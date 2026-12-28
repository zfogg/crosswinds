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
use crosswinds_sim::{CombatBody, Friend, HeroInstanceId, Player, Slowable, TeamRole};
use gotel::process::Span;

use crate::{CameraRig, Game, ShoulderLook, menu::Screen, present_camera, shoulder};

const MIN_DISTANCE: f32 = 8.0;
const MAX_DISTANCE: f32 = 95.0;
const MIN_PITCH: f32 = -1.42;
const MAX_PITCH: f32 = -0.14;
const SPEED_STEPS: [f32; 4] = [0.5, 1.0, 2.0, 4.0];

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

/// Follow camera framing style: LoL top-down/tactical vs Smite/Smite 2 behind-the-shoulder chase.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum FollowStyle {
    #[default]
    Tactical,
    Chase,
}

impl FollowStyle {
    pub(crate) const fn toggle(self) -> Self {
        match self {
            Self::Tactical => Self::Chase,
            Self::Chase => Self::Tactical,
        }
    }

    pub(crate) const fn telemetry_name(self) -> &'static str {
        match self {
            Self::Tactical => "tactical",
            Self::Chase => "chase",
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
    pub(crate) follow_style: FollowStyle,
    pub(crate) last_followed: HeroInstanceId,
    pub(crate) playback: PlaybackBuffer,
    // Current smoothed camera pose
    pub(crate) focus_point: Vec3,
    pub(crate) yaw: f32,
    pub(crate) pitch: f32,
    pub(crate) distance: f32,
    // Target camera pose for LoL/Smite-style exponential damping
    pub(crate) target_focus: Vec3,
    pub(crate) target_yaw: f32,
    pub(crate) target_pitch: f32,
    pub(crate) target_distance: f32,
    pub(crate) manual_pitch: bool,
    pub(crate) paused: bool,
    pub(crate) speed: f32,
    pub(crate) scrub_fraction: f32,
    pub(crate) timeline: SpectatorTimeline,
    pub(crate) last_jump_key: Option<SpectatorEventKey>,
    pub(crate) hovered_event: Option<SpectatorEvent>,
    pub(crate) pending_friend_match: Option<FriendMatch>,
    pub(crate) active_ticket: Option<crosswinds_protocol::spectator::SpectatorTicket>,
    pub(crate) hud_hidden: bool,
    pub(crate) auto_switch_at: f64,
    pub(crate) seeded_demo_timeline: bool,
    pub(crate) auto_enter: bool,
}

impl Default for SpectatorState {
    fn default() -> Self {
        let default_focus = Vec3::new(0.0, 2.0, 0.0);
        let default_yaw = 0.72;
        let default_pitch = -0.62;
        let default_distance = 38.0;
        Self {
            active: false,
            policy: SpectatePolicy::Live,
            delay_seconds: 0,
            fog_view: FogView::Both,
            camera_mode: SpectatorCameraMode::Free,
            follow_style: FollowStyle::Tactical,
            last_followed: TeamRole::ALL[0].hero(crosswinds_sim::Team::Tide),
            playback: PlaybackBuffer::default(),
            focus_point: default_focus,
            yaw: default_yaw,
            pitch: default_pitch,
            distance: default_distance,
            target_focus: default_focus,
            target_yaw: default_yaw,
            target_pitch: default_pitch,
            target_distance: default_distance,
            manual_pitch: false,
            paused: false,
            speed: 1.0,
            scrub_fraction: 1.0,
            timeline: SpectatorTimeline::new(SPECTATOR_TIMELINE_CAPACITY),
            last_jump_key: None,
            hovered_event: None,
            pending_friend_match: None,
            active_ticket: None,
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
        let initial_hero = TeamRole::ALL[0].hero(crosswinds_sim::Team::Tide);
        self.last_followed = initial_hero;
        self.camera_mode = SpectatorCameraMode::Follow(initial_hero);
        self.follow_style = FollowStyle::Tactical;
        self.fog_view = FogView::Both;
        self.manual_pitch = false;
        self.paused = false;
        self.speed = 1.0;
        self.scrub_fraction = 1.0;
        self.hud_hidden = false;
        let span = Span::start("spectator.enter");
        span.attribute("spectator.policy", policy_label(policy));
        span.attribute("spectator.mode", self.camera_mode.telemetry_name());
        span.finish("ok", None);
    }

    pub(crate) fn exit(&mut self) {
        if !self.active {
            return;
        }
        let span = Span::start("spectator.exit");
        span.attribute("spectator.policy", policy_label(self.policy));
        span.finish("ok", None);
        self.active = false;
        self.pending_friend_match = None;
        self.active_ticket = None;
        self.hovered_event = None;
    }

    pub(crate) fn set_mode(&mut self, mode: SpectatorCameraMode) {
        if let SpectatorCameraMode::Follow(id) = mode {
            self.last_followed = id;
            self.manual_pitch = false;
        }
        if self.camera_mode == mode {
            return;
        }
        self.camera_mode = mode;
        let span = Span::start("spectator.mode_change");
        span.attribute("spectator.mode", mode.telemetry_name());
        span.finish("ok", None);
    }

    pub(crate) fn toggle_follow_style(&mut self) {
        self.follow_style = self.follow_style.toggle();
        self.manual_pitch = false;
        match self.follow_style {
            FollowStyle::Chase => {
                self.target_distance = 11.5;
                self.target_pitch = -0.24;
            }
            FollowStyle::Tactical => {
                self.target_distance = 32.0;
                self.target_pitch = pitch_for_distance(32.0);
            }
        }
        let span = Span::start("spectator.follow_style");
        span.attribute("spectator.follow_style", self.follow_style.telemetry_name());
        span.finish("ok", None);
    }

    pub(crate) fn jump_to(&mut self, event: SpectatorEvent, sim_time: f32) {
        self.target_focus = Vec3::from_array(event.position);
        self.camera_mode = SpectatorCameraMode::Free;
        self.target_distance = 30.0;
        if !self.manual_pitch {
            self.target_pitch = pitch_for_distance(30.0);
        }
        self.last_jump_key = Some(event.key);
        self.hovered_event = Some(event.clone());
        if sim_time > 0.0 {
            self.scrub_fraction = (event.time_seconds / sim_time).clamp(0.0, 1.0);
            self.playback.seek_fraction(self.scrub_fraction);
        }
        let span = Span::start("spectator.jump");
        span.attribute("spectator.jump_kind", event.kind.telemetry_name());
        span.finish("ok", None);
    }

    pub(crate) fn step_speed(&mut self, faster: bool) {
        let idx = SPEED_STEPS
            .iter()
            .position(|&s| (s - self.speed).abs() < 0.01)
            .unwrap_or(1);
        let next = if faster {
            (idx + 1).min(SPEED_STEPS.len() - 1)
        } else {
            idx.saturating_sub(1)
        };
        self.speed = SPEED_STEPS[next];
    }

    pub(crate) fn go_live(&mut self) {
        self.scrub_fraction = 1.0;
        self.paused = false;
        self.speed = 1.0;
        self.playback.go_live();
    }

    /// Competitive delayed spectators cannot freely toggle team-only fog views.
    pub(crate) fn can_cycle_fog(&self) -> bool {
        self.policy == SpectatePolicy::Live
    }

    pub(crate) fn cycle_fog(&mut self) {
        if self.can_cycle_fog() {
            self.fog_view = self.fog_view.next();
        }
    }

    /// Returns whether entities belonging to `team` are visible under the current `FogView`.
    pub(crate) fn visible_to_fog(&self, team: crosswinds_sim::Team) -> bool {
        if !self.can_cycle_fog() {
            return true;
        }
        matches!(
            (self.fog_view, team),
            (FogView::Both, _)
                | (FogView::Tide, crosswinds_sim::Team::Tide)
                | (FogView::Gale, crosswinds_sim::Team::Gale)
        )
    }

    pub(crate) fn step_playback(&mut self, forward: bool) {
        let delta = if forward { 1 } else { -1 };
        if self.playback.step(delta) {
            self.scrub_fraction = self.playback.fraction();
        } else {
            self.scrub_fraction =
                (self.scrub_fraction + if forward { 0.05 } else { -0.05 }).clamp(0.0, 1.0);
        }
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

/// Timestamped snapshot ring driving real Play/Pause, step, speed, scrub, and LIVE snap.
#[derive(Clone, Debug)]
pub(crate) struct PlaybackBuffer {
    frames: std::collections::VecDeque<crosswinds_protocol::Snapshot>,
    #[allow(dead_code)]
    capacity: usize,
    cursor: f32,
    at_live: bool,
}

impl Default for PlaybackBuffer {
    fn default() -> Self {
        Self::new(9_000)
    }
}

impl PlaybackBuffer {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            frames: std::collections::VecDeque::with_capacity(capacity.min(256)),
            capacity: capacity.max(1),
            cursor: 0.0,
            at_live: true,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub(crate) fn push(&mut self, snapshot: crosswinds_protocol::Snapshot) {
        if self
            .frames
            .back()
            .is_some_and(|last| last.tick == snapshot.tick)
        {
            return;
        }
        self.frames.push_back(snapshot);
        if self.frames.len() > self.capacity {
            self.frames.pop_front();
            if self.cursor > 0.0 {
                self.cursor = (self.cursor - 1.0).max(0.0);
            }
        }
        if self.at_live {
            self.cursor = self.max_index() as f32;
        }
    }

    fn max_index(&self) -> usize {
        self.frames.len().saturating_sub(1)
    }

    pub(crate) fn advance(&mut self, dt_seconds: f32, paused: bool, speed: f32) {
        if paused || self.frames.is_empty() {
            return;
        }
        let max = self.max_index() as f32;
        self.cursor = (self.cursor + dt_seconds * 60.0 * speed).clamp(0.0, max);
        self.at_live = self.cursor >= max - 0.5;
    }

    pub(crate) fn step(&mut self, delta: isize) -> bool {
        if self.frames.is_empty() {
            return false;
        }
        let max = self.max_index() as f32;
        self.cursor = (self.cursor + delta as f32).clamp(0.0, max);
        self.at_live = self.cursor >= max - 0.5;
        true
    }

    #[allow(dead_code)]
    pub(crate) fn seek_fraction(&mut self, fraction: f32) {
        if self.frames.is_empty() {
            return;
        }
        let max = self.max_index() as f32;
        self.cursor = (fraction.clamp(0.0, 1.0) * max).clamp(0.0, max);
        self.at_live = self.cursor >= max - 0.5;
    }

    pub(crate) fn go_live(&mut self) {
        self.at_live = true;
        self.cursor = self.max_index() as f32;
    }

    pub(crate) fn fraction(&self) -> f32 {
        let max = self.max_index();
        if max == 0 {
            1.0
        } else {
            (self.cursor / max as f32).clamp(0.0, 1.0)
        }
    }

    #[allow(dead_code)]
    pub(crate) fn current(&self) -> Option<&crosswinds_protocol::Snapshot> {
        self.frames.get(self.cursor.round() as usize)
    }
}

/// Auto-tilt curve matching LoL/Smite feel: closer zoom looks flatter, far zoom looks top-down.
fn pitch_for_distance(distance: f32) -> f32 {
    let t = ((distance - MIN_DISTANCE) / (MAX_DISTANCE - MIN_DISTANCE)).clamp(0.0, 1.0);
    -0.28 - t * 0.78
}

/// Shortest signed angular delta so yaw damping never spins the long way around.
fn lerp_angle(current: f32, target: f32, alpha: f32) -> f32 {
    let diff = (target - current + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    current + diff * alpha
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
            let focus = Vec3::new(-45.0, 2.0, 8.0);
            state.focus_point = focus;
            state.target_focus = focus;
            state.yaw = -0.65;
            state.target_yaw = -0.65;
            state.pitch = -0.52;
            state.target_pitch = -0.52;
            state.distance = 32.0;
            state.target_distance = 32.0;
            state.auto_enter = true;
        }
        app.insert_resource(state)
            .add_systems(OnEnter(Screen::Title), auto_enter_spectate)
            .add_systems(OnExit(crate::menu::LiveMatch), exit_on_leave_match)
            .add_systems(
                Update,
                (
                    enter_cursor_mode,
                    spectator_controls,
                    sync_playback_buffer,
                    record_local_events,
                )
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

fn exit_on_leave_match(mut spectator: ResMut<SpectatorState>) {
    spectator.exit();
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
const TIDE_DIGIT_KEYS: [KeyCode; 5] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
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
    let sim_time = spectator
        .timeline
        .iter()
        .next_back()
        .map_or(game.0.time, |e| e.time_seconds.max(game.0.time))
        .max(1.0);
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);

    // HUD / playback / mode hotkeys (LoL + Smite + Smite 2)
    if keys.just_pressed(KeyCode::KeyH) || keys.just_pressed(KeyCode::KeyU) {
        spectator.hud_hidden = !spectator.hud_hidden;
    }
    if keys.just_pressed(KeyCode::KeyP) {
        spectator.paused = !spectator.paused;
    }
    if keys.just_pressed(KeyCode::Minus) {
        spectator.step_speed(false);
    }
    if keys.just_pressed(KeyCode::Equal) {
        spectator.step_speed(true);
    }
    if keys.just_pressed(KeyCode::KeyL) {
        spectator.go_live();
    }
    if keys.just_pressed(KeyCode::KeyC) {
        let next = if spectator.camera_mode == SpectatorCameraMode::Auto {
            SpectatorCameraMode::Free
        } else {
            SpectatorCameraMode::Auto
        };
        spectator.set_mode(next);
    }
    if keys.just_pressed(KeyCode::KeyV) {
        spectator.toggle_follow_style();
    }
    if keys.just_pressed(KeyCode::Space) {
        let next = match spectator.camera_mode {
            SpectatorCameraMode::Free => SpectatorCameraMode::Follow(spectator.last_followed),
            _ => SpectatorCameraMode::Free,
        };
        spectator.set_mode(next);
    }

    // Hero follow: F1–F5 (without Ctrl, reserved by role_camera) or 1–5 for Tide, 6–0 (or Shift+1–5) for Gale
    for idx in 0..5 {
        if (!ctrl && keys.just_pressed(TIDE_KEYS[idx]))
            || (!shift && !ctrl && keys.just_pressed(TIDE_DIGIT_KEYS[idx]))
        {
            let hero = TeamRole::ALL[idx].hero(crosswinds_sim::Team::Tide);
            spectator.set_mode(SpectatorCameraMode::Follow(hero));
        }
        if keys.just_pressed(GALE_KEYS[idx]) || (shift && keys.just_pressed(TIDE_DIGIT_KEYS[idx])) {
            let hero = TeamRole::ALL[idx].hero(crosswinds_sim::Team::Gale);
            spectator.set_mode(SpectatorCameraMode::Follow(hero));
        }
    }

    // Event jumping: F tower, G fight, comma/period step timeline events
    if keys.just_pressed(KeyCode::KeyF)
        && let Some(event) = spectator
            .timeline
            .latest_of_kind(&[
                SpectatorEventKind::TowerAttack,
                SpectatorEventKind::TowerFall,
            ])
            .cloned()
    {
        spectator.jump_to(event, sim_time);
    }
    if keys.just_pressed(KeyCode::KeyG)
        && let Some(event) = spectator
            .timeline
            .latest_of_kind(&[SpectatorEventKind::Fight, SpectatorEventKind::Kill])
            .cloned()
    {
        spectator.jump_to(event, sim_time);
    }
    if keys.just_pressed(KeyCode::Comma)
        && let Some(event) = spectator
            .timeline
            .prev_before(spectator.last_jump_key)
            .cloned()
    {
        spectator.jump_to(event, sim_time);
    }
    if keys.just_pressed(KeyCode::Period)
        && let Some(event) = spectator
            .timeline
            .next_after(spectator.last_jump_key)
            .cloned()
    {
        spectator.jump_to(event, sim_time);
    }

    // Camera-relative horizontal pan (Smite WASD + LoL Arrow keys + Shift sprint)
    let mut pan = Vec3::ZERO;
    let forward = Vec3::new(
        -spectator.target_yaw.sin(),
        0.0,
        -spectator.target_yaw.cos(),
    )
    .normalize_or_zero();
    let right = Vec3::new(forward.z, 0.0, -forward.x).normalize_or_zero();
    if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
        pan += forward;
    }
    if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) {
        pan -= forward;
    }
    if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) {
        pan += right;
    }
    if keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft) {
        pan -= right;
    }
    if keys.pressed(KeyCode::KeyE) {
        pan.y += 0.72;
    }
    if keys.pressed(KeyCode::KeyQ) {
        pan.y -= 0.72;
    }
    if pan.length_squared() > 0.0 {
        let boost = if shift { 2.2 } else { 1.0 };
        let base_speed = (spectator.target_distance * 1.05).clamp(14.0, 68.0) * boost;
        spectator.target_focus += pan.normalize() * base_speed * dt;
        spectator.target_focus.y = spectator.target_focus.y.clamp(0.5, 48.0);
        if spectator.camera_mode != SpectatorCameraMode::Free {
            spectator.set_mode(SpectatorCameraMode::Free);
        }
    }

