use bevy::{prelude::*, text::FontSize, ui::Pressed, ui_widgets::Button};
use crosswinds_protocol::matchmaking::{QueueEntry, QueueStatus, ReadyAnswer};
use crosswinds_sim::TeamRole;

use crate::{
    campaign_account_ui as account_ui,
    campaign_api::{Connection, QueueFailure, Request},
    campaign_identity::Identity,
    menu::Screen,
    net::Online,
    ui_style as style,
    view_transition::{PanelMotion, ViewTransition},
};

pub(crate) struct CampaignQueueMenu;

impl Plugin for CampaignQueueMenu {
    fn build(&self, app: &mut App) {
        app.init_resource::<Queue>()
            .init_resource::<Identity>()
            .init_resource::<account_ui::Form>()
            .add_systems(OnEnter(Screen::CampaignQueue), (spawn, account_ui::spawn))
            .add_systems(
                OnExit(Screen::CampaignQueue),
                (despawn, account_ui::despawn),
            )
            .add_systems(
                Update,
                (
                    account_ui::input,
                    // Handle clicks against the status the player saw before applying a poll.
                    controls,
                    update,
                    refresh_labels,
                    account_ui::render,
                )
                    .chain()
                    .run_if(in_state(Screen::CampaignQueue)),
            );
    }
}

#[derive(Resource)]
pub(crate) struct Queue {
    connection: Option<Connection>,
    status: QueueStatus,
    error: Option<String>,
    entry: QueueEntry,
    party_size: u8,
    observed_at: f64,
    next_poll: f64,
    known: bool,
    action: Option<Request>,
    assignment: Option<String>,
    leaving_assignment: Option<String>,
    finished_assignment: Option<String>,
    requeue: bool,
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            connection: None,
            status: QueueStatus::Idle,
            error: None,
            entry: QueueEntry {
                max_ping_ms: 120,
                ..default()
            },
            party_size: 2,
            observed_at: 0.0,
            next_poll: 0.0,
            known: false,
            action: None,
            assignment: None,
            leaving_assignment: None,
            finished_assignment: None,
            requeue: false,
        }
    }
}

impl Queue {
    pub(crate) fn select_mode(&mut self, mode: crosswinds_protocol::RoomMode) {
        if self.entry.mode != mode {
            self.entry.party = None;
            self.entry.mode = mode;
        }
    }

    fn visible_mode(&self) -> crosswinds_protocol::RoomMode {
        self.status.mode().unwrap_or(self.entry.mode)
    }

    pub(crate) fn leave_assignment(&mut self) {
        self.leaving_assignment = self.assignment.take();
    }

    pub(crate) fn finish_assignment(&mut self, requeue: bool) {
        self.finished_assignment = self.assignment.take();
        self.requeue = requeue;
    }
}

#[derive(Component)]
struct QueuePanel;

#[derive(Component)]
struct QueueTitle;

#[derive(Component)]
struct QueueNotice;

#[derive(Component)]
struct QueueContents;

enum QueueStage {
    Form,
    Party,
    Searching,
    Ready,
    Starting,
}

#[derive(Clone, Copy, Component)]
enum QueueControl {
    Primary,
    Secondary,
    Ping,
    PartySize,
    CopyParty,
    PasteParty,
    Solo,
    Join,
    Cancel,
    Accept,
    Decline,
    Account,
    PrivateRoom,
    Back,
}

