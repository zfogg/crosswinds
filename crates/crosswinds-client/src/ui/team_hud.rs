use std::collections::VecDeque;

use bevy::{input::mouse::AccumulatedMouseMotion, prelude::*};
use crosswinds_protocol::{ClientRoomMessage, PingKind, PlayerId, TacticalPing, VgsCallout};
use crosswinds_sim::{CombatBody, MatchState, Player, TeamRole, modes::arena::BargeStatus};

use crate::{
    Game, MatchHud, ShoulderLook, aim_at_reticle, menu::Screen, net::Online,
    scoreboard::MutedPlayers, settings::ClientSettings, sound::CombatSounds, ui_style as style,
};

const PING_DISPLAY_SECONDS: f64 = 4.5;
const FEED_DISPLAY_SECONDS: f64 = 5.0;
const VGS_TIMEOUT_SECONDS: f64 = 3.5;
const MAX_ACTIVE_PINGS: usize = 6;
const MAX_FEED_LINES: usize = 4;
const WHEEL_DRAG_THRESHOLD: f32 = 28.0;

const MAP_PING_KEYS: [(KeyCode, PingKind); 5] = [
    (KeyCode::KeyZ, PingKind::ContestObjective),
    (KeyCode::KeyX, PingKind::OnMyWay),
    (KeyCode::KeyC, PingKind::EnemyMissing),
    (KeyCode::KeyV, PingKind::Retreat),
    (KeyCode::KeyB, PingKind::AssistMe),
];

const VGS_KEYS: [(KeyCode, VgsCallout); 8] = [
    (KeyCode::Digit1, VgsCallout::EnemyMissingHigh),
    (KeyCode::Digit2, VgsCallout::EnemyMissingMid),
    (KeyCode::Digit3, VgsCallout::EnemyMissingLow),
    (KeyCode::KeyA, VgsCallout::AttackAnchor),
    (KeyCode::KeyD, VgsCallout::DefendLane),
    (KeyCode::KeyG, VgsCallout::GroupUp),
    (KeyCode::KeyB, VgsCallout::BeRightBack),
    (KeyCode::KeyN, VgsCallout::NicePlay),
];

/// Map held modifier key to an explicit ping kind when clicking the minimap; returns `None`
/// to let contextual pinging pick `ContestObjective` vs `Alert`.
pub(crate) fn map_ping_kind(keys: &ButtonInput<KeyCode>) -> Option<PingKind> {
    MAP_PING_KEYS
        .iter()
        .find(|(key, _)| keys.pressed(*key))
        .map(|(_, kind)| *kind)
}

/// Choose `ContestObjective` when pinging near the Storm Anchor, Arena Barge, or a living Tower.
pub(crate) fn contextual_ping_kind(game: &MatchState, world_pos: Vec3) -> PingKind {
    const OBJECTIVE_RADIUS_SQ: f32 = 9.0 * 9.0;
    let map = game.terrain();
    let anchor = Vec3::from_array(map.anchor().position);
    if map.arena_site().is_none()
        && world_pos.xz().distance_squared(anchor.xz()) <= OBJECTIVE_RADIUS_SQ
    {
        return PingKind::ContestObjective;
    }
    if let Some(BargeStatus::Available { .. } | BargeStatus::UnderTow { .. }) = game.arena_barge() {
        let barge_pos = match game.arena_barge() {
            Some(BargeStatus::UnderTow { position, .. }) => Vec3::from_array(position),
            _ => map
                .arena_site()
                .map_or(anchor, |site| Vec3::from_array(site.tow_point)),
        };
        if world_pos.xz().distance_squared(barge_pos.xz()) <= OBJECTIVE_RADIUS_SQ {
            return PingKind::ContestObjective;
        }
    }
    if game.towers().iter().any(|tower| {
        tower.is_alive()
            && world_pos
                .xz()
                .distance_squared(Vec2::new(tower.position.x, tower.position.z))
                <= OBJECTIVE_RADIUS_SQ
    }) {
        return PingKind::ContestObjective;
    }
    PingKind::Alert
}

