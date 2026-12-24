//! Presentation for Grand Opening's authoritative banner and delivery zone.

use bevy::prelude::*;
use crosswinds_sim::HeroInstanceId;

use crate::{Game, menu::LiveMatch};

pub struct DeliveryBannerVisual;

impl Plugin for DeliveryBannerVisual {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, create_assets)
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
}

#[derive(Component)]
pub(crate) struct Banner(pub(crate) HeroInstanceId);

#[derive(Component)]
struct BannerCloth;

#[derive(Component)]
struct BannerOutline {
    edges: Vec<(Vec3, Vec3)>,
    shortcut: bool,
}

fn create_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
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
    });
}

fn sync_banners(
    mut commands: Commands,
    game: Res<Game>,
    assets: Res<BannerAssets>,
    mut banners: Query<(Entity, &Banner, &mut Transform, &mut BannerOutline)>,
) {
    for (entity, banner, mut transform, mut outline) in &mut banners {
        if let Some(zone) = game.0.delivery_zones().iter().find(|zone| {
            zone.owner == banner.0 && game.0.can_scout_delivery_zone(game.0.hero.team, zone)
        }) {
            if transform.translation != zone.center || outline.shortcut != game.0.shortcut_active()
            {
                *outline = zone_outline(&game.0, zone.center, zone.radius);
            }
            transform.translation = zone.center;
        } else {
            commands.entity(entity).despawn();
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
        commands
            .spawn((
                Banner(zone.owner),
                crate::cel_shading::CelShadeRoot,
                zone_outline(&game.0, zone.center, zone.radius),
                Transform::from_translation(zone.center),
                Visibility::default(),
            ))
            .with_children(|root| {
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

fn zone_outline(game: &crosswinds_sim::MatchState, center: Vec3, radius: f32) -> BannerOutline {
    let mut result = Vec::new();
    let mut previous = None;
    for index in 0..=64 {
        let angle = std::f32::consts::TAU * index as f32 / 64.0;
        let point = center + Vec3::new(angle.cos(), 0.0, angle.sin()) * radius;
        let ground = game.terrain().ground_point(point, game.shortcut_active());
        if let (Some(from), Some(to)) = (previous, ground) {
            result.push((from + Vec3::Y * 0.08, to + Vec3::Y * 0.08));
        }
        previous = ground;
    }
    BannerOutline {
        edges: result,
        shortcut: game.shortcut_active(),
    }
}

fn draw_zone(
    outlines: Query<&BannerOutline>,
    game: Res<Game>,
    time: Res<Time>,
    mut gizmos: Gizmos,
) {
    let pulse = 0.7 + 0.2 * (time.elapsed_secs() * 2.0).sin();
    for outline in &outlines {
        for &(from, to) in &outline.edges {
            gizmos.line(from, to, Color::srgba(0.32, 1.0, 0.79, pulse));
        }
    }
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
    }
}