impl QueueControl {
    fn label(self, queue: &Queue) -> String {
        match self {
            Self::Primary => format!("Primary  /  {}", role_name(queue.entry.primary, "Flex")),
            Self::Secondary => {
                format!("Secondary  /  {}", role_name(queue.entry.secondary, "None"))
            }
            Self::Ping => format!("Ping limit  /  {} ms", queue.entry.max_ping_ms),
            Self::PartySize => format!("Party size  /  {}", queue.party_size),
            Self::CopyParty => if queue.entry.party.is_some() {
                "Copy party invite"
            } else {
                "Create and copy invite"
            }
            .into(),
            Self::PasteParty => "Paste party invite".into(),
            Self::Solo => "Play solo".into(),
            Self::Join => "Find match".into(),
            Self::Cancel => "Leave queue".into(),
            Self::Accept => "Accept".into(),
            Self::Decline => "Decline".into(),
            Self::Account => "Account".into(),
            Self::PrivateRoom => "Join a private room".into(),
            Self::Back => "Back".into(),
        }
    }

    fn shown(self, queue: &Queue) -> bool {
        match self {
            Self::Primary
            | Self::Secondary
            | Self::Ping
            | Self::PartySize
            | Self::CopyParty
            | Self::PasteParty
            | Self::Join => queue.known && matches!(queue.status, QueueStatus::Idle),
            Self::Solo => {
                queue.known
                    && matches!(queue.status, QueueStatus::Idle)
                    && queue.entry.party.is_some()
            }
            Self::Back
                if queue.leaving_assignment.is_some() || queue.finished_assignment.is_some() =>
            {
                true
            }
            Self::Back | Self::PrivateRoom => {
                matches!(queue.status, QueueStatus::Idle)
                    && queue.action.is_none()
                    && !queue
                        .connection
                        .as_ref()
                        .is_some_and(Connection::changing_queue)
            }
            Self::Cancel => matches!(
                queue.status,
                QueueStatus::Searching { .. } | QueueStatus::Party { .. }
            ),
            Self::Accept => matches!(
                queue.status,
                QueueStatus::Ready {
                    you_accepted: false,
                    ..
                }
            ),
            Self::Decline => matches!(queue.status, QueueStatus::Ready { .. }),
            Self::Account => {
                Identity::required()
                    && queue.known
                    && matches!(queue.status, QueueStatus::Idle)
                    && queue.action.is_none()
                    && !queue
                        .connection
                        .as_ref()
                        .is_some_and(Connection::changing_queue)
            }
        }
    }

    fn highlight(self) -> bool {
        matches!(self, Self::Join | Self::Accept)
    }
}

