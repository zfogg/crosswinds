use std::path::{Path, PathBuf};

use bevy::{
    asset::{RenderAssetUsages, io::embedded::EmbeddedAssetRegistry},
    camera::Exposure,
    image::{CompressedImageFormats, ImageSampler, ImageType},
    light::{NotShadowCaster, Skybox},
    mesh::{PrimitiveTopology, VertexAttributeValues},
    prelude::*,
    render::render_resource::{TextureViewDescriptor, TextureViewDimension},
};
use crosswinds_sim::{CORE_RADIUS, Team, Terrain};

use crate::{
    Game,
    art_textures::{PropTextures, build_mips},
    loading::{InitialScene, scene_ready},
    menu::{DebugOrigin, Screen},
    structure_markings,
};

pub(crate) fn storm_sky(images: &mut Assets<Image>) -> Skybox {
    let mut image = Image::from_buffer(
        include_bytes!("../../../assets/maps/storm_sky.png"),
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::linear(),
        RenderAssetUsages::RENDER_WORLD,
    )
    .expect("embedded storm sky is a valid PNG");
    image
        .reinterpret_stacked_2d_as_array(6)
        .expect("storm sky contains six stacked faces");
    build_mips(&mut image);
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    Skybox {
        image: Some(images.add(image)),
        brightness: Exposure::default().exposure().recip(),
        ..default()
    }
}

#[derive(Clone, Copy, Component, Eq, PartialEq)]
pub(crate) enum MapLayer {
    Campaign,
    Arena,
}

impl MapLayer {
    pub(crate) fn for_game(game: &Game) -> Self {
        if game.0.terrain().arena_site().is_some() {
            Self::Arena
        } else {
            Self::Campaign
        }
    }

    pub(crate) fn current(game: &Game, screen: Screen) -> Self {
        if Self::for_game(game) == Self::Arena
            && (screen.match_is_live()
                || matches!(
                    screen,
                    Screen::Results | Screen::Debug(DebugOrigin::Results, _)
                ))
        {
            Self::Arena
        } else {
            Self::Campaign
        }
    }

    fn visibility(self) -> Visibility {
        match self {
            Self::Campaign => Visibility::Inherited,
            Self::Arena => Visibility::Hidden,
        }
    }
}

pub(crate) struct MapArt;

impl Plugin for MapArt {
    fn build(&self, app: &mut App) {
        let registry = app.world().resource::<EmbeddedAssetRegistry>();
        for (path, bytes) in [
            (
                "maps/gale_reach.glb",
                include_bytes!("../../../assets/maps/gale_reach.glb").as_slice(),
            ),
            (
                "maps/the_bellring.glb",
                include_bytes!("../../../assets/maps/the_bellring.glb").as_slice(),
            ),
        ] {
            registry.insert_asset(PathBuf::new(), Path::new(path), bytes);
        }
        app.add_systems(Startup, (spawn_environment, spawn_arena_cover))
            .add_systems(Update, (show_active_map, present_arena_cover));
    }
}

fn spawn_environment(mut commands: Commands, assets: Res<AssetServer>) {
    for (layer, name, path) in [
        (
            MapLayer::Campaign,
            "Gale Reach environment",
            "embedded://maps/gale_reach.glb",
        ),
        (
            MapLayer::Arena,
            "The Bellring environment",
            "embedded://maps/the_bellring.glb",
        ),
    ] {
        commands
            .spawn((
                layer,
                layer.visibility(),
                Name::new(name),
                WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(path))),
                InitialScene::default(),
            ))
            .observe(scene_ready);
    }
}

