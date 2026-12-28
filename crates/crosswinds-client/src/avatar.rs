use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use bevy::{
    asset::io::embedded::EmbeddedAssetRegistry, gltf::GltfMaterialName, prelude::*,
    world_serialization::WorldInstanceReady,
};
use crosswinds_sim::{AbilityId, HeroDefinition, HeroId, HeroInstanceId, Player, Team};

use crate::{
    Actor, Game, PreviousPositions,
    loading::{InitialScene, scene_ready},
};

pub(crate) struct HeroArt;

const MODELS: [(HeroId, &str, &[u8]); 6] = [
    (
        HeroId::Brann,
        "heroes/brann.glb",
        include_bytes!("../../../assets/heroes/brann.glb"),
    ),
    (
        HeroId::Sable,
        "heroes/sable.glb",
        include_bytes!("../../../assets/heroes/sable.glb"),
    ),
    (
        HeroId::Ione,
        "heroes/ione.glb",
        include_bytes!("../../../assets/heroes/ione.glb"),
    ),
    (
        HeroId::Pip,
        "heroes/pip.glb",
        include_bytes!("../../../assets/heroes/pip.glb"),
    ),
    (
        HeroId::Kestral,
        "heroes/kestral.glb",
        include_bytes!("../../../assets/heroes/kestral.glb"),
    ),
    (
        HeroId::Vesper,
        "heroes/vesper.glb",
        include_bytes!("../../../assets/heroes/vesper.glb"),
    ),
];

impl Plugin for HeroArt {
    fn build(&self, app: &mut App) {
        let registry = app.world().resource::<EmbeddedAssetRegistry>();
        for (_, path, bytes) in MODELS {
            registry.insert_asset(PathBuf::new(), Path::new(path), bytes);
        }
        app.add_systems(Startup, spawn_avatars);
    }
}

#[derive(Component)]
pub(crate) struct Avatar(pub HeroId);

#[derive(Component)]
pub(crate) struct MatchAvatar(HeroInstanceId, Team);

pub(crate) fn sync_match_avatars(
    mut commands: Commands,
    online: Res<crate::net::Online>,
    game: Res<Game>,
    assets: Res<AssetServer>,
    existing: Query<(Entity, &MatchAvatar, &Avatar)>,
) {
    let dynamic =
        |id| online.round.is_some() || (id != game.0.hero.instance && id != game.0.enemy.instance);
    for (entity, marker, avatar) in &existing {
        if !dynamic(marker.0)
            || !game
                .0
                .hero_instance(marker.0)
                .is_some_and(|hero| hero.definition.id == avatar.0 && hero.team == marker.1)
        {
            commands.entity(entity).despawn();
        }
    }
    for hero in game.0.heroes().filter(|hero| dynamic(hero.instance)) {
        if existing.iter().any(|(_, marker, avatar)| {
            marker.0 == hero.instance && marker.1 == hero.team && avatar.0 == hero.definition.id
        }) {
            continue;
        }
        let id = hero.definition.id;
        let (_, path, _) = MODELS
            .iter()
            .find(|model| model.0 == id)
            .expect("hero model");
        let scene = assets.load(GltfAssetLabel::Scene(0).from_asset(format!("embedded://{path}")));
        let actor = if hero.instance == game.0.hero.instance {
            Actor::Player
        } else {
            Actor::Remote(hero.instance)
        };
        commands
            .spawn((
                Avatar(id),
                crate::cel_shading::CelShadeRoot,
                actor,
                MatchAvatar(hero.instance, hero.team),
                WorldAssetRoot(scene),
                InitialScene::default(),
                Transform::from_translation(Vec3::from_array(hero.position.to_array())),
                Visibility::Hidden,
            ))
            .observe(bind_scene)
            .observe(scene_ready);
    }
}

#[derive(Component)]
pub(crate) struct Joint {
    owner: Entity,
    rest: Quat,
    side: f32,
    kind: Motion,
}

enum Motion {
    Leg,
    Arm,
    Mantle,
}