fn role_name(role: Option<u8>, empty: &'static str) -> &'static str {
    role.and_then(TeamRole::from_number)
        .map_or(empty, TeamRole::label)
}

fn spawn(mut commands: Commands, mut queue: ResMut<Queue>, identity: Res<Identity>) {
    queue.known = false;
    queue.next_poll = 0.0;
    queue.status = QueueStatus::Idle;
    queue.error = None;
    queue.action = None;
    let require_account =
        Identity::required() || queue.entry.mode == crosswinds_protocol::RoomMode::Arena;
    match Connection::configured(identity.token(), require_account) {
        Ok(None)
            if queue.entry.mode == crosswinds_protocol::RoomMode::Arena
                && !Identity::required() =>
        {
            queue.connection = None;
            queue.error = Some("Arena matchmaking requires Crosswinds account sign-in.".into());
        }
        Ok(connection) => queue.connection = connection,
        Err(error) => {
            queue.connection = None;
            queue.error = Some(error);
        }
    }
    commands
        .spawn((
            QueuePanel,
            style::FocusScope,
            GlobalZIndex(24),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                padding: UiRect::all(Val::Px(16.0)),
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.05, 0.08, 0.28)),
        ))
        .with_children(|root| {
            root.spawn((
                QueueContents,
                PanelMotion::staged(0.25),
                Node {
                    width: Val::Percent(100.0),
                    max_width: Val::Px(535.0),
                    max_height: Val::Percent(100.0),
                    padding: UiRect::all(Val::Px(22.0)),
                    border_radius: BorderRadius::all(Val::Px(20.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(7.0),
                    ..default()
                },
                BackgroundColor(style::PANEL),
            ))
            .with_children(|panel| {
                panel.spawn((
                    QueueTitle,
                    Text::new(queue.visible_mode().name()),
                    style::heading(38.0),
                    TextColor(style::CREAM),
                ));
                panel.spawn((
                    QueueNotice,
                    Text::default(),
                    TextFont::from_font_size(FontSize::Px(15.0)),
                    TextColor(style::MUTED),
                    Node {
                        margin: UiRect::bottom(Val::Px(4.0)),
                        ..default()
                    },
                ));
                for row in [
                    &[QueueControl::Primary, QueueControl::Secondary][..],
                    &[QueueControl::Ping, QueueControl::PartySize],
                    &[
                        QueueControl::CopyParty,
                        QueueControl::PasteParty,
                        QueueControl::Solo,
                    ],
                    &[
                        QueueControl::Join,
                        QueueControl::Cancel,
                        QueueControl::Accept,
                        QueueControl::Decline,
                    ],
                    &[
                        QueueControl::Account,
                        QueueControl::PrivateRoom,
                        QueueControl::Back,
                    ],
                ] {
                    panel
                        .spawn(Node {
                            column_gap: Val::Px(6.0),
                            flex_wrap: FlexWrap::Wrap,
                            row_gap: Val::Px(5.0),
                            ..default()
                        })
                        .with_children(|row_node| {
                            for &action in row {
                                row_node
                                    .spawn((
                                        action,
                                        Button,
                                        style::HoverMotion::button(action.highlight()),
                                        Node {
                                            display: if action.shown(&queue) {
                                                Display::Flex
                                            } else {
                                                Display::None
                                            },
                                            min_height: Val::Px(36.0),
                                            border_radius: BorderRadius::all(Val::Px(8.0)),
                                            padding: UiRect::horizontal(Val::Px(9.0)),
                                            flex_grow: 1.0,
                                            align_items: AlignItems::Center,
                                            ..default()
                                        },
                                        BackgroundColor(style::control_color(
                                            action.highlight(),
                                            false,
                                        )),
                                    ))
                                    .with_child((
                                        Text::new(action.label(&queue)),
                                        style::heading(15.0),
                                        TextColor(if action.highlight() {
                                            style::INK
                                        } else {
                                            style::CREAM
                                        }),
                                    ));
                            }
                        });
                }
            });
        });
}

fn despawn(mut commands: Commands, panels: Query<Entity, With<QueuePanel>>) {
    for entity in &panels {
        commands.entity(entity).despawn();
    }
}

fn update(
    time: Res<Time<Real>>,
    mut queue: ResMut<Queue>,
    mut online: ResMut<Online>,
    mut identity: ResMut<Identity>,
    transition: Res<ViewTransition>,
    mut next: ResMut<NextState<Screen>>,
) {
    let now = time.elapsed_secs_f64();
    if Identity::required() {
        let Some(token) = identity.token() else {
            queue.connection = None;
            queue.known = false;
            queue.action = None;
            return;
        };
        if !queue
            .connection
            .as_ref()
            .is_some_and(|connection| connection.uses_token(token))
        {
            match Connection::configured(Some(token), true) {
                Ok(connection) => {
                    queue.connection = connection;
                    queue.known = false;
                    queue.next_poll = 0.0;
                    queue.error = None;
                }
                Err(error) => queue.error = Some(error),
            }
        }
    }
    if let Some((result, parent)) = queue.connection.as_mut().and_then(Connection::receive) {
        match result {
            Ok(status) => {
                if queue.finished_assignment.is_some()
                    && !matches!(&status, QueueStatus::Assigned { match_id, .. }
                        if Some(match_id) == queue.finished_assignment.as_ref())
                {
                    queue.finished_assignment = None;
                }
                if queue.leaving_assignment.is_some()
                    && !matches!(&status, QueueStatus::Assigned { match_id, .. }
                        if Some(match_id) == queue.leaving_assignment.as_ref())
                {
                    queue.leaving_assignment = None;
                    queue.error = None;
                }
                let before = crate::campaign_api::queue_state(&queue.status);
                let after = crate::campaign_api::queue_state(&status);
                if before != after || queue.status.mode() != status.mode() {
                    let transition = gotel::process::Span::at(
                        "queue.state_changed",
                        gotel::opentelemetry::trace::SpanKind::Internal,
                        &parent,
                        std::time::SystemTime::now(),
                    );
                    transition.attribute("queue.previous_state", before);
                    transition.attribute("queue.state", after);
                    transition.attribute(
                        "game.mode",
                        status.mode().unwrap_or(queue.entry.mode).name(),
                    );
                    transition.finish("observed", None);
                }
                queue.known = true;
                queue.status = status;
                queue.observed_at = now;
            }
            Err(QueueFailure::Message(error)) => queue.error = Some(error),
            Err(QueueFailure::Unauthorized) if Identity::required() => {
                identity.expire();
                queue.connection = None;
                queue.known = false;
                return;
            }
            Err(QueueFailure::Unauthorized) => {
                queue.error = Some("Campaign sign-in requires a configured PlayFab title.".into());
            }
        }
        queue.next_poll = now + 1.0;
    }
    if transition.blocks_input() {
        return;
    }
    if queue.requeue && queue.known && matches!(queue.status, QueueStatus::Idle) {
        queue.requeue = false;
        queue.action = Some(Request::Join(queue.entry.clone()));
    }
    if queue.leaving_assignment.is_none()
        && queue.finished_assignment.is_none()
        && matches!(queue.status, QueueStatus::Assigned { .. })
        && let QueueStatus::Assigned {
            match_id,
            mode,
            role,
            invitation,
            ..
        } = std::mem::take(&mut queue.status)
    {
        queue.select_mode(mode);
        queue.assignment = Some(match_id.clone());
        online.assign(
            match_id,
            invitation,
            format!("{} assigned. Connecting...", role_name(Some(role), "Role")),
        );
        next.set(Screen::OnlineRoom);
        return;
    }
    if !queue.connection.as_ref().is_some_and(Connection::busy) {
        let request = queue.action.take().or_else(|| {
            (now >= queue.next_poll).then(|| {
                queue
                    .leaving_assignment
                    .as_ref()
                    .map(|id| Request::LeaveAssignment(id.clone()))
                    .unwrap_or(Request::Status)
            })
        });
        if let (Some(request), Some(connection)) = (request, &mut queue.connection) {
            connection.send(request);
        }
    }
}

type QueueButtons<'w, 's> = Query<
    'w,
    's,
    (
        &'static QueueControl,
        Option<Ref<'static, Pressed>>,
        &'static Children,
        &'static mut Node,
    ),
>;

fn controls(
    keys: Res<ButtonInput<KeyCode>>,
    transition: Res<ViewTransition>,
    mut next: ResMut<NextState<Screen>>,
    mut buttons: QueueButtons,
    mut queue: ResMut<Queue>,
    mut identity: ResMut<Identity>,
    mut panel: Query<&mut Visibility, With<QueuePanel>>,
) {
    if let Ok(mut panel) = panel.single_mut() {
        *panel = if identity.visible() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
    }
    if identity.visible() {
        return;
    }
    let allow_input = !transition.blocks_input();
    let mut selected = None;
    for (&action, pressed, _, mut node) in &mut buttons {
        let shown = action.shown(&queue);
        node.display = if shown { Display::Flex } else { Display::None };
        if allow_input && shown && pressed.is_some_and(|pressed| pressed.is_added()) {
            selected = Some(action);
        }
    }
    if !allow_input {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        selected = [
            QueueControl::Back,
            QueueControl::Cancel,
            QueueControl::Decline,
        ]
        .into_iter()
        .find(|action| action.shown(&queue));
    } else if keys.just_pressed(KeyCode::Enter) {
        selected = [QueueControl::Join, QueueControl::Accept]
            .into_iter()
            .find(|action| action.shown(&queue));
    }
    let Some(action) = selected else { return };
    match action {
        QueueControl::Back => {
            queue.requeue = false;
            next.set(Screen::Title);
        }
        QueueControl::PrivateRoom => {
            crate::menu::mode_selected("private_room", "menu");
            next.set(Screen::OnlineRoom);
        }
        QueueControl::Account => {
            identity.opened = true;
            identity.notice.clear();
        }
        QueueControl::Primary => {
            queue.entry.primary = next_role(queue.entry.primary, queue.entry.secondary)
        }
        QueueControl::Secondary => {
            queue.entry.secondary = next_role(queue.entry.secondary, queue.entry.primary)
        }
        QueueControl::Ping => {
            const LIMITS: [u16; 6] = [40, 60, 90, 120, 160, 220];
            queue.entry.max_ping_ms = LIMITS
                .into_iter()
                .find(|&limit| limit > queue.entry.max_ping_ms)
                .unwrap_or(LIMITS[0]);
        }
        QueueControl::PartySize => {
            queue.party_size = queue.party_size % 5 + 1;
            queue.party_size = queue.party_size.max(2);
            queue.entry.party = None;
        }
        QueueControl::Solo => {
            queue.entry.party = None;
            queue.error = None;
        }
        QueueControl::CopyParty => {
            let size = queue.party_size;
            let code = queue
                .entry
                .party
                .get_or_insert_with(|| format!("{size}-{}", uuid::Uuid::new_v4()))
                .clone();
            queue.error = Some(
                match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(code)) {
                    Ok(()) => {
                        "Party invite copied. Share it, then have everyone select Find match."
                            .into()
                    }
                    Err(_) => "Could not copy the party invite.".into(),
                },
            );
        }
        QueueControl::PasteParty => {
            match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
                Ok(code) if party_size(&code).is_some() => {
                    queue.party_size = party_size(&code).expect("valid party size");
                    queue.entry.party = Some(code.trim().to_owned());
                    queue.error =
                        Some("Party invite added. Select Find match when you're ready.".into());
                }
                _ => queue.error = Some("Copy a valid party invite first.".into()),
            }
        }
        QueueControl::Join => {
            let entry = queue.entry.clone();
            send(&mut queue, Request::Join(entry));
        }
        QueueControl::Cancel => send(&mut queue, Request::Cancel),
        QueueControl::Accept | QueueControl::Decline => {
            if let QueueStatus::Ready { match_id, .. } = &queue.status {
                let answer = ReadyAnswer {
                    match_id: match_id.clone(),
                    accept: matches!(action, QueueControl::Accept),
                };
                send(&mut queue, Request::Answer(answer));
            }
        }
    }
}

