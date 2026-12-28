use crate::{
    BountySource, CAMPAIGN_TEAM_SIZE, CombatBody, Combatant, Friend, HeroInstanceId, MatchState,
    SEAT_COUNT, SimEvent, shutdown_bonus_gold,
};

const ASSIST_PROXIMITY_RADIUS: f32 = 12.0;

impl MatchState {
    pub(crate) fn award_passive_xp(&mut self, amount: f32) {
        self.grant_xp(amount);
        self.enemy.gain_xp(amount);
        for hero in self.other_heroes.values_mut() {
            hero.gain_xp(amount);
        }
    }

    pub(crate) fn award_passive_gold(&mut self, amount: f32) {
        for hero in self.heroes_mut() {
            hero.inventory.add_passive_gold(amount);
        }
    }

    pub(crate) fn award_defeat_xp(&mut self) {
        let player_xp = self.hero.nearby_defeat_xp(&self.events);
        let enemy_xp = self.enemy.nearby_defeat_xp(&self.events);
        self.grant_xp(player_xp);
        self.enemy.gain_xp(enemy_xp);
        for hero in self.other_heroes.values_mut() {
            hero.gain_xp(hero.nearby_defeat_xp(&self.events));
        }
    }

    /// Distribute gold bounties for all [`SimEvent::Death`] events from the current tick
    /// through the shared [`BountySource`] pipeline.
    ///
    /// Expects [`Self::record_hero_stats`] to have already run for this tick so
    /// [`SimEvent::AssistCredited`] events are present for hero takedowns.
    pub(crate) fn award_defeat_gold(&mut self, victim_streaks: &[(HeroInstanceId, u32)]) {
        let mut payouts = [0u32; SEAT_COUNT];
        let mut add_payout = |id: HeroInstanceId, amount: u32| {
            if amount > 0
                && let Some(slot) = payouts.get_mut(usize::from(id.0))
            {
                *slot = slot.saturating_add(amount);
            }
        };

        // Snapshot deaths and credited assists deterministically before mutating hero state.
        let mut deaths = Vec::new();
        let mut assists = Vec::new();
        for event in &self.events {
            match *event {
                SimEvent::Death(death) => deaths.push(death),
                SimEvent::AssistCredited { killer, assistant } => {
                    assists.push((killer, assistant));
                }
                _ => {}
            }
        }

        for death in deaths {
            let killer_team = death.killer.team();
            if killer_team == death.victim.team() {
                continue;
            }
            let bounty = death.victim.gold_bounty();

            // 1. Global team gold (e.g. towers, barges, neutral objectives) applies even
            // if a minion landed the final hit.
            if bounty.global_team_gold > 0 {
                for hero in self.heroes() {
                    if hero.is_friend_of(killer_team) {
                        add_payout(hero.instance, bounty.global_team_gold);
                    }
                }
            }

            // 2. Killer gold (+ shutdown bonus when ending an enemy hero's kill streak).
            let Combatant::Hero { id: killer_id, .. } = death.killer else {
                continue;
            };
            let shutdown = match death.victim {
                Combatant::Hero { id: victim_id, .. } => victim_streaks
                    .iter()
                    .find_map(|&(id, streak)| (id == victim_id).then_some(streak))
                    .map_or(0, shutdown_bonus_gold),
                _ => 0,
            };
            add_payout(killer_id, bounty.killer_gold.saturating_add(shutdown));

            // 3. Assist pool split evenly across assist participants (for hero kills)
            // or nearby living teammates within XP range (for minions / barges).
            if bounty.assist_pool > 0 {
                let mut recipients = [HeroInstanceId(0); CAMPAIGN_TEAM_SIZE];
                let mut count = 0usize;
                match death.victim {
                    Combatant::Hero { .. } => {
                        for &(assist_killer, assistant) in &assists {
                            if assist_killer == killer_id
                                && assistant != killer_id
                                && !recipients[..count].contains(&assistant)
                                && count < recipients.len()
                            {
                                recipients[count] = assistant;
                                count += 1;
                            }
                        }
                    }
                    _ => {
                        let radius_sq = ASSIST_PROXIMITY_RADIUS * ASSIST_PROXIMITY_RADIUS;
                        for hero in self.heroes() {
                            if hero.instance != killer_id
                                && hero.is_friend_of(killer_team)
                                && hero.is_alive()
                                && hero.position.distance_squared(death.position) <= radius_sq
                                && count < recipients.len()
                            {
                                recipients[count] = hero.instance;
                                count += 1;
                            }
                        }
                    }
                }
                if count > 0 {
                    let share = bounty.assist_pool / count as u32;
                    for &assistant in &recipients[..count] {
                        add_payout(assistant, share);
                    }
                }
            }
        }

        for (index, amount) in payouts.into_iter().enumerate() {
            if amount == 0 {
                continue;
            }
            let id = HeroInstanceId(index as u8);
            if let Some(hero) = self.hero_instance_mut(id) {
                hero.inventory.add_gold(amount);
                self.events.push(SimEvent::GoldAwarded { hero: id, amount });
            }
        }
    }

    pub fn grant_xp(&mut self, amount: f32) {
        let levels = self.hero.gain_xp(amount);
        self.events
            .extend(std::iter::repeat_n(SimEvent::LevelUp, levels as usize));
    }
}

#[cfg(test)]
mod tests {
    use crate::{CombatBody, Combatant, Death, HeroId, Team, test_arena};
    use glam::Vec3;

    use super::*;

    #[test]
    fn defeat_xp_follows_the_victims_team_and_position_for_both_heroes() {
        let mut game = MatchState::on_map(HeroId::Brann, test_arena());
        let player = game.hero.combatant();
        let enemy = game.enemy.combatant();
        game.hero.position = Vec3::new(-18.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(18.0, 1.0, 0.0);
        let defeat = |killer, victim, position| {
            SimEvent::Death(Death {
                killer,
                victim,
                position,
            })
        };
        game.events.extend([
            defeat(player, enemy, game.enemy.position),
            defeat(
                player,
                Combatant::Minion {
                    team: Team::Gale,
                    id: 1,
                },
                game.hero.position,
            ),
            defeat(
                enemy,
                Combatant::Minion {
                    team: Team::Tide,
                    id: 2,
                },
                game.enemy.position,
            ),
            defeat(
                player,
                Combatant::Minion {
                    team: Team::Gale,
                    id: 3,
                },
                game.hero.position,
            ),
        ]);
        game.award_defeat_xp();
        assert_eq!(game.hero.xp, 48.0);
        assert_eq!(game.enemy.xp, 24.0);
    }
}
