//! Resting model dimensions shared by the renderer and projectile hit shapes.

use glam::Vec3;

use crate::MinionKind;

pub const SCALE: f32 = 1.5;
pub const EYE_CENTER: Vec3 = Vec3::new(0.0, 0.04, -0.29);
pub const EYE_EDGE: f32 = 0.17;
pub const MAGE_ORB_CENTER: Vec3 = Vec3::new(0.0, 0.55, 0.0);
pub const MAGE_ORB_RADIUS: f32 = 0.20;
pub const SHIELD_RADIUS: f32 = 0.25;
pub const SHIELD_DEPTH: f32 = 0.095;
pub const SHIELD_SCALE: Vec3 = Vec3::new(0.34, 1.0, 1.08);
pub const SHIELD_YAW: f32 = 0.49;

pub fn hull_size(kind: MinionKind) -> Vec3 {
    match kind {
        MinionKind::Warrior => Vec3::new(0.585, 0.47, 0.63),
        MinionKind::Mage => Vec3::new(0.46, 0.59, 0.48),
        MinionKind::Archer => Vec3::new(0.44, 0.36, 0.70),
    }
}

pub fn shield_center(side: f32) -> Vec3 {
    Vec3::new(side * 0.20, 0.035, -0.11)
}

pub fn archer_fin_center(side: f32) -> Vec3 {
    Vec3::new(side * 0.16, 0.04, 0.15)
}

pub const ARCHER_FIN_SIZE: Vec3 = Vec3::new(0.14, 0.10, 0.43);
pub const ARCHER_FIN_YAW: f32 = 0.32;
