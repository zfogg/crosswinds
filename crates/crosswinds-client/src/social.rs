use std::{
    sync::{Mutex, mpsc},
    time::Duration,
};

use bevy::{
    input::{ButtonState, keyboard::KeyboardInput},
    prelude::*,
    ui::Pressed,
    ui_widgets::Button,
};
use crosswinds_protocol::{
    matchmaking::QueueEntry,
    social::{FRIEND_LIMIT, SocialAction, SocialPlayer, SocialState},
};
use gotel::process::Span;

use crate::{
    campaign_api::{matchmaker_endpoint, measure_regions},
    campaign_identity::Identity,
    menu::Screen,
    party_voice::Voice,
    player_avatar::PlayerAvatar,
    player_context::{PlayerContext, PlayerTarget},
    ui_style as style,
};

#[derive(Resource)]
pub(crate) struct DemoFriends;

pub(crate) struct FriendsParty;

impl Plugin for FriendsParty {
    fn build(&self, app: &mut App) {
        app.init_resource::<Social>()
            .add_systems(OnEnter(Screen::Social), enter)
            .add_systems(OnExit(Screen::Social), clear)
            .add_systems(Update, input.run_if(in_state(Screen::Social)))
            .add_systems(Update, update.after(input))
            .add_systems(
                Update,
                (
                    presence::seed_demo_friends.run_if(resource_exists::<DemoFriends>),
                    presence::render_home.run_if(in_state(Screen::Title)),
                    #[cfg(debug_assertions)]
                    presence::capture_home_demo.run_if(in_state(Screen::Title)),
                    presence::handle_watch.run_if(|screen: Res<State<Screen>>| {
                        matches!(screen.get(), Screen::Title | Screen::Social)
                    }),
                    presence::toasts,
                )
                    .chain()
                    .after(update),
            )
            .add_systems(
                Update,
                render.after(update).run_if(in_state(Screen::Social)),
            );
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SocialError {
    Unauthorized,
    Message(String),
}

impl From<&str> for SocialError {
    fn from(message: &str) -> Self {
        Self::Message(message.to_owned())
    }
}

impl From<String> for SocialError {
    fn from(message: String) -> Self {
        Self::Message(message)
    }
}

pub(crate) type Reply = Result<SocialState, SocialError>;

mod presence;
pub(crate) use presence::home_friends;

#[derive(Resource, Default)]
pub(crate) struct Social {
    state: Option<SocialState>,
    viewer: Option<String>,
    request: Option<Mutex<mpsc::Receiver<Reply>>>,
    submitting: bool,
    notice_after_submit: Option<&'static str>,
    poll_at: f64,
    queue_handoff: bool,
    message: Option<String>,
    handle: String,
    editing: bool,
    chat_editing: bool,
    draft: String,
    sent_chat: bool,
    muted: std::collections::BTreeSet<String>,
    voice: Voice,
    cap: u16,
    redraw: bool,
    presence_changes: Vec<(String, String, bool)>,
    match_started_toast: Option<String>,
}

impl Social {
    fn queued_for_viewer(&self, state: &SocialState) -> bool {
        state.party.as_ref().is_some_and(|party| {
            party.queued
                && party
                    .members
                    .iter()
                    .any(|member| member.queued && Some(&member.player.tag) == self.viewer.as_ref())
        })
    }

    pub(crate) fn in_party(&self) -> bool {
        self.state
            .as_ref()
            .is_some_and(|state| state.party.is_some())
    }

    pub(crate) fn mute(&self, tag: &str) -> (bool, bool) {
        self.state
            .as_ref()
            .and_then(|state| state.mutes.iter().find(|mute| mute.tag == tag))
            .map_or((false, false), |mute| (mute.text, mute.voice))
    }

    pub(crate) fn party_matchmaking(&self) -> bool {
        self.state
            .as_ref()
            .and_then(|state| state.party.as_ref())
            .is_some_and(|party| party.queued || party.check.is_some())
    }

    pub(crate) fn refresh_mutes(&mut self, state: SocialState) {
        if let Some(current) = self.state.as_mut() {
            current.mutes = state.mutes;
        } else {
            self.state = Some(state);
            self.redraw = true;
        }
        // Discard a poll started before the moderation request committed.
        if !self.submitting {
            self.request = None;
            self.poll_at = 0.0;
        }
    }
}

#[derive(Component)]
struct Panel;

#[derive(Component)]
struct HandleLabel;

#[derive(Component)]
struct ChatLabel;

#[derive(Clone, Component)]
enum Control {
    Back,
    LogIn,
    Campaign,
    Edit,
    RequestFriend,
    EditChat,
    SendChat,
    ToggleMute(String),
    ToggleVoice,
    PingCap,
    Apply(SocialAction),
}

fn enter(mut social: ResMut<Social>) {
    social.request = None;
    social.submitting = false;
    social.sent_chat = false;
    social.notice_after_submit = None;
    social.poll_at = 0.0;
    social.redraw = true;
    if social.cap == 0 {
        social.cap = 120;
    }
}

fn clear(mut commands: Commands, panels: Query<Entity, With<Panel>>) {
    for entity in &panels {
        commands.entity(entity).despawn();
    }
}

pub(crate) fn fetch(token: String, action: Option<SocialAction>) -> Mutex<mpsc::Receiver<Reply>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(request(&token, action));
    });
    Mutex::new(receiver)
}