impl Motion {
    fn from_node(name: &str) -> Option<(Self, f32)> {
        let (joint, side) = name.split_once('.')?;
        let side = match side {
            "-1" => -1.0,
            "1" => 1.0,
            _ => return None,
        };
        let motion = match joint {
            "Leg" => Self::Leg,
            "Arm" => Self::Arm,
            "Mantle" => Self::Mantle,
            _ => return None,
        };
        Some((motion, side))
    }
}

fn spawn_avatars(mut commands: Commands, assets: Res<AssetServer>, game: Res<Game>) {
    for hero in HeroDefinition::roster() {
        let (_, path, _) = MODELS
            .iter()
            .find(|model| model.0 == hero.id)
            .expect("roster hero must have an embedded model");
        let scene = assets.load(GltfAssetLabel::Scene(0).from_asset(format!("embedded://{path}")));
        commands
            .spawn((
                Avatar(hero.id),
                crate::cel_shading::CelShadeRoot,
                Actor::Player,
                WorldAssetRoot(scene.clone()),
                InitialScene::default(),
                Transform::IDENTITY,
                Visibility::Hidden,
            ))
            .observe(bind_scene)
            .observe(scene_ready);
        if hero.id == game.0.enemy.definition.id {
            commands
                .spawn((
                    Avatar(hero.id),
                    crate::cel_shading::CelShadeRoot,
                    Actor::Enemy,
                    WorldAssetRoot(scene),
                    InitialScene::default(),
                    Transform::IDENTITY,
                    Visibility::Hidden,
                ))
                .observe(bind_scene)
                .observe(scene_ready);
        }
    }
}

fn bind_scene(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    children: Query<&Children>,
    actors: Query<(&Actor, &Avatar, Option<&MatchAvatar>)>,
    nodes: Query<(&Name, &Transform)>,
    surfaces: Query<(&MeshMaterial3d<StandardMaterial>, &GltfMaterialName)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Ok((actor, avatar, network)) = actors.get(ready.entity) else {
        return;
    };
    let mut joints = 0;
    let mut recolored = HashMap::new();
    for entity in children.iter_descendants(ready.entity) {
        if let Ok((name, transform)) = nodes.get(entity)
            && let Some((kind, side)) = Motion::from_node(name.as_str())
        {
            commands.entity(entity).insert(Joint {
                owner: ready.entity,
                rest: transform.rotation,
                side,
                kind,
            });
            joints += 1;
        }
        if network.map_or(matches!(actor, Actor::Enemy), |network| {
            network.1 == Team::Gale
        }) && let Ok((handle, name)) = surfaces.get(entity)
            && let Some(material) = gale_material(&mut materials, &mut recolored, handle, &name.0)
        {
            commands.entity(entity).insert(MeshMaterial3d(material));
        }
    }

    let expected = if avatar.0 == HeroId::Brann { 4 } else { 6 };
    if joints != expected {
        error!(name: "hero.rig_incomplete", { hero = ?avatar.0, joints, expected }, "hero model has an incomplete animation rig");
    } else {
        debug!(name: "hero.rig_ready", { hero = ?avatar.0, joints }, "hero animation rig is ready");
    }
}

fn gale_material(
    materials: &mut Assets<StandardMaterial>,
    cache: &mut HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>>,
    source: &MeshMaterial3d<StandardMaterial>,
    name: &str,
) -> Option<Handle<StandardMaterial>> {
    let color = match name {
        "fabric" => Color::srgb(0.62, 0.22, 0.13),
        "seam" => Color::srgb(0.30, 0.091, 0.058),
        "trim" => Color::srgb(0.91, 0.59, 0.29),
        "rune" => Color::srgb(1.0, 0.32, 0.10),
        _ => return None,
    };
    let id = source.0.id();
    if let Some(handle) = cache.get(&id) {
        return Some(handle.clone());
    }
    let mut material = materials.get(id)?.clone();
    material.base_color = color;
    if name == "rune" {
        material.emissive = LinearRgba::rgb(2.0, 0.20, 0.048);
    }
    let handle = materials.add(material);
    cache.insert(id, handle.clone());
    Some(handle)
}

