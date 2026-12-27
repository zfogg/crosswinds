use glam::Vec3;

use crate::{AnchorState, HeroId, MAX_HERO_LEVEL, MatchState, Player, SimEvent, Team};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PracticeDrill {
    #[default]
    Kit,
    LastHit,
    Bridge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptSkillAdjustment {
    pub slot: usize,
    pub rank: usize,
    pub skill_points: u32,
}

impl MatchState {
    /// Local bot-match scripting helper for hero levels (`1..=MAX_HERO_LEVEL`).
    pub fn adjust_script_level(&mut self, id: crate::HeroInstanceId, up: bool) -> Option<u32> {
        let hero = self.hero_instance_mut(id)?;
        if !(1..=MAX_HERO_LEVEL).contains(&hero.level)
            || (up && hero.level == MAX_HERO_LEVEL)
            || (!up && hero.level == 1)
        {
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
                && state.rank > 0
            {
                state.rank -= 1;
            }
        }
        hero.xp = 0.0;
        Some(hero.level)
    }

    /// Local bot-match scripting helper for skill levels.
    ///
    /// Ranking up respects available skill points and hero level gates for each
    /// rank. Ranking down decreases the skill rank and refunds 1 skill point.
    pub fn adjust_script_skill_level(
        &mut self,
        id: crate::HeroInstanceId,
        slot: Option<usize>,
        up: bool,
    ) -> Result<ScriptSkillAdjustment, &'static str> {
        let hero = self.hero_instance(id).ok_or("unknown hero")?;
        if up {
            if hero.skill_points == 0 {
                return Err("no skill points available");
            }
            let target_slot = match slot {
                Some(slot) => {
                    let Some((ability, state)) = hero.abilities().nth(slot) else {
                        return Err("skill slot must be between 1 and 4");
                    };
                    if state.rank >= ability.ranks.len() {
                        return Err("skill is already at max level");
                    }
                    if !hero.can_rank_up(ability.id) {
                        return Err("hero level is too low for the next skill rank");
                    }
                    slot
                }
                None => hero
                    .abilities()
                    .enumerate()
                    .filter(|(_, (ability, _))| hero.can_rank_up(ability.id))
                    .min_by_key(|(idx, (_, state))| (state.rank, *idx))
                    .map(|(idx, _)| idx)
                    .ok_or("no skill is eligible to level up at this hero level")?,
            };
            let ability_id = hero.definition.abilities[target_slot].id;
            let hero = self.hero_instance_mut(id).expect("hero exists");
            hero.skill_points -= 1;
            hero.ability_states[target_slot].rank += 1;
            let result = ScriptSkillAdjustment {
                slot: target_slot,
                rank: hero.ability_states[target_slot].rank,
                skill_points: hero.skill_points,
            };
            self.events.push(SimEvent::AbilityRanked(ability_id));
            Ok(result)
        } else {
            let target_slot = match slot {
                Some(slot) => {
                    let Some((_, state)) = hero.abilities().nth(slot) else {
                        return Err("skill slot must be between 1 and 4");
                    };
                    if state.rank == 0 {
                        return Err("skill is already at level 0");
                    }
                    slot
                }
                None => hero
                    .abilities()
                    .enumerate()
                    .filter(|(_, (_, state))| state.rank > 0)
                    .max_by_key(|(idx, (_, state))| (state.rank, *idx))
                    .map(|(idx, _)| idx)
                    .ok_or("no unlocked skill to level down")?,
            };
            let hero = self.hero_instance_mut(id).expect("hero exists");
            hero.ability_states[target_slot].rank -= 1;
            hero.skill_points += 1;
            Ok(ScriptSkillAdjustment {
                slot: target_slot,
                rank: hero.ability_states[target_slot].rank,
                skill_points: hero.skill_points,
            })
        }
    }

    pub fn practice(hero: HeroId, drill: PracticeDrill) -> Self {
        Self::practice_with_seed(hero, drill, crate::RandomSeed::default_for_match())
    }

    pub fn practice_with_seed(hero: HeroId, drill: PracticeDrill, seed: crate::RandomSeed) -> Self {
        let mut game = Self::new_with_seed(hero, seed);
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
    use super::*;

    #[test]
    fn scripted_levels_stop_at_both_bounds_and_preserve_xp_on_noop() {
        let mut game = MatchState::new(HeroId::Sable);
        let id = game.hero.instance;
        assert_eq!(game.hero.skill_points, 1);
        assert!(game.hero.abilities().all(|(_, state)| state.rank == 0));

        game.hero.xp = 50.0;
        assert_eq!(game.adjust_script_level(id, false), None);
        assert_eq!(game.hero.xp, 50.0);
        for level in 2..=MAX_HERO_LEVEL {
            assert_eq!(game.adjust_script_level(id, true), Some(level));
            assert_eq!(game.hero.skill_points, level);
        }
        game.hero.xp = 10.0;
        assert_eq!(game.adjust_script_level(id, true), None);
        assert_eq!(game.hero.xp, 10.0);
        for level in (1..MAX_HERO_LEVEL).rev() {
            assert_eq!(game.adjust_script_level(id, false), Some(level));
            assert_eq!(game.hero.skill_points, level);
            assert_eq!(game.hero.xp, 0.0);
        }
    }

    #[test]
    fn scripted_skill_levels_respect_points_level_gates_and_refund_on_down() {
        let mut game = MatchState::new(HeroId::Kestral);
        let id = game.hero.instance;
        // Start at level 1 with 1 skill point and all 4 abilities at rank 0.
        assert_eq!(game.hero.skill_points, 1);
        assert!(game.adjust_script_skill_level(id, Some(0), false).is_err());

        // Unlock skill 1 at hero level 1 -> spends the 1 point.
        let up1 = game.adjust_script_skill_level(id, Some(0), true).unwrap();
        assert_eq!(
            up1,
            ScriptSkillAdjustment {
                slot: 0,
                rank: 1,
                skill_points: 0
            }
        );

        // Cannot unlock a second skill with 0 skill points.
        assert!(game.adjust_script_skill_level(id, Some(1), true).is_err());

        // Level up to hero level 2 -> +1 SP; cannot put rank 2 in skill 1 yet (needs Lv 3),
        // must unlock a 2nd skill!
        assert_eq!(game.adjust_script_level(id, true), Some(2));
        assert!(game.adjust_script_skill_level(id, Some(0), true).is_err());
        let up2 = game.adjust_script_skill_level(id, Some(1), true).unwrap();
        assert_eq!(
            up2,
            ScriptSkillAdjustment {
                slot: 1,
                rank: 1,
                skill_points: 0
            }
        );

        // Level up to hero level 3 -> unlock 3rd basic skill!
        assert_eq!(game.adjust_script_level(id, true), Some(3));
        let up3 = game.adjust_script_skill_level(id, Some(2), true).unwrap();
        assert_eq!(
            up3,
            ScriptSkillAdjustment {
                slot: 2,
                rank: 1,
                skill_points: 0
            }
        );

        // Taking skill 2 down refunds the skill point so we can upgrade skill 1 to rank 2 at Lv 3!
        let down = game.adjust_script_skill_level(id, Some(1), false).unwrap();
        assert_eq!(
            down,
            ScriptSkillAdjustment {
                slot: 1,
                rank: 0,
                skill_points: 1
            }
        );
        let rank2 = game.adjust_script_skill_level(id, Some(0), true).unwrap();
        assert_eq!(
            rank2,
            ScriptSkillAdjustment {
                slot: 0,
                rank: 2,
                skill_points: 0
            }
        );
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
