use std::{
    sync::{Mutex, mpsc},
    time::{Duration, SystemTime},
};

use bevy::{
    input::{ButtonState, keyboard::KeyboardInput},
    prelude::*,
    ui::Pressed,
    ui_widgets::Button,
};
use crosswinds_protocol::campaign_result::{PublicMatch, PublicPlayer, StandingsPage};
use gotel::{
    opentelemetry::{Context, trace::SpanKind},
    process::Span as Operation,
};
use serde::de::DeserializeOwned;

use crate::{
    campaign_api::matchmaker_endpoint,
    campaign_identity::Identity,
    menu::Screen,
    net::Online,
    player_context::{PlayerContext, PlayerTarget},
    ui_style as style,
};

pub(crate) struct CampaignLadder;

impl Plugin for CampaignLadder {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ladder>()
            .init_resource::<Published>()
            .add_systems(OnEnter(Screen::Results), prepare_result)
            .add_systems(OnExit(Screen::Results), cancel_result_request)
            .add_systems(OnEnter(Screen::Leaderboard(false)), open_top)
            .add_systems(OnEnter(Screen::Leaderboard(true)), open_match)
            .add_systems(
                OnExit(Screen::Leaderboard(false)),
                (clear, cancel_ladder_request),
            )
            .add_systems(
                OnExit(Screen::Leaderboard(true)),
                (clear, cancel_ladder_request),
            )
            .add_systems(
                Update,
                (controls, collect, render, update_search).chain().run_if(
                    |screen: Res<State<Screen>>| matches!(screen.get(), Screen::Leaderboard(_)),
                ),
            )
            .add_systems(
                Update,
                (poll_result, result_label, result_players)
                    .chain()
                    .run_if(in_state(Screen::Results)),
            );
    }
}

#[derive(Clone, Debug)]
enum Page {
    Top {
        offset: i64,
        search: String,
        around_me: bool,
    },
    Player(String),
    Match(String),
}

enum Payload {
    Standings(StandingsPage),
    Player(PublicPlayer),
    Match(PublicMatch),
    Pending,
    Missing,
}

type Reply = Result<Payload, RequestError>;
type Fetch = Mutex<mpsc::Receiver<Reply>>;

#[derive(Resource, Default)]
pub(crate) struct Ladder {
    page: Option<Page>,
    history: Vec<Page>,
    request: Option<Fetch>,
    payload: Option<Reply>,
    search: String,
    editing: bool,
    redraw: bool,
    match_request_after: f64,
    external: Option<(Screen, String)>,
    return_screen: Option<Screen>,
}

#[derive(Resource, Default)]
struct Published {
    id: Option<String>,
    request: Option<Fetch>,
    payload: Option<Reply>,
    next: f64,
}

#[derive(Component)]
struct LadderPanel;

#[derive(Component)]
struct SearchLabel;

#[derive(Component)]
pub(crate) struct ResultLabel;

#[derive(Clone, Component)]
enum Control {
    Open(Page),
    Edit,
    Search,
    Back,
}

fn fetch(page: &Page, identity: Option<&Identity>) -> Fetch {
    let page = page.clone();
    let token = identity.and_then(Identity::token).map(str::to_owned);
    let (sender, receiver) = mpsc::channel();
    let started = SystemTime::now();
    let parent = Context::current();
    std::thread::spawn(move || {
        let span = Operation::at("ladder.request", SpanKind::Client, &parent, started);
        let view = match &page {
            Page::Top {
                around_me: true, ..
            } => "around_me",
            Page::Top { search, .. } if !search.is_empty() => "search",
            Page::Top { .. } => "standings",
            Page::Player(_) => "player",
            Page::Match(_) => "match",
        };
        span.attribute("ladder.view", view);
        let result = configured_endpoint()
            .and_then(|endpoint| request(&endpoint, page, token.as_deref(), &span.context()));
        let (outcome, error) = match &result {
            Ok(Payload::Match(_)) => ("published", None),
            Ok(Payload::Pending) => ("pending", None),
            Ok(Payload::Missing) => ("unavailable", None),
            Ok(_) => ("loaded", None),
            Err(error) if error.kind == "ladder.unauthorized" => ("rejected", None),
            Err(error) => ("failed", Some(error.kind)),
        };
        if sender.send(result).is_ok() {
            span.finish(outcome, error);
        } else {
            span.finish("cancelled", None);
        }
    });
    Mutex::new(receiver)
}

struct RequestError {
    kind: &'static str,
    message: String,
}

fn configured_endpoint() -> Result<String, RequestError> {
    matchmaker_endpoint()
        .map_err(|message| RequestError {
            kind: "ladder.configuration",
            message,
        })?
        .ok_or_else(|| RequestError {
            kind: "ladder.configuration",
            message: "Campaign matchmaking is not configured.".into(),
        })
}

