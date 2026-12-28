use std::{
    f32::consts::{PI, TAU},
    time::{Instant, SystemTime},
};

use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::VisibilityRange,
    image::ImageSampler,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use crosswinds_sim::{CORE_GROVE, HEADLAND_GROVES, Player, Team, Terrain};
use gotel::{
    opentelemetry::{Context, trace::SpanKind},
    process::Span,
};

use crate::{Game, art_textures::build_mips, menu::Screen, scenery::MapLayer};

const WIND_DIRECTION: Vec2 = Vec2::new(0.8, 0.6);
const PREPARE: &str = "foliage.prepare";

struct PlantMesh {
    wood: Handle<Mesh>,
    canopy: Handle<Mesh>,
    pivot: f32,
    triangles: usize,
}

#[derive(Component)]
pub(crate) struct Foliage {
    radius: f32,
    bend: Vec2,
    brushed: bool,
    rotation: Quat,
}

#[derive(Resource)]
pub(crate) struct BrushCounter(gotel::opentelemetry::metrics::Counter<u64>);

pub(crate) fn build(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    map: &Terrain,
    parent: Entity,
) {
    let start = Instant::now();
    let span = Span::at(
        PREPARE,
        SpanKind::Internal,
        &Context::current(),
        SystemTime::now(),
    );
    let leaf = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(surface_texture(true))),
        perceptual_roughness: 0.86,
        reflectance: 0.22,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    let bark = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(surface_texture(false))),
        perceptual_roughness: 0.96,
        reflectance: 0.16,
        cull_mode: None,
        ..default()
    });

    let mut triangles = 0;
    let mut bush_variants: Option<[PlantMesh; 4]> = None;
    for (core_index, core) in map.cores.iter().enumerate() {
        let sign = if core.team == Team::Tide { 1.0 } else { -1.0 };
        let variants: [PlantMesh; CORE_GROVE.len()] = std::array::from_fn(|index| {
            let seed = (index + 13 * core_index) as u32;
            let (wood, canopy, pivot) = plant(CORE_GROVE[index].3, seed);
            PlantMesh {
                triangles: wood.triangles() + canopy.triangles(),
                wood: meshes.add(wood.mesh()),
                canopy: meshes.add(canopy.mesh()),
                pivot,
            }
        });
        if core_index == 0 {
            bush_variants = Some(std::array::from_fn(|index| {
                let (wood, canopy, pivot) = plant(false, (index + 4) as u32);
                PlantMesh {
                    triangles: wood.triangles() + canopy.triangles(),
                    wood: meshes.add(wood.mesh()),
                    canopy: meshes.add(canopy.mesh()),
                    pivot,
                }
            }));
        }
        // Decorative headland trees remain separate scenery; all gameplay concealment
        // bushes below come exclusively from `Terrain::bushes`.
        for (index, (x, z, size, tree)) in CORE_GROVE.into_iter().chain(HEADLAND_GROVES).enumerate()
        {
            if !tree {
                continue;
            }
            let (model, yaw) = if index < CORE_GROVE.len() {
                (&variants[index], 0.0)
            } else {
                let seed = 1 + index as u32 + 97 * core_index as u32;
                let mut variation = Random(seed.wrapping_mul(0x9e37_79b9));
                let model = &variants[(index + index / 3) % 4];
                (model, variation.range(-PI, PI))
            };
            let base = Vec3::from_array(core.position) + Vec3::new(sign * x, -0.04, sign * z);
            let rotation = Quat::from_rotation_y(yaw);
            triangles += model.triangles;
            let range = VisibilityRange {
                start_margin: 0.0..0.0,
                end_margin: 145.0..165.0,
                use_aabb: false,
            };
            let root = commands
                .spawn((
                    ChildOf(parent),
                    crate::cel_shading::CelShadeRoot,
                    Name::new("Headland tree"),
                    Transform::from_translation(base).with_scale(Vec3::splat(size)),
                    Visibility::Inherited,
                ))
                .id();
            commands.spawn((
                ChildOf(root),
                Mesh3d(model.wood.clone()),
                MeshMaterial3d(bark.clone()),
                Transform::from_rotation(rotation),
                range.clone(),
            ));
            commands.spawn((
                ChildOf(root),
                Mesh3d(model.canopy.clone()),
                MeshMaterial3d(leaf.clone()),
                Transform::from_translation(Vec3::Y * model.pivot).with_rotation(rotation),
                range,
                Foliage {
                    radius: 0.0,
                    bend: Vec2::ZERO,
                    brushed: false,
                    rotation,
                },
            ));
        }
    }

    if let Some(bush_variants) = &bush_variants {
        for (index, site) in map.bushes.iter().enumerate() {
            let mut variation = Random((index as u32 + 1).wrapping_mul(0x9e37_79b9));
            let model = &bush_variants[(index + index / 3) % bush_variants.len()];
            let yaw = variation.range(-PI, PI);
            let rotation = Quat::from_rotation_y(yaw);
            let scale = (site.radius / 1.42).clamp(0.55, 2.4);
            triangles += model.triangles;
            let range = VisibilityRange {
                start_margin: 0.0..0.0,
                end_margin: 145.0..165.0,
                use_aabb: false,
            };
            let root = commands
                .spawn((
                    ChildOf(parent),
                    crate::cel_shading::CelShadeRoot,
                    Name::new("Concealment bush"),
                    Transform::from_translation(Vec3::from_array(site.center))
                        .with_scale(Vec3::splat(scale)),
                    Visibility::Inherited,
                ))
                .id();
            commands.spawn((
                ChildOf(root),
                Mesh3d(model.wood.clone()),
                MeshMaterial3d(bark.clone()),
                Transform::from_rotation(rotation),
                range.clone(),
            ));
            commands.spawn((
                ChildOf(root),
                Mesh3d(model.canopy.clone()),
                MeshMaterial3d(leaf.clone()),
                Transform::from_translation(Vec3::Y * model.pivot).with_rotation(rotation),
                range,
                Foliage {
                    radius: site.radius,
                    bend: Vec2::ZERO,
                    brushed: false,
                    rotation,
                },
            ));
        }
    }

    let tree_count = map.cores.len()
        * CORE_GROVE
            .into_iter()
            .chain(HEADLAND_GROVES)
            .filter(|(_, _, _, tree)| *tree)
            .count();
    let count = (tree_count + map.bushes.len()) as i64;
    let duration_ms = start.elapsed().as_secs_f64() * 1_000.0;
    span.attribute("foliage.plants", count);
    span.attribute("foliage.triangles", triangles as i64);
    if let Some(meter) = gotel::process::meter("crosswinds") {
        meter
            .f64_histogram("foliage.prepare.duration")
            .with_unit("ms")
            .build()
            .record(duration_ms, &[]);
        commands.insert_resource(BrushCounter(
            meter.u64_counter("foliage.bush.brushes").build(),
        ));
    }
    let _guard = span.context().attach();
    info!(
        name: PREPARE,
        { foliage.plants = count, foliage.triangles = triangles as i64, duration_ms },
        "Campaign headland foliage prepared"
    );
    span.finish("ready", None);
}

