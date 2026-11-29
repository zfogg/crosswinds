use bevy::prelude::*;
use crosswinds_sim::Team;

use crate::Game;

#[derive(Component)]
struct Fireball;

#[derive(Component)]
struct FlameLobe {
    length: f32,
    radius: f32,
    orbit: f32,
    phase: f32,
}

#[derive(Resource)]
struct FireballAssets {
    sphere: Handle<Mesh>,
    core: Handle<StandardMaterial>,
    mantle: [Handle<StandardMaterial>; 2],
}

#[derive(Default, Resource)]
struct FireballPool(Vec<Entity>);

pub(crate) struct Fireballs;

impl Plugin for Fireballs {
    fn build(&self, app: &mut App) {
        app.init_resource::<FireballPool>()
            .add_systems(Startup, load_fireballs)
            .add_systems(Update, (present_fireballs, animate_flames).chain());
    }
}

fn load_fireballs(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let core = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.87, 0.48),
        emissive: LinearRgba::rgb(5.0, 2.6, 0.42),
        ..default()
    });
    let flame = |color, glow| StandardMaterial {
        base_color: color,
        emissive: glow,
        alpha_mode: AlphaMode::Add,
        ..default()
    };
    let tide = materials.add(flame(
        Color::srgba(1.0, 0.48, 0.05, 0.42),
        LinearRgba::rgb(3.2, 0.62, 0.035),
    ));
    let gale = materials.add(flame(
        Color::srgba(1.0, 0.20, 0.025, 0.42),
        LinearRgba::rgb(3.2, 0.21, 0.04),
    ));
    commands.insert_resource(FireballAssets {
        sphere: meshes.add(Sphere::new(1.0)),
        core,
        mantle: [tide, gale],
    });
}

fn spawn_fireball(
    commands: &mut Commands,
    assets: &FireballAssets,
    transform: Transform,
) -> Entity {
    commands
        .spawn((Fireball, transform, Visibility::Inherited))
        .with_children(|fireball| {
            fireball.spawn((
                Mesh3d(assets.sphere.clone()),
                MeshMaterial3d(assets.core.clone()),
                Transform::from_scale(Vec3::new(0.096, 0.096, 0.14)),
            ));
            for (length, radius, orbit, phase) in [
                (0.10, 0.15, 0.025, 0.0),
                (0.26, 0.11, 0.055, 2.0),
                (0.45, 0.068, 0.075, 3.8),
                (0.70, 0.042, 0.10, 5.2),
            ] {
                fireball.spawn((
                    FlameLobe {
                        length,
                        radius,
                        orbit,
                        phase,
                    },
                    Mesh3d(assets.sphere.clone()),
                    MeshMaterial3d(assets.mantle[0].clone()),
                    Transform::from_xyz(0.0, 0.0, length).with_scale(Vec3::splat(radius)),
                ));
            }
        })
        .id()
}

fn present_fireballs(
    mut commands: Commands,
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    assets: Res<FireballAssets>,
    mut pool: ResMut<FireballPool>,
    mut roots: Query<(&mut Transform, &mut Visibility), With<Fireball>>,
) {
    let mut count = 0;
    for (index, flight) in game.0.projectile_frames().enumerate() {
        count = index + 1;
        let direction = Vec3::from_array(flight.direction);
        let up = if direction.y.abs() < 0.95 {
            Vec3::Y
        } else {
            Vec3::Z
        };
        let position = Vec3::from_array(flight.previous)
            .lerp(Vec3::from_array(flight.position), fixed.overstep_fraction());
        let pose = Transform::from_translation(position).looking_to(direction, up);
        if let Some(entity) = pool.0.get(index) {
            if let Ok((mut transform, mut visibility)) = roots.get_mut(*entity) {
                *transform = pose;
                visibility.set_if_neq(Visibility::Inherited);
            }
        } else {
            pool.0.push(spawn_fireball(&mut commands, &assets, pose));
        }
    }
    for &entity in &pool.0[count..] {
        if let Ok((_, mut visibility)) = roots.get_mut(entity) {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

fn animate_flames(
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    assets: Res<FireballAssets>,
    pool: Res<FireballPool>,
    children: Query<&Children, With<Fireball>>,
    mut lobes: Query<(
        &FlameLobe,
        &mut Transform,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let time = game.0.time + fixed.overstep().as_secs_f32();
    for (index, flight) in game.0.projectile_frames().enumerate() {
        let Ok(children) = children.get(pool.0[index]) else {
            continue;
        };
        let mantle = &assets.mantle[usize::from(flight.team == Team::Gale)];
        for child in children.iter() {
            let Ok((lobe, mut transform, mut material)) = lobes.get_mut(child) else {
                continue;
            };
            let phase = time * 37.0 + lobe.phase;
            let flicker = 0.88 + 0.18 * (phase * 1.5).sin();
            transform.translation = Vec3::new(
                phase.cos() * lobe.orbit,
                phase.sin() * lobe.orbit,
                lobe.length * flicker,
            );
            transform.scale = Vec3::new(lobe.radius, lobe.radius, lobe.radius * 1.9) * flicker;
            if material.0 != *mantle {
                material.0 = mantle.clone();
            }
        }
    }
}
