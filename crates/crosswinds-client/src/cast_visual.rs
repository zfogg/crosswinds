use bevy::prelude::*;
use crosswinds_sim::{
    AbilityId, BasicWindupView, CastView, HeroId, MatchState, PROJECTILE_RADIUS, PlacementPreview,
    Terrain,
};

use crate::{
    Game, PlayerInput, PreviousPositions, ShoulderLook, aim_at_position, render_hero_position,
};

pub(crate) fn present(
    game: Res<Game>,
    input: Res<PlayerInput>,
    look: Res<ShoulderLook>,
    previous: Res<PreviousPositions>,
    fixed: Res<Time<Fixed>>,
    mut gizmos: Gizmos,
    seats: Option<Res<crate::script::ScriptSeats>>,
) {
    let game = &game.0;
    let bridge = game.shortcut_active();
    let before_tick = fixed
        .timestep()
        .saturating_sub(fixed.overstep())
        .as_secs_f32();
    if let Some(windup) = game.basic_windup(game.enemy.team, before_tick) {
        let origin = previous.enemy.lerp(
            Vec3::from_array(game.enemy.position.to_array()),
            fixed.overstep_fraction(),
        );
        draw_enemy_windup(&mut gizmos, game.terrain(), origin, windup, bridge);
    }
    let hero = seats
        .as_ref()
        .map_or(&game.hero, |seats| seats.viewed(game));
    let alpha = fixed.overstep_fraction();
    let position = if hero.instance == game.hero.instance {
        previous
            .hero
            .lerp(Vec3::from_array(hero.position.to_array()), alpha)
    } else {
        render_hero_position(hero, alpha)
    };
    if let Some(cast) = game
        .cast_view_for(hero.instance, before_tick)
        .filter(|cast| cast.windup)
    {
        if let Some(placement) = cast.ground {
            let color = if placement.ready {
                Color::srgb(0.82, 0.57, 1.0)
            } else {
                Color::srgb(0.99, 0.41, 0.24)
            };
            draw_placement(&mut gizmos, game, cast.ability, placement, color, position);
            placement_ring(
                &mut gizmos,
                game,
                cast.ability,
                Vec3::from_array(placement.center.to_array()),
                placement.radius * (1.0 - 0.78 * cast.pose),
                color,
            );
        }
        draw_charge(
            &mut gizmos,
            game.terrain(),
            position,
            hero.definition.id,
            cast,
            bridge,
        );
    } else if let Some(ability) = input.placement.filter(|_| look.captured)
        && seats
            .as_ref()
            .is_none_or(|seats| seats.controlled(game).instance == hero.instance)
        && let Some(placement) = game.preview_placement_for(
            hero.instance,
            ability,
            aim_at_position(game, position, &look).point,
        )
    {
        let color = if placement.ready {
            Color::srgb(0.52, 0.89, 1.0)
        } else {
            Color::srgb(0.99, 0.41, 0.24)
        };
        draw_placement(&mut gizmos, game, ability, placement, color, position);
    }
}

fn draw_enemy_windup(
    gizmos: &mut Gizmos,
    terrain: &Terrain,
    origin: Vec3,
    windup: BasicWindupView,
    bridge: bool,
) {
    let aim = Vec3::from_array(windup.direction.to_array());
    let end = origin + aim * (1.0 + 1.3 * windup.progress);
    let clear = terrain
        .sphere_cast_in_match(origin.to_array(), end.to_array(), PROJECTILE_RADIUS, bridge)
        .unwrap_or(1.0);
    let tip = origin.lerp(end, clear);
    let charge = origin.lerp(tip, 0.42);
    let color = Color::srgba(1.0, 0.42 + 0.37 * windup.progress, 0.16, 0.85);
    gizmos.line(charge, tip, color);
    let rotation = Quat::from_rotation_arc(Vec3::Z, aim);
    gizmos.circle(
        Isometry3d::new(charge, rotation),
        0.27 - 0.15 * windup.progress,
        color,
    );
    for offset in [-0.24_f32, 0.24] {
        let side = rotation * Vec3::X * offset * (1.0 - 0.55 * windup.progress);
        gizmos.line(charge + side, tip, color.with_alpha(0.65));
    }
}