    // Right-mouse drag: smooth orbit (yaw + pitch); relaxes behind shoulder on release in Chase
    if mouse.pressed(MouseButton::Right) {
        let delta = motion.delta;
        if delta.length_squared() > 0.0 {
            spectator.target_yaw -= delta.x * 0.0055;
            spectator.target_pitch =
                (spectator.target_pitch - delta.y * 0.0045).clamp(MIN_PITCH, MAX_PITCH);
            spectator.manual_pitch = true;
        }
    } else if spectator.follow_style == FollowStyle::Chase
        && matches!(spectator.camera_mode, SpectatorCameraMode::Follow(_))
    {
        spectator.manual_pitch = false;
    }

    // Middle-mouse drag: LoL ground-plane pan
    if mouse.pressed(MouseButton::Middle) {
        let delta = motion.delta;
        if delta.length_squared() > 0.0 {
            let drag_scale = (spectator.target_distance * 0.0022).clamp(0.02, 0.22);
            spectator.target_focus += (-right * delta.x + forward * delta.y) * drag_scale;
            if spectator.camera_mode != SpectatorCameraMode::Free {
                spectator.set_mode(SpectatorCameraMode::Free);
            }
        }
    }

    // Wheel zoom: smooth exponential zoom with automatic LoL/Smite tilt curve
    for ev in wheel.read() {
        let lines = match ev.unit {
            MouseScrollUnit::Line => ev.y,
            MouseScrollUnit::Pixel => ev.y / 40.0,
        };
        let zoom_factor = (1.0 - lines * 0.12).clamp(0.65, 1.45);
        spectator.target_distance =
            (spectator.target_distance * zoom_factor).clamp(MIN_DISTANCE, MAX_DISTANCE);
        if !spectator.manual_pitch {
            spectator.target_pitch = pitch_for_distance(spectator.target_distance);
        }
    }

