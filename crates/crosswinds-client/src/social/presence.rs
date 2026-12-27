use std::collections::{HashMap, HashSet};

use crosswinds_protocol::social::{FriendMatch, SpectatePolicy};

use super::*;
use crate::{settings::ClientSettings, sound::PresenceSounds};

// Both cues are 440 ms. Leave a short gap when a batch contains both directions.
const SECOND_CHIME_DELAY: f32 = 0.54;

#[derive(Component)]
pub(super) struct HomeFriends;

#[derive(Component)]
pub(super) struct WatchButton(FriendMatch);

pub(super) fn render_watch_button(parent: &mut ChildSpawnerCommands, active: &FriendMatch) {
    let watch_enabled = active.policy != SpectatePolicy::Disabled;
    let badge = match active.policy {
        SpectatePolicy::Live => "LIVE".into(),
        SpectatePolicy::Delayed => format!("{}m delay", (active.delay_seconds / 60).max(1)),
        SpectatePolicy::Disabled => "OFF".into(),
    };
    let badge_bg = match active.policy {
        SpectatePolicy::Live => style::MINT,
        SpectatePolicy::Delayed => style::PEACH,
        SpectatePolicy::Disabled => style::SURFACE,
    };
    parent
        .spawn((
            BackgroundColor(badge_bg),
            Node {
                padding: UiRect::axes(Val::Px(6.0), Val::Px(1.5)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                flex_shrink: 0.0,
                ..default()
            },
        ))
        .with_children(|pill| {
            pill.spawn((Text::new(badge), style::heading(9.5), TextColor(style::INK)));
        });
    parent
        .spawn((
            Button,
            style::HoverMotion::button(watch_enabled),
            WatchButton(active.clone()),
            BackgroundColor(if watch_enabled {
                style::PINK
            } else {
                style::SURFACE
            }),
            Node {
                padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                border_radius: BorderRadius::all(Val::Px(7.0)),
                flex_shrink: 0.0,
                ..default()
            },
        ))
        .with_children(|btn| {
            btn.spawn((
                Text::new(if watch_enabled { "Watch" } else { "Off" }),
                style::heading(11.5),
                TextColor(if watch_enabled {
                    style::INK
                } else {
                    style::MUTED
                }),
            ));
        });
}

type SpectatorTicketReply = Result<crosswinds_protocol::spectator::SpectatorTicket, SocialError>;

struct PendingWatchTicket {
    active_match: FriendMatch,
    token: String,
    receiver: Mutex<mpsc::Receiver<SpectatorTicketReply>>,
}

#[derive(Resource, Default)]
pub(super) struct WatchTicketPending(Option<PendingWatchTicket>);

pub(super) fn seed_demo_friends(mut social: ResMut<Social>, mut seeded: Local<bool>) {
    if *seeded {
        return;
    }
    *seeded = true;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let friend = |tag: &str, handle: &str| SocialPlayer {
        tag: tag.into(),
        handle: handle.into(),
    };
    social.viewer = Some("demo".into());
    social.state = Some(SocialState {
        friends: vec![
            friend("4821", "Maya#4821"),
            friend("1904", "Tomas#1904"),
            friend("7732", "Hana#7732"),
            friend("3110", "Devon#3110"),
            friend("5509", "Kira#5509"),
        ],
        online_friends: vec!["4821", "1904", "7732", "3110", "5509"]
            .into_iter()
            .map(String::from)
            .collect(),
        active_matches: vec![
            FriendMatch {
                tag: "4821".into(),
                match_id: "demo-1".into(),
                mode: "Gale Reach".into(),
                hero: "Brann".into(),
                started_at: now - 760,
                policy: SpectatePolicy::Delayed,
                delay_seconds: 120,
                private_room: false,
            },
            FriendMatch {
                tag: "1904".into(),
                match_id: "demo-2".into(),
                mode: "Arena".into(),
                hero: "Sable".into(),
                started_at: now - 255,
                policy: SpectatePolicy::Live,
                delay_seconds: 0,
                private_room: false,
            },
            FriendMatch {
                tag: "7732".into(),
                match_id: "demo-3".into(),
                mode: "Private room".into(),
                hero: "Ione".into(),
                started_at: now - 482,
                policy: SpectatePolicy::Live,
                delay_seconds: 0,
                private_room: true,
            },
        ],
        ..default()
    });
    social.match_started_toast = Some("Maya#4821".into());
}

fn apply_watch_reply(
    active_match: FriendMatch,
    expected_token: &str,
    reply: SpectatorTicketReply,
    identity: Option<&mut Identity>,
    social: &mut Social,
    spectator: &mut crate::spectator::SpectatorState,
    next: &mut NextState<Screen>,
) {
    if identity.as_deref().and_then(Identity::token) != Some(expected_token) {
        return;
    }
    match reply {
        Ok(ticket) => {
            spectator.pending_friend_match = Some(active_match);
            let policy = ticket.policy;
            let delay = ticket.delay_seconds;
            spectator.active_ticket = Some(ticket);
            spectator.enter(policy, delay);
            next.set_if_different(Screen::Playing);
        }
        Err(SocialError::Unauthorized) => {
            if let Some(identity) = identity {
                identity.expire();
            }
            social.message = Some("Your session expired. Log in again.".into());
        }
        Err(SocialError::Message(err)) => {
            social.message = Some(err);
        }
    }
}

pub(super) fn handle_watch(
    buttons: Query<(&WatchButton, Option<Ref<Pressed>>), With<Button>>,
    demo: Option<Res<DemoFriends>>,
    mut identity: Option<ResMut<Identity>>,
    mut pending: Local<WatchTicketPending>,
    mut social: ResMut<Social>,
    mut spectator: ResMut<crate::spectator::SpectatorState>,
    mut next: ResMut<NextState<Screen>>,
) {
    if let Some(ticket) = pending.0.take()
        && identity.as_deref().and_then(Identity::token) == Some(ticket.token.as_str())
    {
        let reply = ticket
            .receiver
            .lock()
            .ok()
            .and_then(|rx| match rx.try_recv() {
                Ok(reply) => Some(reply),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Spectator request ended early.".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            });
        if let Some(reply) = reply {
            apply_watch_reply(
                ticket.active_match,
                &ticket.token,
                reply,
                identity.as_deref_mut(),
                &mut social,
                &mut spectator,
                &mut next,
            );
            return;
        }
        pending.0 = Some(ticket);
    }
    for (watch, pressed) in &buttons {
        if !pressed.is_some_and(|state| state.is_added()) {
            continue;
        }
        if watch.0.policy == SpectatePolicy::Disabled {
            continue;
        }
        let span = Span::start("social.spectate_watch");
        span.attribute(
            "spectator.policy",
            crate::spectator::policy_label(watch.0.policy),
        );
        span.finish("ok", None);
        if demo.is_some() {
            spectator.pending_friend_match = Some(watch.0.clone());
            spectator.enter(watch.0.policy, watch.0.delay_seconds);
            spectator.seed_demo_timeline();
            next.set_if_different(Screen::Playing);
            continue;
        }
        let Some(token) = identity
            .as_deref()
            .and_then(Identity::token)
            .map(str::to_owned)
        else {
            social.message = Some("Log in to spectate friends.".into());
            continue;
        };
        let match_id = watch.0.match_id.clone();
        let request_token = token.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(request_spectator_ticket(&request_token, &match_id));
        });
        pending.0 = Some(PendingWatchTicket {
            active_match: watch.0.clone(),
            token,
            receiver: Mutex::new(rx),
        });
    }
}

/// Calls `POST /v1/social/spectate` to request a read-only spectator ticket for a friend's match.
pub(crate) fn request_spectator_ticket(token: &str, match_id: &str) -> SpectatorTicketReply {
    let endpoint = matchmaker_endpoint()?.ok_or("Campaign matchmaking is not configured.")?;
    request_spectator_ticket_from(&endpoint, token, match_id)
}

fn request_spectator_ticket_from(
    endpoint: &str,
    token: &str,
    match_id: &str,
) -> SpectatorTicketReply {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(5)))
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .into();
    let url = format!("{endpoint}/v1/social/spectate");
    let auth = format!("Bearer {token}");
    let span = Span::start("social.spectate_ticket_request");
    let context = span.context();
    let response = gotel::tracers::ureq::inject(agent.post(&url), &context)
        .header("Authorization", &auth)
        .send_json(crosswinds_protocol::spectator::SpectatorTicketRequest {
            match_id: match_id.into(),
        });
    let result = match response {
        Ok(mut response) => match response.status().as_u16() {
            200 => response
                .body_mut()
                .read_json()
                .map_err(|_| "Could not read spectator ticket.".into()),
            401 => Err(SocialError::Unauthorized),
            409 => response
                .body_mut()
                .read_to_string()
                .ok()
                .filter(|text| !text.is_empty())
                .map_or_else(
                    || Err("That match cannot be spectated.".into()),
                    |text| Err(SocialError::Message(text)),
                ),
            _ => Err("Spectating is temporarily unavailable.".into()),
        },
        Err(_) => Err("Could not reach the Campaign matchmaker.".into()),
    };
    span.finish(
        if result.is_ok() { "ok" } else { "failed" },
        result.as_ref().err().map(|error| match error {
            SocialError::Unauthorized => "social.spectate_unauthorized",
            SocialError::Message(_) => "social.spectate_ticket",
        }),
    );
    result
}

