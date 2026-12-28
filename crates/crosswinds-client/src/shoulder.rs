pub(crate) use crosswinds_sim::script::CAMERA_FOCUS_HEIGHT;
use crosswinds_sim::script::{LookAngles, camera_distance, clip_boom, scroll_zoom};
use std::f32::consts::FRAC_PI_2;

use bevy::{
    input::mouse::{AccumulatedMouseMotion, MouseScrollUnit, MouseWheel},
    prelude::*,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};
use crosswinds_sim::{Combatant, MatchOutcome, SimEvent, Terrain};

use crate::{
    CameraRig, Game,
    hud_input::{CursorMode, MatchModal},
    settings::ClientSettings,
};

const SCROLL_PIXELS_PER_LINE: f32 = 40.0;

#[derive(Default, Resource)]
pub(crate) struct CameraShake {
    at: f32,
    strength: f32,
}

pub(crate) fn clear_shake(mut shake: ResMut<CameraShake>) {
    *shake = CameraShake::default();
}

pub(crate) fn record_shake(
    game: Res<Game>,
    settings: Res<ClientSettings>,
    mut shake: ResMut<CameraShake>,
) {
    if !settings.values().camera_shake {
        return;
    }
    let hero = game.0.hero.team;
    let mut strength = 0.0_f32;
    for event in &game.0.events {
        if let SimEvent::Damage(hit) = event {
            if matches!(hit.target, Combatant::Hero { team, .. } if team == hero) {
                strength = strength.max(0.024 + hit.amount.min(100.0) * 0.00065);
            } else if matches!(hit.source, Combatant::Hero { team, .. } if team == hero) {
                strength = strength.max(0.012 + hit.amount.min(100.0) * 0.00031);
            }
        }
    }
    if strength > 0.0 {
        *shake = CameraShake {
            at: game.0.time,
            strength,
        };
    }
}

pub(crate) fn apply_shake(
    game: Res<Game>,
    settings: Res<ClientSettings>,
    fixed: Res<Time<Fixed>>,
    shake: Res<CameraShake>,
    look: Res<ShoulderLook>,
    mut camera: Query<&mut Transform, With<CameraRig>>,
    seats: Option<Res<crate::script::ScriptSeats>>,
    spectator: Option<Res<crate::spectator::SpectatorState>>,
) {
    if spectator.is_some_and(|s| s.active)
        || look.cursor_mode.is_hud()
        || look.orbiting()
        || !settings.values().camera_shake
        || shake.strength == 0.0
    {
        return;
    }
    if seats
        .as_ref()
        .is_some_and(|seats| seats.viewed(&game.0).instance != game.0.hero.instance)
    {
        return;
    }
    let drawn_at = game.0.time
        - fixed
            .timestep()
            .saturating_sub(fixed.overstep())
            .as_secs_f32();
    let age = drawn_at - shake.at;
    if !(0.0..0.20).contains(&age) {
        return;
    }
    if let Ok(mut camera) = camera.single_mut() {
        let decay = (1.0 - age / 0.20).powi(2) * shake.strength;
        // Roll around the reticle so the shake cannot displace the aiming ray.
        camera.rotate_local_z((age * 113.0).sin() * decay);
    }
}

#[derive(Clone, Debug, PartialEq, Resource, serde::Deserialize, serde::Serialize)]
pub(crate) struct ShoulderLook {
    view: LookAngles,
    orbit: Option<LookAngles>,
    #[serde(default)]
    zoom: f32,
    pub(crate) captured: bool,
    #[serde(default)]
    pub(crate) cursor_mode: CursorMode,
}

impl Default for ShoulderLook {
    fn default() -> Self {
        Self {
            view: LookAngles::new(-FRAC_PI_2, -0.16),
            orbit: None,
            zoom: 0.0,
            captured: false,
            cursor_mode: CursorMode::Menu,
        }
    }
}

impl ShoulderLook {
    pub(crate) fn is_finite(&self) -> bool {
        self.view.is_finite()
            && self.orbit.is_none_or(LookAngles::is_finite)
            && (0.0..=1.0).contains(&self.zoom)
    }

    pub(crate) fn set_script_view(&mut self, view: LookAngles, zoom: f32) {
        self.view = view;
        self.zoom = zoom;
        self.orbit = None;
    }

    fn scroll(&mut self, lines: f32) {
        self.zoom = scroll_zoom(self.zoom, lines);
    }

    pub(crate) fn face_script_direction(&mut self, direction: Vec3) {
        self.view.face(direction);
    }

    #[cfg(test)]
    pub(crate) fn set_test_orbit(&mut self, active: bool) {
        self.orbit = active.then_some(self.view);
    }

