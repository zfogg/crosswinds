//! Client terrain rendering, foliage animation, Storm Bridges, movable cover, and walls.

pub(crate) mod bridge;
pub(crate) mod core_foliage;
pub(crate) mod movable;
pub(crate) mod walls;

pub(crate) use bridge::{StormBridge, WARNING_SECONDS};
pub(crate) use movable::{MovableTerrain, WallModel};
pub(crate) use walls::{ArenaCoverModel, TerrainWalls};

use bevy::prelude::*;
use crosswinds_sim::Terrain;

pub(crate) struct TerrainPlugin;

impl Plugin for TerrainPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((StormBridge, MovableTerrain, TerrainWalls))
            .add_systems(Update, core_foliage::animate);
    }
}

pub(crate) fn build_campaign(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    map: &Terrain,
    parent: Entity,
) {
    core_foliage::build(commands, meshes, materials, images, map, parent);
    walls::build_coast(commands, meshes, materials, map, parent);
}

pub(super) fn effects_gain(settings: Option<&crate::settings::ClientSettings>) -> f32 {
    settings.map_or(0.0, |settings| {
        let values = settings.values();
        if values.effects_muted {
            0.0
        } else {
            settings.master_volume() * values.effects_volume.clamp(0.0, 1.0)
        }
    })
}

pub(super) fn ring_point(center: Vec3, radius: f32, segment: usize, segments: usize) -> Vec3 {
    let angle = segment as f32 * std::f32::consts::TAU / segments as f32;
    center + Vec3::new(angle.cos(), 0.0, angle.sin()) * radius
}