const HOME_SIGNED_OUT_BG: Color = Color::srgba(0.105, 0.105, 0.17, 0.68);
const HOME_SIGNED_OUT_BORDER: Color = Color::srgba(0.36, 0.32, 0.42, 0.42);
const HOME_ACTIVE_BORDER: Color = Color::srgba(0.36, 0.32, 0.42, 0.85);

pub(crate) fn home_friends(root: &mut ChildSpawnerCommands) {
    root.spawn((
        HomeFriends,
        BackgroundColor(style::PANEL),
        BorderColor::all(HOME_ACTIVE_BORDER),
        Node {
            width: Val::Percent(40.0),
            max_width: Val::Px(340.0),
            max_height: Val::Percent(100.0),
            border: UiRect::all(Val::Px(1.0)),
            ..style::card()
        },
    ));
}

pub(super) fn changes(before: &SocialState, after: &SocialState) -> Vec<(String, String, bool)> {
    let before_online: HashSet<_> = before.online_friends.iter().collect();
    let after_online: HashSet<_> = after.online_friends.iter().collect();
    let prior_friends: HashSet<_> = before.friends.iter().map(|friend| &friend.tag).collect();
    after
        .friends
        .iter()
        .filter_map(|friend| {
            let online = after_online.contains(&friend.tag);
            (prior_friends.contains(&friend.tag) && before_online.contains(&friend.tag) != online)
                .then(|| (friend.tag.clone(), friend.handle.clone(), online))
        })
        .collect()
}

