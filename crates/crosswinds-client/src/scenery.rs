use bevy::prelude::*;
use crosswinds_sim::{CORE_RADIUS, Team, Terrain};

use crate::Game;

#[derive(Component)]
pub(crate) struct CoreModel(Team);

#[derive(Component)]
pub(crate) struct CoreCrystal;

#[derive(Component)]
pub(crate) struct CoreWard(Team);

pub(crate) fn build_coast(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    map: &Terrain,
) {
    let slab = meshes.add(Cuboid::from_size(Vec3::ONE));
    let mut rock = Sphere::new(0.5).mesh().ico(0).expect("valid icosphere");
    rock.duplicate_vertices();
    rock.compute_flat_normals();
    let shard = meshes.add(rock);
    let shale = [
        materials.add(Color::srgb(0.18, 0.23, 0.25)),
        materials.add(Color::srgb(0.14, 0.21, 0.22)),
        materials.add(Color::srgb(0.21, 0.29, 0.30)),
    ];
    let copper = materials.add(StandardMaterial {
        base_color: Color::srgb(0.52, 0.31, 0.15),
        metallic: 0.54,
        perceptual_roughness: 0.5,
        ..default()
    });
    let sea = materials.add(StandardMaterial {
        base_color: Color::srgb(0.028, 0.21, 0.24),
        metallic: 0.48,
        perceptual_roughness: 0.27,
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(160.0, 160.0))),
        MeshMaterial3d(sea),
        Transform::from_xyz(0.0, -5.1, 0.0),
    ));

    let [width, _, depth] = map.ground.size;
    for span in 0..4 {
        let horizontal = span < 2;
        let length = if horizontal { width } else { depth };
        let teeth = (length / 1.35).round() as usize;
        let side = if span % 2 == 0 { -1.0 } else { 1.0 };
        for i in 0..teeth {
            let t = (i as f32 + 0.5) / teeth as f32;
            let height = 2.7 + 2.3 * noise(i * 17 + span * 59);
            let along = (t - 0.5) * length;
            let edge = if horizontal {
                Vec3::new(along, 0.0, side * depth * 0.49)
            } else {
                Vec3::new(side * width * 0.49, 0.0, along)
            };
            shape(
                commands,
                &shard,
                &shale[(span + i) % shale.len()],
                edge + Vec3::NEG_Y * (height * 0.5 + 0.18),
                Vec3::new(2.0, height, 2.1),
                Quat::from_rotation_y(t * 9.0 + span as f32),
            );
            if i % 4 == 1 {
                shape(
                    commands,
                    &slab,
                    &copper,
                    edge + Vec3::NEG_Y * 0.34,
                    Vec3::new(0.31, 0.73, 0.31),
                    Quat::from_rotation_y(0.785),
                );
            }
        }
    }

    for i in 0..14 {
        let angle = i as f32 * std::f32::consts::TAU / 14.0;
        let distance = 29.0 + 28.0 * noise(i * 71);
        let height = 5.0 + 14.0 * noise(i * 139);
        shape(
            commands,
            &shard,
            &shale[i % shale.len()],
            Vec3::new(
                angle.cos() * distance,
                height * 0.24 - 5.5,
                angle.sin() * distance,
            ),
            Vec3::new(3.5 + noise(i * 13) * 6.0, height, 4.0 + noise(i * 31) * 5.0),
            Quat::from_rotation_y(angle * 2.0) * Quat::from_rotation_z(0.12 * angle.cos()),
        );
    }

    for cover in &map.cover {
        let cover_center = Vec3::from_array(cover.center);
        let [x, y, z] = cover.size;
        for sign in [-1.0, 1.0] {
            for end in [-1.0, 1.0] {
                shape(
                    commands,
                    &slab,
                    &copper,
                    cover_center + Vec3::new(sign * (x * 0.5 + 0.022), 0.0, end * z * 0.39),
                    Vec3::new(0.08, y * 0.95, 0.13),
                    Quat::IDENTITY,
                );
            }
        }
        shape(
            commands,
            &slab,
            &shale[2],
            cover_center + Vec3::Y * (y * 0.5 + 0.04),
            Vec3::new(x + 0.08, 0.13, z + 0.08),
            Quat::IDENTITY,
        );
    }

    let pedestal = meshes.add(Cylinder::new(CORE_RADIUS, 0.28));
    let ward_shape = meshes.add(Sphere::new(1.0));
    for site in &map.cores {
        let color = match site.team {
            Team::Tide => [0.08, 0.82, 1.0],
            Team::Gale => [1.0, 0.24, 0.10],
        };
        let prism = materials.add(StandardMaterial {
            base_color: Color::srgb(color[0], color[1], color[2]),
            emissive: LinearRgba::rgb(color[0] * 2.7, color[1] * 2.7, color[2] * 2.7),
            metallic: 0.35,
            perceptual_roughness: 0.35,
            ..default()
        });
        let ward = materials.add(StandardMaterial {
            base_color: Color::srgba(color[0], color[1], color[2], 0.16),
            emissive: LinearRgba::rgb(color[0] * 0.8, color[1] * 0.8, color[2] * 0.8),
            alpha_mode: AlphaMode::Blend,
            ..default()
        });
        commands
            .spawn((
                CoreModel(site.team),
                Transform::from_translation(Vec3::from_array(site.position)),
                Visibility::Inherited,
            ))
            .with_children(|core| {
                core.spawn((
                    Mesh3d(pedestal.clone()),
                    MeshMaterial3d(copper.clone()),
                    Transform::from_xyz(0.0, 0.16, 0.0),
                ));
                core.spawn((
                    CoreCrystal,
                    Mesh3d(shard.clone()),
                    MeshMaterial3d(prism),
                    Transform::from_xyz(0.0, CORE_RADIUS + 0.22, 0.0)
                        .with_scale(Vec3::new(1.05, 1.86, 1.05)),
                ));
                core.spawn((
                    CoreWard(site.team),
                    Mesh3d(ward_shape.clone()),
                    MeshMaterial3d(ward),
                    Transform::from_xyz(0.0, 1.15, 0.0).with_scale(Vec3::new(1.34, 1.22, 1.34)),
                ));
                for angle in [0.0_f32, 2.094, 4.188] {
                    let axis = Vec3::new(angle.cos(), 0.0, angle.sin());
                    core.spawn((
                        Mesh3d(slab.clone()),
                        MeshMaterial3d(shale[0].clone()),
                        Transform::from_translation(axis * 0.79 + Vec3::Y * 0.53)
                            .with_scale(Vec3::new(0.27, 0.9, 0.29))
                            .with_rotation(
                                Quat::from_rotation_y(-angle) * Quat::from_rotation_z(0.2),
                            ),
                    ));
                }
            });
    }
}

