use bevy::{
    input::mouse::{AccumulatedMouseMotion, MouseScrollUnit, MouseWheel},
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};
use crosswinds_protocol::{
    Team,
    social::{FriendMatch, SpectatePolicy},
    spectator::{
        SPECTATOR_TIMELINE_CAPACITY, SpectatorEvent, SpectatorEventKey, SpectatorEventKind,
        SpectatorTimeline,
    },
};
use crosswinds_sim::{HeroInstanceId, Player, TeamRole};
use gotel::process::Span;

use crate::{CameraRig, Game, ShoulderLook, menu::Screen, present_camera, shoulder};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum SpectatorCameraMode {
    #[default]
    Free,
    Follow(HeroInstanceId),
    Auto,
}

impl SpectatorCameraMode {
    pub(crate) const fn telemetry_name(self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::Follow(_) => "follow",
            Self::Auto => "auto",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum FogView {
    #[default]
    Both,
    Tide,
    Gale,
}

impl FogView {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Both => "Fog: Both",
            Self::Tide => "Fog: Tide",
            Self::Gale => "Fog: Gale",
        }
    }

    pub(crate) const fn next(self) -> Self {
        match self {
            Self::Both => Self::Tide,
            Self::Tide => Self::Gale,
            Self::Gale => Self::Both,
        }
    }
}

#[derive(Resource)]
pub(crate) struct SpectatorState {
    pub(crate) active: bool,
    pub(crate) policy: SpectatePolicy,
    pub(crate) delay_seconds: u32,
    pub(crate) fog_view: FogView,
    pub(crate) camera_mode: SpectatorCameraMode,
    pub(crate) focus_point: Vec3,
    pub(crate) yaw: f32,
    pub(crate) pitch: f32,
    pub(crate) distance: f32,
    pub(crate) paused: bool,
    pub(crate) speed: f32,
    pub(crate) scrub_fraction: f32,
    pub(crate) timeline: SpectatorTimeline,
    pub(crate) last_jump_key: Option<SpectatorEventKey>,
    pub(crate) hovered_event: Option<SpectatorEvent>,
    pub(crate) pending_friend_match: Option<FriendMatch>,
    pub(crate) hud_hidden: bool,
    pub(crate) auto_switch_at: f64,
    pub(crate) seeded_demo_timeline: bool,
    pub(crate) auto_enter: bool,
}

impl Default for SpectatorState {
    fn default() -> Self {
        Self {
            active: false,
            policy: SpectatePolicy::Live,
            delay_seconds: 0,
            fog_view: FogView::Both,
            camera_mode: SpectatorCameraMode::Free,
            focus_point: Vec3::new(0.0, 2.0, 0.0),
            yaw: 0.72,
            pitch: -0.62,
            distance: 38.0,
            paused: false,
            speed: 1.0,
            scrub_fraction: 1.0,
            timeline: SpectatorTimeline::new(SPECTATOR_TIMELINE_CAPACITY),
            last_jump_key: None,
            hovered_event: None,
            pending_friend_match: None,
            hud_hidden: false,
            auto_switch_at: 0.0,
            seeded_demo_timeline: false,
            auto_enter: false,
        }
    }
}

impl SpectatorState {
    pub(crate) fn enter(&mut self, policy: SpectatePolicy, delay_seconds: u32) {
        self.active = true;
        self.policy = policy;
        self.delay_seconds = delay_seconds;
        self.camera_mode =
            SpectatorCameraMode::Follow(TeamRole::ALL[1].hero(crosswinds_sim::Team::Tide));
        self.fog_view = if policy == SpectatePolicy::Delayed {
            FogView::Both
        } else {
            FogView::Both
        };
        self.paused = false;
        self.speed = 1.0;
        self.scrub_fraction = 1.0;
        self.hud_hidden = false;
        let span = Span::start("spectator.enter");
        span.attribute("spectator.policy", policy_label(policy));
        span.attribute("spectator.mode", self.camera_mode.telemetry_name());
        span.finish("ok", None);
    }

    #[allow(dead_code)]
    pub(crate) fn exit(&mut self) {
        if !self.active {
            return;
        }
        let span = Span::start("spectator.exit");
        span.attribute("spectator.policy", policy_label(self.policy));
        span.finish("ok", None);
        self.active = false;
        self.pending_friend_match = None;
        self.hovered_event = None;
    }