fn request(endpoint: &str, page: Page, token: Option<&str>, context: &Context) -> Reply {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(5)))
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .into();
    let (path, authorize) = match &page {
        Page::Top {
            offset,
            search,
            around_me,
        } => (
            format!(
                "/v1/standings?offset={offset}&around_me={around_me}&search={}",
                encode_query(search),
            ),
            *around_me,
        ),
        Page::Player(tag) => (format!("/v1/players/{tag}"), false),
        Page::Match(id) => (format!("/v1/matches/{id}"), true),
    };
    let mut request = gotel::tracers::ureq::inject(agent.get(format!("{endpoint}{path}")), context);
    if authorize && let Some(token) = token {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    let response = request.call().map_err(|_| RequestError {
        kind: "ladder.network",
        message: "Could not reach the Campaign matchmaker.".into(),
    })?;
    let status = response.status().as_u16();
    match status {
        200 => match page {
            Page::Top { .. } => read_json(response).map(Payload::Standings),
            Page::Player(_) => read_json(response).map(Payload::Player),
            Page::Match(_) => read_json(response).map(Payload::Match),
        },
        202 => Ok(Payload::Pending),
        404 => Ok(Payload::Missing),
        401 => Err(RequestError {
            kind: "ladder.unauthorized",
            message: "Sign in to view standings around your rank.".into(),
        }),
        _ => Err(RequestError {
            kind: if matches!(status, 408 | 429 | 500..=599) {
                "ladder.http_temporary"
            } else {
                "ladder.http"
            },
            message: "Could not load Campaign standings.".into(),
        }),
    }
}

fn read_json<T: DeserializeOwned>(
    mut response: ureq::http::Response<ureq::Body>,
) -> Result<T, RequestError> {
    response.body_mut().read_json().map_err(|_| RequestError {
        kind: "ladder.response",
        message: "The matchmaker response was invalid.".into(),
    })
}

fn encode_query(text: &str) -> String {
    let mut output = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            output.push(char::from(byte));
        } else {
            use std::fmt::Write;
            let _ = write!(output, "%{byte:02X}");
        }
    }
    output
}

fn receive(request: &mut Option<Fetch>) -> Option<Reply> {
    let result = match request
        .as_mut()?
        .get_mut()
        .expect("ladder receiver")
        .try_recv()
    {
        Ok(reply) => reply,
        Err(mpsc::TryRecvError::Empty) => return None,
        Err(mpsc::TryRecvError::Disconnected) => Err(RequestError {
            kind: "ladder.worker",
            message: "The Campaign request stopped.".into(),
        }),
    };
    *request = None;
    Some(result)
}

fn result_retry_delay(reply: &Reply) -> Option<f64> {
    match reply {
        Ok(Payload::Pending) => Some(2.0),
        Err(error)
            if matches!(
                error.kind,
                "ladder.network" | "ladder.http_temporary" | "ladder.worker"
            ) =>
        {
            Some(5.0)
        }
        _ => None,
    }
}

fn top() -> Page {
    Page::Top {
        offset: 0,
        search: String::new(),
        around_me: false,
    }
}

impl Ladder {
    pub(crate) fn open_player(
        &mut self,
        tag: String,
        origin: Screen,
        identity: Option<&Identity>,
        next: &mut NextState<Screen>,
    ) {
        if matches!(origin, Screen::Leaderboard(_)) {
            self.push(Page::Player(tag), identity);
        } else {
            self.external = Some((origin, tag));
            next.set(Screen::Leaderboard(false));
        }
    }

    fn push(&mut self, page: Page, identity: Option<&Identity>) {
        if let Some(previous) = self.page.clone() {
            self.history.push(previous);
        }
        self.show(page, identity);
    }

    fn show(&mut self, page: Page, identity: Option<&Identity>) {
        self.request = Some(fetch(&page, identity));
        if let Page::Top { search, .. } = &page {
            self.search.clone_from(search);
        }
        self.page = Some(page);
        self.payload = None;
        self.editing = false;
        self.redraw = true;
    }
}

fn open_top(mut ladder: ResMut<Ladder>, identity: Option<Res<Identity>>) {
    let external = ladder.external.take();
    *ladder = Ladder::default();
    if let Some((origin, tag)) = external {
        ladder.return_screen = Some(origin);
        ladder.show(Page::Player(tag), identity.as_deref());
    } else {
        ladder.show(top(), identity.as_deref());
    }
}

fn open_match(mut ladder: ResMut<Ladder>, online: Res<Online>, identity: Option<Res<Identity>>) {
    *ladder = Ladder::default();
    let page = online
        .rated_match_id()
        .map_or_else(top, |id| Page::Match(id.to_owned()));
    ladder.show(page, identity.as_deref());
}

fn cancel_ladder_request(mut ladder: ResMut<Ladder>) {
    ladder.request = None;
}

fn clear(mut commands: Commands, panels: Query<Entity, With<LadderPanel>>) {
    for entity in &panels {
        commands.entity(entity).despawn();
    }
}

fn collect(mut ladder: ResMut<Ladder>, identity: Option<Res<Identity>>, time: Res<Time<Real>>) {
    let now = time.elapsed_secs_f64();
    if let Some(reply) = receive(&mut ladder.request) {
        ladder.match_request_after = now + result_retry_delay(&reply).unwrap_or_default();
        ladder.payload = Some(reply);
        ladder.redraw = true;
    } else if ladder.request.is_none()
        && now >= ladder.match_request_after
        && ladder
            .payload
            .as_ref()
            .and_then(result_retry_delay)
            .is_some()
        && let Some(page @ Page::Match(_)) = &ladder.page
    {
        ladder.request = Some(fetch(page, identity.as_deref()));
    }
}