fn send(queue: &mut Queue, request: Request) {
    if queue.connection.is_some() {
        queue.error = None;
        queue.action = Some(request);
    }
}

fn next_role(current: Option<u8>, excluded: Option<u8>) -> Option<u8> {
    ((current.unwrap_or(0) + 1)..=TeamRole::ALL.len() as u8).find(|&role| Some(role) != excluded)
}

fn party_size(code: &str) -> Option<u8> {
    let (size, secret) = code.trim().split_once('-')?;
    let size = size.parse().ok()?;
    ((2..=5).contains(&size) && uuid::Uuid::parse_str(secret).is_ok()).then_some(size)
}

fn refresh_labels(
    time: Res<Time<Real>>,
    queue: Res<Queue>,
    mut buttons: Query<(&QueueControl, &Children, &mut Node)>,
    mut labels: Query<&mut Text, (Without<QueueNotice>, Without<QueueTitle>)>,
    mut notices: Query<&mut Text, (With<QueueNotice>, Without<QueueTitle>)>,
    mut titles: Query<&mut Text, With<QueueTitle>>,
    mut contents: Query<&mut PanelMotion, With<QueueContents>>,
) {
    let mode = queue.visible_mode().name();
    for mut title in &mut titles {
        title.set_if_neq(Text::new(mode));
    }
    let stage = match queue.status {
        QueueStatus::Idle => QueueStage::Form,
        QueueStatus::Party { .. } => QueueStage::Party,
        QueueStatus::Searching { .. } => QueueStage::Searching,
        QueueStatus::Ready { .. } => QueueStage::Ready,
        QueueStatus::Starting { .. } | QueueStatus::Assigned { .. } => QueueStage::Starting,
    } as u8;
    for mut motion in &mut contents {
        motion.set_stage(stage);
    }
    for (&action, children, mut node) in &mut buttons {
        let display = if action.shown(&queue) {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
        if let Some(child) = children.first()
            && let Ok(mut text) = labels.get_mut(*child)
        {
            text.set_if_neq(Text::new(action.label(&queue)));
        }
    }
    let elapsed = (time.elapsed_secs_f64() - queue.observed_at).max(0.0) as u64;
    let busy = queue.connection.as_ref().is_some_and(Connection::busy);
    let mut notice = match queue.status {
        _ if queue.connection.is_none() => "Public matchmaking is unavailable.".into(),
        _ if queue.leaving_assignment.is_some() => format!("Leaving your {mode} room..."),
        _ if queue.finished_assignment.is_some() => "Recording your last match…".into(),
        QueueStatus::Idle if !queue.known => {
            format!("Connecting to {}...", queue.entry.mode.name())
        }
        QueueStatus::Idle if busy => format!("Checking {}...", queue.entry.mode.name()),
        QueueStatus::Idle if queue.entry.party.is_some() => format!(
            "Party of {}. Everyone uses the same invite.",
            queue.party_size
        ),
        QueueStatus::Idle => "Choose roles or queue as Flex.".into(),
        QueueStatus::Party { joined, .. } => {
            format!("Waiting for crew · {joined}/{} ready", queue.party_size)
        }
        QueueStatus::Searching { age_secs, .. } => {
            format!("Searching · {} in queue", clock(age_secs + elapsed))
        }
        QueueStatus::Ready {
            remaining_secs,
            accepted,
            ..
        } => format!(
            "Match found · {accepted}/10 accepted · {} left",
            clock(remaining_secs.saturating_sub(elapsed))
        ),
        QueueStatus::Starting { .. } | QueueStatus::Assigned { .. } => {
            "Preparing hero select…".into()
        }
    };
    if let Some(error) = &queue.error {
        notice.push('\n');
        notice.push_str(error);
    }
    for mut text in &mut notices {
        text.set_if_neq(Text::new(notice.clone()));
    }
}

fn clock(seconds: u64) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosswinds_protocol::RoomMode;

    #[test]
    fn ready_check_heading_uses_the_server_mode() {
        let mut app = App::new();
        app.init_resource::<Queue>()
            .init_resource::<Time<Real>>()
            .add_systems(Update, refresh_labels);
        app.world_mut()
            .resource_mut::<Queue>()
            .select_mode(RoomMode::Arena);
        let title = app.world_mut().spawn((QueueTitle, Text::default())).id();
        app.update();
        assert_eq!(app.world().get::<Text>(title).unwrap().0, "Arena");

        app.world_mut().resource_mut::<Queue>().status = QueueStatus::Ready {
            mode: RoomMode::Campaign,
            match_id: "campaign-match".into(),
            age_secs: 0,
            remaining_secs: 30,
            accepted: 0,
            you_accepted: false,
        };
        app.update();
        assert_eq!(app.world().get::<Text>(title).unwrap().0, "Campaign");
        assert_eq!(app.world().resource::<Queue>().entry.mode, RoomMode::Arena);
    }
}
