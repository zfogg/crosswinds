use bevy::{picking::hover::Hovered, ui::Pressed, ui_widgets::Button};
use bevy::{
    prelude::*,
    text::FontSize,
    window::{CursorOptions, PrimaryWindow},
};
use crosswinds_sim::{HeroDefinition, HeroId, MatchCommand, MatchOutcome, MatchState};

use crate::view_transition::{ViewTransition, ViewTransitions};
use crate::{Game, PlayerInput, PreviousPositions, ShoulderLook, modal, positions, shoulder};
use crate::{hero_picker, ui_style as style};

/// The displayed route, including pages inside settings and debug tools.
/// Set `NextState<Screen>` to navigate. The transition plugin applies it at blackout.
/// Use `set_if_different` for navigation and `set` to intentionally reset the current view.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, States)]
pub(crate) enum Screen {
    #[default]
    Loading,
    LoadFailed,
    Title,
    TitleSettings(SettingsTab),
    Heroes,
    CampaignQueue,
    Leaderboard(bool),
    Social,
    OnlineRoom,
    OnlineLoading,
    Playing,
    EscMenu,
    LeaveConfirm,
    MatchSettings(SettingsTab),
    Debug(DebugOrigin, DebugPage),
    Results,
    Exiting,
}

impl Screen {
    pub(crate) const TITLE_SETTINGS: Self = Self::TitleSettings(SettingsTab::Display);
    pub(crate) const MATCH_SETTINGS: Self = Self::MatchSettings(SettingsTab::Display);

    pub(crate) fn match_is_live(self) -> bool {
        matches!(
            self,
            Self::Playing
                | Self::EscMenu
                | Self::LeaveConfirm
                | Self::MatchSettings(_)
                | Self::Debug(DebugOrigin::Match, _)
                | Self::OnlineLoading
        )
    }
}

#[derive(Clone, Copy, Component, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum SettingsTab {
    #[default]
    Display,
    Controls,
    Aim,
    Audio,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum DebugOrigin {
    Title,
    Match,
    Results,
}

