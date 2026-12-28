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
                    animate_passive_bursts,
                    animate_pastel_flashes,
                    sync_passive_ready_auras,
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
    material: Handle<StandardMaterial>,
}

#[derive(Component)]
struct ElectricBurstPart {
    elapsed: f32,
    duration: f32,
    kind: ElectricPartKind,
    material: Handle<StandardMaterial>,
}

enum ElectricPartKind {
    Pillar,
    Ring { max_scale: f32 },
    Spark { origin: Vec3, velocity: Vec3 },
}

#[derive(Component)]
struct HeroPassiveAura {
    owner: HeroInstanceId,
    hero: HeroId,
    ring_mat: Handle<StandardMaterial>,
    orb_mats: Vec<Handle<StandardMaterial>>,
}

#[derive(Component)]
struct AuraOrb {
    index: usize,
    total: usize,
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
    mut std_materials: ResMut<Assets<StandardMaterial>>,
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
                slams.0.insert(owner, 0.45);
                let ground_y = (pos.y - 0.72).max(0.16);
                let mat = slam_materials.add(AnchorSlamMaterial { progress: 0.0 });
                let quad = meshes.add(Plane3d::default().mesh().size(7.0, 7.0));
                commands.spawn((
                    AnchorSlamBurst {
                        elapsed: 0.0,
                        duration: 0.72,
                        material: mat.clone(),
                    },
                    Mesh3d(quad),
                    MeshMaterial3d(mat),
                    Transform::from_translation(pos.with_y(ground_y)),
                    bevy::light::NotShadowCaster,
                ));

                let spark_mesh = meshes.add(Sphere::new(0.14));
                for idx in 0..18 {
                    let angle = (idx as f32 / 18.0) * std::f32::consts::TAU;
                    let speed = 3.4 + (idx % 3) as f32 * 1.25;
                    let spark_mat = std_materials.add(StandardMaterial {
                        base_color: Color::srgb(1.0, 0.85, 0.15),
                        emissive: LinearRgba::rgb(6.0, 4.2, 0.25),
                        unlit: true,
                        alpha_mode: AlphaMode::Blend,
                        ..default()
                    });
                    commands.spawn((
                        EmberSpark {
                            elapsed: 0.0,
                            duration: 0.62 + (idx % 4) as f32 * 0.08,
                            origin: pos.with_y(ground_y + 0.15),
                            velocity: Vec3::new(
                                angle.cos() * speed,
                                3.6 + (idx % 5) as f32 * 0.65,
                                angle.sin() * speed,
                            ),
                            phase: idx as f32 * 1.37,
                            material: spark_mat.clone(),
                        },
                        Mesh3d(spark_mesh.clone()),
                        MeshMaterial3d(spark_mat),
                        Transform::from_translation(pos.with_y(ground_y + 0.15)),
                        bevy::light::NotShadowCaster,
                    ));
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
                let ground_y = (pos.y - 0.72).max(0.16);
                let center = pos.with_y(ground_y);

                let pillar_mat = std_materials.add(StandardMaterial {
                    base_color: Color::srgba(0.6, 0.98, 1.0, 0.95),
                    emissive: LinearRgba::rgb(2.2, 6.0, 7.5),
                    unlit: true,
                    alpha_mode: AlphaMode::Blend,
                    ..default()
                });
                commands.spawn((
                    ElectricBurstPart {
                        elapsed: 0.0,
                        duration: 0.52,
                        kind: ElectricPartKind::Pillar,
                        material: pillar_mat.clone(),
                    },
                    Mesh3d(meshes.add(Cylinder::new(0.28, 5.2))),
                    MeshMaterial3d(pillar_mat),
                    Transform::from_translation(center + Vec3::Y * 2.6),
                    bevy::light::NotShadowCaster,
                ));

                for (max_scale, emissive) in [
                    (4.8, LinearRgba::rgb(0.4, 4.8, 7.0)),
                    (3.4, LinearRgba::rgb(3.2, 0.9, 7.0)),
                ] {
                    let ring_mat = std_materials.add(StandardMaterial {
                        base_color: Color::srgba(0.4, 0.95, 1.0, 0.95),
                        emissive,
                        unlit: true,
                        alpha_mode: AlphaMode::Blend,
                        ..default()
                    });
                    commands.spawn((
                        ElectricBurstPart {
                            elapsed: 0.0,
                            duration: 0.58,
                            kind: ElectricPartKind::Ring { max_scale },
                            material: ring_mat.clone(),
                        },
                        Mesh3d(meshes.add(Torus::new(0.08, 1.0))),
                        MeshMaterial3d(ring_mat),
                        Transform::from_translation(center + Vec3::Y * 0.14),
                        bevy::light::NotShadowCaster,
                    ));
                }

                let orb_mesh = meshes.add(Sphere::new(0.13));
                for idx in 0..12 {
                    let angle = (idx as f32 / 12.0) * std::f32::consts::TAU;
                    let speed = 4.6 + (idx % 3) as f32 * 1.3;
                    let emissive = if idx % 2 == 0 {
                        LinearRgba::rgb(0.4, 5.0, 7.5)
                    } else {
                        LinearRgba::rgb(3.6, 1.0, 7.5)
                    };
                    let spark_mat = std_materials.add(StandardMaterial {
                        base_color: Color::srgb(0.7, 0.98, 1.0),
                        emissive,
                        unlit: true,
                        alpha_mode: AlphaMode::Blend,
                        ..default()
                    });
                    commands.spawn((
                        ElectricBurstPart {
                            elapsed: 0.0,
                            duration: 0.52,
                            kind: ElectricPartKind::Spark {
                                origin: center + Vec3::Y * 0.6,
                                velocity: Vec3::new(
                                    angle.cos() * speed,
                                    1.8 + (idx % 3) as f32 * 0.8,
                                    angle.sin() * speed,
                                ),
                            },
                            material: spark_mat.clone(),
                        },
                        Mesh3d(orb_mesh.clone()),
                        MeshMaterial3d(spark_mat),
                        Transform::from_translation(center + Vec3::Y * 0.6),
                        bevy::light::NotShadowCaster,
                    ));
                }
            }
            PassiveTriggerKind::VesperResonantChime => {
                let ground_y = (pos.y - 0.72).max(0.16);
                let center = pos.with_y(ground_y);
                let ring_mat = std_materials.add(StandardMaterial {
                    base_color: Color::srgba(0.95, 0.80, 0.34, 0.90),
                    emissive: LinearRgba::rgb(4.2, 3.2, 0.8),
                    unlit: true,
                    alpha_mode: AlphaMode::Blend,
                    ..default()
                });
                commands.spawn((
                    ElectricBurstPart {
                        elapsed: 0.0,
                        duration: 0.56,
                        kind: ElectricPartKind::Ring { max_scale: 6.5 },
                        material: ring_mat.clone(),
                    },
                    Mesh3d(meshes.add(Torus::new(0.06, 1.0))),
                    MeshMaterial3d(ring_mat),
                    Transform::from_translation(center + Vec3::Y * 0.16),
                    bevy::light::NotShadowCaster,
                ));
                let vol = settings.master_volume() * 0.45;
                if owner == game.0.hero.instance {
                    sounds.play_vesper_chime(&mut commands, vol);
                } else {
                    let dist = pos.distance(Vec3::from_array(game.0.hero.position.to_array()));
                    let falloff = (1.0 - dist / 18.0).max(0.0);
                    sounds.play_vesper_chime(&mut commands, vol * falloff);
                }
            }
            PassiveTriggerKind::BrannBallastReady => {}
        }
    }
}

