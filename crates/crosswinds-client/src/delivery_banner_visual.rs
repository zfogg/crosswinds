//! Presentation for Grand Opening's authoritative banner and delivery zone.

use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
    time::SystemTime,
};

use bevy::{
    asset::{RenderAssetUsages, io::embedded::EmbeddedAssetRegistry},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use crosswinds_sim::HeroInstanceId;
use gotel::opentelemetry::{Context, KeyValue, metrics::Counter, trace::SpanKind};

use crate::{Game, menu::LiveMatch};

pub struct DeliveryBannerVisual;

impl Plugin for DeliveryBannerVisual {
    fn build(&self, app: &mut App) {
        app.world()
            .resource::<EmbeddedAssetRegistry>()
            .insert_asset(
                PathBuf::new(),
                Path::new("shaders/grand_opening.wesl"),
                include_bytes!("../../../assets/shaders/grand_opening.wesl").as_slice(),
            );
        app.add_plugins(MaterialPlugin::<DeliveryMaterial>::default())
            .add_systems(Startup, create_assets)
            .add_systems(
                Update,
                (sync_banners, animate_banner, draw_zone).run_if(in_state(LiveMatch)),
            )
            .add_systems(OnExit(LiveMatch), clear_banners);
    }
}

#[derive(Resource)]
struct BannerAssets {
    pole: Handle<Mesh>,
    cloth: Handle<Mesh>,
    gem: Handle<Mesh>,
    gold: Handle<StandardMaterial>,
    mint: Handle<StandardMaterial>,
    pink: Handle<StandardMaterial>,
    floor: Handle<DeliveryMaterial>,
    curtain: Handle<DeliveryMaterial>,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct DeliveryMaterial {
    #[uniform(0)]
    curtain: f32,
}

impl Material for DeliveryMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://shaders/grand_opening.wesl".into()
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

#[derive(Component)]
pub(crate) struct Banner(pub(crate) HeroInstanceId);

#[derive(Component)]
struct BannerCloth;

#[derive(Component)]
struct BannerOutline {
    shortcut: bool,
}

#[derive(Component)]
struct DeliverySurface {
    curtain: bool,
}

fn record_visual(state: &'static str) {
    static CHANGES: OnceLock<Counter<u64>> = OnceLock::new();
    if let Some(meter) = gotel::process::meter("crosswinds") {
        CHANGES
            .get_or_init(|| {
                meter
                    .u64_counter("game.delivery_zone_visual_changes")
                    .build()
            })
            .add(1, &[KeyValue::new("state", state)]);
    }
    let span = gotel::process::Span::at(
        "game.delivery_zone_visual",
        SpanKind::Internal,
        &Context::current(),
        SystemTime::now(),
    );
    span.attribute("state", state);
    let _guard = span.context().attach();
    info!(name: "game.delivery_zone_visual", state, "game.delivery_zone_visual");
    span.finish(state, None);
}

fn create_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut delivery_materials: ResMut<Assets<DeliveryMaterial>>,
) {
    commands.insert_resource(BannerAssets {
        pole: meshes.add(Cylinder::new(0.055, 2.4)),
        cloth: meshes.add(Cuboid::new(0.95, 0.62, 0.07)),
        gem: meshes.add(Sphere::new(0.17).mesh().uv(16, 12)),
        gold: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.72, 0.28),
            metallic: 0.42,
            perceptual_roughness: 0.38,
            ..default()
        }),
        mint: materials.add(StandardMaterial {
            base_color: Color::srgb(0.13, 0.83, 0.73),
            perceptual_roughness: 0.65,
            ..default()
        }),
        pink: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.37, 0.55),
            perceptual_roughness: 0.65,
            ..default()
        }),
        floor: delivery_materials.add(DeliveryMaterial { curtain: 0.0 }),
        curtain: delivery_materials.add(DeliveryMaterial { curtain: 1.0 }),
    });
}

