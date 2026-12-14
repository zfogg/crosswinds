use bevy::prelude::*;

use crate::{Game, menu::LiveMatch};

pub(crate) struct MovableTerrain;

#[derive(Component)]
struct WallModel {
    index: usize,
    size: [f32; 3],
    actual: Vec3,
    glow: f32,
    lit: bool,
    accent: Handle<StandardMaterial>,
}

impl Plugin for MovableTerrain {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(LiveMatch), spawn)
            .add_systems(
                Update,
                (reconcile, present).chain().run_if(in_state(LiveMatch)),
            )
            .add_systems(OnExit(LiveMatch), despawn);
    }
}

fn spawn(
    mut commands: Commands,
    game: Res<Game>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    textures: Option<Res<crate::art_textures::PropTextures>>,
) {
    let cube = meshes.add(Cuboid::from_size(Vec3::ONE));
    let stone = materials.add(StandardMaterial {
        base_color: Color::srgb(0.66, 0.80, 0.94),
        base_color_texture: textures.as_ref().map(|textures| textures.stone.clone()),
        perceptual_roughness: 0.8,
        ..default()
    });
    for (index, wall) in game.0.pushable_walls().iter().enumerate() {
        let bounds = wall.bounds();
        let size = Vec3::from_array(bounds.size);
        let trim = materials.add(StandardMaterial {
            base_color: Color::srgb(0.95, 0.67, 0.24),
            base_color_texture: textures.as_ref().map(|textures| textures.brass.clone()),
            emissive: LinearRgba::rgb(0.45, 0.18, 0.025),
            metallic: 0.45,
            ..default()
        });
        commands
            .spawn((
                Name::new("Movable stone gate"),
                WallModel {
                    index,
                    size: bounds.size,
                    actual: bounds.center.into(),
                    glow: 0.0,
                    lit: false,
                    accent: trim.clone(),
                },
                crate::cel_shading::CelShadeRoot,
                Transform::from_translation(bounds.center.into()),
                Visibility::Inherited,
            ))
            .with_children(|parent| {
                parent.spawn((
                    Mesh3d(cube.clone()),
                    MeshMaterial3d(stone.clone()),
                    Transform::from_scale(size),
                ));
                for y in [-0.35, 0.35] {
                    parent.spawn((
                        Mesh3d(cube.clone()),
                        MeshMaterial3d(trim.clone()),
                        Transform::from_xyz(0.0, size.y * y, 0.0).with_scale(Vec3::new(
                            size.x + 0.04,
                            0.08,
                            size.z + 0.04,
                        )),
                    ));
                }
                if let Some(direction) = wall.opening_direction() {
                    let direction = Vec3::from_array(direction);
                    parent
                        .spawn((
                            Transform::from_xyz(0.0, size.y * 0.5 + 0.08, 0.0).with_rotation(
                                Quat::from_rotation_y(-direction.z.atan2(direction.x)),
                            ),
                            Visibility::Inherited,
                        ))
                        .with_children(|arrow| {
                            for (x, z, angle, length) in [
                                (-0.10, 0.0, 0.0, 1.35),
                                (0.38, -0.25, -0.65, 0.75),
                                (0.38, 0.25, 0.65, 0.75),
                            ] {
                                arrow.spawn((
                                    Mesh3d(cube.clone()),
                                    MeshMaterial3d(trim.clone()),
                                    Transform::from_xyz(x, 0.0, z)
                                        .with_rotation(Quat::from_rotation_y(angle))
                                        .with_scale(Vec3::new(length, 0.09, 0.10)),
                                ));
                            }
                        });
                }
            });
    }
}

fn present(
    game: Res<Game>,
    time: Res<Time>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut models: Query<(&mut WallModel, &mut Transform)>,
) {
    for (mut model, mut transform) in &mut models {
        if let Some(wall) = game.0.pushable_walls().get(model.index) {
            let target = Vec3::from_array(wall.bounds().center);
            if target.distance_squared(model.actual) > 0.000001 {
                model.glow = 0.5;
                model.actual = target;
            } else {
                model.glow = (model.glow - time.delta_secs()).max(0.0);
            }
            let lit = model.glow > 0.0;
            if lit != model.lit {
                model.lit = lit;
                if let Some(mut material) = materials.get_mut(&model.accent) {
                    let intensity = if lit { 1.5 } else { 0.45 };
                    material.emissive =
                        LinearRgba::rgb(intensity, intensity * 0.4, intensity * 0.055);
                }
            }
            transform.translation = transform
                .translation
                .lerp(target, (time.delta_secs() * 16.0).min(1.0));
        }
    }
}

// OnlineLoading can begin before the baseline replaces the local map. Rebuild
// the meshes when that baseline changes the number or dimensions of walls.
fn reconcile(
    mut commands: Commands,
    game: Res<Game>,
    meshes: ResMut<Assets<Mesh>>,
    materials: ResMut<Assets<StandardMaterial>>,
    textures: Option<Res<crate::art_textures::PropTextures>>,
    models: Query<(Entity, &WallModel)>,
) {
    let walls = game.0.pushable_walls();
    if models.iter().count() == walls.len()
        && models.iter().all(|(_, model)| {
            walls
                .get(model.index)
                .is_some_and(|wall| wall.bounds().size == model.size)
        })
    {
        return;
    }
    for (entity, _) in &models {
        commands.entity(entity).despawn();
    }
    spawn(commands, game, meshes, materials, textures);
}

fn despawn(mut commands: Commands, models: Query<Entity, With<WallModel>>) {
    for entity in &models {
        commands.entity(entity).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosswinds_sim::{HeroId, MatchState};

    #[test]
    fn baseline_map_changes_rebuild_the_wall_model_and_movement_lights_it() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .insert_resource(Game(MatchState::new(HeroId::Sable)))
            .add_systems(Update, (reconcile, present).chain());
        app.update();
        let world = app.world_mut();
        let mut query = world.query::<&WallModel>();
        let campaign_size = query.single(world).unwrap().size;
        world.resource_mut::<Game>().0 = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        app.update();
        let world = app.world_mut();
        let mut query = world.query::<&WallModel>();
        let model = query.single(world).unwrap();
        assert_ne!(model.size, campaign_size);
        assert_eq!(model.size, [3.0, 3.0, 3.0]);
        let mut moved = world.resource::<Game>().0.pushable_walls()[0]
            .bounds()
            .center;
        moved[0] += 0.2;
        assert!(
            world
                .resource_mut::<Game>()
                .0
                .set_replica_pushable_walls(&[moved])
        );
        app.update();
        let world = app.world_mut();
        let mut query = world.query::<&WallModel>();
        assert!(query.single(world).unwrap().lit);
    }
}