fn animate_passive_bursts(
    mut commands: Commands,
    time: Res<Time>,
    mut slams: ResMut<BrannSlamPoses>,
    mut bursts: Query<(Entity, &mut AnchorSlamBurst)>,
    mut slam_materials: ResMut<Assets<AnchorSlamMaterial>>,
    mut sparks: Query<(Entity, &mut EmberSpark, &mut Transform)>,
    mut electric: Query<(Entity, &mut ElectricBurstPart, &mut Transform), Without<EmberSpark>>,
    mut std_materials: ResMut<Assets<StandardMaterial>>,
) {
    let dt = time.delta_secs();
    let elapsed = time.elapsed_secs();
    slams.0.retain(|_, remaining| {
        *remaining -= dt;
        *remaining > 0.0
    });

    for (entity, mut burst) in &mut bursts {
        burst.elapsed += dt;
        let t = (burst.elapsed / burst.duration).clamp(0.0, 1.0);
        if let Some(mut mat) = slam_materials.get_mut(&burst.material) {
            mat.progress = t;
        }
        if burst.elapsed >= burst.duration {
            commands.entity(entity).despawn();
        }
    }

    for (entity, mut spark, mut transform) in &mut sparks {
        spark.elapsed += dt;
        let t = (spark.elapsed / spark.duration).clamp(0.0, 1.0);
        transform.translation = spark.origin
            + spark.velocity * spark.elapsed
            + Vec3::Y * (-6.8 * spark.elapsed * spark.elapsed);
        transform.scale = Vec3::splat((1.25 - t * 0.7).max(0.2));
        if let Some(mut mat) = std_materials.get_mut(&spark.material) {
            let flash = 0.5 + 0.5 * (elapsed * 38.0 + spark.phase).sin();
            if flash > 0.5 {
                mat.base_color = Color::srgba(1.0, 0.94, 0.22, 1.0 - t * 0.7);
                mat.emissive = LinearRgba::rgb(6.5, 4.8, 0.25) * (1.0 - t * 0.5);
            } else {
                mat.base_color = Color::srgba(1.0, 0.18, 0.05, 1.0 - t * 0.7);
                mat.emissive = LinearRgba::rgb(6.5, 0.32, 0.05) * (1.0 - t * 0.5);
            }
        }
        if spark.elapsed >= spark.duration {
            commands.entity(entity).despawn();
        }
    }

    for (entity, mut part, mut transform) in &mut electric {
        part.elapsed += dt;
        let t = (part.elapsed / part.duration).clamp(0.0, 1.0);
        let alpha = (1.0 - t * 0.8).clamp(0.0, 1.0);
        match part.kind {
            ElectricPartKind::Pillar => {
                let s = (1.3 - t * 0.9).max(0.15);
                transform.scale = Vec3::new(s, 1.0 + t * 0.3, s);
            }
            ElectricPartKind::Ring { max_scale } => {
                let s = 0.5 + t * max_scale;
                transform.scale = Vec3::new(s, 1.0, s);
            }
            ElectricPartKind::Spark { origin, velocity } => {
                transform.translation = origin + velocity * part.elapsed;
                transform.scale = Vec3::splat((1.2 - t * 0.7).max(0.2));
            }
        }
        if let Some(mut mat) = std_materials.get_mut(&part.material) {
            mat.base_color.set_alpha(alpha);
        }
        if part.elapsed >= part.duration {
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

fn sync_passive_ready_auras(
    mut commands: Commands,
    time: Res<Time>,
    game: Res<Game>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut auras: Query<(
        Entity,
        &HeroPassiveAura,
        &mut Transform,
        &mut Visibility,
        &Children,
    )>,
    mut orbs: Query<(&AuraOrb, &mut Transform), Without<HeroPassiveAura>>,
) {
    let t = time.elapsed_secs();

    for hero in game.0.heroes() {
        if !matches!(hero.definition.id, HeroId::Brann | HeroId::Ione) {
            continue;
        }
        let existing = auras.iter().any(|(_, a, _, _, _)| a.owner == hero.instance);
        if !existing {
            let ring_mat = materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.7, 0.2, 0.9),
                emissive: LinearRgba::rgb(4.0, 2.0, 0.3),
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                ..default()
            });
            let orb_count = 6;
            let mut orb_mats = Vec::with_capacity(orb_count);
            for _ in 0..orb_count {
                orb_mats.push(materials.add(StandardMaterial {
                    base_color: Color::srgb(1.0, 0.9, 0.2),
                    emissive: LinearRgba::rgb(5.0, 3.0, 0.3),
                    unlit: true,
                    ..default()
                }));
            }
            let orb_mesh = meshes.add(Sphere::new(0.11));
            let ring_mesh = meshes.add(Torus::new(0.06, 0.92));
            commands
                .spawn((
                    HeroPassiveAura {
                        owner: hero.instance,
                        hero: hero.definition.id,
                        ring_mat: ring_mat.clone(),
                        orb_mats: orb_mats.clone(),
                    },
                    Visibility::Hidden,
                    Mesh3d(ring_mesh),
                    MeshMaterial3d(ring_mat),
                    Transform::default(),
                    bevy::light::NotShadowCaster,
                ))
                .with_children(|parent| {
                    for (index, mat) in orb_mats.into_iter().enumerate() {
                        parent.spawn((
                            AuraOrb {
                                index,
                                total: orb_count,
                            },
                            Mesh3d(orb_mesh.clone()),
                            MeshMaterial3d(mat),
                            Transform::default(),
                            bevy::light::NotShadowCaster,
                        ));
                    }
                });
        }
    }

    for (_, aura, mut transform, mut vis, children) in &mut auras {
        let Some(hero) = game.0.hero_instance(aura.owner) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        if !hero.is_alive() {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        let pos = Vec3::from_array(hero.position.to_array());
        let ground_y = (pos.y - 0.72).max(0.14);
        transform.translation = pos.with_y(ground_y);

        match aura.hero {
            HeroId::Brann => {
                let stacks = game.0.brann_ballast_stacks(hero.instance);
                if stacks == 0 {
                    vis.set_if_neq(Visibility::Hidden);
                    continue;
                }
                vis.set_if_neq(Visibility::Inherited);
                let ready = stacks >= 3;
                let pulse = 0.5 + 0.5 * (t * if ready { 16.0 } else { 6.0 }).sin();
                let scale = 0.85 + stacks as f32 * 0.14 + if ready { pulse * 0.12 } else { 0.0 };
                transform.scale = Vec3::new(scale, 1.0, scale);
                if let Some(mut mat) = materials.get_mut(&aura.ring_mat) {
                    if ready {
                        mat.base_color = Color::srgba(1.0, 0.25 + pulse * 0.65, 0.08, 0.96);
                        mat.emissive = LinearRgba::rgb(6.0, 0.8 + pulse * 4.0, 0.15);
                    } else {
                        mat.base_color = Color::srgba(1.0, 0.62, 0.18, 0.85);
                        mat.emissive = LinearRgba::rgb(3.5, 1.8, 0.25);
                    }
                }
                for child in children.iter() {
                    if let Ok((orb, mut orb_tf)) = orbs.get_mut(child) {
                        let angle = t * if ready { 4.8 } else { 2.2 }
                            + (orb.index as f32 / orb.total as f32) * std::f32::consts::TAU;
                        orb_tf.translation = Vec3::new(
                            angle.cos() * 0.96,
                            0.38 + 0.32 * (t * 7.0 + orb.index as f32).sin().abs(),
                            angle.sin() * 0.96,
                        );
                        orb_tf.scale = Vec3::splat(if ready { 1.35 } else { 0.8 });
                        if let Some(mat_h) = aura.orb_mats.get(orb.index)
                            && let Some(mut mat) = materials.get_mut(mat_h)
                        {
                            let spark = (t * 22.0 + orb.index as f32 * 1.9).sin() > 0.0;
                            if ready && !spark {
                                mat.base_color = Color::srgb(1.0, 0.18, 0.04);
                                mat.emissive = LinearRgba::rgb(6.5, 0.35, 0.05);
                            } else {
                                mat.base_color = Color::srgb(1.0, 0.92, 0.18);
                                mat.emissive = LinearRgba::rgb(6.5, 4.8, 0.25);
                            }
                        }
                    }
                }
            }
            HeroId::Ione => {
                if !hero.is_in_own_zone(&game.0, crosswinds_sim::SkillId::IoneStaticCharge) {
                    vis.set_if_neq(Visibility::Hidden);
                    continue;
                }
                vis.set_if_neq(Visibility::Inherited);
                let pulse = 0.5 + 0.5 * (t * 12.0).sin();
                transform.scale = Vec3::new(1.05 + pulse * 0.16, 1.0, 1.05 + pulse * 0.16);
                if let Some(mut mat) = materials.get_mut(&aura.ring_mat) {
                    mat.base_color = Color::srgba(0.28, 0.96, 1.0, 0.96);
                    mat.emissive = LinearRgba::rgb(0.45, 4.8, 7.0);
                }
                for child in children.iter() {
                    if let Ok((orb, mut orb_tf)) = orbs.get_mut(child) {
                        let angle =
                            t * 5.2 + (orb.index as f32 / orb.total as f32) * std::f32::consts::TAU;
                        orb_tf.translation = Vec3::new(
                            angle.cos() * 0.96,
                            0.45 + 0.45 * (t * 9.0 + orb.index as f32).sin().abs(),
                            angle.sin() * 0.96,
                        );
                        orb_tf.scale = Vec3::splat(1.25);
                        if let Some(mat_h) = aura.orb_mats.get(orb.index)
                            && let Some(mut mat) = materials.get_mut(mat_h)
                        {
                            if orb.index % 2 == 0 {
                                mat.base_color = Color::srgb(0.35, 0.98, 1.0);
                                mat.emissive = LinearRgba::rgb(0.4, 5.0, 7.5);
                            } else {
                                mat.base_color = Color::srgb(0.75, 0.45, 1.0);
                                mat.emissive = LinearRgba::rgb(3.5, 0.9, 7.5);
                            }
                        }
                    }
                }
            }
            _ => {
                vis.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

fn clear_passive_effects(
    mut commands: Commands,
    mut slams: ResMut<BrannSlamPoses>,
    bursts: Query<Entity, With<AnchorSlamBurst>>,
    sparks: Query<Entity, With<EmberSpark>>,
    electric: Query<Entity, With<ElectricBurstPart>>,
    auras: Query<Entity, With<HeroPassiveAura>>,
) {
    slams.0.clear();
    for entity in &bursts {
        commands.entity(entity).despawn();
    }
    for entity in &sparks {
        commands.entity(entity).despawn();
    }
    for entity in &electric {
        commands.entity(entity).despawn();
    }
    for entity in &auras {
        commands.entity(entity).despawn();
    }
}