    pub(crate) fn set_mode(&mut self, mode: SpectatorCameraMode) {
        if self.camera_mode == mode {
            return;
        }
        self.camera_mode = mode;
        let span = Span::start("spectator.mode_change");
        span.attribute("spectator.mode", mode.telemetry_name());
        span.finish("ok", None);
    }

    pub(crate) fn jump_to(&mut self, event: SpectatorEvent, sim_time: f32) {
        self.focus_point = Vec3::from_array(event.position);
        self.camera_mode = SpectatorCameraMode::Free;
        self.distance = 30.0;
        self.last_jump_key = Some(event.key);
        if sim_time > 0.0 {
            self.scrub_fraction = (event.time_seconds / sim_time).clamp(0.0, 1.0);
        }
        let span = Span::start("spectator.jump");
        span.attribute("spectator.jump_kind", event.kind.telemetry_name());
        span.finish("ok", None);
    }

    pub(crate) fn seed_demo_timeline(&mut self) {
        if self.seeded_demo_timeline {
            return;
        }
        self.seeded_demo_timeline = true;
        let events = [
            (
                95,
                SpectatorEventKind::Fight,
                "First clash",
                "Bridge",
                [-6.0, 1.5, -2.0],
                None,
            ),
            (
                188,
                SpectatorEventKind::Kill,
                "Elimination",
                "Mid lane",
                [4.0, 1.5, 3.0],
                Some(Team::Tide),
            ),
            (
                312,
                SpectatorEventKind::TowerAttack,
                "Tower under attack",
                "Mid Tower",
                [-14.0, 2.0, 1.5],
                Some(Team::Gale),
            ),
            (
                445,
                SpectatorEventKind::TowerFall,
                "Tower destroyed",
                "Mid Tower",
                [-14.0, 2.0, 1.5],
                Some(Team::Tide),
            ),
            (
                610,
                SpectatorEventKind::Objective,
                "Anchor opened",
                "Center",
                [0.0, 1.0, 0.0],
                None,
            ),
            (
                828,
                SpectatorEventKind::Fight,
                "Fight",
                "Mid Tower",
                [3.5, 1.5, -2.5],
                None,
            ),
        ];
        for (i, (secs, kind, label, location, position, team)) in events.into_iter().enumerate() {
            self.timeline.push(SpectatorEvent {
                key: SpectatorEventKey {
                    tick: (secs as u64) * 60,
                    ordinal: i as u16,
                },
                time_seconds: secs as f32,
                kind,
                label: label.into(),
                location: location.into(),
                position,
                team,
            });
        }
        self.hovered_event = self.timeline.iter().next_back().cloned();
    }

    pub(crate) fn policy_badge(&self) -> (String, bool) {
        match self.policy {
            SpectatePolicy::Live => ("LIVE".into(), true),
            SpectatePolicy::Delayed => {
                let mins = self.delay_seconds / 60;
                let secs = self.delay_seconds % 60;
                (format!("DELAY {mins}:{secs:02}"), false)
            }
            SpectatePolicy::Disabled => ("OFF".into(), false),
        }
    }
}

pub(crate) const fn policy_label(policy: SpectatePolicy) -> &'static str {
    match policy {
        SpectatePolicy::Live => "live",
        SpectatePolicy::Delayed => "delayed",
        SpectatePolicy::Disabled => "disabled",
    }
}

pub(crate) struct SpectatorPlugin {
    pub(crate) start_spectating: bool,
    pub(crate) delay_seconds: u32,
}

impl Plugin for SpectatorPlugin {
    fn build(&self, app: &mut App) {
        let mut state = SpectatorState::default();
        if self.start_spectating {
            let policy = if self.delay_seconds > 0 {
                SpectatePolicy::Delayed
            } else {
                SpectatePolicy::Live
            };
            state.enter(policy, self.delay_seconds);
            state.seed_demo_timeline();
            state.camera_mode = SpectatorCameraMode::Free;
            state.focus_point = Vec3::new(-45.0, 2.0, 8.0);
            state.yaw = -0.65;
            state.pitch = -0.52;
            state.distance = 32.0;
            state.auto_enter = true;
        }
        app.insert_resource(state)
            .add_systems(OnEnter(Screen::Title), auto_enter_spectate)
            .add_systems(
                Update,
                (enter_cursor_mode, spectator_controls, record_local_events)
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                Update,
                apply_spectator_camera
                    .after(present_camera)
                    .before(shoulder::apply_shake)
                    .run_if(in_state(Screen::Playing)),
            );
    }
}

