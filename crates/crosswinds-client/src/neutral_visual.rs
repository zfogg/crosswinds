//! Procedural 3D rendering, overhead health bars, boss telegraphs, and spawn lantern cues
//! for neutral jungle camps and the Tempest Eye evolving boss pit.

use std::collections::HashMap;

use bevy::prelude::*;
use crosswinds_sim::{
    BossTelegraphKind, CampTimerStatus, CombatBody, CrowdControllable, NeutralKind,
};

use crate::{Game, menu::LiveMatch};

pub(crate) struct NeutralVisuals;

impl Plugin for NeutralVisuals {
    fn build(&self, app: &mut App) {
        app.init_resource::<NeutralEntities>()
            .add_systems(Startup, build_assets)
            .add_systems(
                Update,
                (sync_neutrals, draw_neutral_overlays).run_if(in_state(LiveMatch)),
            )
            .add_systems(OnExit(LiveMatch), cleanup_neutrals);
    }
}

#[derive(Resource, Default)]
struct NeutralEntities {
    spawned: HashMap<u32, (Entity, NeutralKind)>,
    campaign_barge: Option<Entity>,
}

#[derive(Resource)]
struct NeutralAssets {
    sphere: Handle<Mesh>,
    box_mesh: Handle<Mesh>,
    cylinder: Handle<Mesh>,
    barge_mesh: Handle<Mesh>,
    materials: [(NeutralKind, Handle<StandardMaterial>); 8],
    barge_tide: Handle<StandardMaterial>,
    barge_gale: Handle<StandardMaterial>,
}

impl NeutralAssets {
    fn material(&self, kind: NeutralKind) -> Handle<StandardMaterial> {
        self.materials
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, h)| h.clone())
            .unwrap_or_else(|| self.materials[0].1.clone())
    }

    fn mesh(&self, kind: NeutralKind) -> Handle<Mesh> {
        match kind {
            NeutralKind::GaleWisp | NeutralKind::IroncladHermit => self.sphere.clone(),
            NeutralKind::BasaltCrag | NeutralKind::ReefBrute | NeutralKind::BarnacleSkitterer => {
                self.box_mesh.clone()
            }
            NeutralKind::SlipstreamStrider
            | NeutralKind::SquallHerald
            | NeutralKind::TempestLeviathan => self.cylinder.clone(),
        }
    }
}

fn build_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let sphere = meshes.add(Sphere::new(1.0).mesh().uv(20, 14));
    let box_mesh = meshes.add(Cuboid::new(1.6, 1.8, 1.6));
    let cylinder = meshes.add(Cylinder::new(0.95, 2.2));
    let barge_mesh = meshes.add(Cuboid::new(1.6, 1.0, 2.8));

    let make = |mats: &mut Assets<StandardMaterial>, color: Color, emissive: LinearRgba| {
        mats.add(StandardMaterial {
            base_color: color,
            emissive,
            perceptual_roughness: 0.55,
            ..default()
        })
    };

    let entries = [
        (
            NeutralKind::GaleWisp,
            make(
                &mut materials,
                Color::srgb(0.32, 0.88, 0.96),
                LinearRgba::new(0.15, 0.65, 0.85, 1.0),
            ),
        ),
        (
            NeutralKind::BasaltCrag,
            make(
                &mut materials,
                Color::srgb(0.36, 0.40, 0.44),
                LinearRgba::BLACK,
            ),
        ),
        (
            NeutralKind::ReefBrute,
            make(
                &mut materials,
                Color::srgb(0.84, 0.28, 0.22),
                LinearRgba::new(0.35, 0.08, 0.04, 1.0),
            ),
        ),
        (
            NeutralKind::BarnacleSkitterer,
            make(
                &mut materials,
                Color::srgb(0.62, 0.52, 0.34),
                LinearRgba::BLACK,
            ),
        ),
        (
            NeutralKind::IroncladHermit,
            make(
                &mut materials,
                Color::srgb(0.28, 0.54, 0.46),
                LinearRgba::BLACK,
            ),
        ),
        (
            NeutralKind::SlipstreamStrider,
            make(
                &mut materials,
                Color::srgb(0.26, 0.86, 0.72),
                LinearRgba::new(0.10, 0.45, 0.36, 1.0),
            ),
        ),
        (
            NeutralKind::SquallHerald,
            make(
                &mut materials,
                Color::srgb(0.46, 0.56, 0.96),
                LinearRgba::new(0.20, 0.30, 0.75, 1.0),
            ),
        ),
        (
            NeutralKind::TempestLeviathan,
            make(
                &mut materials,
                Color::srgb(0.64, 0.32, 0.96),
                LinearRgba::new(0.45, 0.16, 0.85, 1.0),
            ),
        ),
    ];

    let barge_tide = make(
        &mut materials,
        Color::srgb(0.20, 0.64, 0.86),
        LinearRgba::new(0.08, 0.25, 0.40, 1.0),
    );
    let barge_gale = make(
        &mut materials,
        Color::srgb(0.86, 0.42, 0.24),
        LinearRgba::new(0.40, 0.16, 0.06, 1.0),
    );

    commands.insert_resource(NeutralAssets {
        sphere,
        box_mesh,
        cylinder,
        barge_mesh,
        materials: entries,
        barge_tide,
        barge_gale,
    });
}