#[derive(PartialEq)]
pub(super) enum HomePresence {
    SignedOut,
    Loading,
    Unavailable,
    Ready {
        in_match: Vec<(SocialPlayer, FriendMatch)>,
        online: Vec<SocialPlayer>,
    },
}

type HomeFriendsSlot<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Option<&'static Children>,
        Option<&'static mut BackgroundColor>,
        Option<&'static mut BorderColor>,
    ),
    With<HomeFriends>,
>;

pub(super) fn render_home(
    mut commands: Commands,
    social: Res<Social>,
    mut slots: HomeFriendsSlot,
    mut snapshot: Local<Option<HomePresence>>,
) {
    let Ok((slot, children, bg, border)) = slots.single_mut() else {
        return;
    };
    if !social.is_changed() && children.is_some() {
        return;
    }
    let next = if let Some(state) = social.state.as_ref() {
        let online_set: HashSet<_> = state.online_friends.iter().collect();
        let match_map: HashMap<_, _> = state
            .active_matches
            .iter()
            .map(|m| (m.tag.as_str(), m.clone()))
            .collect();
        let mut in_match = Vec::new();
        let mut online = Vec::new();
        for friend in &state.friends {
            if let Some(active) = match_map.get(friend.tag.as_str()) {
                in_match.push((friend.clone(), active.clone()));
            } else if online_set.contains(&friend.tag) {
                online.push(friend.clone());
            }
        }
        HomePresence::Ready { in_match, online }
    } else if social.viewer.is_none() {
        HomePresence::SignedOut
    } else if social.message.is_some() {
        HomePresence::Unavailable
    } else {
        HomePresence::Loading
    };
    if children.is_some() && snapshot.as_ref() == Some(&next) {
        return;
    }
    let signed_out = matches!(next, HomePresence::SignedOut);
    if let Some(mut bg) = bg {
        bg.set_if_neq(BackgroundColor(if signed_out {
            HOME_SIGNED_OUT_BG
        } else {
            style::PANEL
        }));
    }
    if let Some(mut border) = border {
        border.set_if_neq(BorderColor::all(if signed_out {
            HOME_SIGNED_OUT_BORDER
        } else {
            HOME_ACTIVE_BORDER
        }));
    }
    for child in children.into_iter().flatten() {
        commands.entity(*child).despawn();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    commands.entity(slot).with_children(|card| {
        let heading = match &next {
            HomePresence::Ready { in_match, online } => {
                format!("Friends · {} online", in_match.len() + online.len())
            }
            _ => "Online friends".into(),
        };
        card.spawn((
            Text::new(heading),
            style::heading(19.0),
            TextColor(if signed_out {
                style::MUTED
            } else {
                style::CREAM
            }),
        ));
        match &next {
            HomePresence::SignedOut => text(card, "Log in to see who's online.", style::MUTED),
            HomePresence::Loading => text(card, "Checking who’s online…", style::MUTED),
            HomePresence::Unavailable => text(
                card,
                "Friend status is temporarily unavailable.",
                style::MUTED,
            ),
            HomePresence::Ready { in_match, online }
                if in_match.is_empty() && online.is_empty() =>
            {
                text(card, "No friends online", style::MUTED)
            }
            HomePresence::Ready { in_match, online } => {
                style::scroll_panel(
                    card,
                    Node {
                        width: Val::Percent(100.0),
                        max_height: Val::Vh(56.0),
                        overflow: Overflow::scroll_y(),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(6.0),
                        ..default()
                    },
                    (),
                    |rows| {
                        if !in_match.is_empty() {
                            rows.spawn((
                                Text::new(format!("IN MATCH · {}", in_match.len())),
                                style::heading(11.0),
                                TextColor(style::MUTED),
                            ));
                            for (friend, active) in in_match {
                                let elapsed = now.saturating_sub(active.started_at).max(0);
                                let clock = format!("{:02}:{:02}", elapsed / 60, elapsed % 60);
                                let (badge, badge_bg) = match active.policy {
                                    SpectatePolicy::Live => ("LIVE".into(), style::MINT),
                                    SpectatePolicy::Delayed => (
                                        format!("{}m delay", (active.delay_seconds / 60).max(1)),
                                        style::PEACH,
                                    ),
                                    SpectatePolicy::Disabled => ("LOCKED".into(), style::SURFACE),
                                };
                                rows.spawn((
                                    BackgroundColor(style::CARD),
                                    BorderColor::all(style::RULE),
                                    Node {
                                        width: Val::Percent(100.0),
                                        padding: UiRect::all(Val::Px(9.0)),
                                        justify_content: JustifyContent::SpaceBetween,
                                        align_items: AlignItems::Center,
                                        column_gap: Val::Px(8.0),
                                        border: UiRect::all(Val::Px(1.0)),
                                        border_radius: BorderRadius::all(Val::Px(10.0)),
                                        ..default()
                                    },
                                ))
                                .with_children(|item| {
                                    item.spawn(Node {
                                        flex_direction: FlexDirection::Column,
                                        row_gap: Val::Px(2.0),
                                        min_width: Val::Px(0.0),
                                        flex_grow: 1.0,
                                        ..default()
                                    })
                                    .with_children(|info| {
                                        info.spawn(Node {
                                            align_items: AlignItems::Center,
                                            column_gap: Val::Px(6.0),
                                            ..default()
                                        })
                                        .with_children(
                                            |top| {
                                                top.spawn((
                                                    Text::new(friend.handle.clone()),
                                                    style::heading(13.5),
                                                    TextColor(style::CREAM),
                                                ));
                                                top.spawn((
                                                    BackgroundColor(style::MINT),
                                                    Node {
                                                        width: Val::Px(7.0),
                                                        height: Val::Px(7.0),
                                                        border_radius: BorderRadius::all(Val::Px(
                                                            3.5,
                                                        )),
                                                        ..default()
                                                    },
                                                ));
                                                top.spawn((
                                                    BackgroundColor(badge_bg),
                                                    Node {
                                                        padding: UiRect::axes(
                                                            Val::Px(6.0),
                                                            Val::Px(1.5),
                                                        ),
                                                        border_radius: BorderRadius::all(Val::Px(
                                                            4.0,
                                                        )),
                                                        ..default()
                                                    },
                                                ))
                                                .with_children(|pill| {
                                                    pill.spawn((
                                                        Text::new(badge),
                                                        style::heading(9.5),
                                                        TextColor(style::INK),
                                                    ));
                                                });
                                            },
                                        );
                                        info.spawn((
                                            Text::new(format!(
                                                "{} · {} · {clock}",
                                                active.hero, active.mode
                                            )),
                                            style::text(11.5),
                                            TextColor(style::MUTED),
                                        ));
                                    });
                                    if active.policy != SpectatePolicy::Disabled {
                                        item.spawn((
                                            Button,
                                            style::HoverMotion::button(true),
                                            WatchButton(active.clone()),
                                            BackgroundColor(style::PINK),
                                            Node {
                                                padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                                                border_radius: BorderRadius::all(Val::Px(7.0)),
                                                flex_shrink: 0.0,
                                                ..default()
                                            },
                                        ))
                                        .with_children(
                                            |btn| {
                                                btn.spawn((
                                                    Text::new("Watch"),
                                                    style::heading(11.5),
                                                    TextColor(style::INK),
                                                ));
                                            },
                                        );
                                    } else {
                                        item.spawn((
                                            BackgroundColor(style::SURFACE),
                                            Node {
                                                padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                                                border_radius: BorderRadius::all(Val::Px(7.0)),
                                                flex_shrink: 0.0,
                                                ..default()
                                            },
                                        ))
                                        .with_children(
                                            |btn| {
                                                btn.spawn((
                                                    Text::new("Off"),
                                                    style::heading(11.5),
                                                    TextColor(style::MUTED),
                                                ));
                                            },
                                        );
                                    }
                                });
                            }
                        }
                        if !in_match.is_empty() && !online.is_empty() {
                            rows.spawn((
                                BackgroundColor(style::RULE),
                                Node {
                                    width: Val::Percent(100.0),
                                    height: Val::Px(1.0),
                                    margin: UiRect::vertical(Val::Px(3.0)),
                                    ..default()
                                },
                            ));
                        }
                        if !online.is_empty() {
                            rows.spawn((
                                Text::new(format!("ONLINE · {}", online.len())),
                                style::heading(11.0),
                                TextColor(style::MUTED),
                            ));
                            for friend in online {
                                friend_row(rows, friend, |_, _| {});
                            }
                        }
                    },
                );
            }
        }
    });
    *snapshot = Some(next);
}

#[cfg(debug_assertions)]
pub(super) fn capture_home_demo(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut elapsed_on_title: Local<f32>,
    mut taken: Local<bool>,
) {
    if *taken {
        return;
    }
    *elapsed_on_title += time.delta_secs();
    if *elapsed_on_title < 2.5 {
        return;
    }
    if let Ok(path) = std::env::var("CROSSWINDS_HOME_SCREENSHOT") {
        *taken = true;
        commands
            .spawn(bevy::render::view::screenshot::Screenshot::primary_window())
            .observe(bevy::render::view::screenshot::save_to_disk(path));
    }
}

#[derive(Component)]
pub(super) struct PresenceToast {
    lifetime: Timer,
    viewer: String,
    offline_chime: Option<Timer>,
}

pub(super) fn toasts(
    mut commands: Commands,
    mut social: ResMut<Social>,
    time: Res<Time<Real>>,
    settings: Res<ClientSettings>,
    sounds: Res<PresenceSounds>,
    mut existing: Query<(Entity, &mut PresenceToast)>,
) {
    let mut showing = false;
    for (entity, mut toast) in &mut existing {
        if social.viewer.as_ref() != Some(&toast.viewer)
            || toast.lifetime.tick(time.delta()).is_finished()
        {
            commands.entity(entity).despawn();
        } else {
            showing = true;
            if let Some(timer) = &mut toast.offline_chime
                && timer.tick(time.delta()).is_finished()
            {
                toast.offline_chime = None;
                sounds.play(&mut commands, false, settings.master_volume());
            }
        }
    }
    if showing {
        return;
    }
    if let Some(handle) = social.match_started_toast.take() {
        let viewer = social.viewer.clone().unwrap_or_default();
        let active_match = social.state.as_ref().and_then(|state| {
            let tag = state
                .friends
                .iter()
                .find(|f| f.handle == handle)
                .map(|f| f.tag.as_str())?;
            state.active_matches.iter().find(|m| m.tag == tag).cloned()
        });
        commands
            .spawn((
                PresenceToast {
                    lifetime: Timer::from_seconds(10.0, TimerMode::Once),
                    viewer,
                    offline_chime: None,
                },
                GlobalZIndex(40),
                BackgroundColor(style::PANEL),
                BorderColor::all(style::RULE),
                Node {
                    position_type: PositionType::Absolute,
                    right: Val::Px(20.0),
                    top: Val::Px(20.0),
                    padding: UiRect::axes(Val::Px(14.0), Val::Px(10.0)),
                    column_gap: Val::Px(6.0),
                    align_items: AlignItems::Center,
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(10.0)),
                    ..default()
                },
            ))
            .with_children(|toast| {
                toast.spawn((
                    Text::new(format!("{handle} started a match · ")),
                    style::text(14.0),
                    TextColor(style::CREAM),
                ));
                if let Some(active) = active_match {
                    toast
                        .spawn((Button, WatchButton(active)))
                        .with_children(|btn| {
                            btn.spawn((
                                Text::new("Watch"),
                                style::heading(14.0),
                                TextColor(style::PINK),
                            ));
                        });
                } else {
                    toast.spawn((
                        Text::new("Watch"),
                        style::heading(14.0),
                        TextColor(style::PINK),
                    ));
                }
            });
        return;
    }
    if social.presence_changes.is_empty() {
        return;
    }
    let Some(viewer) = social.viewer.clone() else {
        return;
    };
    let changes = std::mem::take(&mut social.presence_changes);
    let online = changes.iter().any(|(_, _, status)| *status);
    let offline = changes.iter().any(|(_, _, status)| !*status);
    let master = settings.master_volume();
    sounds.play(&mut commands, online, master);
    let event = Span::start("social.presence_changes");
    event.attribute("presence.changes", changes.len() as i64);
    event.attribute(
        "presence.chime",
        match (master > 0.0, online, offline) {
            (false, _, _) => "muted",
            (true, true, true) => "both",
            (true, true, false) => "online",
            (true, false, _) => "offline",
        },
    );
    event.finish("shown", None);
    commands
        .spawn((
            PresenceToast {
                lifetime: Timer::from_seconds(7.0, TimerMode::Once),
                viewer,
                offline_chime: (master > 0.0 && online && offline)
                    .then(|| Timer::from_seconds(SECOND_CHIME_DELAY, TimerMode::Once)),
            },
            bevy::picking::Pickable::IGNORE,
            GlobalZIndex(40),
            BackgroundColor(style::PANEL),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(20.0),
                top: Val::Px(20.0),
                max_width: Val::Percent(70.0),
                ..style::card()
            },
        ))
        .with_children(|toast| {
            for online in [true, false] {
                let mut group = changes.iter().filter(|(_, _, status)| *status == online);
                if let Some((_, name, _)) = group.next() {
                    let extra = group.count();
                    let who = if extra == 0 {
                        name.clone()
                    } else {
                        format!("{name} and {extra} more")
                    };
                    let status = if online {
                        "came online"
                    } else {
                        "went offline"
                    };
                    toast.spawn((
                        Text::new(format!("{who} {status}")),
                        style::text(15.0),
                        TextColor(if online { style::MINT } else { style::MUTED }),
                        bevy::picking::Pickable::IGNORE,
                    ));
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::{CoastAmbience, load};

    fn init_toasts(world: &mut World) {
        world.init_resource::<Time<Real>>();
        world.init_resource::<ClientSettings>();
        world.init_resource::<Assets<AudioSource>>();
        world.run_system_cached(load).unwrap();
    }

    #[test]
    fn toasts_only_track_existing_friends_who_change_status() {
        let friend = |name: &str| SocialPlayer {
            tag: name.into(),
            handle: name.into(),
        };
        let before = SocialState {
            friends: ["leaving", "joining", "removed"].map(friend).to_vec(),
            online_friends: vec!["leaving".into(), "removed".into()],
            ..default()
        };
        let after = SocialState {
            friends: ["leaving", "joining", "new"].map(friend).to_vec(),
            online_friends: vec!["joining".into(), "new".into()],
            ..default()
        };
        assert_eq!(
            changes(&before, &after),
            vec![
                ("leaving".into(), "leaving".into(), false),
                ("joining".into(), "joining".into(), true)
            ]
        );
        assert!(changes(&after, &after).is_empty());
    }

    #[test]
    fn home_lists_online_names_and_toast_expires() {
        let mut world = World::new();
        world.spawn(HomeFriends);
        world.insert_resource(Social {
            viewer: Some("000001".into()),
            state: Some(SocialState {
                friends: vec![
                    SocialPlayer {
                        tag: "000002".into(),
                        handle: "Online#000002".into(),
                    },
                    SocialPlayer {
                        tag: "000003".into(),
                        handle: "Offline#000003".into(),
                    },
                ],
                online_friends: vec!["000002".into()],
                ..default()
            }),
            presence_changes: vec![("000002".into(), "Online#000002".into(), true)],
            ..default()
        });
        init_toasts(&mut world);
        world.run_system_cached(render_home).unwrap();
        world.run_system_cached(toasts).unwrap();
        let shown = world
            .query::<&Text>()
            .iter(&world)
            .map(|text| text.0.clone())
            .collect::<Vec<_>>();
        assert!(
            shown
                .iter()
                .any(|text| text.contains("Online#000002 came online"))
        );
        assert!(shown.iter().any(|text| text == "Online#000002"));
        assert!(!shown.iter().any(|text| text.contains("Offline#000003")));
        world.resource_mut::<Social>().presence_changes =
            vec![("000003".into(), "Offline#000003".into(), false)];
        world.run_system_cached(toasts).unwrap();
        assert_eq!(world.resource::<Social>().presence_changes.len(), 1);
        world
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_secs(7));
        world.run_system_cached(toasts).unwrap();
        assert!(world.resource::<Social>().presence_changes.is_empty());
        assert!(
            world
                .query::<&Text>()
                .iter(&world)
                .any(|text| text.0 == "Offline#000003 went offline")
        );
        world
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_secs(7));
        world.run_system_cached(toasts).unwrap();
        assert_eq!(world.query::<&PresenceToast>().iter(&world).count(), 0);
    }

    #[test]
    fn presence_sounds_play_once_per_direction_and_respect_mute() {
        let mut world = World::new();
        world.insert_resource(Social {
            viewer: Some("000001".into()),
            presence_changes: vec![
                ("000002".into(), "Arriving".into(), true),
                ("000003".into(), "Also arriving".into(), true),
                ("000004".into(), "Leaving".into(), false),
            ],
            ..default()
        });
        init_toasts(&mut world);
        world.run_system_cached(toasts).unwrap();
        let mut cues =
            world.query_filtered::<(&AudioPlayer, &PlaybackSettings), Without<CoastAmbience>>();
        let (online, playback) = cues.single(&world).unwrap();
        let first = online.0.id();
        assert!((playback.volume.to_linear() - 0.8 * 0.36).abs() < 1e-5);

        world
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_millis(500));
        world.run_system_cached(toasts).unwrap();
        assert_eq!(cues.iter(&world).count(), 1);
        world
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_millis(50));
        world.run_system_cached(toasts).unwrap();
        assert_eq!(cues.iter(&world).count(), 2);
        assert!(cues.iter(&world).any(|(cue, _)| cue.0.id() != first));

        world
            .resource_mut::<ClientSettings>()
            .change(|values| values.master_volume = 0.0);
        world.resource_mut::<Social>().presence_changes =
            vec![("000005".into(), "Next".into(), true)];
        world
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_secs(7));
        world.run_system_cached(toasts).unwrap();
        assert_eq!(cues.iter(&world).count(), 2);
        assert!(
            world
                .query::<&Text>()
                .iter(&world)
                .any(|text| text.0 == "Next came online")
        );
    }

    #[test]
    fn home_explains_why_presence_is_missing_before_sign_in() {
        let mut world = World::new();
        let slot = world
            .spawn((
                HomeFriends,
                BackgroundColor(style::PANEL),
                BorderColor::all(HOME_ACTIVE_BORDER),
            ))
            .id();
        world.init_resource::<Social>();
        world.run_system_cached(render_home).unwrap();
        let mut text = world.query::<&Text>();
        assert!(text.iter(&world).any(|label| label.0 == "Online friends"));
        assert!(
            text.iter(&world)
                .any(|label| label.0 == "Log in to see who's online.")
        );
        assert_eq!(
            world.get::<BackgroundColor>(slot).unwrap().0,
            HOME_SIGNED_OUT_BG
        );
        assert_eq!(
            *world.get::<BorderColor>(slot).unwrap(),
            BorderColor::all(HOME_SIGNED_OUT_BORDER)
        );
    }

    #[test]
    fn spectator_ticket_401_maps_to_unauthorized_and_expires_identity() {
        use std::{
            io::{BufRead, BufReader, Read, Write},
            net::TcpListener,
            thread,
        };

        use crosswinds_protocol::accounts::{AccountSession, PlayerProfile};

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let responder = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut line = String::new();
            let mut content_length = 0usize;
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
                if let Some((name, value)) = line.split_once(':')
                    && name.eq_ignore_ascii_case("content-length")
                {
                    content_length = value.trim().parse().unwrap_or(0);
                }
            }
            if content_length > 0 {
                let mut body = vec![0u8; content_length];
                let _ = reader.read_exact(&mut body);
            }
            let _ = write!(
                stream,
                "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
        });
        let result = request_spectator_ticket_from(&endpoint, "expired", "match-1");
        responder.join().unwrap();
        assert!(matches!(result, Err(SocialError::Unauthorized)));

        let mut identity = Identity::with_test_session(AccountSession {
            access_token: "expired".into(),
            expires_at: String::new(),
            player: PlayerProfile::new("acc".into(), "Viewer".into(), 1),
        });
        let mut social = Social::default();
        let mut spectator = crate::spectator::SpectatorState::default();
        let mut next = NextState::<Screen>::Unchanged;
        apply_watch_reply(
            FriendMatch {
                tag: "000002".into(),
                match_id: "match-1".into(),
                mode: "Campaign".into(),
                hero: "Sable".into(),
                started_at: 0,
                policy: SpectatePolicy::Live,
                delay_seconds: 0,
                private_room: false,
            },
            "expired",
            result,
            Some(&mut identity),
            &mut social,
            &mut spectator,
            &mut next,
        );
        assert!(!identity.signed_in());
        assert!(matches!(next, NextState::Unchanged));
    }

    #[test]
    fn stale_spectator_ticket_reply_is_ignored_after_logout_or_session_switch() {
        use crosswinds_protocol::{
            accounts::{AccountSession, PlayerProfile},
            spectator::SpectatorTicket,
        };

        let active_match = FriendMatch {
            tag: "000002".into(),
            match_id: "match-1".into(),
            mode: "Campaign".into(),
            hero: "Sable".into(),
            started_at: 0,
            policy: SpectatePolicy::Live,
            delay_seconds: 0,
            private_room: false,
        };
        let ticket = SpectatorTicket {
            match_id: "match-1".into(),
            region: "local".into(),
            port: 5900,
            policy: SpectatePolicy::Live,
            delay_seconds: 0,
            token: "spectate-token".into(),
            expires_at: 9_999_999_999,
        };

        // Late Ok(ticket) after logout must not enter Screen::Playing.
        let mut logged_out = Identity::default();
        let mut social = Social::default();
        let mut spectator = crate::spectator::SpectatorState::default();
        let mut next = NextState::<Screen>::Unchanged;
        apply_watch_reply(
            active_match.clone(),
            "old-token",
            Ok(ticket.clone()),
            Some(&mut logged_out),
            &mut social,
            &mut spectator,
            &mut next,
        );
        assert!(spectator.active_ticket.is_none());
        assert!(spectator.pending_friend_match.is_none());
        assert!(matches!(next, NextState::Unchanged));

        // Late 401 from an old token must not expire a newly signed-in session.
        let mut new_session = Identity::with_test_session(AccountSession {
            access_token: "new-token".into(),
            expires_at: String::new(),
            player: PlayerProfile::new("acc-2".into(), "NewViewer".into(), 2),
        });
        apply_watch_reply(
            active_match.clone(),
            "old-token",
            Err(SocialError::Unauthorized),
            Some(&mut new_session),
            &mut social,
            &mut spectator,
            &mut next,
        );
        assert!(new_session.signed_in());
        assert_eq!(new_session.token(), Some("new-token"));
        assert!(social.message.is_none());

        // Late Ok(ticket) from an old token must also be ignored on a new session.
        apply_watch_reply(
            active_match,
            "old-token",
            Ok(ticket),
            Some(&mut new_session),
            &mut social,
            &mut spectator,
            &mut next,
        );
        assert!(spectator.active_ticket.is_none());
        assert!(matches!(next, NextState::Unchanged));
    }
}
