use std::f32::consts::{PI, TAU};

use crate::Terrain;
use glam::{Quat, Vec2, Vec3};

pub struct AimPose {
    pub translation: Vec3,
    pub rotation: Quat,
}

impl AimPose {
    pub fn forward(&self) -> Vec3 {
        self.rotation * Vec3::NEG_Z
    }
}

pub const CAMERA_FOCUS_HEIGHT: f32 = 0.78;
pub const YAW_SPEED: f32 = 9.0;
const PITCH_SPEED: f32 = 6.0;
const MIN_PITCH: f32 = -1.15;
const MAX_PITCH: f32 = 0.9;

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct LookAngles {
    pub yaw: f32,
    pub pitch: f32,
    yaw_remaining: f32,
    pitch_target: f32,
}

impl LookAngles {
    pub fn new(yaw: f32, pitch: f32) -> Self {
        Self {
            yaw,
            pitch,
            yaw_remaining: 0.0,
            pitch_target: pitch,
        }
    }

    pub fn toward(&mut self, yaw: f32, pitch: f32) {
        self.yaw_remaining = (yaw - self.yaw + PI).rem_euclid(TAU) - PI;
        self.pitch_target = pitch.clamp(MIN_PITCH, MAX_PITCH);
    }

    pub fn mouse(&mut self, delta: Vec2) {
        self.yaw_remaining = (self.yaw_remaining - delta.x).clamp(-TAU, TAU);
        self.pitch_target = (self.pitch_target - delta.y).clamp(MIN_PITCH, MAX_PITCH);
    }

    pub fn advance(&mut self, seconds: f32) {
        let seconds = seconds.min(0.1);
        let turn = self
            .yaw_remaining
            .clamp(-YAW_SPEED * seconds, YAW_SPEED * seconds);
        self.yaw = (self.yaw + turn).rem_euclid(TAU);
        self.yaw_remaining -= turn;
        self.pitch +=
            (self.pitch_target - self.pitch).clamp(-PITCH_SPEED * seconds, PITCH_SPEED * seconds);
    }

    pub fn is_finite(self) -> bool {
        [self.yaw, self.pitch, self.yaw_remaining, self.pitch_target]
            .into_iter()
            .all(f32::is_finite)
    }

    pub fn face(&mut self, direction: Vec3) {
        self.toward(
            (-direction.x).atan2(-direction.z),
            direction.y.atan2(direction.with_y(0.0).length()),
        );
    }

    pub fn heading(self) -> Quat {
        Quat::from_rotation_y(self.yaw)
    }

    pub fn aim_pose(self, map: &Terrain, hero: Vec3, bridge: bool, zoom: f32) -> AimPose {
        let rotation = self.rotation();
        let focus = hero + Vec3::Y * CAMERA_FOCUS_HEIGHT;
        let offset = shoulder_offset(zoom);
        let boom = self.heading() * Vec3::X * offset + rotation * Vec3::Z * camera_distance(zoom);
        AimPose {
            translation: clip_boom(map, focus, boom, bridge),
            rotation,
        }
    }

    pub fn settled(self) -> bool {
        self.yaw_remaining.abs() < 0.0001 && (self.pitch_target - self.pitch).abs() < 0.0001
    }

    pub fn rotation(self) -> Quat {
        Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(self.pitch)
    }
}

pub fn shoulder_offset(zoom: f32) -> f32 {
    0.88 - (0.88 - 0.68) * zoom
}

pub fn camera_distance(zoom: f32) -> f32 {
    4.6 * 2.5_f32.powf(-zoom)
}

pub fn scroll_zoom(zoom: f32, lines: f32) -> f32 {
    if lines.is_finite() {
        (zoom + lines / 6.0).clamp(0.0, 1.0)
    } else {
        zoom
    }
}

pub fn clip_boom(map: &Terrain, focus: Vec3, boom: Vec3, shortcut_active: bool) -> Vec3 {
    let desired = focus + boom;
    let clearance = map
        .sphere_cast_in_match(focus.to_array(), desired.to_array(), 0.25, shortcut_active)
        .map_or(1.0, |hit| (hit - 0.01).max(0.0));
    focus + boom * clearance
}
