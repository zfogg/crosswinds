use bevy::{platform::collections::HashMap, prelude::*};
use crosswinds_sim::{Combatant, MINION_MODEL_LIFT, SimEvent, Team};

use crate::{
    Game,
    deaths::{DeathLog, MINION_FALL_SECONDS},
    menu::Screen,
    tick,
};

pub(crate) struct MinionVisuals;

impl Plugin for MinionVisuals {
    fn build(&self, app: &mut App) {
        app.init_resource::<MinionCombatCues>()
            .add_systems(Startup, build_assets)
            .add_systems(OnEnter(Screen::Playing), clear_hits)
            .add_systems(
                FixedUpdate,
                record_hits.after(tick).run_if(in_state(Screen::Playing)),
            )
            .add_systems(Update, (present_minions, animate_combat).chain());
    }
}

#[derive(Resource)]
struct MinionAssets {
    hull: Handle<Mesh>,
    fin: Handle<Mesh>,
    crystal: Handle<Mesh>,
    striker: Handle<Mesh>,
    spark: Handle<Mesh>,
    armor: Handle<StandardMaterial>,
    hot_armor: Handle<StandardMaterial>,
    alarm: Handle<StandardMaterial>,
    brass: Handle<StandardMaterial>,
    lenses: [Handle<StandardMaterial>; 2],
}

#[derive(Component)]
struct MinionModel {
    id: u32,
    fall_rotation: Option<Quat>,
}

#[derive(Component)]
struct MinionHull;

#[derive(Component)]
struct MinionFin(f32);

#[derive(Component)]
struct MinionStriker;

#[derive(Component)]
struct MinionEye(usize);

#[derive(Component)]
struct MinionSpark(f32);

#[derive(Default)]
struct CombatCue {
    hit: Option<f32>,
    landed: Option<f32>,
}

#[derive(Resource, Default)]
struct MinionCombatCues(HashMap<u32, CombatCue>);

type ModelParts<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Transform,
        &'static mut Visibility,
        Option<&'static MinionFin>,
        Has<MinionStriker>,
        Option<&'static MinionSpark>,
        Has<MinionHull>,
    ),
>;

fn build_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let lens = |[r, g, b]: [f32; 3]| StandardMaterial {
        base_color: Color::srgb(r, g, b),
        emissive: LinearRgba::rgb(r * 2.0, g * 2.0, b * 2.0),
        ..default()
    };
    commands.insert_resource(MinionAssets {
        hull: meshes.add(Sphere::new(0.5).mesh().ico(0).expect("valid icosphere")),
        fin: meshes.add(Cuboid::new(0.24, 0.09, 0.32)),
        crystal: meshes.add(Cuboid::new(0.17, 0.17, 0.17)),
        striker: meshes.add(Cuboid::new(0.22, 0.13, 0.46)),
        spark: meshes.add(Cuboid::new(0.04, 0.20, 0.04)),
        armor: materials.add(Color::srgb(0.23, 0.33, 0.36)),
        hot_armor: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.69, 0.32),
            emissive: LinearRgba::rgb(2.5, 0.62, 0.08),
            ..default()
        }),
        alarm: materials.add(lens([1.0, 0.83, 0.14])),
        brass: materials.add(StandardMaterial {
            base_color: Color::srgb(0.59, 0.37, 0.19),
            metallic: 0.6,
            perceptual_roughness: 0.45,
            ..default()
        }),
        lenses: [
            materials.add(lens([0.07, 0.77, 0.98])),
            materials.add(lens([1.0, 0.25, 0.08])),
        ],
    });
}

