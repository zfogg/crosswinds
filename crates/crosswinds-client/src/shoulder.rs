use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::{
    input::mouse::AccumulatedMouseMotion,
    prelude::*,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};
use crosswinds_sim::{Combatant, SimEvent, Terrain};

use crate::{CameraRig, Game, settings::ClientSettings};

pub(crate) const CAMERA_FOCUS_HEIGHT: f32 = 0.78;
const YAW_SPEED: f32 = 9.0;
const PITCH_SPEED: f32 = 6.0;
const MIN_PITCH: f32 = -1.15;
const MAX_PITCH: f32 = 0.9;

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
) {
    if look.orbiting() || !settings.values().camera_shake || shake.strength == 0.0 {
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
        let offset = camera.rotation
            * Vec3::new((age * 113.0).sin(), (age * 157.0).sin() * 0.46, 0.0)
            * decay;
        let to = camera.translation + offset;
        if Terrain::gale_reach()
            .sphere_cast_in_match(
                camera.translation.to_array(),
                to.to_array(),
                0.11,
                game.0.shortcut_active(),
            )
            .is_none()
        {
            camera.translation = to;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Resource, serde::Deserialize, serde::Serialize)]
pub(crate) struct ShoulderLook {
    view: LookAngles,
    orbit: Option<LookAngles>,
    pub(crate) captured: bool,
    pub(crate) hud_cursor: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
struct LookAngles {
    yaw: f32,
    pitch: f32,
    yaw_remaining: f32,
    pitch_target: f32,
}

impl LookAngles {
    fn new(yaw: f32, pitch: f32) -> Self {
        Self {
            yaw,
            pitch,
            yaw_remaining: 0.0,
            pitch_target: pitch,
        }
    }

    fn toward(&mut self, yaw: f32, pitch: f32) {
        self.yaw_remaining = (yaw - self.yaw + PI).rem_euclid(TAU) - PI;
        self.pitch_target = pitch.clamp(MIN_PITCH, MAX_PITCH);
    }

    fn mouse(&mut self, delta: Vec2) {
        self.yaw_remaining = (self.yaw_remaining - delta.x).clamp(-TAU, TAU);
        self.pitch_target = (self.pitch_target - delta.y).clamp(MIN_PITCH, MAX_PITCH);
    }

    fn advance(&mut self, seconds: f32) {
        let seconds = seconds.min(0.1);
        let turn = self
            .yaw_remaining
            .clamp(-YAW_SPEED * seconds, YAW_SPEED * seconds);
        self.yaw = (self.yaw + turn).rem_euclid(TAU);
        self.yaw_remaining -= turn;
        self.pitch +=
            (self.pitch_target - self.pitch).clamp(-PITCH_SPEED * seconds, PITCH_SPEED * seconds);
    }

    fn settled(self) -> bool {
        self.yaw_remaining.abs() < 0.0001 && (self.pitch_target - self.pitch).abs() < 0.0001
    }

    fn rotation(self) -> Quat {
        Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(self.pitch)
    }
}

impl Default for ShoulderLook {
    fn default() -> Self {
        Self {
            view: LookAngles::new(-FRAC_PI_2, -0.16),
            orbit: None,
            captured: false,
            hud_cursor: false,
        }
    }
}

impl ShoulderLook {
    pub(crate) fn is_finite(&self) -> bool {
        let valid = |angles: LookAngles| {
            [
                angles.yaw,
                angles.pitch,
                angles.yaw_remaining,
                angles.pitch_target,
            ]
            .into_iter()
            .all(f32::is_finite)
        };
        valid(self.view) && self.orbit.is_none_or(valid)
    }

    pub(crate) fn face_script_direction(&mut self, direction: Vec3) {
        self.view.toward(
            (-direction.x).atan2(-direction.z),
            direction.y.atan2(direction.with_y(0.0).length()),
        );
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
        Quat::from_rotation_y(self.view.yaw)
    }

    pub(crate) fn camera(&self, hero: Vec3, shortcut_active: bool) -> Transform {
        if let Some(orbit) = self.orbit {
            let focus = hero + Vec3::Y * CAMERA_FOCUS_HEIGHT;
            let rotation = orbit.rotation();
            let position = clip_boom(focus, rotation * Vec3::Z * 4.6, shortcut_active);
            // The radial boom always points at the subject, even when terrain shortens it.
            Transform::from_translation(position).with_rotation(rotation)
        } else {
            self.aim_camera(hero, shortcut_active)
        }
    }

    pub(crate) fn aim_camera(&self, hero: Vec3, shortcut_active: bool) -> Transform {
        let rotation = self.view.rotation();
        let focus = hero + Vec3::Y * CAMERA_FOCUS_HEIGHT;
        let boom = self.heading() * Vec3::X * 0.88 + rotation * Vec3::Z * 4.6;
        Transform::from_translation(clip_boom(focus, boom, shortcut_active)).with_rotation(rotation)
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

fn clip_boom(focus: Vec3, boom: Vec3, shortcut_active: bool) -> Vec3 {
    let desired = focus + boom;
    let clearance = Terrain::gale_reach()
        .sphere_cast_in_match(focus.to_array(), desired.to_array(), 0.25, shortcut_active)
        .map_or(1.0, |hit| (hit - 0.01).max(0.0));
    focus + boom * clearance
}

pub(crate) fn capture_cursor(
    mut window: Query<(&mut Window, &mut CursorOptions), With<PrimaryWindow>>,
    mut look: ResMut<ShoulderLook>,
    script: Option<Res<crate::script::ScriptInput>>,
) {
    if let Ok((mut window, mut cursor)) = window.single_mut() {
        let virtual_input = script.is_some_and(|script| script.active);
        look.captured = window.focused || virtual_input;
        let physical_capture = window.focused && !virtual_input;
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
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    settings: Res<ClientSettings>,
    time: Res<Time<Real>>,
    mut window: Query<(&mut Window, &mut CursorOptions), With<PrimaryWindow>>,
    mut look: ResMut<ShoulderLook>,
    script: Option<Res<crate::script::ScriptInput>>,
    device: Option<Res<crate::script::ScriptDevice>>,
) {
    let (keys, motion, seconds) = device.as_deref().filter(|device| device.fixed).map_or(
        (&*keys, motion.delta, time.delta_secs()),
        |device| {
            (
                &device.keys,
                device.motion,
                crosswinds_sim::MATCH_TICK_SECONDS,
            )
        },
    );
    let Ok((mut window, mut cursor)) = window.single_mut() else {
        return;
    };
    let was_captured = look.captured;
    let virtual_input = script.is_some_and(|script| script.active);
    let accepts_input = window.focused || virtual_input;
    look.hud_cursor = accepts_input && keys.pressed(KeyCode::Tab);
    look.captured = accepts_input && !look.hud_cursor && !keys.just_pressed(KeyCode::Escape);
    let physical_capture = window.focused && look.captured && !virtual_input;
    if physical_capture && (cursor.visible || window.physical_cursor_position().is_none()) {
        center_cursor(&mut window);
    }
    set_cursor_capture(&mut cursor, physical_capture);

    if look.captured {
        let (sensitivity, invert_y) = settings.mouse_look();
        let scale = 0.0025 * sensitivity;
        let vertical = if invert_y { -1.0 } else { 1.0 };
        let delta = if was_captured {
            motion * Vec2::new(scale, scale * vertical)
        } else {
            Vec2::ZERO
        };
        let orbit = keys.pressed(KeyCode::AltLeft) && keys.pressed(KeyCode::ShiftLeft);
        look.turn(delta, orbit, seconds);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(forward.dot(look.camera(hero, false).translation - focus) < 0.0);
        for _ in 0..30 {
            look.turn(Vec2::ZERO, true, 1.0 / 60.0);
        }
        let front = look.camera(hero, false);
        assert!(forward.dot(front.translation - focus) > 1.0);
        assert!(front.forward().dot((focus - front.translation).normalize()) > 0.999);
        assert_eq!(look.heading(), heading);
        look.turn(Vec2::ZERO, false, 1.0 / 60.0);
        assert!(look.orbiting());
        assert!(front.forward().dot(*look.camera(hero, false).forward()) > 0.98);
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
                    let camera = look.camera(hero, false);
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