fn cleanup_neutrals(mut commands: Commands, mut state: ResMut<NeutralEntities>) {
    for (_, (entity, _)) in state.spawned.drain() {
        commands.entity(entity).despawn();
    }
    if let Some(entity) = state.campaign_barge.take() {
        commands.entity(entity).despawn();
    }
}

fn sync_neutrals(
    mut commands: Commands,
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    assets: Res<NeutralAssets>,
    mut state: ResMut<NeutralEntities>,
    mut transforms: Query<&mut Transform>,
) {
    let blend = fixed.overstep_fraction();
    let live = game.0.neutrals();
    let mut seen = Vec::with_capacity(live.len());

    for unit in &live {
        seen.push(unit.id);
        let pos = unit.previous_position().lerp(unit.position, blend);
        let facing = unit.facing;
        let yaw = (-facing.x).atan2(-facing.z);
        let r = unit.radius();
        let scale = Vec3::new(r, r * if unit.kind.is_boss() { 1.15 } else { 0.95 }, r);
        let transform = Transform::from_translation(Vec3::from_array(pos.to_array()))
            .with_rotation(Quat::from_rotation_y(yaw))
            .with_scale(scale);

        if let Some(&(entity, existing_kind)) = state.spawned.get(&unit.id) {
            if existing_kind == unit.kind {
                if let Ok(mut tf) = transforms.get_mut(entity) {
                    *tf = transform;
                }
                continue;
            }
            commands.entity(entity).despawn();
        }
        let entity = commands
            .spawn((
                Name::new(unit.kind.display_name()),
                Mesh3d(assets.mesh(unit.kind)),
                MeshMaterial3d(assets.material(unit.kind)),
                transform,
            ))
            .id();
        state.spawned.insert(unit.id, (entity, unit.kind));
    }

    state.spawned.retain(|id, (entity, _)| {
        if seen.contains(id) {
            true
        } else {
            commands.entity(*entity).despawn();
            false
        }
    });

    if let Some(barge) = game.0.campaign_barge() {
        let pos = Vec3::from_array(barge.body.hurtbox().position.to_array());
        let facing = barge.body.facing();
        let yaw = (-facing.x).atan2(-facing.z);
        let transform = Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(yaw));
        if let Some(entity) = state.campaign_barge {
            if let Ok(mut tf) = transforms.get_mut(entity) {
                *tf = transform;
            }
        } else {
            let mat = match barge.body.combatant().team_opt() {
                Some(crosswinds_sim::Team::Gale) => assets.barge_gale.clone(),
                _ => assets.barge_tide.clone(),
            };
            let entity = commands
                .spawn((
                    Name::new("Storm Barge"),
                    Mesh3d(assets.barge_mesh.clone()),
                    MeshMaterial3d(mat),
                    transform,
                ))
                .id();
            state.campaign_barge = Some(entity);
        }
    } else if let Some(entity) = state.campaign_barge.take() {
        commands.entity(entity).despawn();
    }
}

