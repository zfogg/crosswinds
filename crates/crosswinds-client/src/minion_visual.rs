use bevy::prelude::*;
use crosswinds_sim::{MINION_MODEL_LIFT, Team};

use crate::{
    Game,
    deaths::{DeathLog, MINION_FALL_SECONDS},
};

pub(crate) struct MinionVisuals;

impl Plugin for MinionVisuals {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, build_assets)
            .add_systems(Update, present_minions);
    }
}

#[derive(Resource)]
struct MinionAssets {
    hull: Handle<Mesh>,
    fin: Handle<Mesh>,
    crystal: Handle<Mesh>,
    armor: Handle<StandardMaterial>,
    brass: Handle<StandardMaterial>,
    lenses: [Handle<StandardMaterial>; 2],
}

#[derive(Component)]
struct MinionModel {
    id: u32,
    fall_rotation: Option<Quat>,
}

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
                        Mesh3d(assets.fin.clone()),
                        MeshMaterial3d(assets.brass.clone()),
                        Transform::from_xyz(side * 0.27, 0.02, 0.08)
                            .with_rotation(Quat::from_rotation_z(-side * 0.28)),
                    ));
                }
            });
    }
}