fn present_minions(
    mut commands: Commands,
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    assets: Res<MinionAssets>,
    deaths: Res<DeathLog>,
    mut models: Query<(Entity, &mut MinionModel, &mut Transform)>,
) {
    let units = game.0.minions();
    let time = game.0.time
        - fixed
            .timestep()
            .saturating_sub(fixed.overstep())
            .as_secs_f32();
    let mut missing: bevy::platform::collections::HashMap<_, _> =
        units.iter().map(|unit| (unit.id(), unit)).collect();
    let position = |unit: &crosswinds_sim::Minion| {
        let interpolated = unit
            .previous_position()
            .lerp(unit.position, fixed.overstep_fraction());
        Vec3::from_array(interpolated.to_array())
            + Vec3::Y * (MINION_MODEL_LIFT + 0.021 * (time * 9.0 + unit.id() as f32).sin())
    };
    for (entity, mut model, mut transform) in &mut models {
        let Some(unit) = missing.remove(&model.id) else {
            if let Some((impact, started)) = deaths.minion_death(model.id) {
                let fall = ((time - started) / MINION_FALL_SECONDS).clamp(0.0, 1.0);
                let from = *model.fall_rotation.get_or_insert(transform.rotation);
                transform.translation = impact + Vec3::Y * (MINION_MODEL_LIFT - 0.42 * fall * fall);
                transform.rotation = from * Quat::from_rotation_z(fall * 2.4);
                transform.scale = Vec3::splat(1.0 - 0.8 * fall.powi(3));
            } else {
                commands.entity(entity).despawn();
            }
            continue;
        };
        if model.fall_rotation.take().is_some() {
            transform.scale = Vec3::ONE;
        }
        transform.translation = position(unit);
        let rotation = |forward| {
            Transform::IDENTITY
                .looking_to(Vec3::from_array(forward), Vec3::Y)
                .rotation
        };
        transform.rotation = rotation(unit.previous_facing().to_array())
            .slerp(rotation(unit.facing.to_array()), fixed.overstep_fraction());
    }
    for unit in units.iter().filter(|unit| missing.contains_key(&unit.id())) {
        let team_index = match unit.team {
            Team::Tide => 0,
            Team::Gale => 1,
        };
        commands
            .spawn((
                MinionModel {
                    id: unit.id(),
                    fall_rotation: None,
                },
                Transform::from_translation(position(unit))
                    .looking_to(Vec3::from_array(unit.facing.to_array()), Vec3::Y),
                Visibility::Inherited,
            ))
            .with_children(|body| {
                body.spawn((
                    MinionHull,
                    Mesh3d(assets.hull.clone()),
                    MeshMaterial3d(assets.armor.clone()),
                    Transform::from_scale(Vec3::new(0.53, 0.44, 0.67)),
                ));
                body.spawn((
                    MinionEye(team_index),
                    Mesh3d(assets.crystal.clone()),
                    MeshMaterial3d(assets.lenses[team_index].clone()),
                    Transform::from_xyz(0.0, 0.04, -0.29)
                        .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_4)),
                ));
                body.spawn((
                    MinionStriker,
                    Mesh3d(assets.striker.clone()),
                    MeshMaterial3d(assets.lenses[team_index].clone()),
                    Transform::from_xyz(0.0, 0.0, -0.27),
                ));
                for side in [-1.0, 1.0] {
                    body.spawn((
                        MinionFin(side),
                        Mesh3d(assets.fin.clone()),
                        MeshMaterial3d(assets.brass.clone()),
                        Transform::from_xyz(side * 0.27, 0.02, 0.08)
                            .with_rotation(Quat::from_rotation_z(-side * 0.28)),
                    ));
                }
                for angle in [0.1_f32, 1.36, 2.62, 3.88, 5.14] {
                    body.spawn((
                        MinionSpark(angle),
                        Mesh3d(assets.spark.clone()),
                        MeshMaterial3d(assets.hot_armor.clone()),
                        Transform::IDENTITY,
                        Visibility::Hidden,
                    ));
                }
            });
    }
}

fn clear_hits(game: Res<Game>, mut hits: ResMut<MinionCombatCues>) {
    if game.0.time == 0.0 {
        hits.0.clear();
    }
}

fn record_hits(game: Res<Game>, mut hits: ResMut<MinionCombatCues>) {
    let now = game.0.time;
    hits.0.retain(|_, cue| {
        [cue.hit, cue.landed]
            .into_iter()
            .flatten()
            .any(|at| now - at < 0.28)
    });
    for event in &game.0.events {
        if let SimEvent::Damage(damage) = event {
            if let Combatant::Minion { id, .. } = damage.source {
                hits.0.entry(id).or_default().landed = Some(now);
            }
            if damage.amount > 0.0
                && let Combatant::Minion { id, .. } = damage.target
            {
                hits.0.entry(id).or_default().hit = Some(now);
            }
        }
    }
}

