//! Visual, shader, and audio responses for hero passive activations.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use bevy::{
    asset::io::embedded::EmbeddedAssetRegistry, prelude::*, render::render_resource::AsBindGroup,
    shader::ShaderRef,
};
use crosswinds_sim::{CombatBody, HeroId, HeroInstanceId, PassiveTriggerKind, SimEvent};

use crate::{
    Actor, Game, avatar::Avatar, menu::LiveMatch, settings::ClientSettings, sound::CombatSounds,
};

pub(crate) struct PassiveEffects;

impl Plugin for PassiveEffects {
    fn build(&self, app: &mut App) {
        app.world()
            .resource::<EmbeddedAssetRegistry>()
            .insert_asset(
                PathBuf::new(),
                Path::new("shaders/anchor_slam.wesl"),
                include_bytes!("../../../assets/shaders/anchor_slam.wesl").as_slice(),
            );
        app.add_plugins(MaterialPlugin::<AnchorSlamMaterial>::default())
            .init_resource::<BrannSlamPoses>()
            .add_systems(
                Update,
                (
                    react_to_passives,
                    animate_anchor_slam_effects,
                    animate_pastel_flashes,
                    draw_passive_ready_auras,
                )
                    .run_if(in_state(LiveMatch)),
            )
            .add_systems(OnExit(LiveMatch), clear_passive_effects);
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub(crate) struct AnchorSlamMaterial {
    #[uniform(0)]
    pub(crate) progress: f32,
}

impl Material for AnchorSlamMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://shaders/anchor_slam.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
}

#[derive(Resource, Default)]
pub(crate) struct BrannSlamPoses(pub(crate) HashMap<HeroInstanceId, f32>);

#[derive(Component)]
struct AnchorSlamBurst {
    elapsed: f32,
    duration: f32,
    material: Handle<AnchorSlamMaterial>,
}

#[derive(Component)]
struct EmberSpark {
    elapsed: f32,
    duration: f32,
    origin: Vec3,
    velocity: Vec3,
    phase: f32,
}

#[derive(Component)]
struct ArcFlashRing {
    elapsed: f32,
    duration: f32,
    center: Vec3,
}

#[derive(Component)]
struct PastelFlash {
    elapsed: f32,
    duration: f32,
    cloned: bool,
    originals: HashMap<AssetId<StandardMaterial>, (Color, LinearRgba)>,
}

fn react_to_passives(
    mut commands: Commands,
    game: Res<Game>,
    settings: Res<ClientSettings>,
    sounds: Res<CombatSounds>,
    mut slams: ResMut<BrannSlamPoses>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut slam_materials: ResMut<Assets<AnchorSlamMaterial>>,
    avatars: Query<(Entity, &Actor, &Avatar)>,
) {
    for event in &game.0.events {
        let SimEvent::PassiveTriggered {
            owner,
            kind,
            position,
        } = *event
        else {
            continue;
        };
        let pos = Vec3::from_array(position.to_array());
        match kind {
            PassiveTriggerKind::BrannAnchorSlam => {
                slams.0.insert(owner, 0.42);
                let mat = slam_materials.add(AnchorSlamMaterial { progress: 0.0 });
                let quad = meshes.add(Plane3d::default().mesh().size(5.6, 5.6));
                commands.spawn((
                    AnchorSlamBurst {
                        elapsed: 0.0,
                        duration: 0.68,
                        material: mat.clone(),
                    },
                    Mesh3d(quad),
                    MeshMaterial3d(mat),
                    Transform::from_translation(pos.with_y(pos.y - 0.85)),
                    bevy::light::NotShadowCaster,
                ));
                for idx in 0..18 {
                    let angle = (idx as f32 / 18.0) * std::f32::consts::TAU;
                    let speed = 3.2 + (idx % 3) as f32 * 1.1;
                    commands.spawn(EmberSpark {
                        elapsed: 0.0,
                        duration: 0.58 + (idx % 4) as f32 * 0.07,
                        origin: pos + Vec3::Y * 0.15,
                        velocity: Vec3::new(
                            angle.cos() * speed,
                            3.0 + (idx % 5) as f32 * 0.6,
                            angle.sin() * speed,
                        ),
                        phase: idx as f32 * 1.37,
                    });
                }
            }
            PassiveTriggerKind::SableTwinRigArmed
            | PassiveTriggerKind::SableTwinRigFired
            | PassiveTriggerKind::SableTailwind => {
                sounds.play_sable_rhythm(&mut commands, settings.master_volume() * 0.55);
                for (entity, actor, avatar) in &avatars {
                    if avatar.0 != HeroId::Sable {
                        continue;
                    }
                    let actor_id = match *actor {
                        Actor::Player => game.0.hero.instance,
                        Actor::Enemy => game.0.enemy.instance,
                        Actor::Remote(id) => id,
                    };
                    if actor_id == owner {
                        commands.entity(entity).insert(PastelFlash {
                            elapsed: 0.0,
                            duration: 0.48,
                            cloned: false,
                            originals: HashMap::new(),
                        });
                    }
                }
            }
            PassiveTriggerKind::IoneArcFlash => {
                commands.spawn(ArcFlashRing {
                    elapsed: 0.0,
                    duration: 0.62,
                    center: pos,
                });
            }
            PassiveTriggerKind::BrannBallastReady => {}
        }
    }
}

fn animate_anchor_slam_effects(
    mut commands: Commands,
    time: Res<Time>,
    mut slams: ResMut<BrannSlamPoses>,
    mut bursts: Query<(Entity, &mut AnchorSlamBurst)>,
    mut sparks: Query<(Entity, &mut EmberSpark)>,
    mut materials: ResMut<Assets<AnchorSlamMaterial>>,
    mut arcs: Query<(Entity, &mut ArcFlashRing)>,
    mut gizmos: Gizmos,
) {
    let dt = time.delta_secs();
    slams.0.retain(|_, remaining| {
        *remaining -= dt;
        *remaining > 0.0
    });
    for (entity, mut burst) in &mut bursts {
        burst.elapsed += dt;
        let t = (burst.elapsed / burst.duration).clamp(0.0, 1.0);
        if let Some(mut mat) = materials.get_mut(&burst.material) {
            mat.progress = t;
        }
        if burst.elapsed >= burst.duration {
            commands.entity(entity).despawn();
        }
    }
    for (entity, mut spark) in &mut sparks {
        spark.elapsed += dt;
        let t = (spark.elapsed / spark.duration).clamp(0.0, 1.0);
        let pos = spark.origin
            + spark.velocity * spark.elapsed
            + Vec3::Y * (-6.5 * spark.elapsed * spark.elapsed);
        let flash = 0.5 + 0.5 * (time.elapsed_secs() * 34.0 + spark.phase).sin();
        let color = if flash > 0.5 {
            Color::srgba(1.0, 0.92, 0.18, 1.0 - t * 0.7)
        } else {
            Color::srgba(1.0, 0.18, 0.06, 1.0 - t * 0.7)
        };
        gizmos.sphere(
            Isometry3d::from_translation(pos),
            0.11 * (1.0 - t * 0.45),
            color,
        );
        if spark.elapsed >= spark.duration {
            commands.entity(entity).despawn();
        }
    }
    for (entity, mut arc) in &mut arcs {
        arc.elapsed += dt;
        let t = (arc.elapsed / arc.duration).clamp(0.0, 1.0);
        let alpha = (1.0 - t * 0.75).clamp(0.0, 1.0);
        // Triple expanding electric rings
        for (scale, col) in [
            (1.0, Color::srgba(0.25, 0.95, 1.0, alpha)),
            (0.72, Color::srgba(0.75, 0.45, 1.0, alpha)),
            (0.42, Color::srgba(1.0, 1.0, 1.0, alpha)),
        ] {
            let radius = 0.65 + t * 4.4 * scale;
            gizmos.circle(
                Isometry3d::new(
                    arc.center + Vec3::Y * 0.18,
                    Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                ),
                radius,
                col,
            );
        }
        // Crackling radial lightning bolts + vertical discharge pillar
        let pillar_top = arc.center + Vec3::Y * (2.8 * (1.0 - t * 0.4));
        gizmos.line(arc.center, pillar_top, Color::srgba(0.85, 0.98, 1.0, alpha));
        for spoke in 0..8 {
            let base_angle = (spoke as f32 / 8.0) * std::f32::consts::TAU;
            let jitter = (time.elapsed_secs() * 40.0 + spoke as f32 * 2.1).sin() * 0.25;
            let dir = Vec3::new(
                (base_angle + jitter).cos(),
                0.0,
                (base_angle + jitter).sin(),
            );
            let perp = Vec3::new(-dir.z, 0.0, dir.x);
            let reach = 0.8 + t * 4.2;
            let p0 = arc.center + Vec3::Y * 0.25;
            let p1 = p0 + dir * (reach * 0.35) + perp * 0.28 + Vec3::Y * 0.35;
            let p2 = p0 + dir * (reach * 0.70) - perp * 0.26 + Vec3::Y * 0.18;
            let p3 = p0 + dir * reach;
            let bolt_col = if spoke % 2 == 0 {
                Color::srgba(0.35, 0.98, 1.0, alpha)
            } else {
                Color::srgba(0.82, 0.55, 1.0, alpha)
            };
            gizmos.linestrip([p0, p1, p2, p3], bolt_col);
        }
        if arc.elapsed >= arc.duration {
            commands.entity(entity).despawn();
        }
    }
}

fn animate_pastel_flashes(
    mut commands: Commands,
    time: Res<Time>,
    children: Query<&Children>,
    mut flashes: Query<(Entity, &mut PastelFlash)>,
    mut mesh_mats: Query<&mut MeshMaterial3d<StandardMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let dt = time.delta_secs();
    let pastel_base = Color::srgb(0.68, 0.88, 1.0);
    let pastel_emissive = LinearRgba::rgb(0.45, 0.80, 1.45);

    for (entity, mut flash) in &mut flashes {
        if !flash.cloned {
            flash.cloned = true;
            for child in children.iter_descendants(entity) {
                if let Ok(mut mat_handle) = mesh_mats.get_mut(child)
                    && let Some(mat) = materials.get(&mat_handle.0).cloned()
                {
                    let cloned_handle = materials.add(mat.clone());
                    flash
                        .originals
                        .insert(cloned_handle.id(), (mat.base_color, mat.emissive));
                    mat_handle.0 = cloned_handle;
                }
            }
        }
        flash.elapsed += dt;
        let t = (flash.elapsed / flash.duration).clamp(0.0, 1.0);
        let pulse = (std::f32::consts::PI * t).sin();
        for (&mat_id, &(orig_base, orig_emissive)) in &flash.originals {
            if let Some(mut mat) = materials.get_mut(mat_id) {
                mat.base_color = orig_base.mix(&pastel_base, pulse * 0.72);
                mat.emissive = LinearRgba::from_vec3(
                    orig_emissive
                        .to_vec3()
                        .lerp(pastel_emissive.to_vec3(), pulse),
                );
            }
        }
        if flash.elapsed >= flash.duration {
            commands.entity(entity).remove::<PastelFlash>();
        }
    }
}

fn draw_passive_ready_auras(time: Res<Time>, game: Res<Game>, mut gizmos: Gizmos) {
    let t = time.elapsed_secs();
    for hero in game.0.heroes() {
        if !hero.is_alive() {
            continue;
        }
        let pos = Vec3::from_array(hero.position.to_array());
        if hero.definition.id == HeroId::Brann {
            let stacks = game.0.brann_ballast_stacks(hero.instance);
            if stacks > 0 {
                let is_ready = stacks >= 3;
                let pulse = 0.5 + 0.5 * (t * if is_ready { 14.0 } else { 5.0 }).sin();
                let ring_col = if is_ready {
                    Color::srgba(1.0, 0.28 + pulse * 0.62, 0.08, 0.95)
                } else {
                    Color::srgba(1.0, 0.62, 0.16, 0.65)
                };
                for r in 0..stacks.min(3) {
                    gizmos.circle(
                        Isometry3d::new(
                            pos + Vec3::Y * (0.10 + r as f32 * 0.06),
                            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                        ),
                        0.72 + r as f32 * 0.14,
                        ring_col,
                    );
                }
                if is_ready {
                    for s in 0..6 {
                        let a = t * 4.5 + (s as f32 / 6.0) * std::f32::consts::TAU;
                        let spark_pos = pos
                            + Vec3::new(
                                a.cos() * 0.85,
                                0.35 + 0.35 * (t * 8.0 + s as f32).sin().abs(),
                                a.sin() * 0.85,
                            );
                        let spark_col = if ((t * 18.0 + s as f32).sin()) > 0.0 {
                            Color::srgba(1.0, 0.92, 0.20, 0.95)
                        } else {
                            Color::srgba(1.0, 0.16, 0.05, 0.95)
                        };
                        gizmos.sphere(Isometry3d::from_translation(spark_pos), 0.075, spark_col);
                    }
                }
            }
        }
        if hero.definition.id == HeroId::Ione && game.0.ione_in_own_zone(hero.instance) {
            let pulse = 0.5 + 0.5 * (t * 12.0).sin();
            gizmos.circle(
                Isometry3d::new(
                    pos + Vec3::Y * 0.14,
                    Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                ),
                0.86 + pulse * 0.16,
                Color::srgba(0.25, 0.98, 1.0, 0.95),
            );
            gizmos.circle(
                Isometry3d::new(
                    pos + Vec3::Y * 0.22,
                    Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                ),
                1.08 - pulse * 0.12,
                Color::srgba(0.72, 0.45, 1.0, 0.90),
            );
            for s in 0..4 {
                let a = t * 5.0 + (s as f32 / 4.0) * std::f32::consts::TAU;
                let base = pos + Vec3::new(a.cos() * 0.78, 0.15, a.sin() * 0.78);
                let mid = pos
                    + Vec3::new(
                        (a + 0.35).cos() * 0.92,
                        0.75 + 0.2 * (t * 14.0 + s as f32).sin(),
                        (a + 0.35).sin() * 0.92,
                    );
                let top = pos + Vec3::new(a.cos() * 0.72, 1.35, a.sin() * 0.72);
                gizmos.linestrip([base, mid, top], Color::srgba(0.45, 0.98, 1.0, 0.92));
            }
        }
    }
}

fn clear_passive_effects(
    mut commands: Commands,
    mut slams: ResMut<BrannSlamPoses>,
    bursts: Query<Entity, With<AnchorSlamBurst>>,
    sparks: Query<Entity, With<EmberSpark>>,
    arcs: Query<Entity, With<ArcFlashRing>>,
) {
    slams.0.clear();
    for entity in &bursts {
        commands.entity(entity).despawn();
    }
    for entity in &sparks {
        commands.entity(entity).despawn();
    }
    for entity in &arcs {
        commands.entity(entity).despawn();
    }
}
