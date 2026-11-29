use bevy::{ecs::hierarchy::ChildSpawnerCommands, prelude::*};
use crosswinds_sim::{AbilityId, HeroId};

use crate::{Actor, Game, PreviousPositions};

#[derive(Component)]
pub(crate) struct Avatar(pub HeroId);

#[derive(Component)]
pub(crate) struct Joint {
    anchor: Vec3,
    side: f32,
    kind: Motion,
}

enum Motion {
    Leg,
    Arm,
    Mantle,
}

struct Geometry {
    beveled: Handle<Mesh>,
    plate: Handle<Mesh>,
    point: Handle<Mesh>,
}

struct Palette {
    coat: Handle<StandardMaterial>,
    trim: Handle<StandardMaterial>,
    leather: Handle<StandardMaterial>,
    steel: Handle<StandardMaterial>,
    light: Handle<StandardMaterial>,
}

pub(crate) fn spawn_avatars(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let geometry = Geometry {
        beveled: meshes.add(Sphere::new(0.5).mesh().ico(1).expect("valid icosphere")),
        plate: meshes.add(Cuboid::from_size(Vec3::ONE)),
        point: meshes.add(Cone {
            radius: 0.5,
            height: 1.0,
        }),
    };
    let leather = materials.add(Color::srgb(0.075, 0.085, 0.09));
    let steel = materials.add(StandardMaterial {
        base_color: Color::srgb(0.25, 0.34, 0.39),
        metallic: 0.55,
        perceptual_roughness: 0.43,
        ..default()
    });
    for (id, gale, coat, trim) in [
        (HeroId::Brann, false, [0.15, 0.33, 0.37], [0.83, 0.58, 0.23]),
        (HeroId::Sable, false, [0.13, 0.44, 0.45], [0.66, 0.77, 0.51]),
        (HeroId::Ione, false, [0.32, 0.20, 0.46], [0.74, 0.67, 0.96]),
        (HeroId::Sable, true, [0.48, 0.16, 0.11], [0.98, 0.56, 0.28]),
    ] {
        let rgb = |[r, g, b]: [f32; 3]| Color::srgb(r, g, b);
        let palette = Palette {
            coat: materials.add(rgb(coat)),
            trim: materials.add(StandardMaterial {
                base_color: rgb(trim),
                metallic: 0.33,
                perceptual_roughness: 0.50,
                ..default()
            }),
            leather: leather.clone(),
            steel: steel.clone(),
            light: materials.add(StandardMaterial {
                base_color: rgb(trim),
                emissive: LinearRgba::rgb(trim[0] * 1.8, trim[1] * 1.8, trim[2] * 1.8),
                ..default()
            }),
        };
        commands
            .spawn((
                if gale { Actor::Enemy } else { Actor::Player },
                Avatar(id),
                Transform::from_xyz(if gale { 8.0 } else { -8.0 }, 1.0, 0.0),
                Visibility::Hidden,
            ))
            .with_children(|root| sculpt(root, &geometry, &palette, id));
    }
}

fn part(
    parent: &mut ChildSpawnerCommands,
    mesh: &Handle<Mesh>,
    material: &Handle<StandardMaterial>,
    position: Vec3,
    size: Vec3,
    rotation: Quat,
) {
    parent.spawn((
        Mesh3d(mesh.clone()),
        MeshMaterial3d(material.clone()),
        Transform::from_translation(position)
            .with_scale(size)
            .with_rotation(rotation),
    ));
}

fn rod(
    parent: &mut ChildSpawnerCommands,
    geo: &Geometry,
    material: &Handle<StandardMaterial>,
    ends: [Vec3; 2],
    width: f32,
) {
    let delta = ends[1] - ends[0];
    part(
        parent,
        &geo.plate,
        material,
        ends[0].lerp(ends[1], 0.5),
        Vec3::new(width, delta.length(), width),
        Quat::from_rotation_arc(Vec3::Y, delta.normalize()),
    );
}

