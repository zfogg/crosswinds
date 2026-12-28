use std::path::{Path, PathBuf};

use bevy::{
    asset::{RenderAssetUsages, io::embedded::EmbeddedAssetRegistry},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use crosswinds_sim::{MatchState, PlacedZone, ZoneKind};

use crate::Game;

const SHADER: &str = "shaders/ione_zone.wesl";
const SECTORS: u32 = 48;
const BANDS: u32 = 4;

pub(crate) struct ZoneVisuals;

impl Plugin for ZoneVisuals {
    fn build(&self, app: &mut App) {
        app.world()
            .resource::<EmbeddedAssetRegistry>()
            .insert_asset(
                PathBuf::new(),
                Path::new(SHADER),
                include_bytes!("../../../assets/shaders/ione_zone.wesl").as_slice(),
            );
        app.add_plugins(MaterialPlugin::<ZoneMaterial>::default())
            .add_systems(Startup, create_materials)
            .add_systems(Update, sync_surfaces);
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub(crate) struct ZoneMaterial {
    #[uniform(0)]
    storm: f32,
}

pub(crate) fn spawn_warmup_probe(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<ZoneMaterial>,
    position: Vec3,
) {
    commands.spawn((
        crate::loading::WarmupProbe,
        Name::new("Warmup probe: ione_zone"),
        Mesh3d(meshes.add(Circle::new(1.0))),
        MeshMaterial3d(materials.add(ZoneMaterial { storm: 1.0 })),
        Transform::from_translation(position).with_scale(Vec3::splat(0.001)),
    ));
}

impl Material for ZoneMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://shaders/ione_zone.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

#[derive(Resource)]
struct ZoneMaterials {
    slow: Handle<ZoneMaterial>,
    storm: Handle<ZoneMaterial>,
}

#[derive(Component, PartialEq)]
struct Surface {
    center: [f32; 3],
    radius: f32,
    kind: ZoneKind,
    bridge: bool,
}

impl Surface {
    fn for_zone(zone: &PlacedZone, bridge: bool) -> Self {
        Self {
            center: zone.center.to_array(),
            radius: zone.radius,
            kind: zone.kind,
            bridge,
        }
    }
}

fn create_materials(mut commands: Commands, mut materials: ResMut<Assets<ZoneMaterial>>) {
    commands.insert_resource(ZoneMaterials {
        slow: materials.add(ZoneMaterial { storm: 0.0 }),
        storm: materials.add(ZoneMaterial { storm: 1.0 }),
    });
}

fn sync_surfaces(
    mut commands: Commands,
    game: Res<Game>,
    materials: Res<ZoneMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    surfaces: Query<(Entity, &Surface)>,
) {
    let game = &game.0;
    let bridge = game.shortcut_active();
    let zones = || {
        game.zones()
            .iter()
            .map(|zone| Surface::for_zone(zone, bridge))
    };
    for (entity, surface) in &surfaces {
        if !zones().any(|zone| zone == *surface) {
            commands.entity(entity).despawn();
        }
    }
    for surface in zones().filter(|surface| !surfaces.iter().any(|(_, old)| old == surface)) {
        let material = match surface.kind {
            ZoneKind::GroundSlow => &materials.slow,
            ZoneKind::Storm => &materials.storm,
        };
        let mesh = surface_mesh(game, &surface);
        let location = Transform::from_translation(Vec3::from_array(surface.center));
        commands.spawn((
            surface,
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material.clone()),
            location,
        ));
    }
}

fn surface_mesh(game: &MatchState, surface: &Surface) -> Mesh {
    let center = Vec3::from_array(surface.center);
    let mut positions = Vec::new();
    let mut uv = Vec::new();
    let mut indices = Vec::new();
    let boundaries: Vec<_> = (0..=SECTORS)
        .map(|sector| {
            let angle = sector as f32 * std::f32::consts::TAU / SECTORS as f32;
            let (sin, cos) = angle.sin_cos();
            let edge = center + Vec3::new(cos, 0.0, sin) * surface.radius;
            Vec3::from_array(game.zone_reach(surface.center, edge.to_array()))
        })
        .collect();
    let vertex = |band, sector| band * (SECTORS + 1) + sector;
    for band in 0..=BANDS {
        let fraction = band as f32 / BANDS as f32;
        for sector in 0..=SECTORS {
            let turn = sector as f32 / SECTORS as f32;
            let boundary = boundaries[sector as usize];
            let ground = match band {
                0 => center,
                BANDS => boundary,
                _ => {
                    let sample = center.lerp(boundary, fraction);
                    Vec3::from_array(game.zone_reach(surface.center, sample.to_array()))
                }
            };
            let position = ground - center + Vec3::Y * 0.10;
            positions.push(position.to_array());
            // Normalize to the clipped edge so its rim follows obstacles and gaps.
            uv.push([fraction, turn]);

            if sector == SECTORS || band == 0 {
                continue;
            }
            let outer = vertex(band, sector);
            let inner = vertex(band - 1, sector);
            indices.extend([inner, outer + 1, outer]);
            if band > 1 {
                indices.extend([inner, inner + 1, outer + 1]);
            }
        }
    }
    let normals = vec![[0.0, 1.0, 0.0]; positions.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
    .with_inserted_indices(Indices::U32(indices))
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use crosswinds_sim::{HeroId, Terrain};

    use super::*;

    #[test]
    fn surface_vertices_follow_the_simulations_reachable_edge() {
        static MAP: LazyLock<Terrain> = LazyLock::new(|| {
            Terrain::from_ron(include_str!(
                "../../crosswinds-sim/testdata/combat_arena.ron"
            ))
            .unwrap()
        });
        let game = MatchState::on_map(HeroId::Ione, &MAP);
        let surface = Surface {
            center: [-5.4, 0.0, -2.6],
            radius: 2.7,
            kind: ZoneKind::GroundSlow,
            bridge: false,
        };
        let mesh = surface_mesh(&game, &surface);
        let vertices = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let first_outer = (BANDS * (SECTORS + 1)) as usize;
        assert!((0.84..0.90).contains(&vertices[first_outer][0]));
        assert!((vertices[first_outer + SECTORS as usize / 2][0] + 2.7).abs() < 0.001);
    }
}