    pub(crate) fn orbiting(&self) -> bool {
        self.orbit.is_some()
    }

    pub(crate) fn for_spawn(facing: [f32; 3]) -> Self {
        Self {
            view: LookAngles::new((-facing[0]).atan2(-facing[2]), -0.16),
            ..Self::default()
        }
    }

    pub(crate) fn reset_view(&mut self, facing: [f32; 3]) {
        self.view = Self::for_spawn(facing).view;
        self.orbit = None;
    }

    pub(crate) fn settle_script_turn(&mut self, seconds: f32) {
        self.turn(Vec2::ZERO, false, seconds);
    }

    pub(crate) fn heading(&self) -> Quat {
        self.view.heading()
    }

    pub(crate) fn camera(&self, map: &Terrain, hero: Vec3, shortcut_active: bool) -> Transform {
        if let Some(orbit) = self.orbit {
            let focus = hero + Vec3::Y * CAMERA_FOCUS_HEIGHT;
            let rotation = orbit.rotation();
            let boom = rotation * Vec3::Z * (camera_distance(self.zoom));
            let position = clip_boom(map, focus, boom, shortcut_active);
            // The radial boom always points at the subject, even when terrain shortens it.
            Transform::from_translation(position).with_rotation(rotation)
        } else {
            self.aim_camera(map, hero, shortcut_active)
        }
    }

    pub(crate) fn aim_camera(&self, map: &Terrain, hero: Vec3, shortcut_active: bool) -> Transform {
        let pose = self.view.aim_pose(map, hero, shortcut_active, self.zoom);
        Transform::from_translation(pose.translation).with_rotation(pose.rotation)
    }