impl DebugOrigin {
    pub(crate) fn resume(self) -> Screen {
        match self {
            Self::Title => Screen::Title,
            Self::Match => Screen::Playing,
            Self::Results => Screen::Results,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub(crate) enum DebugPage {
    #[default]
    Home,
    History,
    Scripts,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct LiveMatch;

impl ComputedStates for LiveMatch {
    type SourceStates = Screen;
    const ALLOW_SAME_STATE_TRANSITIONS: bool = false;

    fn compute(screen: Screen) -> Option<Self> {
        screen.match_is_live().then_some(Self)
    }
}

#[derive(Clone, Copy, Component)]
enum Action {
    Heroes,
    ArenaHeroes,
    ArenaOnline,
    JoinPrivate,
    Online,
    Title,
    Play(HeroId),
    Try(HeroId),
    OpenEscMenu,
    Debug,
    Resume,
    Rematch,
    QueueAgain,
    Standings,
    Social,
    Settings,
    ExitCrosswinds,
    CancelLeave,
    ConfirmLeave,
}

impl Action {
    fn destination(self, screen: Screen) -> Screen {
        match self {
            Self::Heroes | Self::ArenaHeroes => Screen::Heroes,
            Self::JoinPrivate => Screen::OnlineRoom,
            Self::Online | Self::ArenaOnline => Screen::CampaignQueue,
            Self::QueueAgain => Screen::CampaignQueue,
            Self::Standings => Screen::Leaderboard(screen == Screen::Results),
            Self::Social => Screen::Social,
            Self::Title => Screen::Title,
            Self::Play(_) | Self::Try(_) | Self::Resume | Self::Rematch => Screen::Playing,
            Self::OpenEscMenu => Screen::EscMenu,
            Self::Debug => Screen::Debug(
                match screen {
                    Screen::Title => DebugOrigin::Title,
                    Screen::Results => DebugOrigin::Results,
                    _ => DebugOrigin::Match,
                },
                DebugPage::Home,
            ),
            Self::Settings if screen == Screen::EscMenu => Screen::MATCH_SETTINGS,
            Self::Settings => Screen::TITLE_SETTINGS,
            Self::ExitCrosswinds => Screen::Exiting,
            Self::CancelLeave => Screen::EscMenu,
            Self::ConfirmLeave => Screen::Title,
        }
    }
}

pub(crate) fn reset_bot_match(
    hero: HeroId,
    game: &mut Game,
    look: &mut ShoulderLook,
    previous: &mut PreviousPositions,
) {
    game.0 = MatchState::new(hero);
    *look = ShoulderLook::for_spawn(game.0.hero.facing.to_array());
    *previous = positions(&game.0);
}

pub(crate) fn reset_arena_match(
    hero: HeroId,
    seed: Option<u64>,
    game: &mut Game,
    look: &mut ShoulderLook,
    previous: &mut PreviousPositions,
) {
    game.0 = seed.map_or_else(
        || MatchState::arena_practice(hero),
        |seed| MatchState::arena_practice_with_seed(hero, seed),
    );
    *look = ShoulderLook::for_spawn(game.0.hero.facing.to_array());
    *previous = positions(&game.0);
}

const HERO_SHORTCUTS: [(KeyCode, &str); 9] = [
    (KeyCode::Digit1, "1"),
    (KeyCode::Digit2, "2"),
    (KeyCode::Digit3, "3"),
    (KeyCode::Digit4, "4"),
    (KeyCode::Digit5, "5"),
    (KeyCode::Digit6, "6"),
    (KeyCode::Digit7, "7"),
    (KeyCode::Digit8, "8"),
    (KeyCode::Digit9, "9"),
];

#[derive(Component)]
struct Overlay;

#[derive(Default, Resource)]
struct LeaveRequest(Option<Action>);

#[derive(Default, Resource)]
struct LocalMatchRequest(Option<LocalMatch>);

#[derive(Default, Resource)]
struct ArenaSelection(bool);

enum LocalMatch {
    Play(HeroId),
    Arena(HeroId),
    Practice(HeroId),
    Rematch,
}

pub(crate) struct MatchMenu;

impl Plugin for MatchMenu {
    fn build(&self, app: &mut App) {
        app.init_state::<Screen>()
            .add_computed_state::<LiveMatch>()
            .add_plugins(ViewTransitions)
            .init_resource::<LeaveRequest>()
            .init_resource::<LocalMatchRequest>()
            .init_resource::<ArenaSelection>()
            .add_systems(
                StateTransition,
                start_local_match
                    .in_set(bevy::state::state::StateTransitionSystems::TransitionSchedules)
                    .run_if(resource_changed::<State<Screen>>),
            )
            .add_systems(OnExit(Screen::Playing), suspend_controls)
            .add_systems(
                Update,
                exit_crosswinds
                    .run_if(in_state(Screen::Exiting))
                    .run_if(crate::view_transition::accepts_input),
            )
            .add_systems(Update, menu_input.run_if(crate::too_small::fits));
        for screen in [
            Screen::Loading,
            Screen::LoadFailed,
            Screen::Title,
            Screen::Heroes,
            Screen::EscMenu,
            Screen::LeaveConfirm,
            Screen::Results,
        ] {
            app.add_systems(OnEnter(screen), show_menu)
                .add_systems(OnExit(screen), clear_menu);
        }
    }
}

fn show_menu(
    mut commands: Commands,
    screen: Res<State<Screen>>,
    game: Res<Game>,
    online: Option<Res<crate::net::Online>>,
    assets: Option<Res<AssetServer>>,
    leave: Res<LeaveRequest>,
    arena: Res<ArenaSelection>,
    social: Option<Res<crate::social::Social>>,
) {
    let mut actions = Vec::new();
    let (heading, detail) = match screen.get() {
        Screen::Loading => ("Crosswinds", "Loading maps"),
        Screen::LoadFailed => (
            "Crosswinds",
            "A game map could not load. Restart to try again.",
        ),
        Screen::Title => {
            actions.push((Action::ArenaHeroes, "A", "Arena".into()));
            actions.push((Action::Online, "C", "Campaign".into()));
            actions.push((Action::Heroes, "Enter", "Bot Match".into()));
            actions.push((Action::JoinPrivate, "J", "Join private room".into()));
            actions.push((Action::Social, "", "Friends & Party".into()));
            actions.push((Action::Standings, "", "Leaderboard".into()));
            actions.push((Action::Settings, "S", "Settings".into()));
            ("Crosswinds", "Select game mode")
        }
        Screen::Heroes => {
            if arena.0 {
                actions.push((Action::ArenaOnline, "", "Find Arena match".into()));
            }
            for (index, hero) in HeroDefinition::roster().iter().enumerate() {
                let shortcut = HERO_SHORTCUTS.get(index).map_or("", |&(_, label)| label);
                actions.push((Action::Play(hero.id), shortcut, hero.name.clone()));
                let name = hero
                    .name
                    .split_once(',')
                    .map_or(hero.name.as_str(), |(name, _)| name);
                if !arena.0 {
                    actions.push((Action::Try(hero.id), "", format!("Try {name}")));
                }
            }
            (
                "Choose a hero",
                if arena.0 {
                    "The Bellring · Arena practice"
                } else {
                    "Lead Tide on Gale Reach."
                },
            )
        }
        Screen::EscMenu => {
            actions.push((Action::Resume, "Esc", "Resume".into()));
            actions.push((Action::Settings, "S", "Settings".into()));
            actions.push((Action::Title, "", "Exit match".into()));
            actions.push((Action::ExitCrosswinds, "", "Exit Crosswinds".into()));
            ("Match menu", "Match is live")
        }
        Screen::LeaveConfirm => {
            let quitting = matches!(leave.0, Some(Action::ExitCrosswinds));
            actions.push((Action::CancelLeave, "Esc", "Stay in match".into()));
            actions.push((
                Action::ConfirmLeave,
                "",
                if quitting {
                    "Quit Crosswinds"
                } else {
                    "Leave match"
                }
                .into(),
            ));
            ("Leave this match?", "The other players will keep playing.")
        }
        Screen::TitleSettings(_) | Screen::MatchSettings(_) | Screen::Debug(..) => {
            return;
        }
        Screen::Results => {
            if online
                .as_ref()
                .is_some_and(|session| session.round.is_some())
            {
                if online.as_ref().is_some_and(|session| session.managed) {
                    if social
                        .as_deref()
                        .is_some_and(crate::social::Social::in_party)
                    {
                        actions.push((Action::Social, "R", "Return to party".into()));
                    } else if online
                        .as_deref()
                        .and_then(crate::net::Online::managed_match_id)
                        .is_some()
                    {
                        actions.push((Action::QueueAgain, "R", "Queue again".into()));
                    }
                    if online
                        .as_deref()
                        .and_then(crate::net::Online::managed_match_id)
                        .is_some()
                    {
                        actions.push((Action::Standings, "", "View match".into()));
                    }
                } else {
                    actions.push((Action::Rematch, "R", "Return to room".into()));
                }
                actions.push((Action::Title, "", "Exit match".into()));
            } else {
                actions.push((Action::Rematch, "R", "Play again".into()));
                actions.push((Action::Heroes, "H", "Hero select".into()));
            }
            match (game.0.outcome, game.0.arena_tickets()) {
                (MatchOutcome::TideVictory, Some(_)) => ("Tide wins", "Arena at The Bellring"),
                (MatchOutcome::GaleVictory, Some(_)) => ("Gale wins", "Arena at The Bellring"),
                (MatchOutcome::TideVictory, None) => ("Tide wins", "Gale's core has fallen."),
                (MatchOutcome::GaleVictory, None) => ("Gale wins", "Tide's core has fallen."),
                (MatchOutcome::InProgress, _) => return,
            }
        }
        Screen::Playing
        | Screen::Leaderboard(_)
        | Screen::Social
        | Screen::CampaignQueue
        | Screen::OnlineRoom
        | Screen::OnlineLoading
        | Screen::Exiting => {
            return;
        }
    };
    let contents = |panel: &mut ChildSpawnerCommands| {
        let result = (*screen.get() == Screen::Results).then(|| {
            (
                &game.0,
                online.as_ref().and_then(|online| online.round.as_ref()),
            )
        });
        draw_menu(panel, heading, detail, actions, assets.as_deref(), result);
    };
    if matches!(screen.get(), Screen::EscMenu | Screen::LeaveConfirm) {
        modal::spawn(&mut commands, Overlay, 430.0, contents);
        return;
    }
    let home = *screen.get() == Screen::Title;
    let veil = if home || *screen.get() == Screen::Heroes {
        0.28
    } else if matches!(screen.get(), Screen::Loading | Screen::LoadFailed) {
        1.0
    } else {
        0.78
    };
    commands
        .spawn((
            Overlay,
            style::FocusScope,
            GlobalZIndex(20),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: if home {
                    JustifyContent::SpaceBetween
                } else {
                    JustifyContent::Start
                },
                padding: UiRect::all(Val::Px(22.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.05, 0.08, veil)),
        ))
        .with_children(|root| {
            style::scroll_panel(
                root,
                Node {
                    width: Val::Percent(if home { 56.0 } else { 100.0 }),
                    max_width: Val::Px(
                        if matches!(screen.get(), Screen::Heroes | Screen::Results) {
                            920.0
                        } else {
                            430.0
                        },
                    ),
                    max_height: Val::Percent(100.0),
                    overflow: Overflow::scroll_y(),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(7.0),
                    padding: UiRect::all(Val::Px(22.0)),
                    border_radius: BorderRadius::all(Val::Px(20.0)),
                    ..default()
                },
                BackgroundColor(style::PANEL),
                contents,
            );
            if home {
                crate::social::home_friends(root);
            }
        });
}

fn draw_menu(
    panel: &mut ChildSpawnerCommands,
    heading: &str,
    detail: &str,
    actions: Vec<(Action, &str, String)>,
    assets: Option<&AssetServer>,
    result: Option<(&MatchState, Option<&crate::net::Playback>)>,
) {
    panel.spawn((
        Text::new(heading),
        style::heading(38.0),
        TextColor(style::CREAM),
    ));
    if !detail.is_empty() {
        panel.spawn((
            Text::new(detail),
            TextFont {
                font_size: FontSize::Px(15.0),
                ..default()
            },
            TextColor(style::MUTED),
            Node {
                margin: UiRect::bottom(Val::Px(7.0)),
                ..default()
            },
        ));
    }
    if let Some((game, round)) = result {
        if let Some(tickets) = game.arena_tickets() {
            panel.spawn((
                Text::new(format!("Tide {}   ·   {} Gale", tickets.tide, tickets.gale)),
                style::heading(23.0),
                TextColor(style::MINT),
            ));
        }
        crate::debrief::draw(panel, game, round);
        if actions
            .iter()
            .any(|(action, _, _)| matches!(action, Action::Standings))
        {
            panel.spawn((
                crate::ladder::ResultLabel,
                Text::new("Publishing match result…"),
                style::text(15.0),
                TextColor(style::MINT),
            ));
        }
    }
    if actions
        .iter()
        .any(|(action, _, _)| matches!(action, Action::Play(_)))
    {
        panel.spawn(hero_picker::list()).with_children(|cards| {
            for (action, key, _) in &actions {
                if let Action::Play(id) = action
                    && let Some(hero) = HeroDefinition::roster().iter().find(|hero| hero.id == *id)
                {
                    hero_picker::card(cards, hero, assets, *action, key);
                }
            }
        });
    }
    let (practice, actions): (Vec<_>, Vec<_>) = actions
        .into_iter()
        .filter(|(action, _, _)| !matches!(action, Action::Play(_)))
        .partition(|(action, _, _)| matches!(action, Action::Try(_)));
    if !practice.is_empty() {
        panel.spawn(hero_picker::list()).with_children(|row| {
            for (action, key, label) in practice {
                menu_button(row, action, key, label);
            }
        });
    }
    for (action, key, label) in actions {
        menu_button(panel, action, key, label);
    }
}

fn menu_button(panel: &mut ChildSpawnerCommands, action: Action, key: &str, label: String) {
    let primary = matches!(
        action,
        Action::Heroes
            | Action::Resume
            | Action::QueueAgain
            | Action::Rematch
            | Action::CancelLeave
    );
    let ink = if primary { style::INK } else { style::CREAM };
    panel
        .spawn((
            Button,
            style::HoverMotion::button(primary),
            action,
            Node {
                min_height: Val::Px(35.0),
                flex_grow: if matches!(action, Action::Try(_)) {
                    1.0
                } else {
                    0.0
                },
                padding: UiRect::horizontal(Val::Px(11.0)),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                border_radius: BorderRadius::all(Val::Px(8.0)),
                ..default()
            },
            BackgroundColor(style::control_color(primary, false)),
        ))
        .with_children(|row| {
            row.spawn((
                Text::new(label),
                TextColor(ink),
                TextFont {
                    font_size: FontSize::Px(17.0),
                    ..default()
                },
            ));
            if !key.is_empty() {
                row.spawn((
                    Text::new(key),
                    TextFont {
                        font_size: FontSize::Px(14.0),
                        ..default()
                    },
                    TextColor(ink),
                ));
            }
        });
}

fn clear_menu(mut commands: Commands, roots: Query<Entity, With<Overlay>>) {
    for root in &roots {
        commands.entity(root).despawn();
    }
}

fn suspend_controls(
    mut look: ResMut<ShoulderLook>,
    mut input: ResMut<PlayerInput>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    look.captured = false;
    look.cursor_mode = crate::hud_input::CursorMode::Menu;
    *input = PlayerInput::default();
    if let Ok(mut cursor) = cursor.single_mut() {
        shoulder::set_cursor_capture(&mut cursor, false);
    }
}

type MenuButtons<'w, 's> = Query<
    'w,
    's,
    (
        &'static Hovered,
        Option<Ref<'static, Pressed>>,
        &'static Action,
        Option<&'static mut BorderColor>,
    ),
>;

fn menu_input(
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<State<Screen>>,
    (mut next, transition, mut leave): (
        ResMut<NextState<Screen>>,
        Res<ViewTransition>,
        ResMut<LeaveRequest>,
    ),
    (mut local_match, mut arena): (ResMut<LocalMatchRequest>, ResMut<ArenaSelection>),
    mut buttons: MenuButtons,
    (mut online, mut queue): (
        Option<ResMut<crate::net::Online>>,
        Option<ResMut<crate::campaign_queue::Queue>>,
    ),
) {
    if transition.blocks_input() {
        return;
    }
    let mut click = None;
    for (hovered, pressed, &action, border) in &mut buttons {
        let active = hovered.get() || pressed.is_some();
        if let Some(mut border) = border {
            border.set_if_neq(BorderColor::all(if active {
                style::PINK
            } else {
                style::RULE
            }));
        }
        if pressed.is_some_and(|state| state.is_added()) {
            click = Some(action);
        }
    }
    let action = click.or_else(|| keyboard_action(*screen.get(), &keys));
    let Some(mut action) = action else {
        return;
    };
    let managed_result = *screen.get() == Screen::Results
        && online
            .as_ref()
            .is_some_and(|session| session.managed && session.round.is_some());
    if managed_result && matches!(action, Action::Rematch) {
        action = if online
            .as_deref()
            .and_then(crate::net::Online::managed_match_id)
            .is_none()
        {
            Action::Social
        } else {
            Action::QueueAgain
        };
    }
    if needs_leave_confirmation(
        *screen.get(),
        online
            .as_ref()
            .is_some_and(|session| session.round.is_some()),
        action,
    ) {
        leave.0 = Some(if matches!(action, Action::ExitCrosswinds) {
            action
        } else {
            Action::Title
        });
        next.set_if_different(Screen::LeaveConfirm);
        return;
    }
    if matches!(action, Action::ConfirmLeave) {
        action = leave.0.take().unwrap_or(Action::CancelLeave);
    } else if matches!(action, Action::CancelLeave) {
        leave.0 = None;
    }
    match action {
        Action::Heroes if *screen.get() == Screen::Title => arena.0 = false,
        Action::ArenaHeroes => arena.0 = true,
        Action::Play(hero) => {
            mode_selected(if arena.0 { "arena" } else { "bots" }, "menu");
            local_match.0 = Some(if arena.0 {
                LocalMatch::Arena(hero)
            } else {
                LocalMatch::Play(hero)
            });
        }
        Action::Try(hero) => {
            mode_selected("practice", "menu");
            local_match.0 = Some(LocalMatch::Practice(hero));
        }
        Action::Online | Action::ArenaOnline => {
            let mode = if matches!(action, Action::ArenaOnline) {
                crosswinds_protocol::RoomMode::Arena
            } else {
                crosswinds_protocol::RoomMode::Campaign
            };
            if let Some(queue) = &mut queue {
                queue.select_mode(mode);
            }
            mode_selected(
                if matches!(action, Action::ArenaOnline) {
                    "arena"
                } else {
                    "campaign"
                },
                "menu",
            );
        }
        Action::Title | Action::QueueAgain | Action::Social => {
            if matches!(action, Action::QueueAgain) {
                mode_selected("campaign", "menu");
            }
            if let Some(session) = &mut online
                && session.round.is_some()
            {
                if managed_result && let Some(queue) = &mut queue {
                    queue.finish_assignment(matches!(action, Action::QueueAgain));
                }
                session.leave();
            }
        }
        Action::Rematch | Action::Heroes
            if *screen.get() == Screen::Results
                && online
                    .as_ref()
                    .is_some_and(|session| session.round.is_some()) =>
        {
            if let Some(session) = &mut online
                && !session.managed
            {
                session
                    .outgoing
                    .push(crosswinds_protocol::ClientRoomMessage::ReturnToRoom);
            }
            return;
        }
        Action::Rematch => local_match.0 = Some(LocalMatch::Rematch),
        _ => {}
    }
    next.set_if_different(action.destination(*screen.get()));
}

pub(crate) fn mode_selected(mode: &'static str, source: &'static str) {
    let operation = gotel::process::Span::start("game.mode_selected");
    operation.attribute("game.mode", mode);
    operation.attribute("game.selection_source", source);
    operation.finish("selected", None);
}

pub(crate) fn local_game_started(mode: &'static str) {
    let operation = gotel::process::Span::start("game.started");
    operation.attribute("game.mode", mode);
    operation.finish("started", None);
}

// Swap the match data with the route, before its enter systems warm up the new scene.
fn start_local_match(
    screen: Res<State<Screen>>,
    mut request: ResMut<LocalMatchRequest>,
    mut game: ResMut<Game>,
    mut look: ResMut<ShoulderLook>,
    mut previous: ResMut<PreviousPositions>,
    practice: Option<ResMut<crate::practice::PracticeSession>>,
) {
    let Some(request) = request
        .0
        .take()
        .filter(|_| *screen.get() == Screen::Playing)
    else {
        return;
    };
    match request {
        LocalMatch::Play(hero) => {
            reset_bot_match(hero, &mut game, &mut look, &mut previous);
            local_game_started("bots");
            return;
        }
        LocalMatch::Arena(hero) => {
            reset_arena_match(hero, None, &mut game, &mut look, &mut previous);
            return;
        }
        LocalMatch::Practice(hero) => {
            if let Some(mut practice) = practice {
                practice.begin(hero, &mut game);
                local_game_started("practice");
            }
        }
        LocalMatch::Rematch => {
            game.0.apply_command(MatchCommand::Rematch);
        }
    }
    *look = ShoulderLook::for_spawn(game.0.hero.facing.to_array());
    *previous = positions(&game.0);
}

fn exit_crosswinds(mut exit: MessageWriter<AppExit>) {
    exit.write(AppExit::Success);
}

fn needs_leave_confirmation(screen: Screen, connected: bool, action: Action) -> bool {
    connected
        && screen == Screen::EscMenu
        && matches!(
            action,
            Action::Title | Action::Heroes | Action::ExitCrosswinds
        )
}

fn keyboard_action(screen: Screen, keys: &ButtonInput<KeyCode>) -> Option<Action> {
    action_for_key(screen, |key| keys.just_pressed(key))
}

pub(crate) fn keyboard_destination(screen: Screen, key: KeyCode) -> Screen {
    if let Screen::Debug(origin, page) = screen {
        return match (page, key) {
            (_, KeyCode::Backquote) | (DebugPage::Home, KeyCode::Escape) => origin.resume(),
            (_, KeyCode::Escape) => Screen::Debug(origin, DebugPage::Home),
            (DebugPage::Home, KeyCode::KeyH) => Screen::Debug(origin, DebugPage::History),
            (DebugPage::Home, KeyCode::KeyR) => Screen::Debug(origin, DebugPage::Scripts),
            _ => screen,
        };
    }
    action_for_key(screen, |candidate| candidate == key)
        .map_or(screen, |action| action.destination(screen))
}

fn action_for_key(screen: Screen, pressed: impl Fn(KeyCode) -> bool) -> Option<Action> {
    match screen {
        Screen::Title | Screen::Playing | Screen::Results
            if cfg!(debug_assertions) && pressed(KeyCode::Backquote) =>
        {
            Some(Action::Debug)
        }
        Screen::Title | Screen::EscMenu if pressed(KeyCode::KeyS) => Some(Action::Settings),
        Screen::Title if pressed(KeyCode::KeyC) => Some(Action::Online),
        Screen::Title if pressed(KeyCode::KeyA) => Some(Action::ArenaHeroes),
        Screen::Title if pressed(KeyCode::KeyJ) => Some(Action::JoinPrivate),
        Screen::Title => pressed(KeyCode::Enter).then_some(Action::Heroes),
        Screen::Loading
        | Screen::LoadFailed
        | Screen::TitleSettings(_)
        | Screen::MatchSettings(_)
        | Screen::Leaderboard(_)
        | Screen::Social
        | Screen::CampaignQueue
        | Screen::Debug(..)
        | Screen::OnlineRoom
        | Screen::OnlineLoading
        | Screen::Exiting => None,
        Screen::Heroes if pressed(KeyCode::Escape) => Some(Action::Title),
        Screen::Heroes => HERO_SHORTCUTS
            .into_iter()
            .zip(HeroDefinition::roster())
            .find_map(|((key, _), hero)| pressed(key).then_some(Action::Play(hero.id))),
        Screen::Playing => pressed(KeyCode::Escape).then_some(Action::OpenEscMenu),
        Screen::EscMenu if pressed(KeyCode::Escape) => Some(Action::Resume),
        Screen::LeaveConfirm => pressed(KeyCode::Escape).then_some(Action::CancelLeave),
        Screen::Results if pressed(KeyCode::KeyR) => Some(Action::Rematch),
        Screen::EscMenu | Screen::Results => pressed(KeyCode::KeyH).then_some(Action::Heroes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;

    #[test]
    fn play_shortcuts_are_inactive_during_startup() {
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::Enter);
        keys.press(KeyCode::Digit1);
        assert!(keyboard_action(Screen::Loading, &keys).is_none());
        assert!(keyboard_action(Screen::LoadFailed, &keys).is_none());
        assert!(matches!(
            keyboard_action(Screen::Title, &keys),
            Some(Action::Heroes)
        ));
        assert_eq!(
            keyboard_destination(Screen::Title, KeyCode::KeyC),
            Screen::CampaignQueue
        );
    }

    #[test]
    fn match_keeps_running_with_gameplay_input_disabled_in_menus() {
        use bevy::asset::AssetApp;

        #[derive(Default, Resource)]
        struct MatchEntries(usize);

        let mut app = App::new();
        let initial = MatchState::new(HeroId::Sable);
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            bevy::asset::AssetPlugin::default(),
            bevy::scene::ScenePlugin,
        ))
        .init_asset::<Font>()
        .init_asset::<Image>()
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_millis(17),
        ))
        .init_resource::<crate::settings::ClientSettings>()
        .insert_resource(positions(&initial))
        .insert_resource(Game(initial))
        .init_resource::<ShoulderLook>()
        .init_resource::<PlayerInput>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<MatchEntries>()
        .add_plugins((MatchMenu, crate::settings_menu::SettingsMenu))
        .add_systems(OnEnter(LiveMatch), |mut entries: ResMut<MatchEntries>| {
            entries.0 += 1
        })
        .add_systems(
            PreUpdate,
            crate::sample_input.run_if(in_state(Screen::Playing)),
        )
        .add_systems(FixedUpdate, crate::tick.run_if(in_state(LiveMatch)));
        app.world_mut()
            .resource_mut::<NextState<Screen>>()
            .set(Screen::Title);
        app.update();
        let press = |app: &mut App, key| {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
            app.update();
            while app.world().resource::<ViewTransition>().blocks_input() {
                app.update();
            }
        };
        let screen = |app: &App| *app.world().resource::<State<Screen>>().get();
        assert_eq!(screen(&app), Screen::Title);
        press(&mut app, KeyCode::KeyS);
        assert_eq!(screen(&app), Screen::TITLE_SETTINGS);
        press(&mut app, KeyCode::Escape);
        assert_eq!(screen(&app), Screen::Title);
        press(&mut app, KeyCode::Enter);
        assert_eq!(screen(&app), Screen::Heroes);
        let mut menu_actions = app.world_mut().query::<&Action>();
        let hero_buttons: Vec<_> = menu_actions
            .iter(app.world())
            .filter_map(|action| match action {
                Action::Play(hero) => Some(*hero),
                _ => None,
            })
            .collect();
        let roster = HeroDefinition::roster();
        assert_eq!(hero_buttons.len(), roster.len());
        for (index, hero) in roster.iter().enumerate() {
            assert!(hero_buttons.contains(&hero.id));
            if let Some(&(key, _)) = HERO_SHORTCUTS.get(index) {
                let mut keys = ButtonInput::default();
                keys.press(key);
                assert!(matches!(
                    keyboard_action(Screen::Heroes, &keys),
                    Some(Action::Play(id)) if id == hero.id
                ));
            }
        }
        press(&mut app, KeyCode::Digit1);
        assert_eq!(screen(&app), Screen::Playing);
        assert_eq!(
            app.world().resource::<Game>().0.hero.definition.id,
            HeroId::Brann
        );

        app.world_mut().resource_mut::<ShoulderLook>().captured = true;
        press(&mut app, KeyCode::Escape);
        assert_eq!(screen(&app), Screen::EscMenu);
        assert!(!app.world().resource::<ShoulderLook>().captured);
        let camera_heading = app.world().resource::<ShoulderLook>().heading();
        let check_live_menu = |app: &mut App| {
            let before = &app.world().resource::<Game>().0;
            let (time, position) = (before.time, before.hero.position);
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .press(MouseButton::Left);
            press(app, KeyCode::KeyW);
            press(app, KeyCode::Space);
            app.world_mut()
                .resource_mut::<PlayerInput>()
                .pending
                .push(MatchCommand::Move {
                    direction: Vec3::X.to_array(),
                });
            app.world_mut().run_schedule(FixedUpdate);
            let game = &app.world().resource::<Game>().0;
            assert!(game.time > time);
            assert_eq!(game.hero.position, position);
            assert_eq!(
                app.world().resource::<ShoulderLook>().heading(),
                camera_heading
            );
            let input = app.world().resource::<PlayerInput>();
            assert_eq!(input.movement, Vec3::ZERO);
            assert!(input.pending.is_empty());
            assert_eq!(app.world().resource::<MatchEntries>().0, 1);
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .reset_all();
        };
        check_live_menu(&mut app);
        press(&mut app, KeyCode::KeyS);
        assert_eq!(screen(&app), Screen::MATCH_SETTINGS);
        check_live_menu(&mut app);
        press(&mut app, KeyCode::Escape);
        assert_eq!(screen(&app), Screen::EscMenu);
        press(&mut app, KeyCode::Escape);
        assert_eq!(screen(&app), Screen::Playing);
        assert_eq!(app.world().resource::<MatchEntries>().0, 1);

        press(&mut app, KeyCode::Escape);
        press(&mut app, KeyCode::KeyS);
        assert_eq!(screen(&app), Screen::MATCH_SETTINGS);
        app.world_mut().resource_mut::<Game>().0.gale_core = 0.0;
        app.world_mut().run_schedule(FixedUpdate);
        app.update();
        assert_eq!(screen(&app), Screen::Results);
        press(&mut app, KeyCode::KeyR);
        assert_eq!(screen(&app), Screen::Playing);
        let match_state = &app.world().resource::<Game>().0;
        assert_eq!(match_state.gale_core, 1000.0);
        assert_eq!(match_state.hero.definition.id, HeroId::Brann);

        let click = |app: &mut App, find: fn(&Action) -> bool| {
            let button = app
                .world_mut()
                .query::<(Entity, &Action)>()
                .iter(app.world())
                .find(|(_, action)| find(action))
                .unwrap()
                .0;
            app.world_mut().entity_mut(button).insert(Pressed);
            app.update();
            app.update();
            while app.world().resource::<ViewTransition>().blocks_input() {
                app.update();
            }
        };
        press(&mut app, KeyCode::Escape);
        click(&mut app, |action| matches!(action, Action::Resume));
        assert_eq!(screen(&app), Screen::Playing);
        press(&mut app, KeyCode::Escape);
        click(&mut app, |action| matches!(action, Action::Title));
        assert_eq!(screen(&app), Screen::Title);
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Digit1);
        press(&mut app, KeyCode::Escape);
        let mut exits = app.world().resource::<Messages<AppExit>>().get_cursor();
        click(&mut app, |action| matches!(action, Action::ExitCrosswinds));
        assert!(
            exits
                .read(app.world().resource::<Messages<AppExit>>())
                .any(|exit| *exit == AppExit::Success)
        );
    }

    #[test]
    fn leaving_an_online_match_requires_confirmation_and_keeps_the_match_live() {
        assert!(needs_leave_confirmation(
            Screen::EscMenu,
            true,
            Action::Title
        ));
        assert!(needs_leave_confirmation(
            Screen::EscMenu,
            true,
            Action::ExitCrosswinds
        ));
        assert!(!needs_leave_confirmation(
            Screen::EscMenu,
            false,
            Action::Title
        ));
        assert!(!needs_leave_confirmation(
            Screen::Results,
            true,
            Action::Title
        ));
        assert!(Screen::LeaveConfirm.match_is_live());
        assert_eq!(
            keyboard_destination(Screen::LeaveConfirm, KeyCode::Escape),
            Screen::EscMenu
        );
    }
}
