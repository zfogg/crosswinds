//! 3D presentation for placed [`StormWard`]s and replicated [`TacticalPing`] world beacons.

use std::collections::HashMap;

use bevy::prelude::*;
use crosswinds_protocol::PingKind;
use crosswinds_sim::{StormWard, Team, WardKind};

use crate::{Game, menu::LiveMatch, spectator::SpectatorState, team_hud::TeamSignals};

pub(crate) struct WardVisual;

impl Plugin for WardVisual {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, create_assets)
            .add_systems(
                Update,
                (sync_wards, draw_ward_rings, draw_ping_beacons).run_if(in_state(LiveMatch)),
            )
            .add_systems(OnExit(LiveMatch), clear_wards);
    }
}

#[derive(Resource)]
struct WardAssets {
    post: Handle<Mesh>,
    sight_crystal: Handle<Mesh>,
    sentry_crystal: Handle<Mesh>,
    post_material: Handle<StandardMaterial>,
    friendly_sight: Handle<StandardMaterial>,
    friendly_sight_stealthed: Handle<StandardMaterial>,
    enemy_sight: Handle<StandardMaterial>,
    friendly_sentry: Handle<StandardMaterial>,
    enemy_sentry: Handle<StandardMaterial>,
}

#[derive(Component)]
struct WardMarker {
    id: u32,
    kind: WardKind,
    hostile: bool,
    stealthed: bool,
}

#[derive(Component)]
struct WardCrystal;

fn create_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(WardAssets {
        post: meshes.add(Cylinder::new(0.06, 0.95)),
        sight_crystal: meshes.add(Sphere::new(0.18).mesh().uv(16, 12)),
        sentry_crystal: meshes.add(Cuboid::new(0.26, 0.34, 0.26)),
        post_material: materials.add(StandardMaterial {
            base_color: Color::srgb(0.28, 0.31, 0.36),
            metallic: 0.45,
            perceptual_roughness: 0.42,
            ..default()
        }),
        friendly_sight: materials.add(StandardMaterial {
            base_color: Color::srgb(0.22, 0.88, 0.96),
            emissive: LinearRgba::rgb(0.20, 1.35, 1.65),
            perceptual_roughness: 0.25,
            ..default()
        }),
        friendly_sight_stealthed: materials.add(StandardMaterial {
            base_color: Color::srgba(0.32, 0.85, 0.95, 0.48),
            emissive: LinearRgba::rgb(0.12, 0.70, 0.90),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.30,
            ..default()
        }),
        enemy_sight: materials.add(StandardMaterial {
            base_color: Color::srgb(0.96, 0.28, 0.24),
            emissive: LinearRgba::rgb(1.45, 0.25, 0.18),
            perceptual_roughness: 0.25,
            ..default()
        }),
        friendly_sentry: materials.add(StandardMaterial {
            base_color: Color::srgb(0.76, 0.44, 1.0),
            emissive: LinearRgba::rgb(1.10, 0.45, 1.80),
            perceptual_roughness: 0.22,
            ..default()
        }),
        enemy_sentry: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.36, 0.62),
            emissive: LinearRgba::rgb(1.65, 0.32, 0.78),
            perceptual_roughness: 0.22,
            ..default()
        }),
    });
}

fn ward_visible(
    game: &crosswinds_sim::MatchState,
    spectator: Option<&SpectatorState>,
    ward: &StormWard,
) -> bool {
    if !ward.is_active() {
        return false;
    }
    if let Some(spec) = spectator.filter(|s| s.active) {
        return spec
            .fog_team()
            .is_none_or(|team| game.can_team_see_ward(team, ward));
    }
    game.can_team_see_ward(game.hero.team, ward)
}

fn crystal_material(
    assets: &WardAssets,
    kind: WardKind,
    hostile: bool,
    stealthed: bool,
) -> Handle<StandardMaterial> {
    match (kind, hostile, stealthed) {
        (WardKind::Sight, false, true) => assets.friendly_sight_stealthed.clone(),
        (WardKind::Sight, false, false) => assets.friendly_sight.clone(),
        (WardKind::Sight, true, _) => assets.enemy_sight.clone(),
        (WardKind::Sentry, false, _) => assets.friendly_sentry.clone(),
        (WardKind::Sentry, true, _) => assets.enemy_sentry.clone(),
    }
}