const PASTE_MODIFIERS: [KeyCode; 4] = [
    KeyCode::ControlLeft,
    KeyCode::ControlRight,
    KeyCode::SuperLeft,
    KeyCode::SuperRight,
];

fn controls(
    keys: Res<ButtonInput<KeyCode>>,
    mut modifiers: Local<ButtonInput<KeyCode>>,
    mut events: MessageReader<KeyboardInput>,
    buttons: Query<(&Control, &Pressed), Added<Pressed>>,
    mut ladder: ResMut<Ladder>,
    identity: Option<Res<Identity>>,
    screen: Res<State<Screen>>,
    mut next: ResMut<NextState<Screen>>,
    (transition, context): (
        Option<Res<crate::view_transition::ViewTransition>>,
        Option<Res<PlayerContext>>,
    ),
) {
    if transition.as_ref().is_some_and(|fade| fade.blocks_input())
        || context.is_some_and(|context| context.is_open())
    {
        events.clear();
        sync_search_modifiers(&mut modifiers, &keys);
        return;
    }
    let action = buttons
        .iter()
        .next()
        .map(|(control, _)| control.clone())
        .or_else(|| keys.just_pressed(KeyCode::Escape).then_some(Control::Back))
        .or_else(|| {
            (ladder.editing && keys.just_pressed(KeyCode::Enter)).then_some(Control::Search)
        });
    for event in events.read() {
        if track_search_modifier(&mut modifiers, event.key_code, event.state) {
            continue;
        }
        if !ladder.editing || event.state != ButtonState::Pressed {
            continue;
        }
        if event.key_code == KeyCode::Backspace {
            ladder.search.pop();
        } else if event.key_code == KeyCode::KeyV && modifiers.any_pressed(PASTE_MODIFIERS) {
            if let Ok(text) =
                arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text())
            {
                append_search(&mut ladder.search, &text);
            }
        } else if let Some(text) = &event.text {
            append_search(&mut ladder.search, text);
        }
    }
    sync_search_modifiers(&mut modifiers, &keys);
    let identity = identity.as_deref();
    match action {
        Some(Control::Edit) => ladder.editing = true,
        Some(Control::Search) => {
            let search = ladder.search.trim().to_owned();
            ladder.show(
                Page::Top {
                    offset: 0,
                    search,
                    around_me: false,
                },
                identity,
            );
        }
        Some(Control::Open(page)) => {
            if matches!(&page, Page::Player(_) | Page::Match(_)) {
                ladder.push(page, identity);
            } else {
                ladder.show(page, identity);
            }
        }
        Some(Control::Back) => {
            if let Some(previous) = ladder.history.pop() {
                ladder.show(previous, identity);
            } else {
                next.set(ladder.return_screen.unwrap_or(
                    if *screen.get() == Screen::Leaderboard(true) {
                        Screen::Results
                    } else {
                        Screen::Title
                    },
                ));
            }
        }
        None => {}
    }
}

fn track_search_modifier(
    modifiers: &mut ButtonInput<KeyCode>,
    key: KeyCode,
    state: ButtonState,
) -> bool {
    if !PASTE_MODIFIERS.contains(&key) {
        return false;
    }
    match state {
        ButtonState::Pressed => modifiers.press(key),
        ButtonState::Released => modifiers.release(key),
    }
    true
}

fn sync_search_modifiers(modifiers: &mut ButtonInput<KeyCode>, keys: &ButtonInput<KeyCode>) {
    modifiers.reset_all();
    for modifier in PASTE_MODIFIERS {
        if keys.pressed(modifier) {
            modifiers.press(modifier);
        }
    }
}

fn append_search(search: &mut String, text: &str) {
    let room = 64_usize.saturating_sub(search.chars().count());
    search.extend(text.chars().filter(|c| !c.is_control()).take(room));
}

fn update_search(ladder: Res<Ladder>, mut labels: Query<&mut Text, With<SearchLabel>>) {
    for mut label in &mut labels {
        let text = if ladder.search.is_empty() {
            "Display name or full handle"
        } else {
            &ladder.search
        };
        let caret = if ladder.editing { " |" } else { "" };
        label.set_if_neq(Text::new(format!("{text}{caret}")));
    }
}

