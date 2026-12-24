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
    /// Local scripting guardrail. Ordinary XP progression remains uncapped.
    pub fn adjust_script_level(&mut self, id: crate::HeroInstanceId, up: bool) -> Option<u32> {
        let hero = self.hero_instance_mut(id)?;
        if !(1..=30).contains(&hero.level) || (up && hero.level == 30) || (!up && hero.level == 1) {
            return None;
        }
        if up {
            hero.level += 1;
            hero.skill_points += 1;
        } else {
            hero.level -= 1;
            // Refund ranks that are now locked before removing the lost point.
            let mut refunded = 0;
            for (ability, state) in hero
                .definition
                .abilities
                .iter()
                .zip(&mut hero.ability_states)
            {
                let allowed = ability
                    .ranks
                    .iter()
                    .take_while(|rank| rank.level <= hero.level)
                    .count();
                refunded += state.rank.saturating_sub(allowed) as u32;
                state.rank = state.rank.min(allowed);
            }
            hero.skill_points += refunded;
            if hero.skill_points > 0 {
                hero.skill_points -= 1;
            } else if let Some(state) = hero
                .ability_states
                .iter_mut()
                .max_by_key(|state| state.rank)
                && state.rank > 1
            {
                state.rank -= 1;
            }
        }
        hero.xp = 0.0;
        Some(hero.level)
    }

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
    fn scripted_levels_stop_at_both_bounds_and_preserve_xp_on_noop() {
        let mut game = MatchState::new(HeroId::Sable);
        let id = game.hero.instance;
        game.hero.xp = 50.0;
        assert_eq!(game.adjust_script_level(id, false), None);
        assert_eq!(game.hero.xp, 50.0);
        for level in 2..=30 {
            assert_eq!(game.adjust_script_level(id, true), Some(level));
            assert_eq!(game.hero.skill_points, level - 1);
        }
        game.hero.xp = 10.0;
        assert_eq!(game.adjust_script_level(id, true), None);
        assert_eq!(game.hero.xp, 10.0);
        for level in (1..30).rev() {
            assert_eq!(game.adjust_script_level(id, false), Some(level));
            assert_eq!(game.hero.skill_points, level - 1);
            assert_eq!(game.hero.xp, 0.0);
        }
    }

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