fn sculpt(root: &mut ChildSpawnerCommands, geo: &Geometry, pal: &Palette, hero: HeroId) {
    let crosswinds_sim::HeroSilhouette {
        width,
        helmet_y: chin,
        depth,
    } = crosswinds_sim::HeroSilhouette::for_hero(hero);
    let v = Vec3::new;
    let fixed = Quat::IDENTITY;
    part(
        root,
        &geo.beveled,
        &pal.coat,
        v(0.0, 0.30, 0.0),
        v(width, 0.83, depth),
        fixed,
    );
    part(
        root,
        &geo.beveled,
        &pal.leather,
        v(0.0, -0.06, 0.0),
        v(width * 0.78, 0.30, depth),
        fixed,
    );
    part(
        root,
        &geo.plate,
        &pal.trim,
        v(0.0, 0.03, -depth * 0.32),
        v(width * 0.72, 0.085, 0.12),
        fixed,
    );
    let helmet = if hero == HeroId::Brann {
        &pal.steel
    } else {
        &pal.coat
    };
    part(
        root,
        &geo.beveled,
        helmet,
        v(0.0, chin, 0.0),
        v(0.40, 0.46, 0.39),
        fixed,
    );
    part(
        root,
        &geo.plate,
        &pal.light,
        v(0.0, chin + 0.01, -0.17),
        v(0.23, 0.043, 0.075),
        fixed,
    );
    part(
        root,
        &geo.plate,
        &pal.trim,
        v(0.0, 0.45, -depth * 0.49),
        v(0.11, 0.11, 0.06),
        Quat::from_rotation_z(0.785),
    );

    for side in [-1.0, 1.0] {
        let leg_anchor = v(side * width * 0.21, -0.12, 0.0);
        root.spawn((
            Joint {
                anchor: leg_anchor,
                side,
                kind: Motion::Leg,
            },
            Transform::from_translation(leg_anchor),
            Visibility::Inherited,
        ))
        .with_children(|leg| {
            let thickness = width * 0.30;
            part(
                leg,
                &geo.beveled,
                &pal.leather,
                v(0.0, -0.31, 0.0),
                v(thickness, 0.72, thickness),
                fixed,
            );
            part(
                leg,
                &geo.plate,
                &pal.steel,
                v(0.0, -0.72, -0.06),
                v(thickness, 0.20, 0.34),
                fixed,
            );
            part(
                leg,
                &geo.beveled,
                &pal.trim,
                v(0.0, -0.38, -0.08),
                v(thickness, 0.25, 0.14),
                fixed,
            );
        });

        let arm_anchor = v(side * (width * 0.45 + 0.075), 0.56, 0.0);
        root.spawn((
            Joint {
                anchor: arm_anchor,
                side,
                kind: Motion::Arm,
            },
            Transform::from_translation(arm_anchor),
            Visibility::Inherited,
        ))
        .with_children(|arm| {
            let plating = if hero == HeroId::Brann { 0.39 } else { 0.24 };
            part(
                arm,
                &geo.beveled,
                &pal.trim,
                Vec3::ZERO,
                v(plating, 0.28, 0.33),
                fixed,
            );
            part(
                arm,
                &geo.beveled,
                &pal.coat,
                v(side * 0.07, -0.27, -0.02),
                v(0.20, 0.59, 0.23),
                Quat::from_rotation_z(side * 0.20),
            );
            part(
                arm,
                &geo.plate,
                &pal.steel,
                v(side * 0.10, -0.48, -0.03),
                v(0.19, 0.19, 0.21),
                fixed,
            );
            if side > 0.0 {
                weapon(arm, geo, pal, hero);
            }
        });
    }

    if hero != HeroId::Brann {
        for side in [-1.0, 1.0] {
            let anchor = v(side * (width * 0.22), 0.58, depth * 0.46);
            root.spawn((
                Joint {
                    anchor,
                    side,
                    kind: Motion::Mantle,
                },
                Transform::from_translation(anchor),
                Visibility::Inherited,
            ))
            .with_children(|mantle| {
                let length = if hero == HeroId::Ione { 1.30 } else { 0.78 };
                part(
                    mantle,
                    &geo.plate,
                    &pal.coat,
                    v(side * 0.04, -length * 0.45, 0.09),
                    v(0.24, length, 0.07),
                    Quat::from_rotation_z(side * 0.15) * Quat::from_rotation_x(-0.14),
                );
            });
        }
    }
}