fn sync_banners(
    mut commands: Commands,
    game: Res<Game>,
    assets: Res<BannerAssets>,
    mut banners: Query<(Entity, &Banner, &mut Transform, &mut BannerOutline)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: Query<(&ChildOf, &DeliverySurface, &mut Mesh3d)>,
) {
    for (entity, banner, mut transform, mut outline) in &mut banners {
        if let Some(zone) = game.0.delivery_zones().iter().find(|zone| {
            zone.owner == banner.0 && game.0.can_scout_delivery_zone(game.0.hero.team, zone)
        }) {
            if transform.translation != zone.center || outline.shortcut != game.0.shortcut_active()
            {
                outline.shortcut = game.0.shortcut_active();
                for (_, surface, mut mesh) in surfaces
                    .iter_mut()
                    .filter(|(parent, _, _)| parent.parent() == entity)
                {
                    mesh.0 = meshes.add(delivery_mesh(
                        &game.0,
                        zone.center,
                        zone.radius,
                        surface.curtain,
                    ));
                }
            }
            transform.translation = zone.center;
        } else {
            commands.entity(entity).despawn();
            record_visual("hidden");
        }
    }
    for zone in game.0.delivery_zones() {
        if !game.0.can_scout_delivery_zone(game.0.hero.team, zone)
            || banners
                .iter()
                .any(|(_, banner, _, _)| banner.0 == zone.owner)
        {
            continue;
        }
        record_visual("shown");
        commands
            .spawn((
                Banner(zone.owner),
                crate::cel_shading::CelShadeRoot,
                BannerOutline {
                    shortcut: game.0.shortcut_active(),
                },
                Transform::from_translation(zone.center),
                Visibility::default(),
            ))
            .with_children(|root| {
                for (curtain, material) in [(false, &assets.floor), (true, &assets.curtain)] {
                    root.spawn((
                        DeliverySurface { curtain },
                        crate::cel_shading::NoCelShade,
                        Mesh3d(meshes.add(delivery_mesh(
                            &game.0,
                            zone.center,
                            zone.radius,
                            curtain,
                        ))),
                        MeshMaterial3d(material.clone()),
                        Transform::default(),
                    ));
                }
                root.spawn((
                    Mesh3d(assets.pole.clone()),
                    MeshMaterial3d(assets.gold.clone()),
                    Transform::from_xyz(0.0, 1.2, 0.0),
                ));
                // The courier's rounded parcel is also the banner's damageable body.
                root.spawn((
                    Mesh3d(assets.gem.clone()),
                    MeshMaterial3d(assets.mint.clone()),
                    Transform::from_xyz(0.0, 1.0, 0.0)
                        .with_scale(Vec3::splat(crosswinds_sim::DELIVERY_BANNER_RADIUS / 0.17)),
                ));
                root.spawn((
                    Mesh3d(assets.gem.clone()),
                    MeshMaterial3d(assets.pink.clone()),
                    Transform::from_xyz(0.0, 2.52, 0.0),
                ));
                root.spawn((
                    BannerCloth,
                    Mesh3d(assets.cloth.clone()),
                    MeshMaterial3d(assets.mint.clone()),
                    Transform::from_xyz(0.48, 1.97, 0.0),
                ));
                root.spawn((
                    Mesh3d(assets.gem.clone()),
                    MeshMaterial3d(assets.gold.clone()),
                    Transform::from_xyz(0.48, 1.97, 0.06).with_scale(Vec3::splat(0.48)),
                ));
            });
    }
}

fn animate_banner(time: Res<Time>, mut cloth: Query<&mut Transform, With<BannerCloth>>) {
    for mut transform in &mut cloth {
        transform.rotation = Quat::from_rotation_y((time.elapsed_secs() * 3.0).sin() * 0.12)
            * Quat::from_rotation_z((time.elapsed_secs() * 2.2).sin() * 0.04);
    }
}

