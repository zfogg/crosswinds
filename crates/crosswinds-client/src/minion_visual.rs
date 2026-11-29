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
        app.init_resource::<MinionHits>()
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
    armor: Handle<StandardMaterial>,
    hot_armor: Handle<StandardMaterial>,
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

#[derive(Resource, Default)]
struct MinionHits(HashMap<u32, f32>);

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
        armor: materials.add(Color::srgb(0.23, 0.33, 0.36)),
        hot_armor: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.55, 0.34),
            emissive: LinearRgba::rgb(1.25, 0.28, 0.09),
            ..default()
        }),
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
        transform.look_to(Vec3::from_array(unit.facing.to_array()), Vec3::Y);
    }
    for unit in units.iter().filter(|unit| missing.contains_key(&unit.id())) {
        let (team_index, heading) = match unit.team {
            Team::Tide => (0, Vec3::X),
            Team::Gale => (1, Vec3::NEG_X),
        };
        commands
            .spawn((
                MinionModel {
                    id: unit.id(),
                    fall_rotation: None,
                },
                Transform::from_translation(position(unit)).looking_to(heading, Vec3::Y),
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
                    Mesh3d(assets.crystal.clone()),
                    MeshMaterial3d(assets.lenses[team_index].clone()),
                    Transform::from_xyz(0.0, 0.04, -0.29)
                        .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_4)),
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
            });
    }
}

fn clear_hits(game: Res<Game>, mut hits: ResMut<MinionHits>) {
    if game.0.time == 0.0 {
        hits.0.clear();
    }
}

fn record_hits(game: Res<Game>, mut hits: ResMut<MinionHits>) {
    hits.0.retain(|_, at| game.0.time - *at < 0.24);
    for event in &game.0.events {
        if let SimEvent::Damage(damage) = event
            && damage.amount > 0.0
            && let Combatant::Minion { id, .. } = damage.target
        {
            hits.0.insert(id, game.0.time);
        }
    }
}

fn animate_combat(
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    hits: Res<MinionHits>,
    assets: Res<MinionAssets>,
    models: Query<(&MinionModel, &Children)>,
    mut fins: Query<(&MinionFin, &mut Transform)>,
    mut hulls: Query<&mut MeshMaterial3d<StandardMaterial>, With<MinionHull>>,
) {
    let before_tick = fixed
        .timestep()
        .saturating_sub(fixed.overstep())
        .as_secs_f32();
    for (model, children) in &models {
        let attack = game
            .0
            .minions()
            .iter()
            .find(|unit| unit.id() == model.id)
            .map_or(0.0, |unit| unit.attack_pose(before_tick));
        let hit = hits.0.get(&model.id).map_or(0.0, |at| {
            let age = game.0.time - before_tick - *at;
            if age < 0.0 {
                0.0
            } else {
                (1.0 - age / 0.19).clamp(0.0, 1.0)
            }
        });
        for child in children.iter() {
            if let Ok((fin, mut pose)) = fins.get_mut(child) {
                let side = fin.0;
                pose.rotation = Quat::from_rotation_z(side * (-0.28 + attack * 0.75 + hit * 0.23))
                    * Quat::from_rotation_y(-side * attack * 0.9);
                pose.translation.z = 0.08 - attack * 0.14;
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
