use std::f32::consts::TAU;

use bevy::{asset::RenderAssetUsages, light::NotShadowCaster, mesh::PrimitiveTopology, prelude::*};
use crosswinds_sim::{CORE_HEAL_RADIUS, Team, Terrain};

use crate::{Game, scenery::MapLayer};

#[derive(Component)]
pub(crate) struct ArenaHealingMark;

pub(crate) fn material() -> StandardMaterial {
    StandardMaterial {
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        ..default()
    }
}

pub(crate) fn tower_mark(terrain: &Terrain, center: Vec3, radius: f32, team: Team) -> Mesh {
    let tint = match team {
        Team::Tide => [0.22, 0.83, 0.97],
        Team::Gale => [1.0, 0.49, 0.22],
    };
    marking(Some((terrain, center)), radius, tint, false)
}

pub(crate) fn healing_mark(ground: Option<(&Terrain, Vec3)>) -> Mesh {
    marking(ground, CORE_HEAL_RADIUS, [0.52, 1.0, 0.73], true)
}

fn marking(
    ground: Option<(&Terrain, Vec3)>,
    radius: f32,
    [r, g, b]: [f32; 3],
    healing: bool,
) -> Mesh {
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    // Gale Reach builds its headland paving above the collision deck.
    let clearance = if ground.is_some_and(|(terrain, _)| terrain.arena_site().is_none()) {
        0.145
    } else {
        0.06
    };
    let sample = |distance: f32, angle: f32| {
        let direction = Vec3::new(angle.cos(), 0.0, angle.sin());
        let offset = direction * distance;
        let height = match ground {
            Some((terrain, center)) => {
                let point = terrain.ground_point(center + offset + Vec3::Y, false)?;
                point.y - center.y
            }
            None => 0.0,
        };
        Some((offset + Vec3::Y * (height + clearance)).to_array())
    };
    let mut strip = |inner, outer, start, end, steps: usize, color| {
        for index in 0..steps {
            let a = start + (end - start) * index as f32 / steps as f32;
            let b = start + (end - start) * (index + 1) as f32 / steps as f32;
            if let [Some(ia), Some(oa), Some(ib), Some(ob)] = [
                sample(inner, a),
                sample(outer, a),
                sample(inner, b),
                sample(outer, b),
            ] {
                positions.extend([ia, ib, ob, ia, ob, oa]);
                colors.extend([color; 6]);
            }
        }
    };
    // The outside edge of the bright stripe is the gameplay boundary.
    let width = (radius * 0.035).clamp(0.055, 0.16);
    strip(radius - width, radius, 0.0, TAU, 256, [r, g, b, 0.88]);
    strip(
        radius - width * 1.7,
        radius - width,
        0.0,
        TAU,
        256,
        [0.01, 0.02, 0.03, 0.70],
    );
    let marks = if healing { 4 } else { 16 };
    for index in 0..marks {
        let center = TAU * index as f32 / marks as f32;
        let angle = width / radius;
        let tip = radius - width * 4.9;
        let top = radius - width * 2.1;
        strip(
            tip,
            top,
            center - angle * 0.4,
            center + angle * 0.4,
            2,
            [r, g, b, 0.83],
        );
        if healing {
            strip(
                tip + width,
                tip + width * 1.8,
                center - angle * 1.4,
                center - angle * 0.4,
                2,
                [r, g, b, 0.83],
            );
            strip(
                tip + width,
                tip + width * 1.8,
                center + angle * 0.4,
                center + angle * 1.4,
                2,
                [r, g, b, 0.83],
            );
        } else {
            strip(
                top,
                top + width * 0.28,
                center - angle * 2.7,
                center + angle * 2.7,
                4,
                [r, g, b, 0.56],
            );
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_NORMAL,
        vec![[0.0, 1.0, 0.0]; positions.len()],
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
}

pub(crate) fn spawn_arena_healing_mark(
    commands: &mut Commands,
    parent: Entity,
    meshes: &mut Assets<Mesh>,
    material: Handle<StandardMaterial>,
) {
    commands.spawn((
        Name::new("Arena spawn healing boundary"),
        ArenaHealingMark,
        ChildOf(parent),
        Mesh3d(meshes.add(healing_mark(None))),
        MeshMaterial3d(material),
        Transform::IDENTITY,
        Visibility::Hidden,
        NotShadowCaster,
    ));
}

pub(crate) fn place_arena_healing_mark(
    game: Res<Game>,
    mut marks: Query<(&mut Transform, &mut Visibility), With<ArenaHealingMark>>,
) {
    for (mut transform, mut visibility) in &mut marks {
        if MapLayer::for_game(&game) == MapLayer::Arena {
            let center = game.0.hero.healing_center(game.0.terrain());
            transform.translation = Vec3::new(center.x, center.y - 1.0, center.z);
            visibility.set_if_neq(Visibility::Inherited);
        } else {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}