pub(crate) fn animate(
    time: Res<Time>,
    game: Res<Game>,
    screen: Res<State<Screen>>,
    counter: Option<Res<BrushCounter>>,
    roots: Query<&Transform, Without<Foliage>>,
    mut foliage: Query<(&ChildOf, &mut Foliage, &mut Transform)>,
) {
    if MapLayer::current(&game, *screen.get()) != MapLayer::Campaign {
        return;
    }

    // Sample the gust once, so every plant leans along the same world-space
    // vector at the same instant. The envelope leaves a lull between gusts.
    let wind = wind_at(time.elapsed_secs());
    let live = screen.get().match_is_live();
    let heroes = game
        .0
        .visible_heroes(game.0.hero.team)
        .filter(|hero| hero.health > 0.0)
        .map(|hero| {
            (
                Vec3::from_array(hero.previous_position().to_array()),
                Vec3::from_array(hero.position.to_array()),
            )
        });
    let minions = game
        .0
        .minions()
        .iter()
        .filter(|minion| minion.health > 0.0)
        .map(|minion| {
            (
                Vec3::from_array(minion.previous_position().to_array()),
                Vec3::from_array(minion.position.to_array()),
            )
        });

    let mut contacts = 0;
    for (parent, mut plant, mut transform) in &mut foliage {
        let bush = plant.radius > 0.0;
        if bush {
            let mut target = Vec2::ZERO;
            if live && let Ok(root) = roots.get(parent.parent()) {
                for (start, end) in heroes.clone().chain(minions.clone()) {
                    target += brush_lean(root.translation, plant.radius, start, end);
                }
            }
            let brushed = target != Vec2::ZERO;
            contacts += u64::from(brushed && !plant.brushed);
            plant.brushed = brushed;
            let response_hz = if brushed { 13.0 } else { 5.0 };
            let blend = 1.0 - (-response_hz * time.delta_secs()).exp();
            plant.bend = plant.bend.lerp(target.clamp_length_max(0.23), blend);
        }
        let lean = wind * if bush { 1.10 } else { 0.75 } + plant.bend;
        transform.rotation =
            Quat::from_scaled_axis(Vec3::new(lean.y, 0.0, -lean.x)) * plant.rotation;
    }
    if contacts > 0
        && let Some(counter) = counter
    {
        counter.0.add(contacts, &[]);
    }
}

