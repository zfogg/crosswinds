use crate::{MatchState, SimEvent};

impl MatchState {
    pub(crate) fn award_passive_xp(&mut self, amount: f32) {
        self.grant_xp(amount);
        self.enemy.gain_xp(amount);
        for hero in self.other_heroes.values_mut() {
            hero.gain_xp(amount);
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