fn draw_neutral_overlays(game: Res<Game>, fixed: Res<Time<Fixed>>, mut gizmos: Gizmos) {
    let blend = fixed.overstep_fraction();
    let phase = game.0.time * 2.4;

    // Draw overhead health bars, CC/leashing rings, and boss telegraphs.
    for unit in game.0.neutrals() {
        let center = Vec3::from_array(
            unit.previous_position()
                .lerp(unit.position, blend)
                .to_array(),
        );
        let r = unit.radius();
        let bar_y = center.y + r * 1.9 + 0.35;
        let width = if unit.kind.is_boss() { 2.4 } else { 1.1 };
        let ratio = (unit.health / unit.max_health.max(1.0)).clamp(0.0, 1.0);
        let left = Vec3::new(center.x - width * 0.5, bar_y, center.z);
        let right = Vec3::new(center.x + width * 0.5, bar_y, center.z);
        let fill_end = left.lerp(right, ratio);

        gizmos.line(left, right, Color::srgba(0.08, 0.10, 0.14, 0.9));
        let bar_color = if unit.leashing {
            Color::srgb(0.45, 0.82, 1.0)
        } else if unit.kind.is_boss() {
            Color::srgb(0.84, 0.44, 1.0)
        } else {
            Color::srgb(0.95, 0.72, 0.24)
        };
        gizmos.line(left + Vec3::Y * 0.04, fill_end + Vec3::Y * 0.04, bar_color);

        let cc = unit.cc_mask();
        if cc.cc_immune {
            draw_ring(
                &mut gizmos,
                center - Vec3::Y * (r * 0.75),
                r + 0.35,
                Color::srgb(1.0, 0.86, 0.35),
            );
        }
        if cc.stunned {
            draw_ring(
                &mut gizmos,
                center + Vec3::Y * (r * 1.4),
                r * 0.65,
                Color::srgb(1.0, 0.78, 0.18),
            );
        }

        if let Some(telegraph) = unit.telegraph {
            let origin = Vec3::from_array(telegraph.origin.to_array()) - Vec3::Y * (r * 0.8);
            let warn_color = match telegraph.kind {
                BossTelegraphKind::ClawSweep => Color::srgb(1.0, 0.35, 0.22),
                BossTelegraphKind::ShockwaveRing => Color::srgb(0.95, 0.68, 0.16),
                BossTelegraphKind::StormBurst => Color::srgb(0.72, 0.42, 1.0),
            };
            draw_ring(&mut gizmos, origin, telegraph.radius, warn_color);
            if telegraph.kind == BossTelegraphKind::ShockwaveRing {
                draw_ring(&mut gizmos, origin, 2.5, warn_color);
            }
        }
    }

    // Diegetic spawn lantern glow indicators on camp bollards.
    let timers = game.0.camp_timers();
    for site in &game.0.terrain().camps {
        let Some(timer) = timers.iter().find(|t| t.camp == site.id) else {
            continue;
        };
        let lantern = Vec3::from_array(site.lantern_position) + Vec3::Y * 1.65;
        let (color, radius) = match timer.status {
            CampTimerStatus::Alive => (
                if site.evolution.is_some() {
                    Color::srgb(0.78, 0.52, 1.0)
                } else {
                    Color::srgb(0.35, 0.92, 0.96)
                },
                0.38,
            ),
            CampTimerStatus::Waiting { remaining } | CampTimerStatus::Respawning { remaining }
                if remaining <= 15.0 =>
            {
                let pulse = 0.26 + 0.10 * phase.sin().abs();
                (Color::srgb(1.0, 0.74, 0.22), pulse)
            }
            CampTimerStatus::Waiting { .. } | CampTimerStatus::Respawning { .. } => {
                (Color::srgba(0.28, 0.34, 0.40, 0.6), 0.18)
            }
        };
        draw_ring(&mut gizmos, lantern, radius, color);
    }
}

fn draw_ring(gizmos: &mut Gizmos, center: Vec3, radius: f32, color: Color) {
    gizmos.linestrip(
        (0..=20).map(|step| {
            let angle = step as f32 / 20.0 * std::f32::consts::TAU;
            let (sin, cos) = angle.sin_cos();
            center + Vec3::new(cos * radius, 0.0, sin * radius)
        }),
        color,
    );
}