fn render(
    mut commands: Commands,
    mut ladder: ResMut<Ladder>,
    panels: Query<Entity, With<LadderPanel>>,
    identity: Option<Res<Identity>>,
) {
    if !std::mem::take(&mut ladder.redraw) {
        return;
    }
    clear(commands.reborrow(), panels);
    let label = match &ladder.payload {
        Some(Ok(Payload::Player(player))) => player.handle.as_str(),
        Some(Ok(Payload::Match(game))) => {
            if matches!(game.summary.winner, crosswinds_protocol::Team::Tide) {
                "Tide won"
            } else {
                "Gale won"
            }
        }
        _ if matches!(&ladder.page, Some(Page::Match(_))) => "Campaign result",
        _ => "Campaign leaderboard",
    };
    commands
        .spawn((
            LadderPanel,
            style::FocusScope,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                padding: UiRect::all(Val::Px(26.0)),
                ..default()
            },
            BackgroundColor(style::INK),
        ))
        .with_children(|root| {
            style::scroll_panel(
                root,
                Node {
                    width: Val::Percent(100.0),
                    max_width: Val::Px(920.0),
                    flex_direction: FlexDirection::Column,
                    overflow: Overflow::scroll_y(),
                    row_gap: Val::Px(12.0),
                    padding: UiRect::axes(Val::Px(16.0), Val::Px(10.0)),
                    ..default()
                },
                (),
                |panel| {
                    panel
                        .spawn(Node {
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(16.0),
                            margin: UiRect::bottom(Val::Px(7.0)),
                            ..default()
                        })
                        .with_children(|heading| {
                            if let Some(Ok(Payload::Player(profile))) = &ladder.payload {
                                heading.spawn(crate::player_avatar::PlayerAvatar::icon(
                                    &profile.public_tag,
                                    68.0,
                                ));
                            }
                            heading.spawn((
                                Text::new(label),
                                style::heading(38.0),
                                TextColor(style::CREAM),
                                Node {
                                    min_width: Val::Px(0.0),
                                    flex_grow: 1.0,
                                    flex_basis: Val::Px(0.0),
                                    flex_shrink: 1.0,
                                    ..default()
                                },
                            ));
                        });
                    panel
                        .spawn(crate::hero_picker::list())
                        .with_children(|row| {
                            button(row, Control::Back, "Back");
                            button(row, Control::Open(top()), "Top");
                            if identity.as_deref().and_then(Identity::token).is_some() {
                                button(
                                    row,
                                    Control::Open(Page::Top {
                                        offset: 0,
                                        search: String::new(),
                                        around_me: true,
                                    }),
                                    "Around me",
                                );
                            }
                            row.spawn((
                                Button,
                                style::HoverMotion::button(false),
                                Control::Edit,
                                button_node(),
                                BackgroundColor(style::SURFACE),
                            ))
                            .with_child((
                                SearchLabel,
                                Text::default(),
                                style::text(16.0),
                                TextColor(style::MUTED),
                            ));
                            button(row, Control::Search, "Search");
                        });
                    match &ladder.payload {
                        Some(Ok(Payload::Standings(page))) => {
                            let (year, quarter) = (page.season / 10, page.season % 10);
                            line(panel, format!("{year} · Season {quarter}"));
                            if page.rows.is_empty() {
                                line(panel, "No standings match this view.");
                            }
                            if !page.rows.is_empty() {
                                panel.spawn(standing_columns()).with_children(|header| {
                                    for title in ["Rank", "Player", "Score", "W–L"] {
                                        header.spawn((
                                            Text::new(title),
                                            style::heading(13.0),
                                            TextColor(style::MUTED),
                                        ));
                                    }
                                });
                            }
                            for row in &page.rows {
                                standing_row(panel, row, page.placement_matches);
                            }
                            let search = match &ladder.page {
                                Some(Page::Top { search, .. }) => search.clone(),
                                _ => String::new(),
                            };
                            if page.offset > 0 {
                                button(
                                    panel,
                                    Control::Open(Page::Top {
                                        offset: (page.offset - 25).max(0),
                                        search: search.clone(),
                                        around_me: false,
                                    }),
                                    "Previous page",
                                );
                            }
                            if page.has_more {
                                button(
                                    panel,
                                    Control::Open(Page::Top {
                                        offset: page.offset + 25,
                                        search,
                                        around_me: false,
                                    }),
                                    "Next page",
                                );
                            }
                        }
                        Some(Ok(Payload::Player(profile))) => profile_cards(panel, profile),
                        Some(Ok(Payload::Match(game))) => {
                            if let Some(map) = &game.summary.map_name {
                                line(panel, map);
                            }
                            style::bridge_card(
                                panel,
                                Node {
                                    padding: UiRect::all(Val::Px(20.0)),
                                    ..style::card()
                                },
                                |card| {
                                    for text in bridge_lines(game) {
                                        line(card, text);
                                    }
                                },
                            );
                            section_heading(panel, "Score changes");
                            for seat in &game.seats {
                                let delta = seat
                                    .score_after
                                    .zip(seat.score_before)
                                    .map(|(after, before)| format!("{:+}", after - before))
                                    .unwrap_or_else(|| "—".into());
                                let handle = seat.handle.as_deref().unwrap_or("Unclaimed player");
                                let label = format!(
                                    "{:?} · {handle} · {} · {delta}",
                                    seat.team,
                                    seat.hero_name.as_deref().unwrap_or("Hero unavailable")
                                );
                                if let Some(tag) = &seat.player {
                                    data_link(
                                        panel,
                                        Control::Open(Page::Player(tag.clone())),
                                        &label,
                                        style::MINT,
                                    )
                                    .insert(PlayerTarget::new(tag, handle));
                                } else {
                                    line(panel, label);
                                }
                            }
                        }
                        Some(Ok(Payload::Pending)) => line(panel, "Standings are updating…"),
                        Some(Ok(Payload::Missing)) => line(panel, "This result is unavailable."),
                        Some(Err(error)) => line(panel, error.message.as_str()),
                        None => line(panel, "Loading…"),
                    }
                },
            );
        });
}

