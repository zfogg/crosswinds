use bevy::{
    input::mouse::AccumulatedMouseMotion,
    prelude::*,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};
use crosswinds_sim::Terrain;

use crate::settings::ClientSettings;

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
        let focus = hero + Vec3::Y * 0.78;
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
) {
    if let Ok((mut window, mut cursor)) = window.single_mut() {
        look.captured = window.focused;
        if look.captured {
            center_cursor(&mut window);
        }
        set_cursor_capture(&mut cursor, look.captured);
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
) {
    let Ok((mut window, mut cursor)) = window.single_mut() else {
        return;
    };
    let was_captured = look.captured;
    look.hud_cursor = window.focused && keys.pressed(KeyCode::Tab);
    look.captured = window.focused && !look.hud_cursor && !keys.just_pressed(KeyCode::Escape);
    if look.captured && (!was_captured || window.physical_cursor_position().is_none()) {
        center_cursor(&mut window);
    }
    set_cursor_capture(&mut cursor, look.captured);

    if was_captured && look.captured {
        let (sensitivity, invert_y) = settings.mouse_look();
        let scale = 0.0025 * sensitivity;
        let vertical = if invert_y { -1.0 } else { 1.0 };
        look.yaw = (look.yaw - motion.delta.x * scale).rem_euclid(std::f32::consts::TAU);
        look.pitch = (look.pitch - motion.delta.y * scale * vertical).clamp(-1.15, 0.9);
    }
}
