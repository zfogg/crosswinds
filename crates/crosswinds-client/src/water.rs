use std::path::{Path, PathBuf};

use bevy::{
    asset::{RenderAssetUsages, io::embedded::EmbeddedAssetRegistry},
    material::OpaqueRendererMethod,
    mesh::{Indices, PrimitiveTopology},
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat},
    shader::ShaderRef,
};
use crosswinds_sim::{AnchorState, Terrain};
use gotel::process::Span;

use crate::{
    CameraRig, Game,
    menu::Screen,
    ocean_fft::{OceanFft, OceanField},
    scenery::MapLayer,
};

const SHADER: &str = "shaders/gale_water.wesl";
pub(crate) type Sea = ExtendedMaterial<StandardMaterial, SeaWaves>;

pub(crate) struct GaleWater;

impl Plugin for GaleWater {
    fn build(&self, app: &mut App) {
        app.world()
            .resource::<EmbeddedAssetRegistry>()
            .insert_asset(
                PathBuf::new(),
                Path::new(SHADER),
                include_bytes!("../../../assets/shaders/gale_water.wesl").as_slice(),
            );
        app.add_plugins((OceanFft, MaterialPlugin::<Sea>::default()))
            .add_systems(
                Update,
                animate_sea
                    .after(crate::present_camera)
                    .after(crate::spectator::apply_spectator_camera),
            );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
struct SeaLook {
    crossing_start: Vec4,
    crossing_end: Vec4,
    anchor: Vec4,
    look: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub(crate) struct SeaWaves {
    #[uniform(100)]
    palette: SeaLook,
    #[texture(101, dimension = "2d_array", filterable = false)]
    field: Handle<Image>,
    #[texture(102, filterable = false)]
    floor: Handle<Image>,
}

impl MaterialExtension for SeaWaves {
    fn vertex_shader() -> ShaderRef {
        "embedded://shaders/gale_water.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://shaders/gale_water.wesl".into()
    }

    fn enable_shadows() -> bool {
        false
    }

    fn enable_prepass() -> bool {
        false
    }
}

#[derive(Component)]
struct OceanSurface;

pub(crate) fn init_ocean_spectrum(
    commands: &mut Commands,
    images: &mut Assets<Image>,
) -> OceanField {
    let field = OceanField::new(images);
    commands.insert_resource(field.clone());
    field
}

pub(crate) fn spawn_ocean_surface(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<Sea>,
    images: &mut Assets<Image>,
    field: &OceanField,
    probe_position: Vec3,
) {
    let terrain = Terrain::gale_reach();
    let [start, end] = terrain.shortcut_endpoints();
    let floor = images.add(floor_heights(terrain));
    let material = materials.add(Sea {
        base: StandardMaterial {
            base_color: Color::srgb(0.20, 0.53, 0.57),
            reflectance: 0.32,
            perceptual_roughness: 0.43,
            opaque_render_method: OpaqueRendererMethod::Forward,
            ..default()
        },
        extension: SeaWaves {
            palette: SeaLook {
                crossing_start: start.extend(
                    Terrain::the_bellring()
                        .arena_site()
                        .expect("Bellring Arena geometry")
                        .floor_radius,
                ),
                crossing_end: end.extend(0.0),
                anchor: Vec3::from_array(terrain.anchor().position).extend(0.0),
                look: Vec4::ZERO,
            },
            field: field.surface(),
            floor,
        },
    });
    commands.spawn((
        OceanSurface,
        Name::new("Spectral ocean"),
        Mesh3d(meshes.add(sea_mesh())),
        MeshMaterial3d(material.clone()),
        Transform::from_xyz(0.0, -5.1, 0.0),
        Visibility::Hidden,
    ));
    commands.spawn((
        crate::loading::WarmupProbe,
        Name::new("Warmup probe: gale_water"),
        // Match `sea_mesh()` vertex layout (POSITION + NORMAL only, no UV_0) so
        // Bevy specializes the exact `OceanSurface` pipeline variant.
        Mesh3d(meshes.add(sea_warmup_probe_mesh())),
        MeshMaterial3d(material),
        Transform::from_translation(probe_position).with_scale(Vec3::splat(0.001)),
    ));
}

fn sea_warmup_probe_mesh() -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 4])
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![
            [-0.5, 0.0, -0.5],
            [0.5, 0.0, -0.5],
            [-0.5, 0.0, 0.5],
            [0.5, 0.0, 0.5],
        ],
    )
    .with_inserted_indices(Indices::U32(vec![0, 2, 1, 1, 2, 3]))
}