fn request(token: &str, mut action: Option<SocialAction>) -> Reply {
    let endpoint = matchmaker_endpoint()?.ok_or("Campaign matchmaking is not configured.")?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(5)))
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .into();
    if let Some(SocialAction::Ready { preferences, .. }) = &mut action {
        preferences.region_ping_ms = measure_regions(&agent, &endpoint, preferences.max_ping_ms)?;
    }
    let url = format!("{endpoint}/v1/social");
    let auth = format!("Bearer {token}");
    let operation = Span::start(if action.is_some() {
        "social.submit"
    } else {
        "social.refresh"
    });
    let context = operation.context();
    let response = if let Some(action) = action {
        gotel::tracers::ureq::inject(agent.post(&url), &context)
            .header("Authorization", &auth)
            .send_json(action)
    } else {
        gotel::tracers::ureq::inject(agent.get(&url), &context)
            .header("Authorization", &auth)
            .call()
    };
    let result = match response {
        Ok(mut response) => match response.status().as_u16() {
            200 => response
                .body_mut()
                .read_json()
                .map_err(|_| "Could not read Friends & Party.".into()),
            401 => Err(SocialError::Unauthorized),
            400 | 409 => response
                .body_mut()
                .read_to_string()
                .ok()
                .filter(|text| !text.is_empty())
                .map_or_else(
                    || Err("That action is unavailable.".into()),
                    |text| Err(SocialError::Message(text)),
                ),
            _ => Err("Friends & Party is temporarily unavailable.".into()),
        },
        Err(_) => Err("Could not reach the Campaign matchmaker.".into()),
    };
    operation.finish(
        if result.is_ok() { "ok" } else { "failed" },
        result.as_ref().err().map(|error| match error {
            SocialError::Unauthorized => "social.unauthorized",
            SocialError::Message(_) => "social.request",
        }),
    );
    result
}

