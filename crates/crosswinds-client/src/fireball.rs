use bevy::prelude::*;
use crosswinds_sim::{AttackOutcome, PROJECTILE_RADIUS, ProjectileImpact, SimEvent, Team};

use crate::{Game, menu::Screen, tick};

#[derive(Component)]
struct Fireball(Team);

#[derive(Component)]
struct ImpactFlash;

const FLASH_SECONDS: f32 = 0.24;

struct TimedImpact {
    hit: ProjectileImpact,
    start: f32,
    time: f32,
    flash: Option<Entity>,
}

#[derive(Default, Resource)]
struct Impacts(Vec<TimedImpact>);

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
    cover_flash: Handle<StandardMaterial>,
}

#[derive(Default, Resource)]
struct FireballPool(Vec<Entity>);

pub(crate) struct Fireballs;

impl Plugin for Fireballs {
    fn build(&self, app: &mut App) {
        app.init_resource::<FireballPool>()
            .init_resource::<Impacts>()
            .add_systems(Startup, load_fireballs)
            .add_systems(OnEnter(Screen::Playing), reset_impacts)
            .add_systems(
                FixedUpdate,
                record_impacts.after(tick).run_if(in_state(Screen::Playing)),
            )
            .add_systems(
                Update,
                (present_fireballs, animate_flames, present_impacts).chain(),
            );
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
    let cover_flash = materials.add(flame(
        Color::srgba(0.64, 0.81, 0.94, 0.45),
        LinearRgba::rgb(0.75, 1.50, 2.40),
    ));
    commands.insert_resource(FireballAssets {
        sphere: meshes.add(Sphere::new(1.0)),
        core,
        mantle: [tide, gale],
        cover_flash,
    });
}

fn spawn_fireball(
    commands: &mut Commands,
    assets: &FireballAssets,
    transform: Transform,
    team: Team,
) -> Entity {
    commands
        .spawn((Fireball(team), transform, Visibility::Inherited))
        .with_children(|fireball| {
            fireball.spawn((
                Mesh3d(assets.sphere.clone()),
                MeshMaterial3d(assets.core.clone()),
                Transform::from_scale(Vec3::splat(PROJECTILE_RADIUS)),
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
    impacts: Res<Impacts>,
    mut pool: ResMut<FireballPool>,
    mut roots: Query<(&mut Transform, &mut Visibility, &mut Fireball)>,
) {
    let now = presentation_time(game.0.time, &fixed);
    let active = game.0.projectile_frames().map(|flight| {
        let start = Vec3::from_array(flight.previous);
        let end = Vec3::from_array(flight.position);
        (
            start.lerp(end, fixed.overstep_fraction()),
            Vec3::from_array(flight.direction),
            flight.team,
        )
    });
    let final_steps = impacts.0.iter().filter_map(|impact| {
        if !impact.hit.stopped || now >= impact.time || impact.time <= impact.start {
            return None;
        }
        let fraction = ((now - impact.start) / (impact.time - impact.start)).clamp(0.0, 1.0);
        Some((
            Vec3::from_array(impact.hit.from.lerp(impact.hit.center, fraction).to_array()),
            Vec3::from_array(impact.hit.direction.to_array()),
            impact.hit.team,
        ))
    });
    let mut count = 0;
    for (index, (position, direction, team)) in active.chain(final_steps).enumerate() {
        count = index + 1;
        let up = if direction.y.abs() < 0.95 {
            Vec3::Y
        } else {
            Vec3::Z
        };
        let pose = Transform::from_translation(position).looking_to(direction, up);
        if let Some(entity) = pool.0.get(index) {
            if let Ok((mut transform, mut visibility, mut fireball)) = roots.get_mut(*entity) {
                *transform = pose;
                visibility.set_if_neq(Visibility::Inherited);
                fireball.0 = team;
            }
        } else {
            pool.0
                .push(spawn_fireball(&mut commands, &assets, pose, team));
        }
    }
    for &entity in &pool.0[count..] {
        if let Ok((_, mut visibility, _)) = roots.get_mut(entity) {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

fn animate_flames(
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    assets: Res<FireballAssets>,
    fireballs: Query<(&Fireball, &Children, &Visibility)>,
    mut lobes: Query<(
        &FlameLobe,
        &mut Transform,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let time = game.0.time + fixed.overstep().as_secs_f32();
    for (fireball, children, visibility) in &fireballs {
        if *visibility == Visibility::Hidden {
            continue;
        }
        let mantle = &assets.mantle[usize::from(fireball.0 == Team::Gale)];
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

fn presentation_time(match_time: f32, fixed: &Time<Fixed>) -> f32 {
    match_time - fixed.timestep().as_secs_f32() + fixed.overstep().as_secs_f32()
}

fn record_impacts(game: Res<Game>, fixed: Res<Time<Fixed>>, mut impacts: ResMut<Impacts>) {
    let dt = fixed.timestep().as_secs_f32();
    let start = game.0.time - dt;
    for event in &game.0.events {
        if let SimEvent::ProjectileImpact(hit) = *event {
            impacts.0.push(TimedImpact {
                hit,
                start,
                time: start + hit.tick_fraction * dt,
                flash: None,
            });
        }
    }
}

fn reset_impacts(mut commands: Commands, game: Res<Game>, mut impacts: ResMut<Impacts>) {
    if game.0.time == 0.0 {
        for flash in impacts.0.drain(..).filter_map(|impact| impact.flash) {
            commands.entity(flash).despawn();
        }
    }
}

fn present_impacts(
    mut commands: Commands,
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    assets: Res<FireballAssets>,
    mut impacts: ResMut<Impacts>,
    mut flashes: Query<&mut Transform, With<ImpactFlash>>,
) {
    let now = presentation_time(game.0.time, &fixed);
    impacts.0.retain_mut(|impact| {
        let age = now - impact.time;
        if age < 0.0 {
            return true;
        }
        let duration = match impact.hit.outcome {
            AttackOutcome::Hit => FLASH_SECONDS,
            AttackOutcome::Blocked => 0.18,
            AttackOutcome::Missed => 0.12,
        };
        if age >= duration {
            if let Some(flash) = impact.flash {
                commands.entity(flash).despawn();
            }
            return false;
        }
        let center = Vec3::from_array(impact.hit.center.to_array());
        let direction = Vec3::from_array(impact.hit.direction.to_array());
        let phase = age / duration;
        let mantle = &assets.mantle[usize::from(impact.hit.team == Team::Gale)];
        let (pose, material) = match impact.hit.outcome {
            AttackOutcome::Hit => {
                let radius = (0.08 + 0.85 * phase) * (1.0 - phase);
                (
                    Transform::from_translation(center + direction * PROJECTILE_RADIUS)
                        .with_scale(Vec3::splat(radius)),
                    mantle,
                )
            }
            AttackOutcome::Blocked => {
                let radius = (0.09 + 1.1 * phase) * (1.0 - phase);
                (
                    Transform::from_translation(center - direction * phase * 0.18)
                        .with_rotation(Quat::from_rotation_arc(Vec3::Z, direction))
                        .with_scale(Vec3::new(radius, radius, 0.21 * radius)),
                    &assets.cover_flash,
                )
            }
            AttackOutcome::Missed => (
                Transform::from_translation(center + direction * phase * 0.12)
                    .with_scale(Vec3::splat(0.08 * (1.0 - phase))),
                mantle,
            ),
        };
        if let Some(flash) = impact.flash {
            if let Ok(mut transform) = flashes.get_mut(flash) {
                *transform = pose;
            }
        } else {
            impact.flash = Some(
                commands
                    .spawn((
                        ImpactFlash,
                        Mesh3d(assets.sphere.clone()),
                        MeshMaterial3d(material.clone()),
                        pose,
                    ))
                    .id(),
            );
        }
        true
    });
}