    // Auto / Directed camera: interest-scored event selection with dwell hysteresis & dynamic framing
    if spectator.camera_mode == SpectatorCameraMode::Auto
        && time.elapsed_secs_f64() >= spectator.auto_switch_at
    {
        if let Some((event, score)) = select_director_event(&spectator.timeline, sim_time) {
            spectator.target_focus = Vec3::from_array(event.position);
            let dynamic_distance = if score >= 8.0 { 34.0 } else { 26.0 };
            spectator.target_distance = dynamic_distance;
            if !spectator.manual_pitch {
                spectator.target_pitch = pitch_for_distance(dynamic_distance);
            }
            spectator.last_jump_key = Some(event.key);
            spectator.auto_switch_at = time.elapsed_secs_f64() + 5.0;
        } else {
            // Fallback when timeline is empty: gently cycle alive heroes.
            let next_hero = game
                .0
                .heroes()
                .filter(|h| h.is_alive())
                .map(|h| h.instance)
                .find(|&id| id != spectator.last_followed)
                .or(Some(spectator.last_followed));
            if let Some(hero_id) = next_hero
                && let Some(hero) = game.0.hero_instance(hero_id)
            {
                spectator.last_followed = hero_id;
                spectator.target_focus =
                    Vec3::from_array(hero.position().to_array()) + Vec3::Y * 1.5;
                spectator.target_distance = 30.0;
                spectator.auto_switch_at = time.elapsed_secs_f64() + 6.0;
            }
        }
    }

