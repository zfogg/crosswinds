use bevy::{
    input::mouse::AccumulatedMouseMotion,
    prelude::*,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};
use crosswinds_sim::{Combatant, SimEvent, Terrain};

use crate::{CameraRig, Game, settings::ClientSettings};

pub(crate) const CAMERA_FOCUS_HEIGHT: f32 = 0.78;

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
    mut camera: Query<&mut Transform, With<CameraRig>>,
) {
    if !settings.values().camera_shake || shake.strength == 0.0 {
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

#[derive(Resource)]
pub(crate) struct ShoulderLook {
    yaw: f32,
    pitch: f32,
    pub(crate) captured: bool,
    pub(crate) hud_cursor: bool,
}

impl Default for ShoulderLook {
    fn default() -> Self {
        Self {
            yaw: -std::f32::consts::FRAC_PI_2,
            pitch: -0.16,
            captured: false,
            hud_cursor: false,
        }
    }
}

impl ShoulderLook {
    pub(crate) fn face_script_direction(&mut self, direction: Vec3) {
        self.yaw = (-direction.x).atan2(-direction.z);
        self.pitch = direction
            .y
            .atan2(direction.with_y(0.0).length())
            .clamp(-1.15, 0.9);
    }

    pub(crate) fn for_spawn(facing: [f32; 3]) -> Self {
        Self {
            yaw: (-facing[0]).atan2(-facing[2]),
            ..Self::default()
        }
    }

    pub(crate) fn heading(&self) -> Quat {
        Quat::from_rotation_y(self.yaw)
    }

    pub(crate) fn camera(&self, hero: Vec3, shortcut_active: bool) -> Transform {
        let heading = self.heading();
        let rotation = heading * Quat::from_rotation_x(self.pitch);
        let focus = hero + Vec3::Y * CAMERA_FOCUS_HEIGHT;
        let boom = heading * Vec3::X * 0.88 + rotation * Vec3::Z * 4.6;
        let desired = focus + boom;
        let clearance = Terrain::gale_reach()
            .sphere_cast_in_match(focus.to_array(), desired.to_array(), 0.25, shortcut_active)
            .map_or(1.0, |hit| (hit - 0.01).max(0.0));
        Transform::from_translation(focus + boom * clearance).with_rotation(rotation)
    }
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
    mut window: Query<(&mut Window, &mut CursorOptions), With<PrimaryWindow>>,
    mut look: ResMut<ShoulderLook>,
    script: Option<Res<crate::script::ScriptInput>>,
) {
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

    if was_captured && look.captured {
        let (sensitivity, invert_y) = settings.mouse_look();
        let scale = 0.0025 * sensitivity;
        let vertical = if invert_y { -1.0 } else { 1.0 };
        look.yaw = (look.yaw - motion.delta.x * scale).rem_euclid(std::f32::consts::TAU);
        look.pitch = (look.pitch - motion.delta.y * scale * vertical).clamp(-1.15, 0.9);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
