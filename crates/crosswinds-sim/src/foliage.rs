//! Shared locations for Campaign scenery and bush concealment.

use crate::{Team, Terrain};
use glam::Vec3;

// Offsets from Tide's core. Gale's headland faces the opposite direction.
pub const CORE_GROVE: [(f32, f32, f32, bool); 8] = [
    (-16.5, -7.4, 1.08, true),
    (-10.5, 13.8, 0.94, true),
    (9.6, 17.2, 1.02, true),
    (7.2, -15.6, 0.86, true),
    (-10.7, -4.1, 1.10, false),
    (-4.8, 8.5, 0.93, false),
    (10.1, 12.1, 1.16, false),
    (13.1, -8.1, 1.00, false),
];
pub const HEADLAND_GROVES: [(f32, f32, f32, bool); 40] = [
    // Outer shore and the clear ground behind the core.
    (-30.0, -19.0, 1.19, true),
    (-28.0, -11.0, 1.04, false),
    (-30.0, -2.0, 0.96, true),
    (-23.0, 5.0, 0.82, false),
    (-31.0, 12.0, 1.10, false),
    (-26.0, 20.0, 1.17, true),
    (-31.0, 31.0, 0.97, true),
    (-25.0, 37.0, 1.14, false),
    (-19.0, 26.0, 0.97, false),
    (-16.0, 42.0, 1.09, true),
    // High Road verge, from the basalt outcrops to the ramp.
    (-9.0, -36.0, 1.16, true),
    (-7.0, -26.0, 0.92, false),
    (1.0, -42.0, 1.14, false),
    (5.0, -34.0, 1.24, true),
    (10.0, -38.0, 0.96, false),
    (14.0, -28.0, 0.92, true),
    (18.0, -44.0, 1.08, true),
    (24.0, -37.0, 1.12, false),
    (30.0, -40.0, 1.18, true),
    (40.0, -44.0, 0.84, false),
    // Between the High Road and Stormway approaches.
    (17.0, -22.0, 0.94, false),
    (24.0, -13.0, 1.13, true),
    (23.0, -3.0, 0.89, false),
    (31.0, -17.0, 1.18, false),
    (36.0, -11.0, 1.24, true),
    (42.0, -19.0, 0.97, true),
    (41.0, -5.0, 1.02, false),
    (34.0, 3.0, 1.15, true),
    (42.0, 7.0, 0.84, false),
    (42.0, 15.0, 1.09, false),
    // Low Docks side of the headland, ending at the shoreline and lane split.
    (-9.0, 22.0, 1.12, false),
    (-6.0, 31.0, 1.13, true),
    (-5.0, 42.0, 1.02, false),
    (3.0, 36.0, 1.23, true),
    (6.0, 27.0, 1.16, false),
    (12.0, 42.0, 0.96, true),
    (17.0, 32.0, 1.18, true),
    (22.0, 39.0, 0.91, false),
    (30.0, 25.0, 0.92, true),
    (39.0, 34.0, 1.08, true),
];

#[derive(Clone, Copy, Debug)]
pub struct ConcealmentBush {
    pub center: Vec3,
    pub radius: f32,
}

impl ConcealmentBush {
    pub fn contains(self, point: Vec3) -> bool {
        point.is_finite()
            && (point.y - self.center.y).abs() <= 3.0
            && point.with_y(0.0).distance_squared(self.center.with_y(0.0))
                <= self.radius * self.radius
    }
}

/// The same authored locations and scale used by the Campaign foliage renderer.
pub fn concealment_bushes(map: &Terrain) -> impl Iterator<Item = ConcealmentBush> + '_ {
    map.cores
        .iter()
        .filter(move |_| map.arena_site().is_none())
        .flat_map(|core| {
            let sign = if core.team == Team::Tide { 1.0 } else { -1.0 };
            CORE_GROVE
                .into_iter()
                .chain(HEADLAND_GROVES)
                .filter(|(_, _, _, tree)| !tree)
                .map(move |(x, z, size, _)| ConcealmentBush {
                    center: Vec3::from_array(core.position) + Vec3::new(sign * x, -0.04, sign * z),
                    radius: 1.42 * size,
                })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HeroId, MatchState, StatusEffect};

    #[test]
    fn hero_in_a_bush_is_hidden_until_an_ally_enters_or_a_reveal_applies() {
        let mut game = MatchState::new(HeroId::Pip);
        let bush = concealment_bushes(game.terrain())
            .next()
            .expect("Campaign has bushes");
        game.enemy.position = bush.center + Vec3::Y;
        game.hero.position = game.enemy.position + Vec3::X * (bush.radius + 2.0);
        assert!(!game.can_scout_hero(game.hero.team, &game.enemy));
        game.record_bush_visibility();
        game.hero.position = game.enemy.position;
        assert!(game.can_scout_hero(game.hero.team, &game.enemy));
        game.record_bush_visibility();
        assert!(
            game.events
                .contains(&crate::SimEvent::BushVisibility { hidden: false })
        );
        game.hero.position = game.enemy.position + Vec3::X * (bush.radius + 2.0);
        game.record_bush_visibility();
        assert!(
            game.events
                .contains(&crate::SimEvent::BushVisibility { hidden: true })
        );
        game.enemy.statuses.push(StatusEffect::Revealed {
            to: game.hero.team,
            remaining: 1.0,
        });
        assert!(game.can_scout_hero(game.hero.team, &game.enemy));
        game.enemy.tick_vitals(1.1, Vec3::splat(1000.0));
        assert!(!game.can_scout_hero(game.hero.team, &game.enemy));
    }

    #[test]
    fn arena_has_no_invisible_campaign_bushes() {
        let game = MatchState::arena_practice_with_seed(HeroId::Pip, 0);
        assert_eq!(concealment_bushes(game.terrain()).count(), 0);
    }
}