/// Build both meshes from the authoritative circular radius, omitting unsupported ground.
fn delivery_mesh(
    game: &crosswinds_sim::MatchState,
    center: Vec3,
    radius: f32,
    curtain: bool,
) -> Mesh {
    const SECTORS: u32 = 64;
    const BANDS: u32 = 8;
    let mut positions = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();
    let sample = |fraction: f32, turn: f32| {
        let angle = turn * std::f32::consts::TAU;
        let point = center + Vec3::new(angle.cos(), 0.0, angle.sin()) * radius * fraction;
        game.terrain()
            .ground_point(point, game.shortcut_active())
            .filter(|ground| (ground.y - center.y).abs() <= 3.0)
    };
    let samples: Vec<Vec<Option<Vec3>>> = (0..=if curtain { 0 } else { BANDS })
        .map(|band| {
            let fraction = if curtain {
                1.0
            } else {
                band as f32 / BANDS as f32
            };
            (0..=SECTORS)
                .map(|sector| sample(fraction, sector as f32 / SECTORS as f32))
                .collect()
        })
        .collect();
    let mut quad = |points: [Vec3; 4], coords: [[f32; 2]; 4]| {
        let base = positions.len() as u32;
        positions.extend(points.map(|p| (p - center).to_array()));
        uvs.extend(coords);
        // Both faces are visible, including from inside the perimeter.
        indices.extend([
            base,
            base + 1,
            base + 2,
            base,
            base + 2,
            base + 3,
            base + 2,
            base + 1,
            base,
            base + 3,
            base + 2,
            base,
        ]);
    };
    for sector in 0..SECTORS {
        let a = sector as f32 / SECTORS as f32;
        let b = (sector + 1) as f32 / SECTORS as f32;
        if curtain {
            if let (Some(p), Some(q)) =
                (samples[0][sector as usize], samples[0][sector as usize + 1])
            {
                let p = p + Vec3::Y * 0.08;
                let q = q + Vec3::Y * 0.08;
                quad(
                    [p, q, q + Vec3::Y * 1.4, p + Vec3::Y * 1.4],
                    [[a, 0.0], [b, 0.0], [b, 1.0], [a, 1.0]],
                );
            }
        } else {
            for band in 0..BANDS {
                let inner = band as f32 / BANDS as f32;
                let outer = (band + 1) as f32 / BANDS as f32;
                if let (Some(p), Some(q), Some(r), Some(s)) = (
                    samples[band as usize][sector as usize],
                    samples[band as usize + 1][sector as usize],
                    samples[band as usize + 1][sector as usize + 1],
                    samples[band as usize][sector as usize + 1],
                ) {
                    quad(
                        [
                            p + Vec3::Y * 0.07,
                            q + Vec3::Y * 0.07,
                            r + Vec3::Y * 0.07,
                            s + Vec3::Y * 0.07,
                        ],
                        [[inner, a], [outer, a], [outer, b], [inner, b]],
                    );
                }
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
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

fn draw_zone(game: Res<Game>, mut gizmos: Gizmos) {
    for zone in game.0.delivery_zones() {
        let Some((direction, progress)) = zone.gust_front() else {
            continue;
        };
        if !game.0.can_scout_delivery_zone(game.0.hero.team, zone) {
            continue;
        }
        let across = Vec3::new(-direction.z, 0.0, direction.x);
        let half_width = (zone.radius * zone.radius - progress * progress)
            .max(0.0)
            .sqrt();
        let mut previous = None;
        for index in 0..=20 {
            let lateral = (index as f32 / 10.0 - 1.0) * half_width;
            let point = zone.center + direction * progress + across * lateral;
            let ground = game
                .0
                .terrain()
                .ground_point(point, game.0.shortcut_active());
            if let (Some(from), Some(to)) = (previous, ground) {
                gizmos.line(
                    from + Vec3::Y * 0.2,
                    to + Vec3::Y * 0.2,
                    Color::srgba(0.72, 1.0, 0.86, 0.95),
                );
                gizmos.line(
                    from + Vec3::Y * 0.8,
                    to + Vec3::Y * 0.8,
                    Color::srgba(1.0, 0.78, 0.35, 0.75),
                );
            }
            previous = ground;
        }
    }
}

fn clear_banners(mut commands: Commands, banners: Query<Entity, With<Banner>>) {
    for entity in &banners {
        commands.entity(entity).despawn();
        record_visual("hidden");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosswinds_sim::{HeroId, MatchState};

    #[test]
    fn delivery_surfaces_follow_the_authoritative_radius_and_have_height() {
        let game = MatchState::arena_practice_with_seed(HeroId::Pip, 0);
        let center = game.terrain().ground_point(Vec3::ZERO, false).unwrap();
        let radius = 7.0;
        let floor = delivery_mesh(&game, center, radius, false);
        let curtain = delivery_mesh(&game, center, radius, true);
        for (mesh, is_curtain) in [(&floor, false), (&curtain, true)] {
            let vertices = mesh
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .unwrap()
                .as_float3()
                .unwrap();
            assert!(!vertices.is_empty());
            for position in vertices {
                let horizontal = Vec2::new(position[0], position[2]).length();
                assert!(horizontal <= radius + 0.001);
                if is_curtain {
                    assert!((horizontal - radius).abs() < 0.001);
                }
            }
            if is_curtain {
                let (low, high) = vertices
                    .iter()
                    .map(|p| p[1])
                    .fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), y| {
                        (low.min(y), high.max(y))
                    });
                assert!(high - low >= 1.39);
            }
        }
    }
}
