//! Static coastal cliff walls, route rock outcrops, and rising arena cover walls.

use bevy::{
    asset::RenderAssetUsages, camera::visibility::VisibilityRange, mesh::PrimitiveTopology,
    prelude::*,
};
use crosswinds_sim::Terrain;

use crate::{Game, art_textures::PropTextures, menu::Screen, scenery::MapLayer};

pub(crate) struct TerrainWalls;

impl Plugin for TerrainWalls {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_arena_cover)
            .add_systems(Update, present_arena_cover);
    }
}

#[derive(Component)]
pub(crate) struct ArenaCoverModel {
    pub(crate) index: usize,
    height: f32,
}

fn spawn_arena_cover(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    textures: Res<PropTextures>,
) {
    let block = meshes.add(Cuboid::from_size(Vec3::ONE));
    let face = materials.add(StandardMaterial {
        base_color: Color::srgb(0.66, 0.80, 0.94),
        base_color_texture: Some(textures.stone.clone()),
        perceptual_roughness: 0.85,
        ..default()
    });
    let brass = materials.add(StandardMaterial {
        base_color: Color::srgb(0.84, 0.73, 0.49),
        base_color_texture: Some(textures.brass.clone()),
        metallic: 0.55,
        perceptual_roughness: 0.57,
        ..default()
    });
    let cap = materials.add(StandardMaterial {
        base_color: Color::srgb(0.48, 0.72, 0.77),
        base_color_texture: Some(textures.stone.clone()),
        perceptual_roughness: 0.76,
        ..default()
    });
    for (index, slot) in Terrain::the_bellring().cover().iter().enumerate() {
        let [width, height, depth] = slot.size;
        let [x, _, z] = slot.center;
        commands
            .spawn((
                Name::new("Bellring rising cover"),
                crate::cel_shading::CelShadeRoot,
                MapLayer::Arena,
                ArenaCoverModel { index, height },
                Visibility::Hidden,
                Transform::from_xyz(x, -height, z),
            ))
            .with_children(|cover| {
                for (material, center, size) in [
                    (&face, height * 0.5, Vec3::new(width, height, depth)),
                    (
                        &cap,
                        height - 0.45,
                        Vec3::new(width + 0.04, 0.26, depth + 0.04),
                    ),
                    (
                        &brass,
                        height - 0.61,
                        Vec3::new(width + 0.045, 0.055, depth + 0.045),
                    ),
                    (&brass, height - 0.035, Vec3::new(width, 0.075, depth)),
                    (
                        &cap,
                        height + 0.008,
                        Vec3::new(width - 0.15, 0.015, depth - 0.15),
                    ),
                ] {
                    cover.spawn((
                        Mesh3d(block.clone()),
                        MeshMaterial3d(material.clone()),
                        Transform::from_xyz(0.0, center, 0.0).with_scale(size),
                    ));
                }
            });
    }
}

fn present_arena_cover(
    game: Res<Game>,
    screen: Res<State<Screen>>,
    fixed: Res<Time<Fixed>>,
    online: Option<Res<crate::net::Online>>,
    mut models: Query<(&ArenaCoverModel, &mut Transform)>,
) {
    if MapLayer::current(&game, *screen.get()) != MapLayer::Arena {
        return;
    }
    let time = if online.is_some_and(|online| online.round.is_some()) {
        game.0.time
    } else {
        (game.0.time - fixed.timestep().as_secs_f32() + fixed.overstep().as_secs_f32()).max(0.0)
    };
    let Some(tops) = game.0.terrain().cover_heights_at(time) else {
        return;
    };
    for (model, mut transform) in &mut models {
        let height = tops[model.index] - model.height;
        if transform.translation.y != height {
            transform.translation.y = height;
        }
    }
}