fn standing_columns() -> Node {
    Node {
        display: Display::Grid,
        grid_template_columns: vec![
            GridTrack::px(76.0),
            GridTrack::flex(1.0),
            GridTrack::px(58.0),
            GridTrack::px(62.0),
        ],
        column_gap: Val::Px(8.0),
        ..style::card()
    }
}

fn standing_row(
    panel: &mut ChildSpawnerCommands,
    row: &crosswinds_protocol::campaign_result::Standing,
    threshold: i32,
) {
    let rank = row.rank.map_or_else(
        || format!("{}/{threshold} placed", row.wins + row.losses),
        |rank| format!("#{rank}"),
    );
    panel
        .spawn((
            Button,
            PlayerTarget::new(&row.public_tag, &row.handle),
            style::HoverMotion::data(),
            Control::Open(Page::Player(row.public_tag.clone())),
            Node {
                border: UiRect::all(Val::Px(1.0)),
                ..standing_columns()
            },
            BackgroundColor(style::CARD),
        ))
        .with_children(|cells| {
            for (index, (text, color)) in [
                (rank, style::MUTED),
                (row.handle.clone(), style::MINT),
                (row.score.to_string(), style::CREAM),
                (format!("{}–{}", row.wins, row.losses), style::CREAM),
            ]
            .into_iter()
            .enumerate()
            {
                let label = (Text::new(text), style::text(16.0), TextColor(color));
                if index == 1 {
                    cells
                        .spawn(Node {
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(8.0),
                            flex_wrap: FlexWrap::Wrap,
                            min_width: Val::Px(0.0),
                            ..default()
                        })
                        .with_children(|identity| {
                            identity.spawn(crate::player_avatar::PlayerAvatar::icon(
                                &row.public_tag,
                                28.0,
                            ));
                            identity.spawn(label);
                        });
                } else {
                    cells.spawn(label);
                }
            }
        });
}

fn standing(row: &crosswinds_protocol::campaign_result::Standing, threshold: i32) -> String {
    let rank = row.rank.map_or_else(
        || format!("Placing {}/{threshold}", row.wins + row.losses),
        |rank| format!("#{rank}"),
    );
    format!(
        "{rank}   {}   ·   {} score   ·   {}–{}",
        row.handle, row.score, row.wins, row.losses
    )
}

fn line(panel: &mut ChildSpawnerCommands, text: impl Into<String>) {
    panel.spawn((Text::new(text), style::text(17.0), TextColor(style::CREAM)));
}

fn section_heading(panel: &mut ChildSpawnerCommands, title: &str) {
    panel.spawn((
        Text::new(title),
        style::heading(23.0),
        TextColor(style::CREAM),
    ));
}

fn profile_cards(panel: &mut ChildSpawnerCommands, profile: &PublicPlayer) {
    let recent = &profile.recent;
    panel
        .spawn((
            Node {
                padding: UiRect::all(Val::Px(20.0)),
                ..style::card()
            },
            BackgroundColor(style::CARD),
        ))
        .with_children(|card| {
            section_heading(card, "Campaign · Last 30 days");
            let recorded = recent.tracked_matches > 0;
            let metrics = [
                ("Matches", (recent.wins + recent.losses).to_string()),
                ("Win–loss", format!("{}–{}", recent.wins, recent.losses)),
                (
                    "Kills / Deaths / Assists",
                    if recorded {
                        format!("{} / {} / {}", recent.kills, recent.deaths, recent.assists)
                    } else {
                        "—".into()
                    },
                ),
                (
                    "Playtime",
                    if recorded {
                        format!(
                            "{}h {}m",
                            recent.playtime_seconds / 3600,
                            recent.playtime_seconds / 60 % 60
                        )
                    } else {
                        "—".into()
                    },
                ),
            ];
            card.spawn(Node {
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(34.0),
                row_gap: Val::Px(8.0),
                ..default()
            })
            .with_children(|row| {
                for (label, value) in metrics {
                    row.spawn(Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(3.0),
                        ..default()
                    })
                    .with_children(|metric| {
                        metric.spawn((
                            Text::new(label),
                            style::text(14.0),
                            TextColor(style::MUTED),
                        ));
                        metric.spawn((
                            Text::new(value),
                            style::heading(22.0),
                            TextColor(style::CREAM),
                        ));
                    });
                }
            });
            if recent.tracked_matches < recent.wins + recent.losses {
                line(
                    card,
                    format!(
                        "Combat and playtime recorded for {} of {} matches.",
                        recent.tracked_matches,
                        recent.wins + recent.losses
                    ),
                );
            }
        });
    panel
        .spawn((
            Node {
                padding: UiRect::all(Val::Px(20.0)),
                ..style::card()
            },
            BackgroundColor(style::CARD),
        ))
        .with_children(|card| {
            section_heading(card, "Campaign record");
            if let Some(row) = &profile.standing {
                line(card, standing(row, 10));
            }
            line(
                card,
                format!("{} wins · {} losses overall", profile.wins, profile.losses),
            );
        });
    section_heading(panel, "Match history");
    if profile.matches.is_empty() {
        line(panel, "No Campaign matches yet.");
    }
    for game in &profile.matches {
        let (outcome, color) = match game.player_won {
            Some(true) => ("Victory".to_owned(), style::MINT),
            Some(false) => ("Defeat".to_owned(), style::LOSS),
            None => (format!("{:?} won", game.winner), style::MUTED),
        };
        let metadata = format!(
            "{} · {} · {}",
            game.map_name.as_deref().unwrap_or("Map unavailable"),
            game.hero_name.as_deref().unwrap_or("Hero unavailable"),
            game.recorded_at
        );
        data_link(
            panel,
            Control::Open(Page::Match(game.match_id.clone())),
            &outcome,
            color,
        )
        .with_child((
            Text::new(metadata),
            style::text(14.0),
            TextColor(style::MUTED),
        ));
    }
}