pub(crate) fn animate_joints(
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    previous: Res<PreviousPositions>,
    slams: Option<Res<crate::passive_effects::BrannSlamPoses>>,
    avatars: Query<&Actor, With<Avatar>>,
    mut joints: Query<(&Joint, &mut Transform), Without<Avatar>>,
) {
    let seconds_before_tick = fixed
        .timestep()
        .saturating_sub(fixed.overstep())
        .as_secs_f32();
    let phase = (game.0.time - seconds_before_tick).max(0.0);
    let now = crate::positions(&game.0);
    let meters = [
        now.hero.distance(previous.hero),
        now.enemy.distance(previous.enemy),
    ];
    for (joint, mut transform) in &mut joints {
        let Ok(actor) = avatars.get(joint.owner) else {
            continue;
        };
        let (state, travel) = match *actor {
            Actor::Player => (&game.0.hero, meters[0]),
            Actor::Enemy => (&game.0.enemy, meters[1]),
            Actor::Remote(id) => {
                let Some(state) = game.0.hero_instance(id) else {
                    continue;
                };
                (
                    state,
                    state.previous_position().distance(state.position).min(0.15),
                )
            }
        };
        let cast = game.0.cast_view_for(state.instance, seconds_before_tick);
        let attack = state.attack_pose(seconds_before_tick);
        let dashing = game.0.is_body_dashing(state.instance);
        let slam_pose = slams
            .as_ref()
            .and_then(|map| map.0.get(&state.instance).copied())
            .unwrap_or(0.0);
        let stride = (travel * 8.0).clamp(0.0, 1.0) * (phase * 13.0).sin() * joint.side;
        let attack_side = if state.attack_serial.is_multiple_of(2) {
            1.0
        } else {
            -1.0
        };
        let turn = if slam_pose > 0.0 && state.definition.id == HeroId::Brann {
            // Overhead windup into a heavy two-handed Anchor Slam impact.
            let arc = (slam_pose * std::f32::consts::PI).sin();
            let strike = (1.0 - slam_pose).clamp(0.0, 1.0);
            match joint.kind {
                Motion::Leg => {
                    Quat::from_rotation_x(joint.side * 0.28 * arc)
                        * Quat::from_rotation_z(joint.side * 0.14)
                }
                Motion::Arm => {
                    let pitch = -2.25 * arc + 1.05 * strike;
                    Quat::from_rotation_x(pitch) * Quat::from_rotation_z(-joint.side * 0.22 * arc)
                }
                Motion::Mantle => Quat::from_rotation_x(0.42 * arc + 0.16),
            }
        } else if dashing {
            match joint.kind {
                Motion::Leg => {
                    Quat::from_rotation_x(if joint.side > 0.0 { -0.85 } else { 0.55 })
                        * Quat::from_rotation_z(joint.side * 0.12)
                }
                Motion::Arm => {
                    Quat::from_rotation_x(-1.05) * Quat::from_rotation_z(joint.side * 0.48)
                }
                Motion::Mantle => Quat::from_rotation_x(0.65 + 0.10 * (phase * 14.0).sin()),
            }
        } else if state.definition.id == HeroId::Kestral && cast.is_none() && attack > 0.0 {
            let beat = state.attack_serial % 3;
            let (yaw_dir, pitch_boost) = match beat {
                0 => (0.75, 0.92),
                1 => (-0.75, 0.85),
                _ => (0.95, 1.08),
            };
            match joint.kind {
                Motion::Leg => {
                    Quat::from_rotation_z(joint.side * attack * 0.20)
                        * Quat::from_rotation_x(
                            stride * (1.0 - attack * 0.6) + joint.side * attack * 0.24,
                        )
                }
                Motion::Arm => {
                    if joint.side > 0.0 {
                        // Keep pitch <= ~62 deg so the -Z scimitar stays forward/up and never clips into the cloak.
                        Quat::from_rotation_y(yaw_dir * attack * 0.70)
                            * Quat::from_rotation_z(-yaw_dir * attack * 0.28)
                            * Quat::from_rotation_x(attack * pitch_boost)
                    } else {
                        Quat::from_rotation_y(-yaw_dir * attack * 0.40)
                            * Quat::from_rotation_x(attack * 0.48)
                    }
                }
                Motion::Mantle => {
                    // Negative X rotates hanging -Y cloak backward (+Z), billowing away from legs.
                    Quat::from_rotation_x(-attack * 0.45 - stride.abs() * 0.18)
                        * Quat::from_rotation_y(yaw_dir * attack * 0.20)
                }
            }
        } else if state.definition.id == HeroId::Pip && cast.is_none() && attack > 0.0 {
            match joint.kind {
                Motion::Leg => {
                    Quat::from_rotation_z(joint.side * attack * 0.16)
                        * Quat::from_rotation_x(
                            stride * (1.0 - attack * 0.7)
                                + attack_side * joint.side * attack * 0.20,
                        )
                }
                Motion::Arm => {
                    let lead = if joint.side == attack_side {
                        1.0
                    } else {
                        -0.35
                    };
                    Quat::from_rotation_y(attack_side * attack * 0.45)
                        * Quat::from_rotation_z(joint.side * attack * 0.30)
                        * Quat::from_rotation_x(-attack * 1.30 * lead - stride * 0.20)
                }
                Motion::Mantle => Quat::from_rotation_x(attack * 0.26 + stride.abs() * 0.16),
            }
        } else {
            match joint.kind {
                Motion::Leg => {
                    let brace = cast.map_or(attack * 0.10, |cast| cast.pose * 0.18);
                    Quat::from_rotation_z(brace * joint.side)
                        * Quat::from_rotation_x(stride * (0.60 - brace))
                }
                Motion::Arm => {
                    if let Some(cast) = cast {
                        let (pitch, yaw, roll) = match cast.ability {
                            AbilityId::BrannShoulderCharge => {
                                (0.75, 0.42 * joint.side, 0.25 * joint.side)
                            }
                            AbilityId::BrannGuardStance => {
                                (1.15, -0.45 * joint.side, 0.5 * joint.side)
                            }
                            AbilityId::BrannAnchorSweep => {
                                (0.7 * joint.side, 1.15, 0.8 * joint.side)
                            }
                            AbilityId::BrannShockwave => {
                                (1.7, 0.55 * joint.side, -0.55 * joint.side)
                            }
                            AbilityId::SablePiercingShot => {
                                (1.4 + 0.25 * joint.side, -0.3 * joint.side, 0.1)
                            }
                            AbilityId::SableSidestep => {
                                (0.65, 0.65 * joint.side, -0.5 * joint.side)
                            }
                            AbilityId::SableSnaringLine => {
                                (1.2, 0.75 * joint.side, 0.4 * joint.side)
                            }
                            AbilityId::SableVolley => (1.85, -0.4 * joint.side, 0.25 * joint.side),
                            AbilityId::IoneArcingOrb => (1.1, 0.6 * joint.side, -0.4 * joint.side),
                            AbilityId::IoneGroundSlow => {
                                (1.5, 0.25 * joint.side, 0.65 * joint.side)
                            }
                            AbilityId::IoneShield => (1.15, -0.45 * joint.side, 0.5 * joint.side),
                            AbilityId::IoneStormZone => (2.0, 0.7 * joint.side, -0.6 * joint.side),
                            AbilityId::PipFoldaway => (1.35, 0.45 * joint.side, -0.55 * joint.side),
                            AbilityId::PipExpressRoute => {
                                (0.95, -0.55 * joint.side, 0.35 * joint.side)
                            }
                            AbilityId::PipParcelPost => {
                                (1.45, 0.55 * joint.side, 0.25 * joint.side)
                            }
                            AbilityId::PipGrandOpening => {
                                (1.8, -0.5 * joint.side, 0.3 * joint.side)
                            }
                            AbilityId::KestralBelayLine => {
                                (-0.95, -0.50 * joint.side, 0.30 * joint.side)
                            }
                            AbilityId::KestralCrossCut => {
                                (-0.90, 1.05 * joint.side, 0.35 * joint.side)
                            }
                            AbilityId::KestralLeewardVault => {
                                (-0.85, 0.30 * joint.side, -0.45 * joint.side)
                            }
                            AbilityId::KestralTempestMooring => {
                                (-1.05, 0.50 * joint.side, -0.35 * joint.side)
                            }
                            AbilityId::VesperTollingBolt => {
                                (1.35, 0.35 * joint.side, -0.25 * joint.side)
                            }
                            AbilityId::VesperDampeningSquall => {
                                (1.55, -0.30 * joint.side, 0.50 * joint.side)
                            }
                            AbilityId::VesperGaleRepulse => {
                                (1.20, 0.90 * joint.side, 0.65 * joint.side)
                            }
                            AbilityId::VesperEyeOfTheBell => {
                                (2.05, 0.45 * joint.side, -0.50 * joint.side)
                            }
                        };
                        let pose = cast.pose * cast.pose * (3.0 - 2.0 * cast.pose);
                        let emphasis = if matches!(
                            cast.ability,
                            AbilityId::BrannShockwave
                                | AbilityId::SableVolley
                                | AbilityId::IoneStormZone
                                | AbilityId::KestralTempestMooring
                                | AbilityId::VesperEyeOfTheBell
                        ) {
                            1.28
                        } else {
                            1.12
                        };
                        // A recovery-only arc gives the release a follow-through while
                        // remaining continuous at both the release and the resting pose.
                        let follow_through = recovery_arc(cast.windup, cast.pose) * joint.side;
                        Quat::from_rotation_y(yaw * pose * emphasis + follow_through * 0.34)
                            * Quat::from_rotation_z(roll * pose * emphasis - follow_through * 0.26)
                            * Quat::from_rotation_x(-pitch * pose * emphasis)
                    } else {
                        Quat::from_rotation_y(attack * 0.22 * joint.side)
                            * Quat::from_rotation_x(-stride * 0.38 - attack * 0.85 * joint.side)
                    }
                }
                Motion::Mantle => {
                    let exertion = cast.map_or(attack, |cast| cast.pose);
                    let sign = if state.definition.id == HeroId::Kestral {
                        -1.0
                    } else {
                        1.0
                    };
                    Quat::from_rotation_x(
                        sign * (stride.abs() * 0.38 + (phase * 2.4).sin() * 0.11 + exertion * 0.16),
                    )
                }
            }
        };
        transform.rotation = joint.rest * turn;
    }
}

