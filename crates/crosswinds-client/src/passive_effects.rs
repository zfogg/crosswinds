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
                let quad = meshes.add(Plane3d::default().mesh().size(4.8, 4.8));
                commands.spawn((
                    AnchorSlamBurst {
                        elapsed: 0.0,
                        duration: 0.52,
                        material: mat.clone(),
                    },
                    Mesh3d(quad),
                    MeshMaterial3d(mat),
                    Transform::from_translation(pos.with_y(pos.y - 0.85)),
                    bevy::light::NotShadowCaster,
                ));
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
                    duration: 0.40,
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
    for (entity, mut arc) in &mut arcs {
        arc.elapsed += dt;
        let t = (arc.elapsed / arc.duration).clamp(0.0, 1.0);
        let radius = 0.6 + t * 3.8;
        let alpha = (1.0 - t) * 0.9;
        let color = Color::srgba(0.55, 0.85, 1.0, alpha);
        gizmos.circle(
            Isometry3d::new(
                arc.center + Vec3::Y * 0.15,
                Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            ),
            radius,
            color,
        );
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

fn draw_passive_ready_auras(game: Res<Game>, mut gizmos: Gizmos) {
    for hero in game.0.heroes() {
        if !hero.is_alive() {
            continue;
        }
        if hero.definition.id == HeroId::Brann && game.0.brann_ballast_stacks(hero.instance) >= 3 {
            let pos = Vec3::from_array(hero.position.to_array());
            let glow = Color::srgba(1.0, 0.72, 0.22, 0.75);
            gizmos.circle(
                Isometry3d::new(
                    pos + Vec3::Y * 0.12,
                    Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
                ),
                0.78,
                glow,
            );
        }
    }
}

fn clear_passive_effects(
    mut commands: Commands,
    mut slams: ResMut<BrannSlamPoses>,
    bursts: Query<Entity, With<AnchorSlamBurst>>,
    arcs: Query<Entity, With<ArcFlashRing>>,
) {
    slams.0.clear();
    for entity in &bursts {
        commands.entity(entity).despawn();
    }
    for entity in &arcs {
        commands.entity(entity).despawn();
    }
}