fn sync_wards(
    mut commands: Commands,
    game: Res<Game>,
    assets: Res<WardAssets>,
    spectator: Option<Res<SpectatorState>>,
    mut existing: Query<(Entity, &mut WardMarker, &mut Transform)>,
    mut crystals: Query<(&ChildOf, &mut MeshMaterial3d<StandardMaterial>), With<WardCrystal>>,
) {
    let viewer_team = spectator
        .as_deref()
        .filter(|s| s.active)
        .map_or(game.0.hero.team, |spec| {
            spec.fog_team().unwrap_or(Team::Tide)
        });
    let mut active_by_id: HashMap<u32, &StormWard> = HashMap::new();
    for ward in game.0.wards() {
        if ward_visible(&game.0, spectator.as_deref(), ward) {
            active_by_id.insert(ward.id, ward);
        }
    }

    let mut seen = HashMap::new();
    for (entity, mut marker, mut transform) in &mut existing {
        if let Some(ward) = active_by_id.get(&marker.id) {
            seen.insert(marker.id, entity);
            transform.translation = Vec3::from_array(ward.center.to_array());
            let hostile = ward.team != viewer_team;
            let stealthed = ward.is_stealthed();
            if marker.hostile != hostile
                || marker.stealthed != stealthed
                || marker.kind != ward.kind
            {
                marker.hostile = hostile;
                marker.stealthed = stealthed;
                marker.kind = ward.kind;
                let mat = crystal_material(&assets, ward.kind, hostile, stealthed);
                for (parent, mut mesh_mat) in &mut crystals {
                    if parent.parent() == entity {
                        mesh_mat.0 = mat.clone();
                    }
                }
            }
        } else {
            commands.entity(entity).despawn();
        }
    }

    for (id, ward) in active_by_id {
        if seen.contains_key(&id) {
            continue;
        }
        let hostile = ward.team != viewer_team;
        let stealthed = ward.is_stealthed();
        let crystal_mesh = match ward.kind {
            WardKind::Sight => assets.sight_crystal.clone(),
            WardKind::Sentry => assets.sentry_crystal.clone(),
        };
        let crystal_mat = crystal_material(&assets, ward.kind, hostile, stealthed);
        commands
            .spawn((
                WardMarker {
                    id,
                    kind: ward.kind,
                    hostile,
                    stealthed,
                },
                Transform::from_translation(Vec3::from_array(ward.center.to_array())),
                Visibility::Visible,
            ))
            .with_children(|parent| {
                parent.spawn((
                    Mesh3d(assets.post.clone()),
                    MeshMaterial3d(assets.post_material.clone()),
                    Transform::from_xyz(0.0, 0.48, 0.0),
                ));
                parent.spawn((
                    WardCrystal,
                    Mesh3d(crystal_mesh),
                    MeshMaterial3d(crystal_mat),
                    Transform::from_xyz(
                        0.0,
                        if ward.kind == WardKind::Sentry {
                            1.05
                        } else {
                            0.98
                        },
                        0.0,
                    ),
                ));
            });
    }
}

fn draw_ward_rings(
    game: Res<Game>,
    time: Res<Time<Real>>,
    spectator: Option<Res<SpectatorState>>,
    mut gizmos: Gizmos,
) {
    let viewer_team = spectator
        .as_deref()
        .filter(|s| s.active)
        .map_or(game.0.hero.team, |spec| {
            spec.fog_team().unwrap_or(Team::Tide)
        });
    let pulse = 0.5 + 0.5 * (time.elapsed_secs() * 3.0).sin();
    for ward in game.0.wards() {
        if !ward_visible(&game.0, spectator.as_deref(), ward) {
            continue;
        }
        let center = Vec3::from_array(ward.center.to_array()) + Vec3::Y * 0.08;
        let hostile = ward.team != viewer_team;
        let ring_color = match (ward.kind, hostile) {
            (WardKind::Sight, false) => Color::srgba(0.25, 0.85, 0.95, 0.35),
            (WardKind::Sight, true) => Color::srgba(0.95, 0.30, 0.25, 0.55),
            (WardKind::Sentry, false) => Color::srgba(0.76, 0.44, 1.0, 0.45 + 0.15 * pulse),
            (WardKind::Sentry, true) => Color::srgba(1.0, 0.36, 0.62, 0.55),
        };
        let rot = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        gizmos.circle(Isometry3d::new(center, rot), 0.75, ring_color);
        if !hostile || ward.kind == WardKind::Sentry {
            gizmos.circle(
                Isometry3d::new(center, rot),
                ward.radius,
                ring_color.with_alpha(0.16),
            );
        }
    }
}

pub(crate) fn ping_color(kind: PingKind) -> Color {
    match kind {
        PingKind::Alert => Color::srgb(0.98, 0.94, 0.58),
        PingKind::EnemyMissing => Color::srgb(1.0, 0.82, 0.24),
        PingKind::OnMyWay => Color::srgb(0.45, 0.94, 0.86),
        PingKind::AssistMe => Color::srgb(0.42, 0.78, 1.0),
        PingKind::Retreat => Color::srgb(1.0, 0.42, 0.36),
        PingKind::ContestObjective => Color::srgb(1.0, 0.58, 0.78),
    }
}

fn draw_ping_beacons(time: Res<Time<Real>>, signals: Res<TeamSignals>, mut gizmos: Gizmos) {
    let now = time.elapsed_secs_f64();
    let rot = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    for (ping, age) in signals.active_pings(now) {
        let life = (1.0 - (age as f32 / 4.5)).clamp(0.0, 1.0);
        let base = Vec3::from_array(ping.world_pos) + Vec3::Y * 0.12;
        let color = ping_color(ping.kind).with_alpha(0.85 * life);
        // Vertical glowing beacon beam.
        gizmos.line(base, base + Vec3::Y * (4.5 + 1.5 * life), color);
        // Expanding ground ripple rings.
        let ripple = ((age as f32 * 1.4) % 1.0) * 3.8 + 0.4;
        gizmos.circle(
            Isometry3d::new(base, rot),
            ripple,
            color.with_alpha((1.0 - ripple / 4.2).max(0.0) * life),
        );
        gizmos.circle(Isometry3d::new(base, rot), 0.75, color);
    }
}

fn clear_wards(mut commands: Commands, wards: Query<Entity, With<WardMarker>>) {
    for entity in &wards {
        commands.entity(entity).despawn();
    }
}