fn data_link<'a>(
    panel: &'a mut ChildSpawnerCommands,
    control: Control,
    label: &str,
    ink: Color,
) -> EntityCommands<'a> {
    let mut row = panel.spawn((
        Button,
        control,
        style::HoverMotion::data(),
        BackgroundColor(style::CARD),
        Node {
            border: UiRect::all(Val::Px(1.0)),
            ..style::card()
        },
    ));
    row.with_child((Text::new(label), style::text(16.0), TextColor(ink)));
    row
}

fn button_node() -> Node {
    Node {
        padding: UiRect::axes(Val::Px(12.0), Val::Px(7.0)),
        border_radius: BorderRadius::all(Val::Px(6.0)),
        ..default()
    }
}

fn button(panel: &mut ChildSpawnerCommands, control: Control, text: &str) {
    panel
        .spawn((
            Button,
            style::HoverMotion::button(false),
            control,
            button_node(),
            BackgroundColor(style::SURFACE),
        ))
        .with_child((Text::new(text), style::text(16.0), TextColor(style::CREAM)));
}

fn prepare_result(online: Option<Res<Online>>, mut published: ResMut<Published>) {
    let id = online.as_deref().and_then(Online::rated_match_id);
    if published.id.as_deref() != id {
        *published = Published {
            id: id.map(str::to_owned),
            ..default()
        };
    }
}

fn cancel_result_request(mut published: ResMut<Published>) {
    published.request = None;
}

fn result_players(
    mut commands: Commands,
    published: Res<Published>,
    rows: Query<(Entity, &crate::debrief::ResultSeat), Without<PlayerTarget>>,
) {
    let Some(Ok(Payload::Match(game))) = &published.payload else {
        return;
    };
    for (entity, row) in &rows {
        if let Some(seat) = game.seats.get(row.0)
            && let (Some(tag), Some(handle)) = (&seat.player, &seat.handle)
        {
            commands.entity(entity).insert((
                Button,
                PlayerTarget::new(tag, handle),
                style::HoverMotion::data(),
            ));
        }
    }
}

fn poll_result(
    mut published: ResMut<Published>,
    identity: Option<Res<Identity>>,
    time: Res<Time<Real>>,
) {
    let now = time.elapsed_secs_f64();
    if let Some(reply) = receive(&mut published.request) {
        published.next = now + result_retry_delay(&reply).unwrap_or_default();
        published.payload = Some(reply);
    }
    if published.request.is_none()
        && now >= published.next
        && published
            .payload
            .as_ref()
            .is_none_or(|reply| result_retry_delay(reply).is_some())
        && let Some(id) = &published.id
    {
        published.request = Some(fetch(&Page::Match(id.clone()), identity.as_deref()));
    }
}

fn result_label(
    published: Res<Published>,
    identity: Option<Res<Identity>>,
    mut labels: Query<&mut Text, With<ResultLabel>>,
) {
    let text = match &published.payload {
        Some(Ok(Payload::Match(game))) => {
            let profile = identity.as_deref().and_then(Identity::profile);
            let delta = profile
                .and_then(|profile| {
                    game.seats
                        .iter()
                        .find(|seat| seat.player.as_deref() == Some(profile.public_tag.as_str()))
                })
                .and_then(|seat| seat.score_after.zip(seat.score_before))
                .map_or_else(
                    || "Campaign result published".into(),
                    |(after, before)| format!("Campaign score {:+} · {after}", after - before),
                );
            let lead = game
                .bridge_story
                .as_ref()
                .and_then(|story| story.iter().find(|opening| !opening.crossings.is_empty()))
                .map_or_else(
                    || {
                        bridge_lines(game)
                            .into_iter()
                            .take(2)
                            .collect::<Vec<_>>()
                            .join("\n")
                    },
                    |opening| {
                        format!(
                            "{:?} opened the bridge\n{}",
                            opening.team,
                            crossing_description(opening, 0)
                        )
                    },
                );
            format!("{delta}\n{lead}")
        }
        Some(reply @ Err(_)) if result_retry_delay(reply).is_some() => {
            "Waiting for the matchmaker…".into()
        }
        Some(Ok(Payload::Missing)) | Some(Err(_)) => "The score update is unavailable.".into(),
        _ => "Standings are updating…".into(),
    };
    for mut label in &mut labels {
        label.set_if_neq(Text::new(text.clone()));
    }
}