fn update(
    mut social: ResMut<Social>,
    demo: Option<Res<DemoFriends>>,
    mut identity: Option<ResMut<Identity>>,
    time: Res<Time<Real>>,
    screen: Res<State<Screen>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut next: ResMut<NextState<Screen>>,
    transition: Option<Res<crate::view_transition::ViewTransition>>,
) {
    if demo.is_some() {
        return;
    }
    let accepts_input = crate::view_transition::accepts_input(transition);
    let viewer = identity
        .as_deref()
        .and_then(Identity::profile)
        .map(|profile| profile.public_tag.clone());
    if social.viewer != viewer {
        social.voice.stop();
        social.muted.clear();
        social.draft.clear();
        social.viewer = viewer;
        social.queue_handoff = false;
        social.state = None;
        social.request = None;
        social.submitting = false;
        social.notice_after_submit = None;
        social.poll_at = 0.0;
        social.message = None;
        social.presence_changes.clear();
        social.redraw = true;
    }
    let now = time.elapsed_secs_f64();
    let reply = social.request.as_ref().and_then(|receiver| {
        receiver
            .lock()
            .ok()
            .and_then(|receiver| match receiver.try_recv() {
                Ok(reply) => Some(reply),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Friends & Party request ended early.".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            })
    });
    if let Some(reply) = reply {
        social.request = None;
        social.submitting = false;
        let notice = social.notice_after_submit.take();
        let was_chat = std::mem::take(&mut social.sent_chat);
        social.poll_at = now
            + match screen.get() {
                Screen::Social => 2.0,
                Screen::Title => 4.0,
                _ => 12.0,
            };
        match reply {
            Ok(state) => {
                if let Some(previous) = social.state.as_ref() {
                    let changes = presence::changes(previous, &state);
                    for (tag, name, online) in changes {
                        social
                            .presence_changes
                            .retain(|(pending, ..)| pending != &tag);
                        social.presence_changes.push((tag, name, online));
                    }
                }
                let previous_party = social
                    .state
                    .as_ref()
                    .and_then(|state| state.party.as_ref())
                    .map(|party| party.id.as_str());
                let party_changed =
                    previous_party != state.party.as_ref().map(|party| party.id.as_str());
                if party_changed {
                    social.voice.stop();
                    social.chat_editing = false;
                }
                if was_chat || party_changed {
                    social.draft.clear();
                    social.redraw = true;
                }
                if let Some(notice) = notice {
                    social.message = Some(notice.to_owned());
                    social.redraw = true;
                }
                let queued = social.queued_for_viewer(&state);
                let was_queued = social
                    .state
                    .as_ref()
                    .is_some_and(|old| social.queued_for_viewer(old));
                social.queue_handoff = queued && (social.queue_handoff || !was_queued);
                if !queued
                    && notice.is_none()
                    && social
                        .state
                        .as_ref()
                        .and_then(|state| state.party.as_ref())
                        .is_some_and(|party| party.check.is_some())
                    && state
                        .party
                        .as_ref()
                        .is_some_and(|party| party.check.is_none())
                {
                    social.message = Some("The party ready check ended.".into());
                    social.redraw = true;
                }
                social.redraw |= social.state.as_ref() != Some(&state);
                social.state = Some(state);
            }
            Err(SocialError::Unauthorized) => {
                if let Some(identity) = identity.as_deref_mut() {
                    identity.expire();
                }
                social.voice.stop();
                social.muted.clear();
                social.draft.clear();
                social.viewer = None;
                social.queue_handoff = false;
                social.state = None;
                social.presence_changes.clear();
                social.message = Some("Your session expired. Log in again.".into());
                social.redraw = true;
            }
            Err(SocialError::Message(message)) => {
                social.redraw |= social.message.as_ref() != Some(&message);
                social.message = Some(message);
            }
        }
    }
    if social.voice.active() {
        let status = social.voice.status();
        let can_talk = windows.single().is_ok_and(|window| window.focused)
            && (*screen.get() == Screen::Playing
                || (*screen.get() == Screen::Social && !social.chat_editing && !social.editing));
        let talking = can_talk && keys.pressed(KeyCode::KeyB);
        let mut muted = social.muted.clone();
        if let Some(state) = &social.state {
            muted.extend(state.blocked.iter().cloned());
            muted.extend(
                state
                    .mutes
                    .iter()
                    .filter(|mute| mute.voice)
                    .map(|mute| mute.tag.clone()),
            );
        }
        social.voice.update(talking, &muted);
        social.redraw |= status != social.voice.status();
    }
    if *screen.get() == Screen::Social && identity.as_deref().is_some_and(|id| !id.signed_in()) {
        social.queue_handoff = false;
        if matches!(*next, NextState::Unchanged) && accepts_input {
            next.set_if_different(Screen::Title);
        }
    } else if *screen.get() == Screen::CampaignQueue {
        social.queue_handoff = false;
    } else if social.queue_handoff
        && matches!(screen.get(), Screen::Title | Screen::Social)
        && matches!(*next, NextState::Unchanged)
        && accepts_input
    {
        next.set_if_different(Screen::CampaignQueue);
    }
    if screen.is_changed() && matches!(screen.get(), Screen::Title | Screen::Social) {
        social.poll_at = now;
    }
    if social.request.is_none()
        && now >= social.poll_at
        && let Some(token) = identity.as_deref().and_then(Identity::token)
    {
        social.request = Some(fetch(token.to_owned(), None));
    }
}

fn input(
    mut social: ResMut<Social>,
    context: Option<Res<PlayerContext>>,
    settings: Option<Res<crate::settings::ClientSettings>>,
    cli_devices: Option<Res<crate::devices::CliDeviceOverrides>>,
    mut keys: MessageReader<KeyboardInput>,
    mut labels: Query<&mut Text, (With<HandleLabel>, Without<ChatLabel>)>,
    mut chat_labels: Query<&mut Text, (With<ChatLabel>, Without<HandleLabel>)>,
    buttons: Query<(Ref<Pressed>, &Control)>,
    mut identity: Option<ResMut<Identity>>,
    mut next: ResMut<NextState<Screen>>,
) {
    if context.is_some_and(|context| context.is_open()) {
        keys.clear();
        return;
    }
    let clicked = buttons
        .iter()
        .find_map(|(pressed, control)| pressed.is_added().then(|| control.clone()));
    let mut submitted = None;
    for key in keys.read().filter(|key| key.state == ButtonState::Pressed) {
        match key.key_code {
            KeyCode::Escape if social.chat_editing => social.chat_editing = false,
            KeyCode::Enter if social.chat_editing => submitted = Some(Control::SendChat),
            KeyCode::Backspace if social.chat_editing => {
                social.draft.pop();
            }
            _ if social.chat_editing => {
                let remaining = 240_usize.saturating_sub(social.draft.chars().count());
                if let Some(text) = &key.text {
                    social
                        .draft
                        .extend(text.chars().filter(|ch| !ch.is_control()).take(remaining));
                }
            }
            KeyCode::Escape if social.editing => social.editing = false,
            KeyCode::Escape => next.set(Screen::Title),
            KeyCode::Enter if social.editing => submitted = Some(Control::RequestFriend),
            KeyCode::Backspace if social.editing => {
                social.handle.pop();
            }
            _ if social.editing => {
                let remaining = 48_usize.saturating_sub(social.handle.chars().count());
                if let Some(text) = &key.text {
                    social
                        .handle
                        .extend(text.chars().filter(|ch| !ch.is_control()).take(remaining));
                }
            }
            _ => {}
        }
    }
    let control = clicked.or(submitted);
    let mut action = None;
    match control {
        Some(Control::Back) => next.set(Screen::Title),
        Some(Control::LogIn) => {
            if let Some(identity) = identity.as_deref_mut() {
                identity.open();
            }
            next.set(Screen::Title);
        }
        Some(Control::Campaign) => next.set(Screen::CampaignQueue),
        Some(Control::Edit) => {
            social.editing = true;
            social.chat_editing = false;
        }
        Some(Control::EditChat) => {
            social.chat_editing = true;
            social.editing = false;
        }
        Some(Control::ToggleVoice) => {
            if let Some(token) = identity.as_deref().and_then(Identity::token) {
                let speakers = settings
                    .as_deref()
                    .and_then(|s| s.values().speakers.clone());
                let microphone = settings
                    .as_deref()
                    .and_then(|s| s.values().microphone.clone());
                let speakers_cli = cli_devices.as_deref().and_then(|c| c.speakers.clone());
                let microphone_cli = cli_devices.as_deref().and_then(|c| c.microphone.clone());
                social
                    .voice
                    .toggle(token, speakers, speakers_cli, microphone, microphone_cli);
                social.redraw = true;
            }
        }
        Some(Control::ToggleMute(tag)) => {
            if !social.muted.remove(&tag) {
                social.muted.insert(tag);
            }
            social.redraw = true;
        }
        Some(Control::SendChat) if !social.submitting && !social.draft.trim().is_empty() => {
            if let Some(party) = social.state.as_ref().and_then(|state| state.party.as_ref()) {
                action = Some(SocialAction::SendMessage {
                    party_id: party.id.clone(),
                    body: social.draft.trim().to_owned(),
                });
            }
        }
        Some(Control::RequestFriend) if !social.handle.trim().is_empty() => {
            social.editing = false;
            action = Some(SocialAction::RequestFriend {
                handle: social.handle.trim().to_owned(),
            });
        }
        Some(Control::PingCap) => {
            social.cap = [60, 90, 120, 160, 220, 300]
                .into_iter()
                .find(|cap| *cap > social.cap)
                .unwrap_or(60);
            social.redraw = true;
        }
        Some(Control::Apply(mut selected)) => {
            if let SocialAction::Ready { preferences, .. } = &mut selected {
                preferences.max_ping_ms = social.cap;
            }
            action = Some(selected);
        }
        _ => {}
    }
    for mut label in &mut labels {
        label.set_if_neq(Text::new(if social.editing {
            format!("{} |", social.handle)
        } else if social.handle.is_empty() {
            "Full handle, including #tag".into()
        } else {
            social.handle.clone()
        }));
    }
    for mut label in &mut chat_labels {
        label.set_if_neq(Text::new(chat_label(&social)));
    }
    if let Some(action) = action
        && !social.submitting
        && let Some(token) = identity.as_deref().and_then(Identity::token)
    {
        social.message = None;
        social.submitting = true;
        social.sent_chat = matches!(action, SocialAction::SendMessage { .. });
        social.notice_after_submit = match &action {
            SocialAction::Invite { .. } => Some("Party invite sent."),
            SocialAction::ReportMessage { .. } => Some("Message reported."),
            SocialAction::CancelCheck { .. } => Some("Ready check cancelled."),
            _ => None,
        };
        social.redraw = true;
        social.request = Some(fetch(token.to_owned(), Some(action)));
    }
}

fn render(mut commands: Commands, mut social: ResMut<Social>, panels: Query<Entity, With<Panel>>) {
    if !std::mem::take(&mut social.redraw) {
        return;
    }
    clear(commands.reborrow(), panels);
    commands
        .spawn((
            Panel,
            style::FocusScope,
            BackgroundColor(style::INK),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                padding: UiRect::all(Val::Px(24.0)),
                ..default()
            },
        ))
        .with_children(|root| {
            style::scroll_panel(
                root,
                Node {
                    width: Val::Percent(100.0),
                    max_width: Val::Px(1020.0),
                    flex_direction: FlexDirection::Column,
                    overflow: Overflow::scroll_y(),
                    row_gap: Val::Px(14.0),
                    ..default()
                },
                (),
                |panel| {
                    control(panel, "Back", Control::Back, false);
                    heading(panel, "Friends & Party", 35.0);
                    if let Some(message) = &social.message {
                        text(panel, message, style::PEACH);
                    }
                    if social.viewer.is_none() {
                        text(
                            panel,
                            "Log in to invite friends and play Campaign together.",
                            style::MUTED,
                        );
                        control(panel, "Log in", Control::LogIn, true);
                        return;
                    }
                    let Some(state) = &social.state else {
                        text(panel, "Loading friends and party…", style::MUTED);
                        return;
                    };
                    panel
                        .spawn(Node {
                            flex_wrap: FlexWrap::Wrap,
                            column_gap: Val::Px(28.0),
                            row_gap: Val::Px(16.0),
                            ..default()
                        })
                        .with_children(|columns| {
                            columns
                                .spawn(column(470.0))
                                .with_children(|party| party_view(party, &social, state));
                            columns.spawn(column(330.0)).with_children(|friends| {
                                friends_view(friends, &social, state);
                                if state.party.is_some() {
                                    chat_view(friends, &social, state);
                                }
                            });
                        });
                },
            );
        });
}

fn chat_label(social: &Social) -> String {
    if social.chat_editing {
        format!("{} |", social.draft)
    } else if social.draft.is_empty() {
        "Message your party".into()
    } else {
        social.draft.clone()
    }
}

fn chat_view(panel: &mut ChildSpawnerCommands, social: &Social, state: &SocialState) {
    heading(panel, "Party chat", 24.0);
    panel
        .spawn(crate::hero_picker::list())
        .with_children(|row| {
            control(
                row,
                if social.voice.active() {
                    "Leave voice"
                } else {
                    "Join voice"
                },
                Control::ToggleVoice,
                false,
            );
            if let Some(status) = social.voice.status() {
                text(row, status, style::MUTED);
            }
        });
    let mut visible = state
        .messages
        .iter()
        .filter(|message| {
            !social.muted.contains(&message.sender.tag)
                && !state
                    .mutes
                    .iter()
                    .any(|mute| mute.text && mute.tag == message.sender.tag)
        })
        .rev()
        .take(8)
        .collect::<Vec<_>>();
    if visible.is_empty() {
        text(panel, "No messages yet.", style::MUTED);
    }
    visible.reverse();
    for message in visible {
        panel.spawn(column(0.0)).with_children(|entry| {
            text(entry, &message.sender.handle, style::MINT);
            text(entry, &message.body, style::CREAM);
            if Some(&message.sender.tag) != social.viewer.as_ref() {
                operation(
                    entry,
                    "Report message",
                    SocialAction::ReportMessage { id: message.id },
                    false,
                );
            }
        });
    }
    panel
        .spawn(crate::hero_picker::list())
        .with_children(|row| {
            row.spawn((
                Button,
                Control::EditChat,
                control_node(),
                BackgroundColor(style::SURFACE),
            ))
            .with_child((
                ChatLabel,
                Text::new(chat_label(social)),
                style::text(15.0),
                TextColor(style::MUTED),
            ));
            control(row, "Send", Control::SendChat, true);
        });
    let Some(party) = &state.party else {
        return;
    };
    for member in &party.members {
        let player = &member.player;
        if Some(&player.tag) == social.viewer.as_ref() {
            continue;
        }
        let blocked = state.blocked.contains(&player.tag);
        friend_row(panel, player, |row, tag| {
            if !blocked {
                control(
                    row,
                    if social.muted.contains(&tag) {
                        "Unmute"
                    } else {
                        "Mute"
                    },
                    Control::ToggleMute(tag.clone()),
                    false,
                );
            }
            operation(
                row,
                if blocked { "Unblock" } else { "Block chat" },
                SocialAction::SetChatBlock {
                    tag,
                    blocked: !blocked,
                },
                false,
            );
        });
    }
}

fn party_view(panel: &mut ChildSpawnerCommands, social: &Social, state: &SocialState) {
    heading(panel, "Party", 24.0);
    for invite in &state.invites {
        panel.spawn(data_row(invite)).with_children(|row| {
            row.spawn(PlayerAvatar::icon(&invite.handle, 28.0));
            text(row, format!("{} invited you", invite.handle), style::CREAM);
            if state.party.is_none() {
                operation(
                    row,
                    "Join",
                    SocialAction::AcceptInvite {
                        tag: invite.tag.clone(),
                    },
                    true,
                );
            }
            operation(
                row,
                "Decline",
                SocialAction::DeclineInvite {
                    tag: invite.tag.clone(),
                },
                false,
            );
        });
    }
    let Some(party) = &state.party else {
        operation(panel, "Create party", SocialAction::CreateParty, true);
        return;
    };
    let me = party
        .members
        .iter()
        .find(|member| Some(&member.player.tag) == social.viewer.as_ref());
    let leader = me.is_some_and(|member| member.leader);
    let has_bench = party.members.iter().any(|member| member.role == 0);
    for (role, label) in [
        (1, "Top"),
        (2, "Jungler"),
        (3, "Mid"),
        (4, "Support"),
        (5, "ADC"),
        (0, "Unassigned"),
    ] {
        let member = party.members.iter().find(|member| member.role == role);
        let mut slot = panel.spawn((
            BackgroundColor(style::CARD),
            Node {
                border: UiRect::all(Val::Px(1.0)),
                ..style::card()
            },
        ));
        if let Some(member) = member {
            slot.insert((
                Button,
                style::HoverMotion::data(),
                PlayerTarget::new(&member.player.tag, &member.player.handle),
            ));
        }
        slot.with_children(|slot| {
            slot.spawn(crate::hero_picker::list()).with_children(|row| {
                text(row, label, style::MUTED);
                if let Some(member) = member {
                    row.spawn(PlayerAvatar::icon(&member.player.handle, 28.0));
                    text(row, &member.player.handle, style::CREAM);
                    if member.leader {
                        text(row, "Leader", style::MINT);
                    }
                    if party.check.is_some() && role != 0 {
                        text(
                            row,
                            if member.ready { "Ready" } else { "Waiting" },
                            if member.ready {
                                style::MINT
                            } else {
                                style::MUTED
                            },
                        );
                    }
                } else if !party.queued {
                    operation(
                        row,
                        if role == 0 { "Move here" } else { "Claim" },
                        SocialAction::Claim { role },
                        false,
                    );
                }
            });
            if let Some(member) = member
                && role > 0
                && has_bench
                && !party.queued
                && (leader || Some(&member.player.tag) == social.viewer.as_ref())
            {
                operation(
                    slot,
                    "Swap with Unassigned",
                    SocialAction::SwapWithBench { role },
                    false,
                );
            }
            if let Some(member) = member
                && leader
                && !member.leader
            {
                slot.spawn(crate::hero_picker::list()).with_children(|row| {
                    operation(
                        row,
                        "Make leader",
                        SocialAction::Promote {
                            tag: member.player.tag.clone(),
                        },
                        false,
                    );
                    operation(
                        row,
                        "Remove",
                        SocialAction::RemoveMember {
                            tag: member.player.tag.clone(),
                        },
                        false,
                    );
                });
            }
        });
    }
    panel
        .spawn(crate::hero_picker::list())
        .with_children(|row| {
            if party.queued {
                if me.is_some_and(|member| member.queued) {
                    control(row, "Open Campaign queue", Control::Campaign, true);
                } else {
                    text(
                        row,
                        "Your party is in queue. You’re sitting out.",
                        style::MUTED,
                    );
                }
            } else if let Some(check) = &party.check {
                text(
                    row,
                    if party.coop_check {
                        "Co-op Bot Match"
                    } else {
                        "Campaign"
                    },
                    style::MUTED,
                );
                if me.is_some_and(|member| member.role > 0 && !member.ready) {
                    operation(
                        row,
                        "Ready",
                        SocialAction::Ready {
                            check: check.clone(),
                            preferences: QueueEntry::default(),
                        },
                        true,
                    );
                }
                if leader
                    && party.members.iter().any(|member| member.role > 0)
                    && party
                        .members
                        .iter()
                        .all(|member| member.role == 0 || member.ready)
                {
                    operation(
                        row,
                        if party.coop_check {
                            "Start Bot Match"
                        } else {
                            "Join queue"
                        },
                        SocialAction::Launch {
                            check: check.clone(),
                        },
                        true,
                    );
                }
                if leader || me.is_some_and(|member| member.role > 0) {
                    operation(
                        row,
                        "Cancel ready check",
                        SocialAction::CancelCheck {
                            check: check.clone(),
                        },
                        false,
                    );
                }
            } else {
                if leader {
                    operation(row, "Find Campaign match", SocialAction::StartCheck, true);
                    operation(row, "Play Co-op Bot Match", SocialAction::StartCoop, false);
                }
                control(
                    row,
                    &format!("Ping limit · {} ms", social.cap),
                    Control::PingCap,
                    false,
                );
            }
            operation(row, "Leave party", SocialAction::Leave, false);
        });
}

fn friends_view(panel: &mut ChildSpawnerCommands, social: &Social, state: &SocialState) {
    heading(
        panel,
        &format!("Friends · {}/{FRIEND_LIMIT}", state.friends.len()),
        24.0,
    );
    panel
        .spawn(crate::hero_picker::list())
        .with_children(|row| {
            row.spawn((
                Button,
                style::HoverMotion::button(false),
                Control::Edit,
                control_node(),
                BackgroundColor(style::SURFACE),
            ))
            .with_child((
                HandleLabel,
                Text::new(if social.handle.is_empty() {
                    "Full handle, including #tag"
                } else {
                    &social.handle
                }),
                style::text(15.0),
                TextColor(style::MUTED),
            ));
            control(row, "Send request", Control::RequestFriend, true);
        });
    for friend in &state.incoming_requests {
        friend_row(panel, friend, |row, tag| {
            operation(
                row,
                "Accept",
                SocialAction::AcceptFriend { tag: tag.clone() },
                true,
            );
            operation(row, "Decline", SocialAction::RemoveFriend { tag }, false);
        });
    }
    for friend in &state.outgoing_requests {
        friend_row(panel, friend, |row, tag| {
            text(row, "Request sent", style::MUTED);
            operation(row, "Cancel", SocialAction::RemoveFriend { tag }, false);
        });
    }
    let can_invite = state.party.as_ref().is_some_and(|party| {
        party.members.len() < 6
            && party
                .members
                .iter()
                .any(|member| member.leader && Some(&member.player.tag) == social.viewer.as_ref())
    });
    for friend in &state.friends {
        let active_match = state
            .active_matches
            .iter()
            .find(|active| active.tag == friend.tag);
        friend_row(panel, friend, |row, tag| {
            let online = state.online_friends.contains(&tag);
            if let Some(active) = active_match {
                presence::render_watch_button(row, active);
            } else {
                text(
                    row,
                    if online { "Online" } else { "Offline" },
                    if online { style::MINT } else { style::MUTED },
                );
            }
            if can_invite {
                operation(
                    row,
                    "Invite",
                    SocialAction::Invite { tag: tag.clone() },
                    true,
                );
            }
            operation(row, "Remove", SocialAction::RemoveFriend { tag }, false);
        });
    }
    if state.friends.is_empty()
        && state.incoming_requests.is_empty()
        && state.outgoing_requests.is_empty()
    {
        text(
            panel,
            "Add a friend using their full Crosswinds handle.",
            style::MUTED,
        );
    }
}

fn friend_row(
    panel: &mut ChildSpawnerCommands,
    player: &SocialPlayer,
    actions: impl FnOnce(&mut ChildSpawnerCommands, String),
) {
    panel.spawn(data_row(player)).with_children(|row| {
        row.spawn(PlayerAvatar::icon(&player.handle, 28.0));
        text(row, &player.handle, style::CREAM);
        actions(row, player.tag.clone());
    });
}

fn data_row(player: &SocialPlayer) -> impl Bundle {
    (
        Button,
        PlayerTarget::new(&player.tag, &player.handle),
        style::HoverMotion::data(),
        BackgroundColor(style::CARD),
        Node {
            border: UiRect::all(Val::Px(1.0)),
            padding: UiRect::all(Val::Px(9.0)),
            border_radius: BorderRadius::all(Val::Px(12.0)),
            ..crate::hero_picker::list()
        },
    )
}

fn column(basis: f32) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        flex_basis: Val::Px(basis),
        flex_grow: 1.0,
        row_gap: Val::Px(9.0),
        ..default()
    }
}