fn shape(
    commands: &mut Commands,
    mesh: &Handle<Mesh>,
    material: &Handle<StandardMaterial>,
    position: Vec3,
    size: Vec3,
    rotation: Quat,
) {
    commands.spawn((
        Mesh3d(mesh.clone()),
        MeshMaterial3d(material.clone()),
        Transform::from_translation(position)
            .with_scale(size)
            .with_rotation(rotation),
    ));
}

fn noise(seed: usize) -> f32 {
    ((seed as u32).wrapping_mul(1_109_351_893).rotate_left(13) & 1023) as f32 / 1023.0
}

pub(crate) fn animate_cores(
    game: Res<Game>,
    mut cores: Query<(&CoreModel, &mut Visibility), Without<CoreWard>>,
    mut wards: Query<(&CoreWard, &mut Visibility)>,
    mut crystals: Query<&mut Transform, With<CoreCrystal>>,
) {
    for (core, mut visibility) in &mut cores {
        let hp = match core.0 {
            Team::Tide => game.0.tide_core,
            Team::Gale => game.0.gale_core,
        };
        visibility.set_if_neq(if hp > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    for mut crystal in &mut crystals {
        let phase = game.0.time;
        crystal.translation.y = CORE_RADIUS + 0.22 + (phase * 2.4).sin() * 0.13;
        crystal.rotation = Quat::from_rotation_y(phase * 0.45) * Quat::from_rotation_z(0.22);
    }
    for (ward, mut visibility) in &mut wards {
        visibility.set_if_neq(if game.0.core_is_protected(ward.0) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}