fn crossing_description(
    opening: &crosswinds_protocol::campaign_result::BridgeOpening,
    index: usize,
) -> String {
    let crossing = &opening.crossings[index];
    let action = if index == 0 {
        "crossed first"
    } else {
        "completed its first crossing"
    };
    let after_close = opening.closed.is_some_and(|tick| {
        (crossing.tick, crossing.ordinal) > (tick, opening.closed_ordinal.unwrap_or(0))
    });
    let timing = if after_close { " after closing" } else { "" };
    format!("{:?} {action}{timing}", crossing.team)
}

fn bridge_lines(game: &PublicMatch) -> Vec<String> {
    let Some(story) = &game.bridge_story else {
        return vec!["Bridge details are unavailable.".into()];
    };
    if story.is_empty() {
        return vec!["The bridge stayed closed.".into()];
    }
    let clock = |tick| {
        let seconds = tick / u64::from(crosswinds_sim::MATCH_TICK_HZ);
        format!("{}:{:02}", seconds / 60, seconds % 60)
    };
    let mut lines = Vec::new();
    for opening in story {
        lines.push(format!(
            "{} · {:?} opened the bridge",
            clock(opening.opened),
            opening.team
        ));
        let mut events = Vec::new();
        for (index, crossing) in opening.crossings.iter().enumerate() {
            events.push((
                crossing.tick,
                i32::from(crossing.ordinal),
                crossing_description(opening, index),
            ));
        }
        for tower in &opening.towers {
            events.push((
                tower.tick,
                i32::from(tower.ordinal),
                format!(
                    "{:?} lost its {} {} tower",
                    tower.team, tower.lane, tower.line
                ),
            ));
        }
        if let Some(closed) = opening.closed {
            events.push((
                closed,
                opening.closed_ordinal.map_or(-1, i32::from),
                "The bridge closed".into(),
            ));
        }
        events.sort_unstable_by_key(|event| (event.0, event.1));
        lines.extend(
            events
                .into_iter()
                .map(|(tick, _, text)| format!("{} · {text}", clock(tick))),
        );
        if opening.crossings.is_empty() {
            lines.push("Neither team completed a crossing.".into());
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosswinds_protocol::{
        Team,
        accounts::{AccountSession, PlayerProfile},
        campaign_result::{
            BridgeCrossing, BridgeOpening, BridgeTowerFall, MatchSeat, MatchSummary,
        },
    };

    #[test]
    fn search_tracks_paste_modifier_events_within_one_frame() {
        let mut modifiers = ButtonInput::default();
        let frame_state = ButtonInput::default();
        for key in [KeyCode::ControlRight, KeyCode::SuperLeft] {
            assert!(track_search_modifier(
                &mut modifiers,
                key,
                ButtonState::Pressed
            ));
            assert!(!track_search_modifier(
                &mut modifiers,
                KeyCode::KeyV,
                ButtonState::Pressed
            ));
            assert!(modifiers.any_pressed(PASTE_MODIFIERS));
            assert!(track_search_modifier(
                &mut modifiers,
                key,
                ButtonState::Released
            ));
            assert!(!modifiers.any_pressed(PASTE_MODIFIERS));
        }
        modifiers.press(KeyCode::ControlLeft);
        sync_search_modifiers(&mut modifiers, &frame_state);
        assert!(!modifiers.any_pressed(PASTE_MODIFIERS));
    }

    #[test]
    fn match_requests_send_the_assignment_and_authenticate_only_for_match_reads() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
        };

        let id = "af804256-e788-42a6-a632-e02650688bc4";
        let token = "test-participant-token";
        let game = PublicMatch {
            summary: MatchSummary {
                map_name: None,
                hero_name: None,
                player_won: None,
                match_id: id.into(),
                winner: Team::Gale,
                season: Some(20264),
                recorded_at: String::new(),
            },
            seats: Vec::new(),
            bridge_story: Some(Vec::new()),
        };
        let json = serde_json::to_string(&game).unwrap();
        let serve = |page, expected_path, expected_token, status, body: String| {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let endpoint = format!("http://{}", listener.local_addr().unwrap());
            let responder = thread::spawn(move || {
                let (mut connection, _) = listener.accept().unwrap();
                connection
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut headers = BufReader::new(&mut connection);
                let mut line = String::new();
                headers.read_line(&mut line).unwrap();
                assert_eq!(line.trim_end(), format!("GET {expected_path} HTTP/1.1"));
                let mut authorization = None;
                loop {
                    line.clear();
                    assert_ne!(headers.read_line(&mut line).unwrap(), 0);
                    let header = line.trim_end();
                    if header.is_empty() {
                        break;
                    }
                    if let Some((name, value)) = header.split_once(':')
                        && name.eq_ignore_ascii_case("authorization")
                    {
                        authorization = Some(value.trim().to_owned());
                    }
                }
                assert_eq!(authorization.as_deref(), expected_token);
                write!(
                    connection,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len(),
                ).unwrap();
            });
            let response = request(&endpoint, page, Some(token), &Context::new());
            responder.join().unwrap();
            response
        };
        let path = format!("/v1/matches/{id}");
        let auth = Some("Bearer test-participant-token");
        let result = |status, body| serve(Page::Match(id.into()), path.clone(), auth, status, body);
        assert!(matches!(
            result("202 Accepted", String::new()),
            Ok(Payload::Pending)
        ));
        assert_eq!(
            result_retry_delay(&result("503 Service Unavailable", String::new())),
            Some(5.0)
        );
        assert!(
            matches!(result("200 OK", json), Ok(Payload::Match(game)) if game.summary.match_id == id)
        );
        assert!(matches!(
            result("404 Not Found", String::new()),
            Ok(Payload::Missing)
        ));
        assert!(matches!(
            serve(
                Page::Player("000001".into()),
                "/v1/players/000001".into(),
                None,
                "404 Not Found",
                String::new()
            ),
            Ok(Payload::Missing)
        ));
    }

    #[test]
    fn results_show_pending_then_published_and_stop_when_unavailable() {
        let mut app = App::new();
        app.init_resource::<Published>()
            .init_resource::<Time<Real>>()
            .add_systems(Update, (prepare_result, poll_result, result_label).chain());
        let id = "af804256-e788-42a6-a632-e02650688bc4";
        let mut online = Online::new(None);
        online.assign(id.into(), Vec::new(), "Assigned".into());
        app.insert_resource(online);
        app.insert_resource(Identity::with_test_session(AccountSession {
            access_token: String::new(),
            expires_at: String::new(),
            player: PlayerProfile::new("account".into(), "Stormcrow".into(), 1),
        }));
        let label = app.world_mut().spawn((Text::default(), ResultLabel)).id();
        app.world_mut().run_system_cached(prepare_result).unwrap();
        assert_eq!(app.world().resource::<Published>().id.as_deref(), Some(id));
        let mut reply = |response| {
            let (send, receive) = mpsc::channel();
            send.send(response)
                .unwrap_or_else(|_| panic!("results receiver closed"));
            app.world_mut().resource_mut::<Published>().request = Some(Mutex::new(receive));
            app.update();
            app.world().get::<Text>(label).unwrap().0.clone()
        };
        assert_eq!(reply(Ok(Payload::Pending)), "Standings are updating…");
        let transient = Err(RequestError {
            kind: "ladder.network",
            message: "Could not reach the Campaign matchmaker.".into(),
        });
        assert_eq!(result_retry_delay(&transient), Some(5.0));
        assert_eq!(reply(transient), "Waiting for the matchmaker…");
        let text = reply(Ok(Payload::Match(PublicMatch {
            summary: MatchSummary {
                map_name: None,
                hero_name: None,
                player_won: None,
                match_id: id.into(),
                winner: Team::Gale,
                season: Some(20264),
                recorded_at: String::new(),
            },
            seats: vec![MatchSeat {
                hero_name: None,
                player: Some("000001".into()),
                handle: Some("Stormcrow#000001".into()),
                team: Team::Gale,
                score_before: Some(937),
                score_after: Some(945),
            }],
            bridge_story: None,
        })));
        assert!(text.starts_with("Campaign score +8 · 945"));
        assert_eq!(
            reply(Ok(Payload::Missing)),
            "The score update is unavailable."
        );
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_secs(5));
        app.update();
        assert!(app.world().resource::<Published>().request.is_none());
    }

    #[test]
    fn search_encodes_handles_and_unicode_without_changing_query_parameters() {
        assert_eq!(
            encode_query("Tide Finch#000042&Î²"),
            "Tide%20Finch%23000042%26%CE%B2",
        );
    }

    #[test]
    fn bridge_story_orders_same_tick_events_and_keeps_empty_openings_visible() {
        let result = PublicMatch {
            summary: MatchSummary {
                map_name: None,
                hero_name: None,
                player_won: None,
                match_id: String::new(),
                winner: Team::Gale,
                season: Some(20264),
                recorded_at: String::new(),
            },
            seats: Vec::new(),
            bridge_story: Some(vec![
                BridgeOpening {
                    team: Team::Tide,
                    opened: 600,
                    closed: Some(720),
                    closed_ordinal: Some(1),
                    crossings: vec![BridgeCrossing {
                        team: Team::Gale,
                        tick: 720,
                        ordinal: 2,
                    }],
                    towers: vec![BridgeTowerFall {
                        team: Team::Tide,
                        lane: "Low Docks".into(),
                        line: "outer".into(),
                        tick: 720,
                        ordinal: 0,
                    }],
                },
                BridgeOpening {
                    team: Team::Gale,
                    opened: 1200,
                    closed: None,
                    closed_ordinal: None,
                    crossings: Vec::new(),
                    towers: Vec::new(),
                },
            ]),
        };
        assert_eq!(
            bridge_lines(&result),
            [
                "0:10 · Tide opened the bridge",
                "0:12 · Tide lost its Low Docks outer tower",
                "0:12 · The bridge closed",
                "0:12 · Gale crossed first after closing",
                "0:20 · Gale opened the bridge",
                "Neither team completed a crossing.",
            ]
        );
    }
}