pub(crate) fn build_coast(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    map: &Terrain,
    parent: Entity,
) {
    let mut rock = Sphere::new(0.5).mesh().ico(2).expect("valid icosphere");
    rock.duplicate_vertices();
    rock.compute_flat_normals();
    let shard = meshes.add(rock);
    let shale = materials.add(Color::srgb(0.37, 0.39, 0.54));
    dress_routes(commands, parent, meshes, map, &shard, &shale);
    if let Some(&court) = map
        .lanes
        .iter()
        .find(|lane| lane.id == "stormway")
        .and_then(|lane| lane.waypoints.get(lane.waypoints.len() / 2))
    {
        commands.spawn((
            ChildOf(parent),
            Name::new("Bell court reflected light"),
            PointLight {
                color: Color::srgb(0.70, 0.82, 1.0),
                intensity: 54_000.0,
                range: 21.0,
                radius: 0.8,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(Vec3::from_array(court) + Vec3::Y * 4.5),
        ));
    }
}

fn dress_routes(
    commands: &mut Commands,
    parent: Entity,
    meshes: &mut Assets<Mesh>,
    map: &Terrain,
    stone: &Handle<Mesh>,
    cliff: &Handle<StandardMaterial>,
) {
    for (lane, route) in map.lanes.iter().enumerate() {
        let width = [15.0, 15.5, 17.5][lane];
        for (i, edge) in route.waypoints.windows(2).enumerate() {
            let from_end = i.min(route.waypoints.len() - 2 - i);
            // Leave the raised central crossings and the two stone causeways open underneath.
            if from_end > 2 || (lane == 1 && from_end == 1) {
                continue;
            }
            let a = Vec3::from_array(edge[0]);
            let b = Vec3::from_array(edge[1]);
            commands.spawn((
                ChildOf(parent),
                Mesh3d(meshes.add(cliff_face(a, b, width, lane * 13 + from_end))),
                MeshMaterial3d(cliff.clone()),
                Transform::IDENTITY,
                VisibilityRange {
                    start_margin: 0.0..0.0,
                    end_margin: 175.0..235.0,
                    use_aabb: true,
                },
            ));
        }
        let sites = route.waypoints.iter().map(|p| Vec3::from_array(*p));
        for (i, site) in sites.enumerate() {
            if i % 2 != 0 {
                continue;
            }
            let height = (site.y + 6.0).max(2.1);
            let rock = site - Vec3::Y * (height * 0.52 + 0.6);
            shape(
                commands,
                parent,
                stone,
                cliff,
                rock,
                Vec3::new(5.1, height, 5.4),
                Quat::from_rotation_y(i as f32 * 0.7),
            );
        }
    }
}

fn shape(
    commands: &mut Commands,
    parent: Entity,
    mesh: &Handle<Mesh>,
    material: &Handle<StandardMaterial>,
    position: Vec3,
    size: Vec3,
    rotation: Quat,
) {
    commands.spawn((
        ChildOf(parent),
        Mesh3d(mesh.clone()),
        MeshMaterial3d(material.clone()),
        Transform::from_translation(position)
            .with_scale(size)
            .with_rotation(rotation),
        VisibilityRange {
            start_margin: 0.0..0.0,
            end_margin: 115.0..170.0,
            use_aabb: false,
        },
    ));
}

fn cliff_face(a: Vec3, b: Vec3, width: f32, seed: usize) -> Mesh {
    const CORNERS: usize = 12;
    let along = (b - a).with_y(0.0);
    let across = along.normalize().cross(Vec3::Y) * width;
    let center = a.lerp(b, 0.5);
    let ring = |level: usize| {
        std::array::from_fn::<_, CORNERS, _>(|corner| {
            let angle = corner as f32 * std::f32::consts::TAU / CORNERS as f32;
            let roughness = noise(seed * 19 + corner * 61);
            let (length_scale, width_scale) = [(0.49, 0.48), (0.45, 0.49), (0.54, 0.56)][level];
            let edge = |value: f32| value.signum() * value.abs().sqrt();
            let along_fraction = edge(angle.cos()) * length_scale;
            let side_fraction = edge(angle.sin()) * width_scale * (0.84 + roughness * 0.16);
            let edge = center + along * along_fraction + across * side_fraction;
            let top = a.lerp(b, 0.5 + along_fraction).y - 0.45;
            let y = [top, top * 0.41 - 5.4 * 0.59 - roughness * 0.6, -6.4][level];
            edge.with_y(y)
        })
    };
    let rings = [ring(0), ring(1), ring(2)];
    let mut vertices = Vec::with_capacity(2 * CORNERS * 6);
    let mut colors = Vec::with_capacity(vertices.capacity());
    for level in 0..2 {
        for i in 0..CORNERS {
            let next = (i + 1) % CORNERS;
            let [a, b, c, d] = [
                rings[level][i],
                rings[level][next],
                rings[level + 1][next],
                rings[level + 1][i],
            ];
            for mut triangle in [[a, b, c], [a, c, d]] {
                let normal = (triangle[1] - triangle[0]).cross(triangle[2] - triangle[0]);
                if normal.dot(((a + b) * 0.5 - center).with_y(0.0)) < 0.0 {
                    triangle.swap(1, 2);
                }
                let tint = (1.35 - level as f32 * 0.45) * (0.68 + noise(seed + i * 37) * 0.50);
                colors.extend([[tint * 0.95, tint, tint * 1.06, 1.0]; 3]);
                vertices.extend(triangle.map(|vertex| vertex.to_array()));
            }
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vertices);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.compute_flat_normals();
    mesh
}

fn noise(seed: usize) -> f32 {
    ((seed as u32).wrapping_mul(1_109_351_893).rotate_left(13) & 1023) as f32 / 1023.0
}