#[derive(Component)]
struct ArenaCoverModel {
    index: usize,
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

fn show_active_map(
    game: Res<Game>,
    screen: Res<State<Screen>>,
    mut maps: Query<(&MapLayer, &mut Visibility)>,
) {
    let active = MapLayer::current(&game, *screen.get());
    for (layer, mut visibility) in &mut maps {
        visibility.set_if_neq(if *layer == active {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

pub(crate) fn map_props(commands: &mut Commands, layer: MapLayer) -> Entity {
    commands
        .spawn((layer, layer.visibility(), Transform::IDENTITY))
        .id()
}

#[derive(Component)]
pub(crate) struct CoreModel(Team);

#[derive(Component)]
pub(crate) struct CoreCrystal;

#[derive(Component)]
pub(crate) struct CoreWard(Team);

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
    let shale = [
        materials.add(Color::srgb(0.37, 0.39, 0.54)),
        materials.add(Color::srgb(0.31, 0.33, 0.47)),
        materials.add(Color::srgb(0.43, 0.44, 0.58)),
    ];
    for i in 0..14 {
        let angle = i as f32 * std::f32::consts::TAU / 14.0;
        let distance = 1.15 * map.bounds[0].hypot(map.bounds[1]) * 0.5 + 33.0 * noise(i * 71);
        let height = 5.0 + 14.0 * noise(i * 139);
        shape(
            commands,
            parent,
            &shard,
            &shale[i % shale.len()],
            Vec3::new(
                angle.cos() * distance,
                height * 0.24 - 5.5,
                angle.sin() * distance,
            ),
            Vec3::new(3.5 + noise(i * 13) * 6.0, height, 4.0 + noise(i * 31) * 5.0),
            Quat::from_rotation_y(angle * 2.0) * Quat::from_rotation_z(0.12 * angle.cos()),
        );
    }

    dress_routes(commands, parent, meshes, map, &shard, &shale[0]);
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

pub(crate) fn build_cores(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    textures: &PropTextures,
    maps: [(&Terrain, Entity, MapLayer); 2],
) {
    let marking = materials.add(structure_markings::material());
    for (_, parent, layer) in maps {
        if layer == MapLayer::Arena {
            structure_markings::spawn_arena_healing_mark(commands, parent, meshes, marking.clone());
        }
    }
    let stone = materials.add(StandardMaterial {
        base_color: Color::srgb(0.78, 0.84, 0.93),
        base_color_texture: Some(textures.stone.clone()),
        perceptual_roughness: 0.81,
        ..default()
    });
    let copper = materials.add(StandardMaterial {
        base_color_texture: Some(textures.brass.clone()),
        metallic: 0.48,
        perceptual_roughness: 0.43,
        ..default()
    });
    let pedestal = meshes.add(profile_mesh(
        &[
            (0.0, CORE_RADIUS),
            (0.08, CORE_RADIUS),
            (0.12, 1.10),
            (0.21, 1.10),
            (0.25, 1.04),
            (0.36, 1.04),
            (0.43, 0.91),
            (0.49, 0.88),
            (0.49, 0.0),
        ],
        48,
    ));
    let collar = meshes.add(profile_mesh(
        &[
            (0.0, 1.03),
            (0.035, 1.12),
            (0.08, 1.12),
            (0.12, 1.03),
            (0.12, 0.96),
        ],
        48,
    ));
    let cradle = meshes.add(profile_mesh(
        &[
            (-0.38, 0.12),
            (-0.26, 0.19),
            (0.11, 0.15),
            (0.30, 0.10),
            (0.40, 0.0),
        ],
        8,
    ));
    let crystal = meshes.add(crystal_mesh(Vec3::new(0.53, 0.93, 0.47)));
    let orbit = meshes.add(
        Torus::new(0.79, 0.85)
            .mesh()
            .major_resolution(48)
            .minor_resolution(10),
    );
    let ward_shape = meshes.add(Sphere::new(1.0));
    for (site, map, parent, layer) in maps.into_iter().flat_map(|(map, parent, layer)| {
        map.cores.iter().map(move |site| (site, map, parent, layer))
    }) {
        let color = match site.team {
            Team::Tide => [0.08, 0.82, 1.0],
            Team::Gale => [1.0, 0.24, 0.10],
        };
        let prism = materials.add(structure_lens(textures, color));
        let ward = materials.add(StandardMaterial {
            base_color: Color::srgba(color[0], color[1], color[2], 0.11),
            alpha_mode: AlphaMode::Add,
            unlit: true,
            ..default()
        });
        let mut position = Vec3::from_array(site.position);
        if layer == MapLayer::Arena {
            // Arena spawn points sit at the listed core positions. Put the
            // decorative monument behind the spawn and leave its lane clear.
            position.x += position.x.signum() * 4.0;
        }
        let mut core = commands.spawn((
            ChildOf(parent),
            Name::new(if layer == MapLayer::Arena {
                "Bellring base monument"
            } else {
                "Core"
            }),
            Transform::from_translation(position),
            Visibility::Inherited,
        ));
        if layer == MapLayer::Campaign {
            core.insert(CoreModel(site.team));
        }
        let healing = (layer == MapLayer::Campaign)
            .then(|| meshes.add(structure_markings::healing_mark(Some((map, position)))));
        core.with_children(|core| {
            if let Some(healing) = healing {
                core.spawn((
                    Name::new("Core healing boundary"),
                    Mesh3d(healing),
                    MeshMaterial3d(marking.clone()),
                    Transform::IDENTITY,
                    NotShadowCaster,
                ));
            }
            core.spawn((
                Mesh3d(pedestal.clone()),
                MeshMaterial3d(stone.clone()),
                Transform::IDENTITY,
            ));
            core.spawn((
                Mesh3d(collar.clone()),
                MeshMaterial3d(copper.clone()),
                Transform::from_xyz(0.0, 0.19, 0.0),
            ));
            core.spawn((
                CoreCrystal,
                Mesh3d(crystal.clone()),
                MeshMaterial3d(prism.clone()),
                Transform::from_xyz(0.0, CORE_RADIUS + 0.22, 0.0),
            ));
            if layer == MapLayer::Campaign {
                core.spawn((
                    CoreWard(site.team),
                    Mesh3d(ward_shape.clone()),
                    MeshMaterial3d(ward),
                    Transform::from_xyz(0.0, 1.25, 0.0).with_scale(Vec3::new(1.34, 1.33, 1.34)),
                    NotShadowCaster,
                ));
            }
            for tilt in [-0.30, 0.30] {
                core.spawn((
                    Mesh3d(orbit.clone()),
                    MeshMaterial3d(copper.clone()),
                    Transform::from_xyz(0.0, 0.91, 0.0).with_rotation(Quat::from_rotation_z(tilt)),
                ));
            }
            for index in 0..6 {
                let angle = index as f32 * std::f32::consts::TAU / 6.0;
                let axis = Vec3::new(angle.cos(), 0.0, angle.sin());
                core.spawn((
                    Mesh3d(cradle.clone()),
                    MeshMaterial3d(stone.clone()),
                    Transform::from_translation(axis * 0.82 + Vec3::Y * 0.62)
                        .with_rotation(Quat::from_rotation_y(-angle) * Quat::from_rotation_z(0.2)),
                ));
            }
        });
    }
}

pub(crate) fn structure_lens(textures: &PropTextures, [r, g, b]: [f32; 3]) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgb(r, g, b),
        base_color_texture: Some(textures.crystal.clone()),
        emissive: LinearRgba::rgb(r * 0.16, g * 0.16, b * 0.16),
        emissive_texture: Some(textures.crystal.clone()),
        metallic: 0.08,
        reflectance: 0.62,
        perceptual_roughness: 0.23,
        ..default()
    }
}

/// Keep a pointed silhouette while giving the polished faces continuous normals.
pub(crate) fn crystal_mesh(size: Vec3) -> Mesh {
    let mut mesh = Sphere::new(1.0).mesh().uv(48, 32);
    let Some(VertexAttributeValues::Float32x3(vertices)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    else {
        unreachable!("UV sphere positions");
    };
    const EXPONENT: f32 = 1.32;
    let mut normals = Vec::with_capacity(vertices.len());
    for vertex in vertices {
        let unit = Vec3::from_array(*vertex);
        let radial = Vec3::new(unit.x, 0.0, unit.z);
        let direction = radial.normalize_or_zero();
        let radius = radial.length().powf(2.0 / EXPONENT);
        let height = unit.y.abs().powf(2.0 / EXPONENT).copysign(unit.y);
        *vertex = ((direction * radius + Vec3::Y * height) * size).to_array();
        let slope = height.abs().powf(EXPONENT - 1.0).copysign(height);
        let gradient = direction * radius.powf(EXPONENT - 1.0) + Vec3::Y * slope;
        normals.push((gradient / size).normalize().to_array());
    }
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh
}

/// Revolve an ordered (height, radius) profile with distinct facets and continuous UVs.
pub(crate) fn profile_mesh(profile: &[(f32, f32)], sides: usize) -> Mesh {
    let mut vertices = Vec::new();
    let mut uv = Vec::new();
    let bottom = profile[0].0;
    let height = profile[profile.len() - 1].0 - bottom;
    for pair in profile.windows(2) {
        let [(low, inner), (high, outer)] = [pair[0], pair[1]];
        for side in 0..sides {
            let start = side as f32 / sides as f32;
            let end = (side + 1) as f32 / sides as f32;
            let mut vertex = |y, radius, u: f32| {
                let (sin, cos) = (u * std::f32::consts::TAU).sin_cos();
                vertices.push([cos * radius, y, sin * radius]);
                uv.push([u, 1.0 - (y - bottom) / height]);
            };
            if outer > 0.0 {
                vertex(low, inner, start);
                vertex(high, outer, start);
                vertex(high, outer, end);
            }
            if inner > 0.0 {
                vertex(low, inner, start);
                vertex(high, outer, end);
                vertex(low, inner, end);
            }
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vertices)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    mesh.compute_flat_normals();
    mesh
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

pub(crate) fn animate_cores(
    game: Res<Game>,
    mut cores: Query<(&CoreModel, &mut Visibility), Without<CoreWard>>,
    mut wards: Query<(&CoreWard, &mut Visibility)>,
    mut crystals: Query<&mut Transform, With<CoreCrystal>>,
) {
    for (core, mut visibility) in &mut cores {
        let hp = match core.0 {
            Team::Tide => game.0.tide_core,
            Team::Gale => game.0.gale_core,
        };
        visibility.set_if_neq(if hp > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    for mut crystal in &mut crystals {
        let phase = game.0.time;
        crystal.translation.y = CORE_RADIUS + 0.22 + (phase * 2.4).sin() * 0.13;
        crystal.rotation = Quat::from_rotation_y(phase * 0.45) * Quat::from_rotation_z(0.22);
    }
    for (ward, mut visibility) in &mut wards {
        visibility.set_if_neq(if game.0.core_is_protected(ward.0) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}
