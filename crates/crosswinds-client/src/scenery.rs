use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology, prelude::*};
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
        Mesh3d(meshes.add(Plane3d::default().mesh().size(420.0, 420.0))),
        MeshMaterial3d(sea),
        Transform::from_xyz(0.0, -5.1, 0.0),
    ));

    for i in 0..14 {
        let angle = i as f32 * std::f32::consts::TAU / 14.0;
        let distance = 1.15 * map.bounds[0].hypot(map.bounds[1]) * 0.5 + 33.0 * noise(i * 71);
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

    for cover in map.cover() {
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

    dress_routes(commands, meshes, materials, map, &shard, &shale[0], &copper);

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

fn dress_routes(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    map: &Terrain,
    stone: &Handle<Mesh>,
    cliff: &Handle<StandardMaterial>,
    bronze: &Handle<StandardMaterial>,
) {
    let rail = meshes.add(Cuboid::from_size(Vec3::ONE));
    let collar = meshes.add(Torus::new(0.68, 0.89));
    let bell = meshes.add(Cone {
        radius: 0.78,
        height: 1.28,
    });
    let wood = materials.add(Color::srgb(0.28, 0.16, 0.095));
    for (lane, route) in map.lanes.iter().enumerate() {
        let width = [7.5, 7.9, 9.0][lane];
        for (i, edge) in route.waypoints.windows(2).enumerate() {
            let from_end = i.min(route.waypoints.len() - 2 - i);
            // The central causeways and stacked approaches are exposed spans.
            if from_end > 2 {
                continue;
            }
            let a = Vec3::from_array(edge[0]);
            let b = Vec3::from_array(edge[1]);
            commands.spawn((
                Mesh3d(meshes.add(cliff_face(a, b, width, lane * 13 + from_end))),
                MeshMaterial3d(cliff.clone()),
                Transform::IDENTITY,
            ));
        }
        let sites = route.waypoints.iter().map(|p| Vec3::from_array(*p));
        for (i, site) in sites.enumerate() {
            if i % 2 != 0 {
                continue;
            }
            let height = (site.y + 6.0).max(2.1);
            let rock = site - Vec3::Y * (height * 0.52 + 0.6);
            shape(
                commands,
                stone,
                cliff,
                rock,
                Vec3::new(5.1, height, 5.4),
                Quat::from_rotation_y(i as f32 * 0.7),
            );
            if i == 2 || i + 3 == route.waypoints.len() {
                match lane {
                    0 => {
                        for side in [-1.0, 1.0] {
                            let plinth = site + Vec3::new(side * 2.8, 1.85, 0.0);
                            shape(
                                commands,
                                &rail,
                                cliff,
                                plinth,
                                Vec3::new(0.55, 3.7, 0.65),
                                Quat::IDENTITY,
                            );
                            shape(
                                commands,
                                &rail,
                                bronze,
                                plinth.with_y(site.y + 3.72),
                                Vec3::new(0.80, 0.28, 0.84),
                                Quat::IDENTITY,
                            );
                            shape(
                                commands,
                                &rail,
                                cliff,
                                site + Vec3::new(side * 1.86, 4.0, 0.0),
                                Vec3::new(2.0, 0.42, 0.68),
                                Quat::from_rotation_z(-side * 0.12),
                            );
                        }
                    }
                    2 => {
                        for side in [-1.0, 1.0] {
                            let edge = site + Vec3::new(0.0, 0.5, side * 3.1);
                            shape(
                                commands,
                                &rail,
                                &wood,
                                edge,
                                Vec3::new(4.8, 0.21, 0.19),
                                Quat::IDENTITY,
                            );
                            for along in [-2.1, 0.0, 2.1] {
                                shape(
                                    commands,
                                    &rail,
                                    &wood,
                                    edge + Vec3::X * along - Vec3::Y * 0.25,
                                    Vec3::new(0.18, 0.72, 0.24),
                                    Quat::IDENTITY,
                                );
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    let stormway = &map.lanes[1].waypoints;
    let court = Vec3::from_array(stormway[stormway.len() / 2]);
    for side in [-1.0, 1.0] {
        shape(
            commands,
            &rail,
            cliff,
            court + Vec3::new(side * 2.3, 1.67, 0.0),
            Vec3::new(0.36, 3.5, 0.38),
            Quat::IDENTITY,
        );
    }
    shape(
        commands,
        &rail,
        bronze,
        court + Vec3::Y * 3.5,
        Vec3::new(5.1, 0.21, 0.33),
        Quat::IDENTITY,
    );
    shape(
        commands,
        &bell,
        bronze,
        court + Vec3::Y * 2.83,
        Vec3::new(0.73, 0.68, 0.73),
        Quat::IDENTITY,
    );
    shape(
        commands,
        &collar,
        bronze,
        court + Vec3::Y * 2.44,
        Vec3::splat(0.70),
        Quat::IDENTITY,
    );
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

fn cliff_face(a: Vec3, b: Vec3, width: f32, seed: usize) -> Mesh {
    const CORNERS: usize = 12;
    let along = (b - a).with_y(0.0);
    let across = along.normalize().cross(Vec3::Y) * width;
    let center = a.lerp(b, 0.5);
    let ring = |level: usize| {
        std::array::from_fn::<_, CORNERS, _>(|corner| {
            let angle = corner as f32 * std::f32::consts::TAU / CORNERS as f32;
            let roughness = noise(seed * 19 + corner * 61);
            let (length_scale, width_scale) = [(0.49, 0.48), (0.46, 0.44), (0.54, 0.54)][level];
            let along_fraction = angle.cos() * length_scale;
            let side_fraction = angle.sin() * width_scale * (0.77 + roughness * 0.23);
            let edge = center + along * along_fraction + across * side_fraction;
            let top = a.lerp(b, 0.5 + along_fraction).y - 0.45;
            let y = [top, top * 0.41 - 5.4 * 0.59 - roughness * 0.6, -6.4][level];
            edge.with_y(y)
        })
    };
    let rings = [ring(0), ring(1), ring(2)];
    let mut vertices = Vec::with_capacity(2 * CORNERS * 6);
    let mut colors = Vec::with_capacity(vertices.capacity());
    for level in 0..2 {
        for i in 0..CORNERS {
            let next = (i + 1) % CORNERS;
            let [a, b, c, d] = [
                rings[level][i],
                rings[level][next],
                rings[level + 1][next],
                rings[level + 1][i],
            ];
            for mut triangle in [[a, b, c], [a, c, d]] {
                let normal = (triangle[1] - triangle[0]).cross(triangle[2] - triangle[0]);
                if normal.dot(((a + b) * 0.5 - center).with_y(0.0)) < 0.0 {
                    triangle.swap(1, 2);
                }
                let tint = (1.15 - level as f32 * 0.27) * (0.8 + noise(seed + i * 37) * 0.33);
                colors.extend([[tint * 0.95, tint, tint * 1.06, 1.0]; 3]);
                vertices.extend(triangle.map(|vertex| vertex.to_array()));
            }
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vertices);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.compute_flat_normals();
    mesh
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
