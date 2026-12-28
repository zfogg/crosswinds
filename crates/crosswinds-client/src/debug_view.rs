use bevy::prelude::*;
use crosswinds_sim::{
    CORE_RADIUS, CombatBody, HitShape, MatchState, PROJECTILE_RADIUS, Team, hit_shape_rotation,
};

use crate::{Game, ShoulderLook, menu::Screen};

pub(crate) struct DebugViews;

impl Plugin for DebugViews {
    fn build(&self, app: &mut App) {
        app.init_resource::<Views>()
            .add_systems(Update, present.run_if(in_state(Screen::Playing)));
    }
}

#[derive(Resource, Default)]
struct Views {
    bodies: bool,
    aim: bool,
    paths: bool,
}

fn present(
    keys: Res<ButtonInput<KeyCode>>,
    mut views: ResMut<Views>,
    game: Res<Game>,
    look: Res<ShoulderLook>,
    mut gizmos: Gizmos,
) {
    views.bodies ^= keys.just_pressed(KeyCode::F6);
    views.aim ^= keys.just_pressed(KeyCode::F7);
    views.paths ^= keys.just_pressed(KeyCode::F8);
    let game = &game.0;
    if views.bodies {
        for unit in [&game.hero, &game.enemy] {
            draw_body(&mut gizmos, unit);
        }
        for unit in game.minions() {
            draw_body(&mut gizmos, unit);
        }
        for unit in game.towers() {
            draw_body(&mut gizmos, unit);
        }
        for team in [Team::Tide, Team::Gale] {
            let center = game.terrain().core_position(team) + Vec3::Y * CORE_RADIUS;
            gizmos.sphere(
                Isometry3d::from_translation(center),
                CORE_RADIUS,
                team_color(team),
            );
        }
        for shot in game.projectile_frames() {
            gizmos.sphere(
                Isometry3d::from_translation(Vec3::from_array(shot.position)),
                PROJECTILE_RADIUS,
                team_color(shot.team),
            );
        }
    }
    if views.aim {
        draw_aim(&mut gizmos, game, &look);
    }
    if views.paths {
        draw_paths(&mut gizmos, game);
    }
}

fn team_color(team: Team) -> Color {
    match team {
        Team::Tide => Color::srgb(0.16, 0.92, 1.0),
        Team::Gale => Color::srgb(1.0, 0.35, 0.24),
    }
}

fn draw_body(gizmos: &mut Gizmos, body: &impl CombatBody) {
    if !body.is_alive() {
        return;
    }
    let origin = body.hurtbox().position;
    let rotation = hit_shape_rotation(body.facing());
    let color = match body.combatant().team_opt() {
        Some(team) => team_color(team),
        None => Color::srgb(0.95, 0.78, 0.24),
    };
    body.visit_hit_shapes(&mut |shape| match shape {
        HitShape::Ellipsoid { center, size } => {
            let center = origin + rotation * center;
            let axes = size * 0.5;
            for (a, b) in [(Vec3::X, Vec3::Y), (Vec3::X, Vec3::Z), (Vec3::Y, Vec3::Z)] {
                let ring = (0..=16).map(|i| {
                    let angle = i as f32 * std::f32::consts::TAU / 16.0;
                    let point = (a * angle.cos() + b * angle.sin()) * axes;
                    center + rotation * point
                });
                gizmos.linestrip(ring, color);
            }
        }
        HitShape::Box {
            center,
            size,
            rotation: local,
        } => {
            let frame = Isometry3d::new(origin + rotation * center, rotation * local);
            gizmos.primitive_3d(&Cuboid::from_size(size), frame, color);
        }
        HitShape::Cylinder {
            center,
            radius,
            height,
        } => {
            let frame = Isometry3d::new(origin + rotation * center, rotation);
            gizmos.primitive_3d(&Cylinder::new(radius, height), frame, color);
        }
    });
}

fn draw_aim(gizmos: &mut Gizmos, game: &MatchState, look: &ShoulderLook) {
    let origin = game.hero.position;
    let bridge = game.shortcut_active();
    let camera = look.camera(game.terrain(), origin, bridge);
    let contact = crate::aim_at_reticle(game, look);
    gizmos.line(
        camera.translation,
        contact.point,
        Color::srgb(0.3, 0.81, 1.0),
    );
    let end = origin + (contact.point - origin).clamp_length_max(game.hero.definition.attack_range);
    let wall = game.terrain().sphere_cast_in_match(
        origin.to_array(),
        end.to_array(),
        PROJECTILE_RADIUS,
        bridge,
    );
    gizmos.line(
        origin,
        origin.lerp(end, wall.unwrap_or(1.0)),
        Color::srgb(1.0, 0.82, 0.24),
    );
    if let Some(fraction) = wall {
        gizmos.sphere(
            Isometry3d::from_translation(origin.lerp(end, fraction)),
            PROJECTILE_RADIUS,
            Color::srgb(1.0, 0.38, 0.22),
        );
    }
}

fn draw_paths(gizmos: &mut Gizmos, game: &MatchState) {
    let map = game.terrain();
    let lift = Vec3::Y * 0.15;
    for (lane, color) in [
        Color::srgb(0.62, 0.72, 1.0),
        Color::srgb(1.0, 0.82, 0.32),
        Color::srgb(0.94, 0.47, 0.28),
    ]
    .into_iter()
    .take(map.lanes.len())
    .enumerate()
    {
        gizmos.linestrip(
            map.lane_route(lane, Team::Tide).map(|point| point + lift),
            color,
        );
    }
    for path in &map.connections {
        gizmos.linestrip(
            path.iter()
                .copied()
                .map(|point| Vec3::from_array(point) + lift),
            Color::srgb(0.64, 0.76, 0.81),
        );
    }
    if game.shortcut_active() {
        let [from, to] = map.shortcut_endpoints();
        gizmos.line(from + lift, to + lift, Color::srgb(0.22, 0.9, 1.0));
    }
    gizmos.linestrip(game.bot_route(), Color::srgb(0.48, 1.0, 0.29));
}
