use bevy::prelude::*;

use crate::{Game, menu::LiveMatch};

pub struct WindRibbonVisual;

impl Plugin for WindRibbonVisual {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, draw.run_if(in_state(LiveMatch)));
    }
}

fn draw(game: Res<Game>, time: Res<Time>, mut gizmos: Gizmos) {
    use crosswinds_sim::Player;
    for hero in game.0.heroes().filter(|hero| {
        hero.definition.id == crosswinds_sim::HeroId::Pip
            && game.0.is_express_dashing(hero.instance)
            && !game.0.hero_hidden_in_bush(game.0.hero.team, hero)
    }) {
        let position = Vec3::from_array(hero.position.to_array());
        let delta =
            Vec3::from_array((hero.position - hero.previous_position()).to_array()).with_y(0.0);
        let facing = Vec3::from_array(hero.facing.to_array());
        let forward = delta.try_normalize().unwrap_or(facing);
        let side = forward.cross(Vec3::Y).normalize_or_zero();
        let phase = time.elapsed_secs() * 11.0;
        for strand in 0..5 {
            let offset = strand as f32 * 1.256_637;
            let mut previous = None;
            for segment in 0..=10 {
                let t = segment as f32 / 10.0;
                let swirl = phase + offset - t * 5.0;
                let at = position - forward * (0.35 + t * 2.6)
                    + side * swirl.cos() * (0.18 + t * 0.22)
                    + Vec3::Y * (0.08 + swirl.sin() * (0.12 + t * 0.12));
                if let Some(from) = previous {
                    gizmos.line(
                        from,
                        at,
                        Color::srgba(0.55 + 0.4 * (1.0 - t), 1.0, 0.86, 0.88 * (1.0 - t * 0.7)),
                    );
                }
                previous = Some(at);
            }
        }
    }
    for ribbon in game.0.wind_ribbons() {
        if !game.0.can_scout_wind_ribbon(game.0.hero.team, ribbon) {
            continue;
        }
        let direction = (ribbon.end - ribbon.start).with_y(0.0).normalize_or_zero();
        let side = direction.cross(Vec3::Y);
        let alpha = (ribbon.remaining / 0.35).clamp(0.0, 1.0);
        let phase = time.elapsed_secs() * 4.0;
        for strand in [-1.0_f32, 1.0] {
            let mut previous = None;
            for index in 0..=24 {
                let t = index as f32 / 24.0;
                let pulse = (t * std::f32::consts::TAU * 2.0 - phase + strand).sin();
                let at = ribbon.start.lerp(ribbon.end, t) - Vec3::Y * 0.83
                    + side * strand * (0.22 + 0.09 * pulse)
                    + Vec3::Y * (0.06 + 0.08 * pulse);
                if let Some(from) = previous {
                    gizmos.line(from, at, Color::srgba(0.42, 1.0, 0.84, alpha * 0.82));
                }
                previous = Some(at);
            }
        }
        for offset in [0.15_f32, 0.55, 0.95] {
            let t = (offset + time.elapsed_secs() * 0.28).fract();
            let at = ribbon.start.lerp(ribbon.end, t) - Vec3::Y * 0.70;
            let wing = side * 0.16;
            gizmos.line(
                at - direction * 0.16 - wing,
                at + direction * 0.12,
                Color::srgba(1.0, 0.89, 0.56, alpha),
            );
            gizmos.line(
                at - direction * 0.16 + wing,
                at + direction * 0.12,
                Color::srgba(1.0, 0.89, 0.56, alpha),
            );
        }
    }
}
