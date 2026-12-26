//! A small, luminous courier stamp above Pip when her priority parcel is ready.

use bevy::prelude::*;
use crosswinds_sim::{CombatBody, HeroInstanceId};

use crate::{Game, menu::LiveMatch, presentation::render_hero_position};

pub(crate) struct PriorityStampVisual;

impl Plugin for PriorityStampVisual {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, create_assets)
            .add_systems(Update, sync.run_if(in_state(LiveMatch)))
            .add_systems(OnExit(LiveMatch), clear);
    }
}

#[derive(Resource)]
struct StampAssets {
    shape: Handle<Mesh>,
    paper: Handle<StandardMaterial>,
    mark: Handle<StandardMaterial>,
}

#[derive(Component)]
struct Stamp(HeroInstanceId);

fn create_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(StampAssets {
        shape: meshes.add(Cuboid::from_size(Vec3::ONE)),
        paper: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.80, 0.38),
            emissive: LinearRgba::rgb(1.2, 0.55, 0.08),
            ..default()
        }),
        mark: materials.add(StandardMaterial {
            base_color: Color::srgb(0.99, 0.28, 0.38),
            emissive: LinearRgba::rgb(1.0, 0.08, 0.1),
            ..default()
        }),
    });
}

fn sync(
    mut commands: Commands,
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    time: Res<Time>,
    assets: Res<StampAssets>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    mut stamps: Query<(Entity, &Stamp, &mut Transform)>,
) {
    let camera = cameras.iter().next().map(GlobalTransform::translation);
    for (entity, stamp, mut transform) in &mut stamps {
        let Some(hero) = game.0.hero_instance(stamp.0).filter(|hero| {
            hero.is_alive()
                && hero.skill_is_ready(
                    crosswinds_sim::SkillId::PipPriorityParcel,
                    crosswinds_sim::SkillType::SkillPassive,
                )
                && !game.0.hero_hidden_in_bush(game.0.hero.team, hero)
                && game.0.can_scout_hero(game.0.hero.team, *hero)
        }) else {
            commands.entity(entity).despawn();
            continue;
        };
        transform.translation = render_hero_position(hero, fixed.overstep_fraction())
            + Vec3::Y * (1.25 + 0.05 * (time.elapsed_secs() * 3.0).sin());
        if let Some(camera) = camera {
            transform.look_at(camera, Vec3::Y);
        }
    }
    for hero in game.0.visible_heroes(game.0.hero.team).filter(|hero| {
        hero.is_alive()
            && hero.skill_is_ready(
                crosswinds_sim::SkillId::PipPriorityParcel,
                crosswinds_sim::SkillType::SkillPassive,
            )
            && game.0.can_scout_hero(game.0.hero.team, *hero)
    }) {
        if stamps.iter().any(|(_, stamp, _)| stamp.0 == hero.instance) {
            continue;
        }
        commands
            .spawn((
                Stamp(hero.instance),
                Transform::from_translation(
                    Vec3::from_array(hero.position.to_array()) + Vec3::Y * 1.25,
                ),
                Visibility::default(),
                crate::cel_shading::CelShadeRoot,
            ))
            .with_children(|stamp| {
                stamp.spawn((
                    Mesh3d(assets.shape.clone()),
                    MeshMaterial3d(assets.paper.clone()),
                    Transform::from_scale(Vec3::new(0.38, 0.32, 0.06)),
                ));
                stamp.spawn((
                    Mesh3d(assets.shape.clone()),
                    MeshMaterial3d(assets.mark.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.04)
                        .with_scale(Vec3::new(0.16, 0.16, 0.04))
                        .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_4)),
                ));
                stamp.spawn((
                    PointLight {
                        color: Color::srgb(1.0, 0.70, 0.24),
                        intensity: 100.0,
                        range: 2.0,
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::default(),
                ));
            });
    }
}

fn clear(mut commands: Commands, stamps: Query<Entity, With<Stamp>>) {
    for entity in &stamps {
        commands.entity(entity).despawn();
    }
}