fn wind_at(seconds: f32) -> Vec2 {
    let phase = seconds * TAU / 8.4;
    let gust = phase.sin().max(0.0).powi(2);
    WIND_DIRECTION * (gust * (0.063 + 0.018 * (seconds * 4.2).sin()))
}

fn brush_lean(base: Vec3, radius: f32, start: Vec3, end: Vec3) -> Vec2 {
    let step = end.xz() - start.xz();
    let distance = step.length();
    // A respawn or a large network correction isn't a walk through the bush.
    if !(0.012..=5.0).contains(&distance) {
        return Vec2::ZERO;
    }
    let fraction = ((base.xz() - start.xz()).dot(step) / step.length_squared()).clamp(0.0, 1.0);
    let nearest = start.lerp(end, fraction);
    if nearest.y - base.y > 2.0 || nearest.y < base.y - 0.35 {
        return Vec2::ZERO;
    }
    let depth = (1.0 - nearest.xz().distance(base.xz()) / radius).clamp(0.0, 1.0);
    (step / distance) * (0.25 * depth.sqrt())
}

fn plant(tree: bool, seed: u32) -> (Geometry, Geometry, f32) {
    let mut rng = Random(seed + 1);
    let mut wood = Geometry::default();
    let mut crown = Geometry::default();
    let pivot = if tree { 2.18 } else { 0.09 };
    let bark = if tree {
        Vec3::new(0.20, 0.122, 0.085)
    } else {
        Vec3::new(0.15, 0.097, 0.052)
    };
    let trunk = [
        (Vec3::new(0.0, -0.12, 0.0), 0.32),
        (Vec3::new(0.0, 0.21, 0.0), 0.22),
        (Vec3::new(-0.14, 1.05, 0.08), 0.15),
        (Vec3::new(-0.02, 2.04, 0.14), 0.11),
        (Vec3::new(0.21, 3.0, 0.17), 0.058),
        (Vec3::new(0.27, 3.79, 0.12), 0.014),
    ];
    if tree {
        wood.branch(&trunk, bark, 14);
    }

    let palette = match seed % 5 {
        0 | 2 => [Vec3::new(0.024, 0.135, 0.088), Vec3::new(0.28, 0.54, 0.21)],
        1 => [Vec3::new(0.036, 0.13, 0.057), Vec3::new(0.59, 0.64, 0.16)],
        3 => [Vec3::new(0.17, 0.073, 0.035), Vec3::new(0.83, 0.36, 0.067)],
        _ => [Vec3::new(0.018, 0.115, 0.114), Vec3::new(0.19, 0.49, 0.34)],
    };
    let offset = rng.next() * TAU;
    for index in 0..7 {
        let angle = offset + index as f32 * 2.39996;
        let heading = Vec3::new(angle.cos(), 0.0, angle.sin());
        let high = index as f32 / 6.0;
        let spread = if tree {
            1.85 - 0.97 * high
        } else {
            0.89 - 0.53 * high
        };
        let height = if tree {
            2.77 + 1.40 * high
        } else {
            0.46 + 0.65 * high
        };
        let center = heading * (spread * rng.range(0.81, 1.12)) + Vec3::Y * height;
        let start = if tree {
            trunk[2 + index / 3].0
        } else {
            Vec3::ZERO
        };
        let elbow = start.lerp(center, 0.53) - Vec3::Y * 0.14;
        wood.branch(
            &[
                (start, if tree { 0.087 } else { 0.032 }),
                (elbow, if tree { 0.048 } else { 0.018 }),
                (center, 0.008),
            ],
            bark,
            9,
        );

        // Smaller lobes overlap at the branch tips and leave gaps between boughs.
        let lobe = if tree {
            Vec3::new(0.91, 0.64, 0.77)
        } else {
            Vec3::new(0.60, 0.40, 0.58)
        };
        let sides = Vec3::new(-heading.z, 0.0, heading.x);
        for side in [-1.0, 1.0] {
            let tip = center + sides * (lobe.x * 0.54 * side) + heading * rng.range(-0.25, 0.23);
            wood.branch(
                &[(elbow, 0.034 * if tree { 1.0 } else { 0.43 }), (tip, 0.005)],
                bark,
                6,
            );
            for _ in 0..if tree { 155 } else { 93 } {
                let radial = rng.direction();
                let density = rng.range(0.43, 1.0).cbrt();
                let origin = tip + radial * lobe * density - Vec3::Y * pivot;
                let green =
                    (0.28 + radial.y * 0.26 + high * 0.19 + rng.range(-0.24, 0.32)).clamp(0.0, 1.0);
                let color = palette[0].lerp(palette[1], green);
                let facing =
                    (radial * 0.67 + Vec3::Y * 0.73 + rng.direction() * 0.47).normalize_or_zero();
                let length = if tree {
                    rng.range(0.13, 0.38)
                } else {
                    rng.range(0.11, 0.28)
                };
                crown.leaf(origin, facing, rng.next() * TAU, length, color);
            }
        }
    }
    (wood, crown, pivot)
}