fn heading(panel: &mut ChildSpawnerCommands, label: &str, size: f32) {
    panel.spawn((
        Text::new(label),
        style::heading(size),
        TextColor(style::CREAM),
    ));
}

fn text(panel: &mut ChildSpawnerCommands, label: impl Into<String>, color: Color) {
    panel.spawn((Text::new(label), style::text(15.0), TextColor(color)));
}

fn control_node() -> Node {
    Node {
        padding: UiRect::axes(Val::Px(10.0), Val::Px(7.0)),
        border_radius: BorderRadius::all(Val::Px(6.0)),
        ..default()
    }
}

fn operation(panel: &mut ChildSpawnerCommands, label: &str, action: SocialAction, primary: bool) {
    control(panel, label, Control::Apply(action), primary);
}

fn control(panel: &mut ChildSpawnerCommands, label: &str, control: Control, primary: bool) {
    let (fill, ink) = if primary {
        (style::PINK, style::INK)
    } else {
        (style::SURFACE, style::CREAM)
    };
    panel
        .spawn((
            Button,
            style::HoverMotion::button(primary),
            control,
            control_node(),
            BackgroundColor(fill),
        ))
        .with_child((Text::new(label), style::text(15.0), TextColor(ink)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosswinds_protocol::{
        accounts::{AccountSession, PlayerProfile},
        social::{Party, PartyMember},
    };

    #[test]
    fn party_queue_handoff_survives_a_background_screen() {
        let profile = PlayerProfile::new("test-account".into(), "Player".into(), 1);
        let tag = profile.public_tag.clone();
        let (send, receive) = mpsc::channel();
        let mut app = App::new();
        app.insert_resource(Identity::with_test_session(AccountSession {
            access_token: String::new(),
            expires_at: String::new(),
            player: profile,
        }))
        .insert_resource(Social {
            viewer: Some(tag.clone()),
            request: Some(Mutex::new(receive)),
            ..Default::default()
        })
        .insert_resource(State::new(Screen::TITLE_SETTINGS))
        .init_resource::<Time<Real>>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<NextState<Screen>>();
        assert!(
            send.send(Ok(SocialState {
                party: Some(Party {
                    id: "test-party".into(),
                    members: vec![PartyMember {
                        player: SocialPlayer {
                            tag,
                            handle: "Player#000001".into()
                        },
                        role: 1,
                        leader: false,
                        ready: false,
                        queued: true,
                    }],
                    check: None,
                    coop_check: false,
                    queued: true,
                }),
                ..Default::default()
            }))
            .is_ok()
        );
        app.world_mut().run_system_cached(update).unwrap();
        assert!(matches!(
            app.world().resource::<NextState<Screen>>(),
            NextState::Unchanged
        ));
        app.insert_resource(State::new(Screen::Title));
        app.world_mut().run_system_cached(update).unwrap();
        assert!(matches!(
            app.world().resource::<NextState<Screen>>(),
            NextState::PendingIfDifferent(Screen::CampaignQueue)
        ));
        app.insert_resource(State::new(Screen::CampaignQueue))
            .insert_resource(NextState::<Screen>::Unchanged);
        app.world_mut().run_system_cached(update).unwrap();
        assert!(!app.world().resource::<Social>().queue_handoff);
    }

    #[test]
    fn unauthorized_reply_expires_identity_and_redirects_from_social_screen() {
        let profile = PlayerProfile::new("test-account".into(), "Player".into(), 1);
        let tag = profile.public_tag.clone();
        let (send, receive) = mpsc::channel();
        let mut app = App::new();
        app.insert_resource(Identity::with_test_session(AccountSession {
            access_token: "expired-token".into(),
            expires_at: String::new(),
            player: profile,
        }))
        .insert_resource(Social {
            viewer: Some(tag),
            request: Some(Mutex::new(receive)),
            ..Default::default()
        })
        .insert_resource(State::new(Screen::Social))
        .init_resource::<Time<Real>>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<NextState<Screen>>();
        send.send(Err(SocialError::Unauthorized)).unwrap();
        app.world_mut().run_system_cached(update).unwrap();
        let identity = app.world().resource::<Identity>();
        assert!(!identity.signed_in());
        assert!(identity.token().is_none());
        let social = app.world().resource::<Social>();
        assert!(social.viewer.is_none());
        assert!(social.state.is_none());
        assert!(matches!(
            app.world().resource::<NextState<Screen>>(),
            NextState::PendingIfDifferent(Screen::Title)
        ));
    }

    #[test]
    fn social_screen_redirects_to_title_when_signed_out_and_offers_login_action() {
        let mut app = App::new();
        app.init_resource::<Identity>()
            .insert_resource(Social {
                redraw: true,
                ..Default::default()
            })
            .insert_resource(State::new(Screen::Social))
            .init_resource::<Time<Real>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<NextState<Screen>>();
        app.world_mut().run_system_cached(update).unwrap();
        assert!(matches!(
            app.world().resource::<NextState<Screen>>(),
            NextState::PendingIfDifferent(Screen::Title)
        ));
        app.world_mut().run_system_cached(render).unwrap();
        let labels = app
            .world_mut()
            .query::<&Text>()
            .iter(app.world())
            .map(|text| text.0.clone())
            .collect::<Vec<_>>();
        assert!(labels.iter().any(|text| text == "Log in"));
        assert!(!labels.iter().any(|text| text == "Open Campaign sign-in"));
    }
}