fn draw_placement(
    gizmos: &mut Gizmos,
    game: &MatchState,
    ability: AbilityId,
    placement: PlacementPreview,
    color: Color,
    origin: Vec3,
) {
    let center = Vec3::from_array(placement.center.to_array());
    placement_ring(gizmos, game, ability, center, placement.radius, color);
    gizmos.line(center + Vec3::Y * 0.035, center + Vec3::Y * 0.25, color);
    if ability == AbilityId::IoneArcingOrb {
        gizmos.linestrip(
            MatchState::orb_preview_path_from(origin.to_array().into(), placement.center)
                .map(|point| Vec3::from_array(point.to_array())),
            color.with_alpha(0.72),
        );
    }
}

fn placement_ring(
    gizmos: &mut Gizmos,
    game: &MatchState,
    ability: AbilityId,
    center: Vec3,
    radius: f32,
    color: Color,
) {
    if matches!(
        ability,
        AbilityId::IoneGroundSlow | AbilityId::IoneStormZone
    ) {
        zone_ring(gizmos, game, center, radius, color);
    } else {
        ground_ring(
            gizmos,
            game.terrain(),
            center,
            radius,
            color,
            game.shortcut_active(),
        );
    }
}

fn zone_ring(gizmos: &mut Gizmos, game: &MatchState, center: Vec3, radius: f32, color: Color) {
    gizmos.linestrip(
        (0..=36).map(|segment| {
            let angle = segment as f32 * std::f32::consts::TAU / 36.0;
            let edge = center + Vec3::new(angle.cos(), 0.0, angle.sin()) * radius;
            zone_marker(game, center, edge)
        }),
        color,
    );
}

fn zone_marker(game: &MatchState, center: Vec3, edge: Vec3) -> Vec3 {
    Vec3::from_array(game.zone_reach(center.to_array(), edge.to_array())) + Vec3::Y * 0.07
}

fn draw_charge(
    gizmos: &mut Gizmos,
    terrain: &Terrain,
    hero: Vec3,
    id: HeroId,
    cast: CastView,
    bridge: bool,
) {
    let [red, green, blue] = match id {
        HeroId::Brann => [1.0, 0.62, 0.30],
        HeroId::Sable => [0.58, 1.0, 0.67],
        HeroId::Ione => [0.77, 0.55, 1.0],
    };
    let color = Color::srgba(red, green, blue, 0.42 + 0.58 * cast.pose);
    match cast.ability {
        AbilityId::BrannGuardStance | AbilityId::IoneShield => {
            let horizontal = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
            let ring = hero + Vec3::Y * (0.85 * cast.pose - 0.6);
            gizmos.circle(Isometry3d::new(ring, horizontal), 0.8, color);
        }
        AbilityId::BrannShockwave => {
            ground_ring(
                gizmos,
                terrain,
                hero - Vec3::Y,
                0.75 + 1.35 * cast.pose,
                color,
                bridge,
            );
        }
        AbilityId::SableVolley | AbilityId::SablePiercingShot | AbilityId::SableSnaringLine => {
            let aim = Vec3::from_array(cast.direction.to_array());
            let muzzle = hero + aim * 0.45;
            let spread: &[f32] = if cast.ability == AbilityId::SableVolley {
                &[-0.24, -0.12, 0.0, 0.12, 0.24]
            } else {
                &[0.0]
            };
            for &yaw in spread {
                let end = muzzle + Quat::from_rotation_y(yaw) * aim * (1.0 + cast.pose);
                let fraction = terrain
                    .sphere_cast_in_match(muzzle.to_array(), end.to_array(), 0.03, bridge)
                    .unwrap_or(1.0);
                gizmos.line(muzzle, muzzle.lerp(end, fraction), color);
            }
        }
        _ => {}
    }
}

pub(crate) fn ground_ring(
    gizmos: &mut Gizmos,
    terrain: &Terrain,
    center: Vec3,
    radius: f32,
    color: Color,
    bridge: bool,
) {
    let mut last = None;
    for index in 0..=48 {
        let angle = index as f32 * std::f32::consts::TAU / 48.0;
        let point = center + Vec3::new(angle.cos(), 0.0, angle.sin()) * radius;
        let from = point + Vec3::Y * 0.85;
        let end = point - Vec3::Y * 0.85;
        let hit = terrain
            .sphere_cast_in_match(from.to_array(), end.to_array(), 0.01, bridge)
            .map(|fraction| from.lerp(end, fraction) + Vec3::Y * 0.04);
        if let (Some(start), Some(end)) = (last, hit) {
            gizmos.line(start, end, color);
        }
        last = hit;
    }
}