#[derive(Default)]
struct Geometry {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    uv: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl Geometry {
    fn vertex(&mut self, position: Vec3, normal: Vec3, color: Vec3, uv: [f32; 2]) {
        self.positions.push(position.to_array());
        self.normals.push(normal.to_array());
        self.colors.push(color.extend(1.0).to_array());
        self.uv.push(uv);
    }

    fn branch(&mut self, rings: &[(Vec3, f32)], color: Vec3, sides: u32) {
        let first = self.positions.len() as u32;
        let axis = (rings[rings.len() - 1].0 - rings[0].0).normalize();
        let across = axis.cross(Vec3::X).normalize();
        let side = axis.cross(across);
        let stride = sides + 1;
        let mut height = 0.0;
        for (ring, &(center, radius)) in rings.iter().enumerate() {
            if ring > 0 {
                height += center.distance(rings[ring - 1].0);
            }
            for index in 0..=sides {
                let u = index as f32 / sides as f32;
                let angle = u * TAU;
                let (sin, cos) = angle.sin_cos();
                let radial = across * cos + side * sin;
                let ridge = 0.83 + 0.13 * (3.0 * angle).cos() + 0.08 * (7.0 * angle).sin();
                self.vertex(
                    center + radius * ridge * radial,
                    radial,
                    color * (0.76 + 0.33 * ridge),
                    [u, height * 0.65],
                );
                if ring > 0 && index < sides {
                    let a = first + ring as u32 * stride + index;
                    self.indices
                        .extend([a - stride, a - stride + 1, a, a, a - stride + 1, a + 1]);
                }
            }
        }
    }

