use glam::Vec3;

use crate::{AnchorState, HeroId, MatchState, Team};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PracticeDrill {
    #[default]
    Kit,
    LastHit,
    Bridge,
}

impl MatchState {
    pub fn practice(hero: HeroId, drill: PracticeDrill) -> Self {
        let mut game = Self::new(hero);
        let map = &game.map;
        if drill == PracticeDrill::Kit {
            game.hero.level = 12;
            game.hero.skill_points = 0;
            for ability in &mut game.hero.ability_states {
                ability.rank = 1;
            }
        }
        let lane = map.lane_route(1, Team::Tide).collect::<Vec<_>>();
        let middle = lane.len() / 2;
        let (start, heading) = if drill == PracticeDrill::Bridge {
            let [first, last] = map.shortcut_endpoints();
            let direction = (last - first).with_y(0.0).normalize_or_zero();
            game.anchor = AnchorState::Open { remaining: 23.0 };
            (first - direction * 2.0, direction)
        } else {
            let player = lane[middle.saturating_sub(1)];
            let opponent = lane[middle];
            if drill == PracticeDrill::Kit {
                let approach = (opponent - player).with_y(0.0).normalize_or_zero();
                let distance = (game.hero.definition.attack_range * 0.7).max(1.5);
                let enemy = player + approach * distance;
                game.enemy.position = map
                    .ground_point(enemy + Vec3::Y * 2.0, false)
                    .unwrap_or(enemy)
                    + Vec3::Y;
                game.enemy.previous_position = game.enemy.position;
            }
            (player, (opponent - player).with_y(0.0).normalize_or_zero())
        };
        game.hero.position = map
            .ground_point(start + Vec3::Y * 2.0, false)
            .unwrap_or(start)
            + Vec3::Y;
        game.hero.previous_position = game.hero.position;
        game.hero.face(heading);
        game.hero.aim_direction = heading;
        game
    }
}

#[cfg(test)]
mod tests {
    use crate::Player;

    use super::*;

    #[test]
    fn practice_starts_with_a_full_kit_and_bridge_drill_has_a_live_route() {
        let kit = MatchState::practice(HeroId::Sable, PracticeDrill::Kit);
        assert!(kit.hero.abilities().all(|(_, ability)| ability.rank > 0));
        let bridge = MatchState::practice(HeroId::Sable, PracticeDrill::Bridge);
        assert!(bridge.anchor.is_open());
        assert!(
            bridge
                .hero
                .position
                .distance(bridge.map.shortcut_endpoints()[0])
                < 6.0
        );
    }
}