/// Resolve radial drag vector `(dx, dy)` in screen coordinates (positive Y down) to a `PingKind`.
pub(crate) fn wheel_slice(drag: Vec2, fallback: PingKind) -> PingKind {
    if drag.length() < WHEEL_DRAG_THRESHOLD {
        return fallback;
    }
    if drag.x.abs() >= drag.y.abs() {
        if drag.x >= 0.0 {
            PingKind::OnMyWay
        } else {
            PingKind::EnemyMissing
        }
    } else if drag.y < 0.0 {
        PingKind::Retreat
    } else {
        PingKind::AssistMe
    }
}

pub(crate) struct TeamHud;

impl Plugin for TeamHud {
    fn build(&self, app: &mut App) {
        app.init_resource::<TeamSignals>()
            .add_systems(Startup, spawn)
            .add_systems(
                OnExit(crate::menu::LiveMatch),
                |mut signals: ResMut<TeamSignals>| {
                    *signals = TeamSignals::default();
                },
            )
            .add_systems(
                Update,
                (update_signals, refresh)
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

#[derive(Clone, Debug)]
struct FeedEntry {
    text: String,
    at: f64,
}

#[derive(Clone, Copy, Debug)]
struct PingWheelState {
    world_pos: [f32; 3],
    fallback: PingKind,
    drag: Vec2,
    selected: PingKind,
}

#[derive(Default, Resource)]
pub(crate) struct TeamSignals {
    recent_sent: VecDeque<f64>,
    pings: VecDeque<(TacticalPing, f64)>,
    feed: VecDeque<FeedEntry>,
    wheel: Option<PingWheelState>,
    vgs_open_at: Option<f64>,
}

impl TeamSignals {
    pub(crate) fn vgs_open(&self) -> bool {
        self.vgs_open_at.is_some()
    }

    #[cfg(test)]
    pub(crate) fn set_vgs_open_for_test(&mut self, open: bool) {
        self.vgs_open_at = open.then_some(1.0);
    }

    pub(crate) fn wheel_open(&self) -> bool {
        self.wheel.is_some()
    }

    /// Active non-expired pings with their age in seconds (for minimap ripples & 3D world beacons).
    pub(crate) fn active_pings(&self, now: f64) -> impl Iterator<Item = (TacticalPing, f64)> + '_ {
        self.pings.iter().filter_map(move |(ping, at)| {
            let age = now - *at;
            (0.0..PING_DISPLAY_SECONDS)
                .contains(&age)
                .then_some((*ping, age))
        })
    }

    pub(crate) fn feed_lines(&self, now: f64) -> impl Iterator<Item = &str> {
        self.feed
            .iter()
            .filter(move |entry| now - entry.at < FEED_DISPLAY_SECONDS)
            .map(|entry| entry.text.as_str())
    }

    fn client_rate_allow(&mut self, now: f64) -> bool {
        while self.recent_sent.front().is_some_and(|at| now - *at >= 8.0) {
            self.recent_sent.pop_front();
        }
        if self.recent_sent.len() >= 4 {
            return false;
        }
        self.recent_sent.push_back(now);
        true
    }

    pub(crate) fn send_ping(
        &mut self,
        online: &mut Online,
        sender: PlayerId,
        team: crosswinds_protocol::Team,
        kind: PingKind,
        world_pos: [f32; 3],
        now: f64,
    ) -> bool {
        if !self.client_rate_allow(now) {
            return false;
        }
        if let Some(match_id) = online.round.as_ref().map(|round| round.id) {
            online.outgoing.push(ClientRoomMessage::TacticalPing {
                match_id,
                kind,
                world_pos,
            });
        } else {
            let ping = TacticalPing {
                sender,
                team,
                kind,
                world_pos,
                tick: 0,
            };
            self.push_received_ping(ping, now);
        }
        true
    }

    pub(crate) fn send_vgs(
        &mut self,
        online: &mut Online,
        sender: PlayerId,
        callout: VgsCallout,
        now: f64,
    ) -> bool {
        if !self.client_rate_allow(now) {
            return false;
        }
        if let Some(match_id) = online.round.as_ref().map(|round| round.id) {
            online
                .outgoing
                .push(ClientRoomMessage::VgsCallout { match_id, callout });
        } else {
            self.push_vgs(sender, callout, now);
        }
        true
    }

    fn push_received_ping(&mut self, ping: TacticalPing, now: f64) {
        self.pings.push_back((ping, now));
        while self.pings.len() > MAX_ACTIVE_PINGS {
            self.pings.pop_front();
        }
        let role = role_label(ping.sender);
        self.push_feed(format!("{role} · {}", ping.kind.label()), now);
    }

    fn push_vgs(&mut self, sender: PlayerId, callout: VgsCallout, now: f64) {
        let role = role_label(sender);
        self.push_feed(
            format!("[{}] {role} · {}", callout.chord(), callout.label()),
            now,
        );
    }

    fn push_feed(&mut self, text: String, now: f64) {
        self.feed.push_back(FeedEntry { text, at: now });
        while self.feed.len() > MAX_FEED_LINES {
            self.feed.pop_front();
        }
    }
}

fn role_label(player: PlayerId) -> &'static str {
    crosswinds_sim::HeroInstanceId::from(player)
        .team_role()
        .map_or("Crew", |(_, role)| role.label())
}

#[derive(Component)]
struct Ally(TeamRole);

#[derive(Component)]
struct WardReadout;

#[derive(Component)]
struct SignalFeedText;

#[derive(Component)]
struct PingWheelOverlay;

#[derive(Component)]
struct VgsMenuOverlay;

fn spawn(mut commands: Commands) {
    commands
        .spawn((
            MatchHud,
            Visibility::Hidden,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(12.0),
                left: Val::Px(12.0),
                max_width: Val::Percent(60.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(5.0),
                ..default()
            },
        ))
        .with_children(|hud| {
            hud.spawn(Node {
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(4.0),
                row_gap: Val::Px(4.0),
                ..default()
            })
            .with_children(|row| {
                for role in TeamRole::ALL {
                    row.spawn((
                        Ally(role),
                        Text::default(),
                        style::heading(12.0),
                        TextColor(style::CREAM),
                        BackgroundColor(style::PANEL),
                        Node {
                            min_width: Val::Px(68.0),
                            padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                            border_radius: BorderRadius::all(Val::Px(6.0)),
                            ..default()
                        },
                    ));
                }
                row.spawn((
                    WardReadout,
                    Text::default(),
                    style::heading(12.0),
                    TextColor(style::MINT),
                    BackgroundColor(style::PANEL),
                    Node {
                        min_width: Val::Px(88.0),
                        padding: UiRect::axes(Val::Px(7.0), Val::Px(4.0)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                ));
            });
            hud.spawn((
                SignalFeedText,
                Text::default(),
                style::heading(14.0),
                TextColor(style::INK),
                BackgroundColor(style::PINK),
                Node {
                    display: Display::None,
                    align_self: AlignSelf::Start,
                    padding: UiRect::axes(Val::Px(9.0), Val::Px(5.0)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
            ));
            hud.spawn((
                VgsMenuOverlay,
                Text::new(
                    "VGS [1] Missing High  [2] Missing Mid  [3] Missing Low\n\
                     [A] Attack Anchor  [D] Defend Lane  [G] Group Up  [B] BRB  [N] Nice Play",
                ),
                style::text(12.0),
                TextColor(style::CREAM),
                BackgroundColor(Color::srgba(0.04, 0.08, 0.12, 0.90)),
                Node {
                    display: Display::None,
                    align_self: AlignSelf::Start,
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
            ));
        });

    // Centered Smart Ping radial wheel overlay (visible while holding G).
    commands.spawn((
        MatchHud,
        PingWheelOverlay,
        Visibility::Hidden,
        Pickable::IGNORE,
        Text::default(),
        style::heading(14.0),
        TextColor(style::CREAM),
        BackgroundColor(Color::srgba(0.04, 0.09, 0.14, 0.92)),
        BorderColor::all(style::MINT),
        Node {
            display: Display::None,
            position_type: PositionType::Absolute,
            left: Val::Percent(40.0),
            top: Val::Percent(36.0),
            padding: UiRect::axes(Val::Px(14.0), Val::Px(10.0)),
            border: UiRect::all(Val::Px(1.5)),
            border_radius: BorderRadius::all(Val::Px(10.0)),
            ..default()
        },
    ));
}

#[allow(clippy::too_many_arguments)]
fn update_signals(
    mut commands: Commands,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    time: Res<Time<Real>>,
    game: Res<Game>,
    mut online: ResMut<Online>,
    mut signals: ResMut<TeamSignals>,
    muted: Option<Res<MutedPlayers>>,
    sounds: Option<Res<CombatSounds>>,
    settings: Option<Res<ClientSettings>>,
    transition: Res<crate::view_transition::ViewTransition>,
    look: Res<ShoulderLook>,
    spectator: Option<Res<crate::spectator::SpectatorState>>,
) {
    let now = time.elapsed_secs_f64();
    let audio_volume = settings
        .as_deref()
        .filter(|s| !s.values().effects_muted)
        .map_or(0.0, |s| s.master_volume() * s.values().effects_volume);
    let is_muted = |sender: PlayerId| muted.as_deref().is_some_and(|m| m.is_muted(sender));

    // Drain incoming replicated tactical pings and VGS callouts, filtering muted senders.
    for ping in online.tactical_pings.drain(..) {
        if is_muted(ping.sender) {
            continue;
        }
        signals.push_received_ping(ping, now);
        if let Some(sounds) = sounds.as_deref() {
            sounds.play_ping(&mut commands, ping.kind, audio_volume);
        }
    }
    for (sender, _team, callout, _tick) in online.vgs_callouts.drain(..) {
        if is_muted(sender) {
            continue;
        }
        signals.push_vgs(sender, callout, now);
        if let Some(sounds) = sounds.as_deref() {
            sounds.play_vgs(&mut commands, audio_volume);
        }
    }

    if spectator.is_some_and(|s| s.active) || transition.blocks_input() || !look.captured {
        signals.wheel = None;
        signals.vgs_open_at = None;
        return;
    }

    let sender = PlayerId(game.0.hero.instance.0);
    let team: crosswinds_protocol::Team = game.0.hero.team.into();

    // 1. VGS chord menu (`V` opens, second key sends callout, `Escape` or timeout cancels).
    if let Some(opened_at) = signals.vgs_open_at {
        if keys.just_pressed(KeyCode::Escape) {
            signals.vgs_open_at = None;
            keys.clear_just_pressed(KeyCode::Escape);
        } else if now - opened_at >= VGS_TIMEOUT_SECONDS {
            signals.vgs_open_at = None;
        } else if let Some((_, callout)) = VGS_KEYS
            .into_iter()
            .find(|(key, _)| keys.just_pressed(*key))
        {
            signals.vgs_open_at = None;
            if signals.send_vgs(&mut online, sender, callout, now)
                && online.round.is_none()
                && let Some(sounds) = sounds.as_deref()
            {
                sounds.play_vgs(&mut commands, audio_volume);
            }
            return;
        }
    } else if keys.just_pressed(KeyCode::KeyV)
        && !keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight])
        && signals.wheel.is_none()
    {
        signals.vgs_open_at = Some(now);
        return;
    }

    // 2. Smart Ping radial wheel (`G` hold + mouse drag, release to send).
    if keys.just_pressed(KeyCode::KeyG) && signals.vgs_open_at.is_none() {
        let aim = aim_at_reticle(&game.0, &look);
        let world_pos = aim.point.to_array();
        let fallback = contextual_ping_kind(&game.0, Vec3::from_array(world_pos));
        signals.wheel = Some(PingWheelState {
            world_pos,
            fallback,
            drag: Vec2::ZERO,
            selected: fallback,
        });
    } else if let Some(mut wheel) = signals.wheel {
        if keys.pressed(KeyCode::KeyG) {
            wheel.drag += motion.delta;
            wheel.selected = wheel_slice(wheel.drag, wheel.fallback);
            signals.wheel = Some(wheel);
        } else {
            signals.wheel = None;
            if signals.send_ping(
                &mut online,
                sender,
                team,
                wheel.selected,
                wheel.world_pos,
                now,
            ) && online.round.is_none()
                && let Some(sounds) = sounds.as_deref()
            {
                sounds.play_ping(&mut commands, wheel.selected, audio_volume);
            }
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn refresh(
    game: Res<Game>,
    signals: Res<TeamSignals>,
    time: Res<Time<Real>>,
    spectator: Option<Res<crate::spectator::SpectatorState>>,
    mut allies: Query<
        (&Ally, &mut Text, &mut TextColor, &mut Node),
        (
            Without<SignalFeedText>,
            Without<WardReadout>,
            Without<PingWheelOverlay>,
            Without<VgsMenuOverlay>,
        ),
    >,
    mut ward_ui: Single<
        (&mut Text, &mut Node),
        (
            With<WardReadout>,
            Without<Ally>,
            Without<SignalFeedText>,
            Without<PingWheelOverlay>,
            Without<VgsMenuOverlay>,
        ),
    >,
    mut notice: Single<
        (&mut Text, &mut Node),
        (
            With<SignalFeedText>,
            Without<Ally>,
            Without<WardReadout>,
            Without<PingWheelOverlay>,
            Without<VgsMenuOverlay>,
        ),
    >,
    mut vgs_menu: Single<
        &mut Node,
        (
            With<VgsMenuOverlay>,
            Without<Ally>,
            Without<WardReadout>,
            Without<SignalFeedText>,
            Without<PingWheelOverlay>,
        ),
    >,
    mut wheel_ui: Single<
        (&mut Text, &mut Node),
        (
            With<PingWheelOverlay>,
            Without<Ally>,
            Without<WardReadout>,
            Without<SignalFeedText>,
            Without<VgsMenuOverlay>,
        ),
    >,
) {
    let now = time.elapsed_secs_f64();
    if spectator.is_some_and(|s| s.active) {
        for (_, _, _, mut node) in &mut allies {
            node.display = Display::None;
        }
        ward_ui.1.display = Display::None;
        vgs_menu.display = Display::None;
        wheel_ui.1.display = Display::None;
        let lines: Vec<&str> = signals.feed_lines(now).collect();
        if lines.is_empty() {
            notice.1.display = Display::None;
        } else {
            notice.0.set_if_neq(Text::new(lines.join("\n")));
            notice.1.display = Display::Flex;
        }
        return;
    }

    for (role, mut text, mut color, mut node) in &mut allies {
        let id = role.0.hero(game.0.hero.team);
        let Some(hero) = game.0.hero_instance(id) else {
            node.display = Display::None;
            continue;
        };
        node.display = Display::Flex;
        let (status, ink) = if !hero.is_alive() {
            (
                format!("{:.0}s", hero.respawn_time_remaining(game.0.time).ceil()),
                style::PEACH,
            )
        } else {
            match hero.abilities().next_back() {
                Some((_, ability)) if ability.rank > 0 && ability.cooldown <= 0.0 => {
                    ("Ult ready".into(), style::MINT)
                }
                Some((_, ability)) if ability.rank > 0 => {
                    (format!("Ult {:.0}s", ability.cooldown.ceil()), style::CREAM)
                }
                _ => ("Ult locked".into(), style::MUTED),
            }
        };
        text.set_if_neq(Text::new(format!("{}\n{status}", role.0.label())));
        color.set_if_neq(TextColor(ink));
    }

    // Update Storm Ward trinket readout.
    let trinket = game.0.hero.ward_trinket;
    ward_ui.1.display = Display::Flex;
    let ward_label = if trinket.charges < trinket.max_charges && trinket.recharge_remaining > 0.0 {
        format!(
            "[T] Wards {}/{}\n{:.0}s",
            trinket.charges,
            trinket.max_charges,
            trinket.recharge_remaining.ceil()
        )
    } else {
        format!(
            "[T] Wards {}/{}\nShift+T Sentry",
            trinket.charges, trinket.max_charges
        )
    };
    ward_ui.0.set_if_neq(Text::new(ward_label));

    // Update compact tactical ping / VGS feed.
    let lines: Vec<&str> = signals.feed_lines(now).collect();
    if lines.is_empty() {
        notice.1.display = Display::None;
    } else {
        notice.0.set_if_neq(Text::new(lines.join("\n")));
        notice.1.display = Display::Flex;
    }

    // Toggle VGS chord menu visibility.
    vgs_menu.display = if signals.vgs_open_at.is_some() {
        Display::Flex
    } else {
        Display::None
    };

    // Toggle Smart Ping radial wheel overlay.
    if let Some(wheel) = signals.wheel {
        let mark = |kind: PingKind, label: &str| {
            if wheel.selected == kind {
                format!(">> {label} <<")
            } else {
                label.to_string()
            }
        };
        wheel_ui.0.set_if_neq(Text::new(format!(
            "          {}\n{}  [ {} ]  {}\n          {}",
            mark(PingKind::Retreat, "UP: Retreat"),
            mark(PingKind::EnemyMissing, "LEFT: Missing"),
            mark(wheel.fallback, wheel.fallback.label()),
            mark(PingKind::OnMyWay, "RIGHT: OMW"),
            mark(PingKind::AssistMe, "DOWN: Assist"),
        )));
        wheel_ui.1.display = Display::Flex;
    } else {
        wheel_ui.1.display = Display::None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_pings_expire_on_real_time() {
        let mut signals = TeamSignals::default();
        let ping = TacticalPing {
            sender: PlayerId(2),
            team: crosswinds_protocol::Team::Tide,
            kind: PingKind::OnMyWay,
            world_pos: [10.0, 0.0, -20.0],
            tick: 120,
        };
        signals.push_received_ping(ping, 8.0);
        assert_eq!(signals.active_pings(12.4).count(), 1);
        assert_eq!(signals.active_pings(12.6).count(), 0);
    }

    #[test]
    fn wheel_slice_maps_cardinal_drag_directions_and_center_fallback() {
        assert_eq!(wheel_slice(Vec2::ZERO, PingKind::Alert), PingKind::Alert);
        assert_eq!(
            wheel_slice(Vec2::new(0.0, -40.0), PingKind::Alert),
            PingKind::Retreat
        );
        assert_eq!(
            wheel_slice(Vec2::new(40.0, 0.0), PingKind::Alert),
            PingKind::OnMyWay
        );
        assert_eq!(
            wheel_slice(Vec2::new(0.0, 40.0), PingKind::Alert),
            PingKind::AssistMe
        );
        assert_eq!(
            wheel_slice(Vec2::new(-40.0, 0.0), PingKind::Alert),
            PingKind::EnemyMissing
        );
    }

    #[test]
    fn held_modifier_selects_map_ping_kind() {
        let mut keys = ButtonInput::default();
        assert_eq!(map_ping_kind(&keys), None);
        keys.press(KeyCode::KeyZ);
        keys.clear();
        assert_eq!(map_ping_kind(&keys), Some(PingKind::ContestObjective));
        keys.release(KeyCode::KeyZ);
        keys.press(KeyCode::KeyX);
        assert_eq!(map_ping_kind(&keys), Some(PingKind::OnMyWay));
        keys.release(KeyCode::KeyX);
        keys.press(KeyCode::KeyC);
        assert_eq!(map_ping_kind(&keys), Some(PingKind::EnemyMissing));
        keys.release(KeyCode::KeyC);
        keys.press(KeyCode::KeyV);
        assert_eq!(map_ping_kind(&keys), Some(PingKind::Retreat));
        keys.release(KeyCode::KeyV);
        keys.press(KeyCode::KeyB);
        assert_eq!(map_ping_kind(&keys), Some(PingKind::AssistMe));
    }

    #[test]
    fn contextual_ping_detects_anchor_and_towers() {
        let game = MatchState::new(crosswinds_sim::HeroId::Sable);
        let anchor = Vec3::from_array(game.terrain().anchor().position);
        assert_eq!(
            contextual_ping_kind(&game, anchor),
            PingKind::ContestObjective
        );
        let tower = Vec3::from_array(game.towers()[0].position.to_array());
        assert_eq!(
            contextual_ping_kind(&game, tower),
            PingKind::ContestObjective
        );
        assert_eq!(
            contextual_ping_kind(&game, Vec3::new(100.0, 0.0, 100.0)),
            PingKind::Alert
        );
    }

    #[test]
    fn muted_players_toggle_and_block_signal_delivery() {
        let mut muted = MutedPlayers::default();
        let noisy = PlayerId(3);
        assert!(!muted.is_muted(noisy));
        assert!(muted.toggle(noisy));
        assert!(muted.is_muted(noisy));
        assert!(!muted.toggle(noisy));
        assert!(!muted.is_muted(noisy));
    }
}