    fn leaf(&mut self, origin: Vec3, normal: Vec3, angle: f32, length: f32, color: Vec3) {
        let first = self.positions.len() as u32;
        let basis = normal.any_orthonormal_vector();
        let axis = Quat::from_axis_angle(normal, angle) * basis;
        let side = axis.cross(normal);
        // Seven vertices describe a folded, pointed leaf, with its brightest
        // color at the tip and a raised center rib catching oblique light.
        for (across, along, lift) in [
            (0.0, 0.0, 0.0),
            (-0.22, 0.28, 0.0),
            (0.22, 0.28, 0.0),
            (0.0, 0.44, 0.14),
            (-0.18, 0.66, 0.02),
            (0.18, 0.66, 0.02),
            (0.0, 1.0, -0.13),
        ] {
            let position = origin + length * (axis * along + side * across + normal * lift);
            let curved_normal = (normal + across * 2.2 * side + along * 0.28 * axis).normalize();
            self.vertex(
                position,
                curved_normal,
                color * (0.72 + 0.43 * along),
                [0.5 + across * 2.0, along],
            );
        }
        self.indices
            .extend([0, 2, 3, 0, 3, 1, 2, 5, 3, 1, 3, 4, 3, 5, 6, 3, 6, 4].map(|i| first + i));
    }

    fn triangles(&self) -> usize {
        self.indices.len() / 3
    }

    fn mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

fn surface_texture(leaf: bool) -> Image {
    const SIZE: u32 = 128;
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    let mut rng = Random(57);
    for y in 0..SIZE {
        let v = y as f32 / SIZE as f32;
        for x in 0..SIZE {
            let u = x as f32 / SIZE as f32;
            let grain = rng.range(-0.029, 0.029);
            let tone = if leaf {
                let rib = (-(u - 0.5).abs() * 62.0).exp();
                let veins = (TAU * (v * 9.0 - (u - 0.5).abs() * 4.5))
                    .cos()
                    .max(0.0)
                    .powi(8);
                0.80 + 0.07 * v + 0.095 * rib + 0.06 * veins + grain
            } else {
                let warp = 0.43 * (TAU * v).sin() + 0.13 * (TAU * (u * 9.0 + v * 3.0)).sin();
                let ridges = (TAU * u * 19.0 + warp).cos();
                let fissure = (TAU * u * 11.0 - warp).cos().max(0.0).powi(9);
                0.76 + 0.15 * ridges - 0.21 * fissure + grain
            };
            let channel = (tone.clamp(0.0, 1.0) * 255.0) as u8;
            pixels.extend([channel, channel, channel, 255]);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    let mut sampler = bevy::image::ImageSamplerDescriptor::linear();
    sampler.address_mode_u = bevy::image::ImageAddressMode::Repeat;
    sampler.address_mode_v = bevy::image::ImageAddressMode::Repeat;
    image.sampler = ImageSampler::Descriptor(sampler);
    build_mips(&mut image);
    image
}

struct Random(u32);

impl Random {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0
    }

    fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.next()
    }

    fn direction(&mut self) -> Vec3 {
        let y = self.range(-1.0, 1.0);
        let (sin, cos) = self.range(-PI, PI).sin_cos();
        let radius = (1.0 - y * y).sqrt();
        Vec3::new(cos * radius, y, sin * radius)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bushes_bend_with_crossing_direction_and_ignore_jumps_and_warps() {
        let entry = Vec3::new(-1.1, 0.8, 0.0);
        let exit = Vec3::new(1.1, 0.8, 0.0);
        let forward = brush_lean(Vec3::ZERO, 1.0, entry, exit);
        assert!(forward.x > 0.2);
        assert_eq!(forward, -brush_lean(Vec3::ZERO, 1.0, exit, entry));
        assert_eq!(brush_lean(Vec3::ZERO, 1.0, entry, entry), Vec2::ZERO);
        assert_eq!(
            brush_lean(Vec3::ZERO, 1.0, entry + Vec3::Y * 3.0, exit + Vec3::Y * 3.0),
            Vec2::ZERO
        );
        assert_eq!(
            brush_lean(Vec3::ZERO, 1.0, entry * 4.0, exit * 4.0),
            Vec2::ZERO
        );
    }

    #[test]
    fn wind_has_a_gust_and_a_lull() {
        assert!(wind_at(2.1).dot(WIND_DIRECTION) > 0.04);
        assert_eq!(wind_at(6.3), Vec2::ZERO);
    }
}