    // Clamp free-cam focus inside playable map bounds so panning cannot drift into empty void.
    let [bound_x, bound_z] = game.0.terrain().bounds;
    let max_x = (bound_x * 0.55).max(40.0);
    let max_z = (bound_z * 0.55).max(40.0);
    spectator.target_focus.x = spectator.target_focus.x.clamp(-max_x, max_x);
    spectator.target_focus.z = spectator.target_focus.z.clamp(-max_z, max_z);
}

fn select_director_event(
    timeline: &SpectatorTimeline,
    now_time: f32,
) -> Option<(SpectatorEvent, f32)> {
    timeline
        .iter()
        .rev()
        .take(12)
        .map(|event| {
            let base = match event.kind {
                SpectatorEventKind::Kill => 10.0,
                SpectatorEventKind::Objective => 9.0,
                SpectatorEventKind::TowerFall => 8.5,
                SpectatorEventKind::Fight => 7.0,
                SpectatorEventKind::TowerAttack => 4.5,
            };
            let age = (now_time - event.time_seconds).max(0.0);
            let recency = (-age / 18.0).exp();
            (event, base * (0.35 + 0.65 * recency))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(event, score)| (event.clone(), score))
}

fn sync_playback_buffer(
    game: Res<Game>,
    time: Res<Time<Real>>,
    mut spectator: ResMut<SpectatorState>,
    mut last_capture: Local<f32>,
) {
    if !spectator.active {
        return;
    }
    let dt = time.delta_secs();
    let sim_time = game.0.time;
    if !spectator.paused && (sim_time - *last_capture).abs() >= 0.1 {
        *last_capture = sim_time;
        let snapshot = local_snapshot_from_game(&game.0);
        spectator.playback.push(snapshot);
    }
    let paused = spectator.paused;
    let speed = spectator.speed;
    spectator.playback.advance(dt, paused, speed);
    if !spectator.playback.is_empty() {
        spectator.scrub_fraction = spectator.playback.fraction();
    }
}

fn local_snapshot_from_game(sim: &crosswinds_sim::MatchState) -> crosswinds_protocol::Snapshot {
    let tick = (sim.time.max(0.0) * 60.0) as u64;
    crosswinds_protocol::Snapshot {
        match_id: crosswinds_protocol::MatchId(0),
        tick,
        simulation_rate: 1.0,
        scripted_seats: 0,
        time: sim.time,
        last_input: None,
        heroes: sim
            .heroes()
            .map(|hero| {
                let stats = hero.effective_stats();
                crosswinds_protocol::HeroFrame {
                    player: hero.instance_id().into(),
                    pick: hero.definition().id.into(),
                    team: hero.team().into(),
                    position: hero.position().to_array(),
                    facing: hero.facing().to_array(),
                    alive: hero.is_alive(),
                    priority_parcel_ready: false,
                    revealed_to_viewer: false,
                    hidden_in_bush: false,
                    vitals: Some(crosswinds_protocol::HeroVitals {
                        health: hero.health(),
                        max_health: stats.max_health,
                        mana: hero.current_mana(),
                        max_mana: stats.max_mana,
                        shield: hero.shield_amount(),
                    }),
                    stats: hero.stats(),
                    level: hero.level(),
                    xp: hero.xp(),
                    skill_points: hero.skill_points(),
                    attack_cooldown: hero.attack_cooldown(),
                    attack_pose: hero.attack_pose(0.0),
                    attack_serial: hero.attack_serial,
                    respawn_seconds: hero.respawn_time_remaining(sim.time),
                    slowed: hero.is_slowed(),
                    cc_mask: crosswinds_sim::CrowdControllable::cc_mask(hero),
                    speed_multiplier: hero.speed_multiplier(),
                    dashing: sim.is_express_dashing(hero.instance_id()),
                    camp_buffs: hero
                        .active_camp_buffs()
                        .map(|(kind, remaining)| crosswinds_protocol::CampBuffFrame {
                            kind,
                            remaining,
                        })
                        .collect(),
                    abilities: [crosswinds_protocol::AbilityFrame::default(); 4],
                    cast: None,
                }
            })
            .collect(),
        minions: Vec::new(),
        neutrals: sim
            .neutrals()
            .into_iter()
            .map(|unit| crosswinds_protocol::NeutralFrame {
                id: unit.id(),
                camp: unit.camp,
                kind: unit.kind,
                position: unit.position.to_array(),
                facing: unit.facing.to_array(),
                health: unit.health,
                max_health: unit.max_health,
                attack_pose: unit.attack_pose(0.0),
                leashing: unit.leashing,
                cc_mask: crosswinds_sim::CrowdControllable::cc_mask(unit),
                boss_telegraph: unit
                    .telegraph
                    .map(|t| (t.origin.to_array(), t.radius, t.kind as u8)),
            })
            .collect(),
        camp_timers: sim
            .camp_timers_for_team(None)
            .into_iter()
            .map(|view| crosswinds_protocol::CampTimerFrame {
                camp: view.camp,
                kind: view.kind,
                position: view.position.to_array(),
                status: view.status,
                buff: view.buff,
            })
            .collect(),
        campaign_barge: sim.campaign_barge().and_then(|barge| {
            let crosswinds_sim::Combatant::Barge { id, team } =
                crosswinds_sim::CombatBody::combatant(&barge.body)
            else {
                return None;
            };
            Some(crosswinds_protocol::CampaignBargeFrame {
                id,
                team: team.into(),
                position: crosswinds_sim::CombatBody::hurtbox(&barge.body)
                    .position
                    .to_array(),
                facing: crosswinds_sim::CombatBody::facing(&barge.body).to_array(),
                health: crosswinds_sim::CombatBody::health(&barge.body),
                max_health: barge.body.max_health,
            })
        }),
        towers: sim
            .towers()
            .iter()
            .map(|tower| crosswinds_protocol::TowerFrame {
                id: tower.id,
                health: tower.health,
                telegraph: None,
            })
            .collect(),
        pushable_walls: Vec::new(),
        dynamic_pushables: Vec::new(),
        wind_ribbons: Vec::new(),
        delivery_zones: Vec::new(),
        tempest_moorings: Vec::new(),
        pushable_latched: Vec::new(),
        pushable_cooldowns: Vec::new(),
        wind_lift_cooldowns: sim.wind_lift_cooldowns().to_vec(),
        dual_bridge_override: sim.dual_bridge_override_remaining(),
        cores: [
            crosswinds_protocol::CoreFrame {
                team: crosswinds_protocol::Team::Tide,
                health: sim.tide_core,
                protected: sim.core_is_protected(crosswinds_sim::Team::Tide),
            },
            crosswinds_protocol::CoreFrame {
                team: crosswinds_protocol::Team::Gale,
                health: sim.gale_core,
                protected: sim.core_is_protected(crosswinds_sim::Team::Gale),
            },
        ],
        arena: None,
        anchor: sim.anchor.into(),
        bridge_effective_tick: 0,
        projectiles: Vec::new(),
        zones: Vec::new(),
        shockwaves: Vec::new(),
        events: Vec::new(),
        objectives: Vec::new(),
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

pub(crate) fn apply_spectator_camera(
    game: Res<Game>,
    mut spectator: ResMut<SpectatorState>,
    time: Res<Time<Real>>,
    mut camera: Query<&mut Transform, With<CameraRig>>,
) {
    if !spectator.active {
        return;
    }
    let dt = time.delta_secs().min(0.1);
    if let SpectatorCameraMode::Follow(hero_id) = spectator.camera_mode
        && let Some(hero) = game.0.hero_instance(hero_id)
    {
        let focus_height = match spectator.follow_style {
            FollowStyle::Chase => 2.2,
            FollowStyle::Tactical => 1.5,
        };
        spectator.target_focus =
            Vec3::from_array(hero.position().to_array()) + Vec3::Y * focus_height;
        if spectator.follow_style == FollowStyle::Chase && !spectator.manual_pitch {
            let facing = hero.facing.to_array();
            spectator.target_yaw = (-facing[0]).atan2(-facing[2]);
            spectator.target_pitch = -0.24;
            spectator.target_distance = 11.5;
        }
    }

    // Exponential damping for silky LoL / Smite 2 camera feel; snap long cross-map jumps.
    if spectator.focus_point.distance(spectator.target_focus) > 65.0 {
        spectator.focus_point = spectator.target_focus;
    } else {
        let pos_alpha = 1.0 - (-9.5 * dt).exp();
        spectator.focus_point = spectator
            .focus_point
            .lerp(spectator.target_focus, pos_alpha);
    }
    let angle_alpha = 1.0 - (-12.0 * dt).exp();
    let zoom_alpha = 1.0 - (-11.0 * dt).exp();

    spectator.yaw = lerp_angle(spectator.yaw, spectator.target_yaw, angle_alpha);
    spectator.pitch = spectator.pitch + (spectator.target_pitch - spectator.pitch) * angle_alpha;
    spectator.distance =
        spectator.distance + (spectator.target_distance - spectator.distance) * zoom_alpha;

    let horiz = spectator.distance * spectator.pitch.cos();
    let offset = Vec3::new(
        spectator.yaw.sin() * horiz,
        -spectator.pitch.sin() * spectator.distance,
        spectator.yaw.cos() * horiz,
    );
    let pos = crosswinds_sim::script::clip_boom(
        game.0.terrain(),
        spectator.focus_point,
        offset,
        matches!(game.0.anchor, crosswinds_sim::AnchorState::Open { .. }),
    );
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

    #[test]
    fn follow_style_and_speed_steps_match_lol_smite_controls() {
        let mut state = SpectatorState::default();
        assert_eq!(state.follow_style, FollowStyle::Tactical);
        state.toggle_follow_style();
        assert_eq!(state.follow_style, FollowStyle::Chase);
        assert!(state.target_distance < 15.0);
        state.toggle_follow_style();
        assert_eq!(state.follow_style, FollowStyle::Tactical);
        assert!(state.target_distance > 25.0);

        state.step_speed(true);
        assert_eq!(state.speed, 2.0);
        state.step_speed(true);
        assert_eq!(state.speed, 4.0);
        state.step_speed(true);
        assert_eq!(state.speed, 4.0); // clamped
        state.step_speed(false);
        state.step_speed(false);
        assert_eq!(state.speed, 1.0);
        state.step_speed(false);
        assert_eq!(state.speed, 0.5);
        state.go_live();
        assert_eq!(state.speed, 1.0);
        assert_eq!(state.scrub_fraction, 1.0);
    }

    #[test]
    fn pitch_curve_tilts_top_down_as_camera_zooms_out() {
        let close = pitch_for_distance(MIN_DISTANCE);
        let far = pitch_for_distance(MAX_DISTANCE);
        assert!(far < close, "far zoom should look steeper downward");
        assert!(close > -0.4);
        assert!(far < -0.9);
    }

    #[test]
    fn playback_buffer_supports_pause_step_speed_scrub_and_live() {
        let make = |tick| crosswinds_protocol::Snapshot {
            match_id: crosswinds_protocol::MatchId(1),
            tick,
            simulation_rate: 1.0,
            scripted_seats: 0,
            time: tick as f32 / 60.0,
            last_input: None,
            heroes: Vec::new(),
            minions: Vec::new(),
            neutrals: Vec::new(),
            camp_timers: Vec::new(),
            campaign_barge: None,
            towers: Vec::new(),
            pushable_walls: Vec::new(),
            dynamic_pushables: Vec::new(),
            wind_ribbons: Vec::new(),
            delivery_zones: Vec::new(),
            tempest_moorings: Vec::new(),
            pushable_latched: Vec::new(),
            pushable_cooldowns: Vec::new(),
            wind_lift_cooldowns: Vec::new(),
            dual_bridge_override: 0.0,
            cores: [
                crosswinds_protocol::CoreFrame {
                    team: crosswinds_protocol::Team::Tide,
                    health: 1000.0,
                    protected: true,
                },
                crosswinds_protocol::CoreFrame {
                    team: crosswinds_protocol::Team::Gale,
                    health: 1000.0,
                    protected: true,
                },
            ],
            arena: None,
            anchor: crosswinds_protocol::AnchorFrame::Ready,
            bridge_effective_tick: 0,
            projectiles: Vec::new(),
            zones: Vec::new(),
            shockwaves: Vec::new(),
            events: Vec::new(),
            objectives: Vec::new(),
        };
        let mut buf = PlaybackBuffer::new(10);
        for tick in 1..=6 {
            buf.push(make(tick));
        }
        assert_eq!(buf.current().map(|s| s.tick), Some(6));
        assert!(buf.step(-2));
        assert_eq!(buf.current().map(|s| s.tick), Some(4));
        buf.advance(1.0 / 60.0, true, 1.0); // paused does not advance
        assert_eq!(buf.current().map(|s| s.tick), Some(4));
        buf.advance(1.0 / 60.0, false, 2.0); // 2x speed advances 2 frames
        assert_eq!(buf.current().map(|s| s.tick), Some(6));
        buf.seek_fraction(0.0);
        assert_eq!(buf.current().map(|s| s.tick), Some(1));
        buf.go_live();
        assert_eq!(buf.current().map(|s| s.tick), Some(6));
        assert_eq!(buf.fraction(), 1.0);
    }

    #[test]
    fn fog_cycling_is_locked_under_delayed_policy() {
        let mut state = SpectatorState::default();
        state.enter(SpectatePolicy::Delayed, 120);
        assert!(!state.can_cycle_fog());
        state.cycle_fog();
        assert_eq!(state.fog_view, FogView::Both);
        state.enter(SpectatePolicy::Live, 0);
        assert!(state.can_cycle_fog());
        state.cycle_fog();
        assert_eq!(state.fog_view, FogView::Tide);
    }

    #[test]
    fn director_prefers_high_interest_recent_events_over_tower_pokes() {
        let mut timeline = SpectatorTimeline::new(16);
        timeline.push(SpectatorEvent {
            key: SpectatorEventKey {
                tick: 600,
                ordinal: 0,
            },
            time_seconds: 10.0,
            kind: SpectatorEventKind::Kill,
            label: "Elimination".into(),
            location: "Center".into(),
            position: [1.0, 0.0, 2.0],
            team: Some(Team::Tide),
        });
        timeline.push(SpectatorEvent {
            key: SpectatorEventKey {
                tick: 660,
                ordinal: 0,
            },
            time_seconds: 11.0,
            kind: SpectatorEventKind::TowerAttack,
            label: "Tower under attack".into(),
            location: "Docks".into(),
            position: [20.0, 0.0, 30.0],
            team: Some(Team::Gale),
        });
        let (picked, score) = select_director_event(&timeline, 12.0).unwrap();
        assert_eq!(picked.kind, SpectatorEventKind::Kill);
        assert!(score > 8.0);
    }
}