/// Pip shifts her weight and twists into each throw, alternating sides per attack.
pub(crate) fn pip_basic_body_pose(pose: f32, serial: u32) -> Quat {
    let pose = pose.clamp(0.0, 1.0);
    let side = if serial.is_multiple_of(2) { 1.0 } else { -1.0 };
    Quat::from_rotation_y(side * pose * 0.38)
        * Quat::from_rotation_z(side * pose * 0.22)
        * Quat::from_rotation_x(-pose * 0.20)
}

/// Kestral's 3-beat scimitar choreography: forehand cut, backhand sweep, and riptide twist.
pub(crate) fn kestral_basic_body_pose(pose: f32, serial: u32) -> Quat {
    let pose = pose.clamp(0.0, 1.0);
    let (yaw, roll, pitch) = match serial % 3 {
        0 => (0.48, 0.18, -0.24),
        1 => (-0.52, -0.20, -0.22),
        _ => (0.85, 0.24, -0.34),
    };
    Quat::from_rotation_y(yaw * pose)
        * Quat::from_rotation_z(roll * pose)
        * Quat::from_rotation_x(pitch * pose)
}

fn recovery_arc(windup: bool, pose: f32) -> f32 {
    if windup {
        0.0
    } else {
        (std::f32::consts::PI * pose).sin()
    }
}