// A metre per texel. The small overlap covers both texel quantization and
// beveled shore geometry. Use the lowest deck where routes are stacked.
fn floor_heights(terrain: &Terrain) -> Image {
    let size = Vec2::from_array(terrain.bounds).ceil().as_uvec2() + UVec2::splat(8);
    let origin = size.as_vec2() * -0.5;
    let mut heights = vec![10_000.0_f32; (size.x * size.y) as usize];
    for deck in terrain.decks() {
        let right = (deck.rotation * Vec3::X).xz().normalize();
        let forward = deck.rotation * Vec3::Z;
        let horizontal = forward.xz().length();
        let along = forward.xz() / horizontal;
        let top = deck.center + deck.rotation * Vec3::Y * (deck.size.y * 0.5);
        let half_width = deck.size.x * 0.5 + 0.85;
        let half_length = deck.size.z * horizontal * 0.5 + 0.85;
        let extent = right.abs() * half_width + along.abs() * half_length;
        let first = ((top.xz() - origin - extent).floor().as_ivec2()).max(IVec2::ZERO);
        let last =
            ((top.xz() - origin + extent).ceil().as_ivec2()).min(size.as_ivec2() - IVec2::ONE);
        for z in first.y..=last.y {
            for x in first.x..=last.x {
                let point = origin + Vec2::new(x as f32 + 0.5, z as f32 + 0.5) - top.xz();
                let lane_offset = point.dot(along);
                if point.dot(right).abs() <= half_width && lane_offset.abs() <= half_length {
                    let height = top.y + lane_offset * forward.y / horizontal;
                    let cell = (z as u32 * size.x + x as u32) as usize;
                    heights[cell] = heights[cell].min(height);
                }
            }
        }
    }
    Image::new(
        Extent3d {
            width: size.x,
            height: size.y,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        heights.into_iter().flat_map(f32::to_ne_bytes).collect(),
        TextureFormat::R32Float,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn sea_mesh() -> Mesh {
    let mut positive: Vec<_> = (1..=132).map(|i| 0.5 * i as f32).collect();
    let mut edge = 66.0;
    let mut spacing = 0.5;
    while edge < 3_200.0 {
        spacing *= 1.36;
        edge += spacing;
        positive.push(edge);
    }
    let axis: Vec<_> = positive
        .iter()
        .rev()
        .map(|x| -x)
        .chain([0.0])
        .chain(positive.iter().copied())
        .collect();
    let width = axis.len() as u32;
    let positions: Vec<_> = axis
        .iter()
        .flat_map(|&z| axis.iter().map(move |&x| [x, 0.0, z]))
        .collect();
    let mut indices = Vec::new();
    for row in 0..width - 1 {
        for column in 0..width - 1 {
            let a = row * width + column;
            let b = a + width;
            indices.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_NORMAL,
        vec![[0.0, 1.0, 0.0]; positions.len()],
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_indices(Indices::U32(indices))
}

#[derive(Default)]
struct Crossing {
    open: bool,
    strength: f32,
    age: f32,
}

fn animate_sea(
    time: Res<Time>,
    game: Res<Game>,
    screen: Res<State<Screen>>,
    camera: Query<&Transform, With<CameraRig>>,
    mut surface: Query<
        (&MeshMaterial3d<Sea>, &mut Transform, &mut Visibility),
        (With<OceanSurface>, Without<CameraRig>),
    >,
    mut materials: ResMut<Assets<Sea>>,
    mut field: Option<ResMut<OceanField>>,
    mut crossing: Local<Crossing>,
) {
    let Some(field) = field.as_mut() else {
        return;
    };
    field.time = time.elapsed_secs();
    let loading = *screen.get() == Screen::Loading;
    let arena = MapLayer::current(&game, *screen.get()) == MapLayer::Arena;
    let live = screen.get().match_is_live() && !arena;
    let opened = live && game.0.shortcut_active();
    if crossing.open != opened {
        crossing.open = opened;
        crossing.age = 0.0;
        if live {
            Span::start("render.water.crossing")
                .finish(if opened { "opened" } else { "closed" }, None);
        }
    }
    crossing.age += time.delta_secs();
    let target = if opened { 1.0 } else { 0.0 };
    crossing.strength += (target - crossing.strength) * (1.0 - (-4.0 * time.delta_secs()).exp());
    if !live {
        crossing.strength = 0.0;
    }
    let warning = live
        && matches!(game.0.anchor, AnchorState::Open { remaining } if remaining < crate::storm_bridge::WARNING_SECONDS);
    let look = Vec4::new(
        f32::from(arena),
        crossing.strength,
        if crossing.strength > 0.001 {
            crossing.age.min(8.0)
        } else {
            0.0
        },
        f32::from(warning),
    );
    for (handle, mut transform, mut visibility) in &mut surface {
        visibility.set_if_neq(if loading {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
        if loading {
            continue;
        }
        if let Ok(camera) = camera.single() {
            let center = (camera.translation.xz() / 6.0).round() * 6.0;
            let position = Vec3::new(center.x, transform.translation.y, center.y);
            if transform.translation != position {
                transform.translation = position;
            }
        }
        if materials
            .get(&handle.0)
            .is_some_and(|material| material.extension.palette.look != look)
            && let Some(mut material) = materials.get_mut(&handle.0)
        {
            material.extension.palette.look = look;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sea_warmup_probe_matches_ocean_surface_vertex_layout() {
        let sea = sea_mesh();
        let probe = sea_warmup_probe_mesh();
        assert_eq!(probe.primitive_topology(), sea.primitive_topology());
        assert_eq!(
            probe.contains_attribute(Mesh::ATTRIBUTE_POSITION),
            sea.contains_attribute(Mesh::ATTRIBUTE_POSITION)
        );
        assert_eq!(
            probe.contains_attribute(Mesh::ATTRIBUTE_NORMAL),
            sea.contains_attribute(Mesh::ATTRIBUTE_NORMAL)
        );
        assert_eq!(
            probe.contains_attribute(Mesh::ATTRIBUTE_UV_0),
            sea.contains_attribute(Mesh::ATTRIBUTE_UV_0)
        );
        assert!(!probe.contains_attribute(Mesh::ATTRIBUTE_UV_0));
    }
}