fn weapon(root: &mut ChildSpawnerCommands, geo: &Geometry, pal: &Palette, hero: HeroId) {
    let v = Vec3::new;
    let x = 0.13;
    let z = -0.09;
    match hero {
        HeroId::Brann => {
            rod(root, geo, &pal.steel, [v(x, -0.87, z), v(x, 0.45, z)], 0.08);
            rod(
                root,
                geo,
                &pal.trim,
                [v(x - 0.25, 0.28, z), v(x + 0.25, 0.28, z)],
                0.09,
            );
            for side in [-1.0, 1.0] {
                let elbow = v(x + side * 0.29, -0.92, z);
                let tip = v(x + side * 0.55, -0.69, z);
                rod(root, geo, &pal.steel, [v(x, -0.77, z), elbow], 0.14);
                rod(root, geo, &pal.steel, [elbow, tip], 0.13);
                part(
                    root,
                    &geo.point,
                    &pal.trim,
                    tip,
                    v(0.29, 0.28, 0.22),
                    Quat::from_rotation_z(-side * 0.42),
                );
            }
        }
        HeroId::Sable => {
            let bow = [
                v(x, -0.92, z + 0.1),
                v(x, -0.77, z - 0.18),
                v(x, -0.46, z - 0.24),
                v(x, -0.19, z - 0.18),
                v(x, -0.04, z + 0.1),
            ];
            for edge in bow.windows(2) {
                rod(root, geo, &pal.trim, [edge[0], edge[1]], 0.062);
            }
            rod(root, geo, &pal.steel, [bow[0], bow[4]], 0.022);
            part(
                root,
                &geo.beveled,
                &pal.light,
                bow[2],
                v(0.15, 0.14, 0.17),
                Quat::IDENTITY,
            );
        }
        HeroId::Ione => {
            rod(
                root,
                geo,
                &pal.steel,
                [v(x, -1.38, z), v(x, 0.72, z)],
                0.065,
            );
            let crown = v(x, 0.85, z);
            part(
                root,
                &geo.beveled,
                &pal.light,
                crown,
                v(0.23, 0.39, 0.23),
                Quat::from_rotation_z(0.28),
            );
            for side in [-1.0, 1.0] {
                rod(
                    root,
                    geo,
                    &pal.trim,
                    [v(x, 0.59, z), v(x + side * 0.19, 0.85, z)],
                    0.05,
                );
                rod(
                    root,
                    geo,
                    &pal.trim,
                    [v(x + side * 0.19, 0.85, z), v(x + side * 0.08, 1.08, z)],
                    0.05,
                );
            }
        }
    }
}

pub(crate) fn animate_joints(
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    previous: Res<PreviousPositions>,
    avatars: Query<&Actor, With<Avatar>>,
    mut joints: Query<(&ChildOf, &Joint, &mut Transform), Without<Avatar>>,
) {
    let seconds_before_tick = fixed
        .timestep()
        .saturating_sub(fixed.overstep())
        .as_secs_f32();
    let phase = game.0.time - seconds_before_tick;
    let now = crate::positions(&game.0);
    let meters = [
        now.hero.distance(previous.hero),
        now.enemy.distance(previous.enemy),
    ];
    let cast = game.0.cast_view(seconds_before_tick);
    for (parent, joint, mut transform) in &mut joints {
        let Ok(actor) = avatars.get(parent.parent()) else {
            continue;
        };
        let (travel, attack) = match actor {
            Actor::Player => (meters[0], game.0.hero.attack_pose(seconds_before_tick)),
            Actor::Enemy => (meters[1], game.0.enemy.attack_pose(seconds_before_tick)),
        };
        let stride = (travel * 8.0).clamp(0.0, 1.0) * (phase * 13.0).sin() * joint.side;
        let turn = match joint.kind {
            Motion::Leg => Quat::from_rotation_x(stride * 0.60),
            Motion::Arm => {
                if let (Actor::Player, Some(cast)) = (actor, cast) {
                    let (pitch, yaw) = match cast.ability {
                        AbilityId::BrannGuardStance | AbilityId::IoneShield => {
                            (1.15, -0.45 * joint.side)
                        }
                        _ => match game.0.hero.definition.id {
                            HeroId::Brann => (0.6 * joint.side, 0.75),
                            HeroId::Sable => (1.25 + joint.side * 0.30, -0.25 * joint.side),
                            HeroId::Ione => (0.95, 0.53 * joint.side),
                        },
                    };
                    Quat::from_rotation_y(yaw * cast.pose)
                        * Quat::from_rotation_x(-pitch * cast.pose)
                } else {
                    Quat::from_rotation_x(-stride * 0.38 - attack * 0.85 * joint.side)
                }
            }
            Motion::Mantle => {
                Quat::from_rotation_x(stride.abs() * 0.38 + (phase * 2.4).sin() * 0.11)
            }
        };
        transform.translation = joint.anchor;
        transform.rotation = turn;
    }
}