    fn turn(&mut self, mouse: Vec2, orbit_pressed: bool, elapsed: f32) {
        if orbit_pressed {
            if self.orbit.is_none() {
                self.view = LookAngles::new(self.view.yaw, self.view.pitch);
            }
            let orbit = self
                .orbit
                .get_or_insert_with(|| LookAngles::new(self.view.yaw, self.view.pitch));
            orbit.mouse(mouse);
            orbit.advance(elapsed);
            return;
        }
        self.view.mouse(mouse);
        self.view.advance(elapsed);
        if let Some(orbit) = &mut self.orbit {
            orbit.toward(self.view.yaw, self.view.pitch);
            orbit.advance(elapsed);
            if orbit.settled() {
                self.orbit = None;
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn step_script_turn(&mut self, seconds: f32) {
        self.settle_script_turn(seconds);
    }
}

pub(crate) fn capture_cursor(
    mut window: Query<(&mut Window, &mut CursorOptions), With<PrimaryWindow>>,
    mut look: ResMut<ShoulderLook>,
    script: Option<Res<crate::script::ScriptInput>>,
    console: Option<Res<crate::script::console::Interactive>>,
) {
    if let Ok((mut window, mut cursor)) = window.single_mut() {
        let virtual_input = script.is_some_and(|script| script.is_dispatching());
        look.captured = window.focused || virtual_input;
        look.cursor_mode = if look.captured {
            CursorMode::Aim
        } else {
            CursorMode::Menu
        };
        let physical_capture =
            window.focused && !virtual_input && !console.is_some_and(|console| console.open);
        if physical_capture {
            center_cursor(&mut window);
        }
        set_cursor_capture(&mut cursor, physical_capture);
    }
}

fn center_cursor(window: &mut Window) {
    let size = window.resolution.physical_size();
    window.set_physical_cursor_position(Some(size.as_dvec2() * 0.5));
}

pub(crate) fn set_cursor_capture(cursor: &mut CursorOptions, captured: bool) {
    let grab = if captured {
        if cfg!(windows) {
            CursorGrabMode::Confined
        } else {
            CursorGrabMode::Locked
        }
    } else {
        CursorGrabMode::None
    };
    if cursor.grab_mode != grab || cursor.visible == captured {
        cursor.grab_mode = grab;
        cursor.visible = !captured;
    }
}

pub(crate) fn update_look(
    (keys, motion): (Res<ButtonInput<KeyCode>>, Res<AccumulatedMouseMotion>),
    mut wheel: MessageReader<MouseWheel>,
    settings: Res<ClientSettings>,
    time: Res<Time<Real>>,
    mut window: Query<(&mut Window, &mut CursorOptions), With<PrimaryWindow>>,
    mut look: ResMut<ShoulderLook>,
    game: Res<Game>,
    modals: Query<(), With<MatchModal>>,
    (script, device, signals): (
        Option<Res<crate::script::ScriptInput>>,
        Option<Res<crate::script::ScriptDevice>>,
        Option<Res<crate::team_hud::TeamSignals>>,
    ),
    seats: Option<Res<crate::script::ScriptSeats>>,
    console: Option<Res<crate::script::console::Interactive>>,
) {
    let scroll = wheel
        .read()
        .map(|event| match event.unit {
            MouseScrollUnit::Line => event.y,
            MouseScrollUnit::Pixel => event.y / SCROLL_PIXELS_PER_LINE,
        })
        .sum();
    let (keys, motion, seconds, scroll) = device.as_deref().filter(|device| device.fixed).map_or(
        (&*keys, motion.delta, time.delta_secs(), scroll),
        |device| {
            (
                &device.keys,
                device.motion,
                crosswinds_sim::MATCH_TICK_SECONDS,
                device.scroll,
            )
        },
    );
    let Ok((mut window, mut cursor)) = window.single_mut() else {
        return;
    };
    let was_captured = look.captured;
    let virtual_input = script.is_some_and(|script| script.is_dispatching())
        || device.as_deref().is_some_and(|device| device.fixed);
    let hero = seats
        .as_ref()
        .map_or(&game.0.hero, |seats| seats.controlled(&game.0));
    look.cursor_mode = CursorMode::playing(
        keys,
        window.focused || virtual_input,
        hero.health > 0.0 && game.0.outcome == MatchOutcome::InProgress,
        !modals.is_empty(),
    );
    look.captured = look.cursor_mode == CursorMode::Aim;
    let physical_capture = window.focused
        && look.captured
        && !virtual_input
        && !console.is_some_and(|console| console.open);
    if physical_capture && (cursor.visible || window.physical_cursor_position().is_none()) {
        center_cursor(&mut window);
    }
    set_cursor_capture(&mut cursor, physical_capture);

    if look.captured {
        look.scroll(scroll);
        let (sensitivity, invert_y) = settings.mouse_look();
        let scale = 0.0025 * sensitivity;
        let vertical = if invert_y { -1.0 } else { 1.0 };
        let wheel_drag = signals
            .as_deref()
            .is_some_and(crate::team_hud::TeamSignals::wheel_open)
            || keys.pressed(KeyCode::KeyG);
        let delta = if was_captured && !wheel_drag {
            motion * Vec2::new(scale, scale * vertical)
        } else {
            Vec2::ZERO
        };
        let orbit = keys.pressed(KeyCode::ShiftLeft) && keys.pressed(KeyCode::ControlLeft);
        look.turn(delta, orbit, seconds);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosswinds_sim::Terrain;
    use crosswinds_sim::script::{YAW_SPEED, shoulder_offset};
    use std::f32::consts::PI;

    #[test]
    fn recorded_looks_without_zoom_load_at_the_widest_view() {
        let look = ShoulderLook::default();
        let new_record = ron::to_string(&look).unwrap();
        let old_record = new_record.replace("zoom:0.0,", "");
        assert_ne!(old_record, new_record);
        assert_eq!(ron::from_str::<ShoulderLook>(&old_record).unwrap(), look);
    }

    #[test]
    fn shoulder_zoom_preserves_framing_and_clamps_its_distance() {
        let hero = Terrain::gale_reach().hero_spawn(crosswinds_sim::Team::Tide);
        let focus = hero + Vec3::Y * CAMERA_FOCUS_HEIGHT;
        let mut look = ShoulderLook::for_spawn([1.0, 0.0, 0.0]);
        let wide = look.camera(Terrain::gale_reach(), hero, false);
        assert!(
            (wide.translation.distance(focus) - camera_distance(0.0).hypot(shoulder_offset(0.0)))
                .abs()
                < 0.001
        );
        look.scroll(-100.0);
        assert_eq!(look.camera(Terrain::gale_reach(), hero, false), wide);
        look.scroll(3.0);
        let middle = look.camera(Terrain::gale_reach(), hero, false);
        look.scroll(100.0);
        let close = look.camera(Terrain::gale_reach(), hero, false);
        assert_eq!(wide.rotation, close.rotation);
        assert!(middle.translation.distance(focus) > close.translation.distance(focus));
        let depth = |camera: Transform| camera.forward().dot(focus - camera.translation);
        assert!((depth(wide) / depth(close) - 2.5).abs() < 0.001);
        let side = look.heading() * Vec3::X;
        assert!(((close.translation - focus).dot(side) - shoulder_offset(1.0)).abs() < 0.001);
        look.scroll(100.0);
        assert_eq!(look.camera(Terrain::gale_reach(), hero, false), close);
        look.scroll(-100.0);
        assert_eq!(look.camera(Terrain::gale_reach(), hero, false), wide);
    }

    #[test]
    fn zoom_while_orbiting_carries_back_to_the_shoulder_view() {
        let hero = Terrain::gale_reach().hero_spawn(crosswinds_sim::Team::Tide);
        let focus = hero + Vec3::Y * CAMERA_FOCUS_HEIGHT;
        let mut look = ShoulderLook::for_spawn([1.0, 0.0, 0.0]);
        let heading = look.heading();
        look.turn(Vec2::new(PI, 0.0), true, 0.1);
        look.scroll(6.0);
        for _ in 0..30 {
            look.turn(Vec2::ZERO, true, 1.0 / 60.0);
        }
        let camera = look.camera(Terrain::gale_reach(), hero, false);
        assert!((camera.translation.distance(focus) - camera_distance(1.0)).abs() < 0.001);
        assert!(
            camera
                .forward()
                .dot((focus - camera.translation).normalize())
                > 0.999
        );
        assert_eq!(look.heading(), heading);
        for _ in 0..30 {
            look.turn(Vec2::ZERO, false, 1.0 / 60.0);
        }
        assert!(!look.orbiting());
        assert!((look.heading() * Vec3::NEG_Z).dot(heading * Vec3::NEG_Z) > 0.999);
        let camera = look.camera(Terrain::gale_reach(), hero, false);
        assert!(
            (camera.forward().dot(focus - camera.translation) - camera_distance(1.0)).abs() < 0.001
        );
    }

    #[test]
    fn quick_mouse_moves_and_scripted_headings_take_time_to_turn() {
        for mouse in [false, true] {
            let mut look = ShoulderLook::for_spawn([0.0, 0.0, -1.0]);
            let original = look.heading() * Vec3::NEG_Z;
            let elapsed = 1.0 / 60.0;
            if mouse {
                look.turn(Vec2::new(PI, 0.0), false, elapsed);
            } else {
                look.face_script_direction(-original);
                look.turn(Vec2::ZERO, false, elapsed);
            }
            let turned = original.angle_between(look.heading() * Vec3::NEG_Z);
            assert!(turned > 0.1 && turned <= YAW_SPEED * elapsed + 0.001);
            for _ in 0..30 {
                look.turn(Vec2::ZERO, false, elapsed);
            }
            assert!(original.dot(look.heading() * Vec3::NEG_Z) < -0.999);
        }
    }

    #[test]
    fn orbit_reaches_the_front_while_the_hero_keeps_facing_forward() {
        let map = Terrain::gale_reach();
        let hero = map.hero_spawn(crosswinds_sim::Team::Tide);
        let mut look = ShoulderLook::for_spawn([1.0, 0.0, 0.0]);
        let focus = hero + Vec3::Y * CAMERA_FOCUS_HEIGHT;
        let heading = look.heading();
        let forward = heading * Vec3::NEG_Z;
        look.turn(Vec2::new(PI, 0.0), true, 1.0 / 60.0);
        assert!(
            forward.dot(look.camera(Terrain::gale_reach(), hero, false).translation - focus) < 0.0
        );
        for _ in 0..30 {
            look.turn(Vec2::ZERO, true, 1.0 / 60.0);
        }
        let front = look.camera(Terrain::gale_reach(), hero, false);
        assert!(forward.dot(front.translation - focus) > 1.0);
        assert!(front.forward().dot((focus - front.translation).normalize()) > 0.999);
        assert_eq!(look.heading(), heading);
        look.turn(Vec2::ZERO, false, 1.0 / 60.0);
        assert!(look.orbiting());
        assert!(
            front
                .forward()
                .dot(*look.camera(Terrain::gale_reach(), hero, false).forward())
                > 0.98
        );
        for _ in 0..30 {
            look.turn(Vec2::ZERO, false, 1.0 / 60.0);
        }
        assert!(!look.orbiting());
    }

    #[test]
    fn shoulder_boom_stays_clear_on_both_aqueduct_ramps() {
        let map = Terrain::gale_reach();
        for mirror in [-1.0, 1.0] {
            let start = Vec3::new(-78.740 * mirror, 6.0, -157.654 * mirror);
            let end = Vec3::new(-92.261 * mirror, 5.0, -160.746 * mirror);
            for facing in [end - start, start - end] {
                let look = ShoulderLook::for_spawn(facing.to_array());
                for progress in [0.2, 0.5, 0.8] {
                    let hero = start.lerp(end, progress) + Vec3::Y;
                    let pivot = hero + Vec3::Y * CAMERA_FOCUS_HEIGHT;
                    let camera = look.camera(Terrain::gale_reach(), hero, false);
                    assert!(pivot.distance(camera.translation) > 4.5);
                    assert!(
                        map.sphere_cast(pivot.to_array(), camera.translation.to_array(), 0.22)
                            .is_none()
                    );
                }
            }
        }
    }
}
