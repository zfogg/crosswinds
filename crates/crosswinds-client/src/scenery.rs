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
        app.add_systems(Startup, spawn_environment)
            .add_systems(Update, show_active_map);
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
pub(crate) struct CoreModel(pub(crate) Team);

#[derive(Component)]
pub(crate) struct CoreCrystal;

#[derive(Component)]
pub(crate) struct CoreWard(Team);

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
            crate::cel_shading::CelShadeRoot,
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