fn animate_combat(
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    hits: Res<MinionCombatCues>,
    assets: Res<MinionAssets>,
    models: Query<(&MinionModel, &Children)>,
    mut parts: ModelParts,
    mut hulls: Query<&mut MeshMaterial3d<StandardMaterial>, With<MinionHull>>,
    mut eyes: Query<(&MinionEye, &mut MeshMaterial3d<StandardMaterial>), Without<MinionHull>>,
) {
    let before_tick = fixed
        .timestep()
        .saturating_sub(fixed.overstep())
        .as_secs_f32();
    for (model, children) in &models {
        let pulse = |at: Option<f32>, duration: f32| {
            at.map_or(0.0, |at| {
                let age = game.0.time - before_tick - at;
                if age < 0.0 {
                    0.0
                } else {
                    (1.0 - age / duration).clamp(0.0, 1.0)
                }
            })
        };
        let cue = hits.0.get(&model.id);
        let hit = pulse(cue.and_then(|cue| cue.hit), 0.22);
        let contact = pulse(cue.and_then(|cue| cue.landed), 0.13);
        let unit = game.0.minions().iter().find(|unit| unit.id() == model.id);
        let pose = unit.map_or(0.0, |unit| unit.attack_pose(before_tick));
        let attack = if contact > 0.0 {
            pose.max(contact)
        } else {
            pose
        };
        let bracing = (-attack).max(0.0);
        let thrust = attack.max(0.0);
        let recoil = hit * (hit * std::f32::consts::TAU).cos();
        let alert = unit.is_some_and(|unit| unit.focused_hero().is_some());
        for child in children.iter() {
            let Ok((mut pose, mut visibility, fin, striker, spark, hull)) = parts.get_mut(child)
            else {
                continue;
            };
            if let Some(fin) = fin {
                let side = fin.0;
                pose.rotation = Quat::from_rotation_z(
                    side * (-0.28 + bracing * 1.6 + thrust * 0.45 + recoil * 0.24),
                ) * Quat::from_rotation_y(-side * attack * 1.1);
                pose.translation.z = 0.08 - thrust * 0.17;
            }
            if striker {
                pose.translation.z = -0.27 - 0.53 * thrust + 0.22 * bracing;
                pose.rotation = Quat::from_rotation_x(-0.72 * bracing + 0.12 * thrust);
                pose.scale = Vec3::new(
                    1.0 + 0.3 * contact,
                    1.0 + 0.4 * contact,
                    0.43 + 0.57 * thrust,
                );
            }
            if let Some(spark) = spark {
                *visibility = if hit > 0.0 {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                let phase = 1.0 - hit;
                let direction = Vec3::new(spark.0.cos(), 0.0, spark.0.sin());
                pose.translation =
                    direction * (0.29 + phase * 0.54) + Vec3::Y * (0.15 + phase * 0.31);
                pose.rotation = Quat::from_rotation_arc(Vec3::Y, (direction + Vec3::Y).normalize());
                pose.scale = Vec3::new(hit, hit * 1.55, hit);
            }
            if hull {
                pose.translation =
                    Vec3::new(0.055 * recoil, 0.085 * recoil, 0.10 * hit - 0.13 * thrust);
                pose.rotation = Quat::from_rotation_x(0.32 * bracing - 0.22 * thrust)
                    * Quat::from_rotation_z(0.42 * recoil);
            }
            if let Ok((eye, mut material)) = eyes.get_mut(child) {
                let wanted = if alert {
                    &assets.alarm
                } else {
                    &assets.lenses[eye.0]
                };
                if material.0 != *wanted {
                    material.0 = wanted.clone();
                }
                pose.scale = Vec3::splat(1.0 + 0.75 * bracing + 0.35 * contact);
            }
            if let Ok(mut material) = hulls.get_mut(child) {
                let wanted = if hit > 0.15 {
                    &assets.hot_armor
                } else {
                    &assets.armor
                };
                if material.0 != *wanted {
                    material.0 = wanted.clone();
                }
            }
        }
    }
}