fn auto_enter_spectate(mut spectator: ResMut<SpectatorState>, mut next: ResMut<NextState<Screen>>) {
    if spectator.auto_enter {
        spectator.auto_enter = false;
        next.set_if_different(Screen::Playing);
    }
}

fn enter_cursor_mode(
    spectator: Res<SpectatorState>,
    mut look: ResMut<ShoulderLook>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    if !spectator.active {
        return;
    }
    look.captured = false;
    if let Ok(mut cursor) = cursor.single_mut() {
        shoulder::set_cursor_capture(&mut cursor, false);
    }
}

const TIDE_KEYS: [KeyCode; 5] = [
    KeyCode::F1,
    KeyCode::F2,
    KeyCode::F3,
    KeyCode::F4,
    KeyCode::F5,
];
const GALE_KEYS: [KeyCode; 5] = [
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
    KeyCode::Digit0,
];

fn spectator_controls(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    mut wheel: MessageReader<MouseWheel>,
    time: Res<Time<Real>>,
    game: Res<Game>,
    mut spectator: ResMut<SpectatorState>,
) {
    if !spectator.active {
        return;
    }
    let dt = time.delta_secs();
    if keys.just_pressed(KeyCode::KeyH) {
        spectator.hud_hidden = !spectator.hud_hidden;
    }
    if keys.just_pressed(KeyCode::KeyP) {
        spectator.paused = !spectator.paused;
    }
    if keys.just_pressed(KeyCode::Space) {
        let next = match spectator.camera_mode {
            SpectatorCameraMode::Free => {
                SpectatorCameraMode::Follow(TeamRole::ALL[1].hero(crosswinds_sim::Team::Tide))
            }
            _ => SpectatorCameraMode::Free,
        };
        spectator.set_mode(next);
    }
    for (idx, key) in TIDE_KEYS.into_iter().enumerate() {
        if keys.just_pressed(key) {
            let hero = TeamRole::ALL[idx].hero(crosswinds_sim::Team::Tide);
            spectator.set_mode(SpectatorCameraMode::Follow(hero));
        }
    }
    for (idx, key) in GALE_KEYS.into_iter().enumerate() {
        if keys.just_pressed(key) {
            let hero = TeamRole::ALL[idx].hero(crosswinds_sim::Team::Gale);
            spectator.set_mode(SpectatorCameraMode::Follow(hero));
        }
    }
    if keys.just_pressed(KeyCode::KeyF)
        && let Some(event) = spectator
            .timeline
            .latest_of_kind(&[
                SpectatorEventKind::TowerAttack,
                SpectatorEventKind::TowerFall,
            ])
            .cloned()
    {
        spectator.jump_to(event, game.0.time.max(862.0));
    }
    if keys.just_pressed(KeyCode::KeyG)
        && let Some(event) = spectator
            .timeline
            .latest_of_kind(&[SpectatorEventKind::Fight, SpectatorEventKind::Kill])
            .cloned()
    {
        spectator.jump_to(event, game.0.time.max(862.0));
    }

    let mut pan = Vec3::ZERO;
    let forward = Vec3::new(-spectator.yaw.sin(), 0.0, -spectator.yaw.cos()).normalize_or_zero();
    let right = Vec3::new(forward.z, 0.0, -forward.x).normalize_or_zero();
    if keys.pressed(KeyCode::KeyW) {
        pan += forward;
    }
    if keys.pressed(KeyCode::KeyS) {
        pan -= forward;
    }
    if keys.pressed(KeyCode::KeyD) {
        pan += right;
    }
    if keys.pressed(KeyCode::KeyA) {
        pan -= right;
    }
    if keys.pressed(KeyCode::KeyE) {
        pan.y += 0.7;
    }
    if keys.pressed(KeyCode::KeyQ) {
        pan.y -= 0.7;
    }
    if pan.length_squared() > 0.0 {
        let speed = (spectator.distance * 0.95).clamp(14.0, 58.0);
        spectator.focus_point += pan.normalize() * speed * dt;
        spectator.focus_point.y = spectator.focus_point.y.clamp(0.5, 42.0);
        if spectator.camera_mode != SpectatorCameraMode::Free {
            spectator.set_mode(SpectatorCameraMode::Free);
        }
    }

    if mouse.pressed(MouseButton::Right) {
        let delta = motion.delta;
        spectator.yaw -= delta.x * 0.0055;
        spectator.pitch = (spectator.pitch - delta.y * 0.0045).clamp(-1.35, -0.18);
    }

    for ev in wheel.read() {
        let lines = match ev.unit {
            MouseScrollUnit::Line => ev.y,
            MouseScrollUnit::Pixel => ev.y / 40.0,
        };
        spectator.distance = (spectator.distance - lines * 3.0).clamp(10.0, 95.0);
    }

    if spectator.camera_mode == SpectatorCameraMode::Auto
        && time.elapsed_secs_f64() >= spectator.auto_switch_at
        && let Some(event) = spectator
            .timeline
            .latest_of_kind(&[
                SpectatorEventKind::Fight,
                SpectatorEventKind::Kill,
                SpectatorEventKind::Objective,
                SpectatorEventKind::TowerAttack,
            ])
            .cloned()
    {
        spectator.focus_point = spectator
            .focus_point
            .lerp(Vec3::from_array(event.position), (dt * 2.4).clamp(0.0, 1.0));
        spectator.auto_switch_at = time.elapsed_secs_f64() + 4.0;
    }
}