/// A whole-body anticipation and release, layered over the facing supplied by
/// the simulation. It never changes the collision body or authoritative aim.
pub(crate) fn cast_body_pose(ability: AbilityId, pose: f32, windup: bool) -> Quat {
    let pose = pose.clamp(0.0, 1.0);
    let ease = pose * pose * (3.0 - 2.0 * pose);
    let release = recovery_arc(windup, pose);
    let (pitch, twist, roll) = match ability {
        AbilityId::BrannShoulderCharge => (0.35, 0.10, -0.20),
        AbilityId::BrannGuardStance => (-0.12, 0.12, 0.22),
        AbilityId::BrannAnchorSweep => (0.12, 0.52, 0.18),
        AbilityId::BrannShockwave => (-0.38, 0.12, -0.16),
        AbilityId::SablePiercingShot => (-0.16, -0.25, 0.13),
        AbilityId::SableSidestep => (0.22, 0.16, -0.30),
        AbilityId::SableSnaringLine => (-0.08, 0.38, 0.20),
        AbilityId::SableVolley => (-0.30, -0.20, 0.10),
        AbilityId::IoneArcingOrb => (-0.12, 0.25, -0.18),
        AbilityId::IoneGroundSlow => (0.26, -0.18, 0.18),
        AbilityId::IoneShield => (-0.12, 0.15, -0.20),
        AbilityId::IoneStormZone => (-0.40, 0.34, -0.12),
        AbilityId::PipFoldaway => (-0.20, 0.22, -0.16),
        AbilityId::PipExpressRoute => (0.38, -0.12, -0.22),
        AbilityId::PipParcelPost => (-0.16, 0.34, 0.10),
        AbilityId::PipGrandOpening => (-0.34, 0.30, -0.12),
        AbilityId::KestralBelayLine => (-0.18, 0.42, -0.18),
        AbilityId::KestralCrossCut => (0.18, 0.68, 0.24),
        AbilityId::KestralLeewardVault => (0.42, -0.16, -0.26),
        AbilityId::KestralTempestMooring => (-0.36, 0.34, -0.14),
        AbilityId::VesperTollingBolt => (-0.14, 0.28, -0.10),
        AbilityId::VesperDampeningSquall => (0.20, -0.24, 0.16),
        AbilityId::VesperGaleRepulse => (-0.18, 0.42, 0.22),
        AbilityId::VesperEyeOfTheBell => (-0.38, 0.26, -0.14),
    };
    Quat::from_rotation_y(twist * ease - twist * release * 0.45)
        * Quat::from_rotation_z(roll * ease - roll * release * 0.35)
        * Quat::from_rotation_x(pitch * ease - pitch * release * 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pip_basic_pose_alternates_and_returns_to_rest() {
        let left = pip_basic_body_pose(1.0, 1);
        let right = pip_basic_body_pose(1.0, 2);
        assert!(!left.abs_diff_eq(right, 0.01));
        assert!(left.y * right.y < 0.0);
        assert!(left.z * right.z < 0.0);
        assert!(pip_basic_body_pose(0.0, 1).abs_diff_eq(Quat::IDENTITY, 0.00001));
        assert!(pip_basic_body_pose(0.0, 2).abs_diff_eq(Quat::IDENTITY, 0.00001));
    }

    #[test]
    fn follow_through_is_continuous_at_release_and_rest() {
        assert_eq!(recovery_arc(true, 1.0), 0.0);
        assert!(recovery_arc(false, 1.0).abs() < 0.00001);
        assert_eq!(recovery_arc(false, 0.0), 0.0);
        assert!((recovery_arc(false, 0.5) - 1.0).abs() < 0.00001);
    }

    #[test]
    fn body_cast_poses_return_smoothly_to_the_resting_facing() {
        for hero in HeroDefinition::roster() {
            for ability in &hero.abilities {
                let rest = cast_body_pose(ability.id, 0.0, false);
                assert!(rest.abs_diff_eq(Quat::IDENTITY, 0.00001));
                let crescendo = cast_body_pose(ability.id, 1.0, true);
                let release = cast_body_pose(ability.id, 1.0, false);
                assert!(crescendo.is_finite() && crescendo.abs_diff_eq(release, 0.00001));
                assert!(!crescendo.abs_diff_eq(Quat::IDENTITY, 0.001));
            }
        }
    }

    #[test]
    fn gale_tint_does_not_change_the_tide_model_material() {
        let mut materials = Assets::<StandardMaterial>::default();
        let tide = Color::srgb(0.24, 0.60, 0.43);
        let source = MeshMaterial3d(materials.add(StandardMaterial {
            base_color: tide,
            ..default()
        }));
        let mut cache = HashMap::new();
        let gale = gale_material(&mut materials, &mut cache, &source, "fabric").unwrap();
        assert_eq!(materials.get(source.0.id()).unwrap().base_color, tide);
        assert_eq!(
            materials.get(gale.id()).unwrap().base_color,
            Color::srgb(0.62, 0.22, 0.13)
        );
        assert_eq!(
            gale_material(&mut materials, &mut cache, &source, "fabric"),
            Some(gale)
        );
    }
}