fn record_local_events(game: Res<Game>, mut spectator: ResMut<SpectatorState>) {
    if !spectator.active || game.0.events.is_empty() {
        return;
    }
    let tick = (game.0.time * 60.0) as u64;
    for (ordinal, event) in game.0.events.iter().enumerate() {
        if let crosswinds_sim::SimEvent::Death(death) = *event
            && let crosswinds_sim::Combatant::Hero { team, .. } = death.victim
        {
            spectator.timeline.push(SpectatorEvent {
                key: SpectatorEventKey {
                    tick,
                    ordinal: ordinal as u16,
                },
                time_seconds: game.0.time,
                kind: SpectatorEventKind::Kill,
                label: "Elimination".into(),
                location: "Lane".into(),
                position: death.position.to_array(),
                team: Some(match team {
                    crosswinds_sim::Team::Tide => Team::Tide,
                    crosswinds_sim::Team::Gale => Team::Gale,
                }),
            });
        }
    }
}

fn apply_spectator_camera(
    game: Res<Game>,
    mut spectator: ResMut<SpectatorState>,
    time: Res<Time<Real>>,
    mut camera: Query<&mut Transform, With<CameraRig>>,
) {
    if !spectator.active {
        return;
    }
    let dt = time.delta_secs();
    if let SpectatorCameraMode::Follow(hero_id) = spectator.camera_mode
        && let Some(hero) = game.0.hero_instance(hero_id)
    {
        let target = Vec3::from_array(hero.position().to_array()) + Vec3::Y * 1.5;
        spectator.focus_point = spectator
            .focus_point
            .lerp(target, (dt * 6.0).clamp(0.0, 1.0));
    }
    let horiz = spectator.distance * spectator.pitch.cos();
    let offset = Vec3::new(
        spectator.yaw.sin() * horiz,
        -spectator.pitch.sin() * spectator.distance,
        spectator.yaw.cos() * horiz,
    );
    let pos = spectator.focus_point + offset;
    if let Ok(mut transform) = camera.single_mut() {
        transform.translation = pos;
        transform.look_at(spectator.focus_point, Vec3::Y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spectator_state_enter_exit_and_policy_badge() {
        let mut state = SpectatorState::default();
        assert!(!state.active);
        state.enter(SpectatePolicy::Delayed, 120);
        assert!(state.active);
        assert_eq!(state.policy_badge(), ("DELAY 2:00".into(), false));
        state.enter(SpectatePolicy::Live, 0);
        assert_eq!(state.policy_badge(), ("LIVE".into(), true));
        state.exit();
        assert!(!state.active);
    }
}
