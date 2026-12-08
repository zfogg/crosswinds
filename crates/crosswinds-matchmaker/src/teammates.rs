use std::collections::BTreeMap;

use crosswinds_protocol::TEAM_SIZE;
use serde::Serialize;
use skillratings::weng_lin::WengLinRating;
use uuid::Uuid;

const PAIR_PRIOR_GAMES: f64 = 8.0;
const LINEUP_WARMUP: i64 = 8;

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub(crate) struct GroupRating {
    pub(crate) effect: f64,
    pub(crate) games: i64,
}

#[derive(Default)]
pub struct History {
    pub(crate) groups: BTreeMap<Vec<Uuid>, GroupRating>,
}

#[derive(Clone, Copy)]
pub(crate) struct TeamEffect {
    pub(crate) bonus: f64,
    pub(crate) weights: [f64; TEAM_SIZE],
}

impl Default for TeamEffect {
    fn default() -> Self {
        Self {
            bonus: 0.0,
            weights: [1.0; TEAM_SIZE],
        }
    }
}

impl TeamEffect {
    pub(crate) fn adjust(
        self,
        mut ratings: [WengLinRating; TEAM_SIZE],
    ) -> [WengLinRating; TEAM_SIZE] {
        for rating in &mut ratings {
            rating.rating += self.bonus / TEAM_SIZE as f64;
        }
        ratings
    }
}

impl History {
    pub(crate) fn team(&self, team: [Uuid; TEAM_SIZE]) -> TeamEffect {
        let mut effect = TeamEffect::default();
        if self.groups.is_empty() {
            return effect;
        }
        for a in 0..TEAM_SIZE {
            for b in a + 1..TEAM_SIZE {
                let mut pair = [team[a], team[b]];
                pair.sort_unstable();
                if let Some(rating) = self.groups.get(pair.as_slice()) {
                    let confidence = rating.games as f64 / (rating.games as f64 + PAIR_PRIOR_GAMES);
                    effect.bonus += confidence * rating.effect;
                    let shared_weight = 0.8 * confidence / (TEAM_SIZE - 1) as f64;
                    effect.weights[a] -= shared_weight;
                    effect.weights[b] -= shared_weight;
                }
            }
        }
        let mut lineup = team;
        lineup.sort_unstable();
        if let Some(rating) = self.groups.get(lineup.as_slice()) {
            let games = (rating.games - LINEUP_WARMUP).max(0) as f64;
            effect.bonus += games / (games + PAIR_PRIOR_GAMES) * rating.effect;
        }
        effect
    }

    pub(crate) fn observe(&mut self, team: [Uuid; TEAM_SIZE], residual: f64) {
        let mut lineup = team;
        lineup.sort_unstable();
        for a in 0..TEAM_SIZE {
            for b in a + 1..TEAM_SIZE {
                self.record(&[lineup[a], lineup[b]], residual, 0.8, 2.0);
            }
        }
        // The expected outcome already includes the current pair effects. The
        // full lineup learns any remaining advantage after its warmup.
        self.record(&lineup, residual, 2.5, 8.0);
    }

    fn record(&mut self, key: &[Uuid], residual: f64, step: f64, limit: f64) {
        if let Some(rating) = self.groups.get_mut(key) {
            let learning = key.len() == 2 || rating.games >= LINEUP_WARMUP;
            if learning {
                rating.effect = (rating.effect * 0.98 + step * residual).clamp(-limit, limit);
            }
            rating.games += 1;
        } else {
            let effect = if key.len() == 2 { step * residual } else { 0.0 };
            self.groups
                .insert(key.to_vec(), GroupRating { effect, games: 1 });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ratings::{self, MATCH_SIZE};
    use skillratings::weng_lin::{WengLinConfig, expected_score_two_teams};

    fn lineup(first: u128) -> [Uuid; TEAM_SIZE] {
        std::array::from_fn(|i| Uuid::from_u128(first + i as u128))
    }

    #[test]
    fn a_pair_carries_its_history_into_a_different_lineup_but_only_as_teammates() {
        let original = lineup(1);
        let mut history = History::default();
        for _ in 0..20 {
            history.observe(original, 0.4);
        }
        let mut novel = lineup(10);
        novel[1] = original[1];
        let alone = history.team(novel);
        assert_eq!(alone.bonus, 0.0);
        assert_eq!(alone.weights[1], 1.0);
        novel[3] = original[0];
        let duo = history.team(novel);
        assert!(duo.bonus > 0.0);
        assert!(duo.weights[1] < 1.0 && duo.weights[3] < 1.0);
        assert_eq!(duo.weights[0], 1.0);
        assert!(history.team(original).bonus > duo.bonus);

        novel.reverse();
        assert_eq!(history.team(novel).bonus, duo.bonus);
    }

    #[test]
    fn repeat_wins_raise_the_lineup_more_than_the_carried_players_individual_rating() {
        let tide = lineup(1);
        let gale = lineup(20);
        let mut history = History::default();
        let mut individual = [WengLinRating::new(); MATCH_SIZE];
        individual[0].rating = 14.0;
        let mut without_history = individual;
        for _ in 0..30 {
            let effects = [history.team(tide), history.team(gale)];
            let adjusted = ratings::with_teammates(&individual, effects);
            let odds = expected_score_two_teams(
                &adjusted[..TEAM_SIZE],
                &adjusted[TEAM_SIZE..],
                &WengLinConfig::default(),
            )
            .0;
            individual = ratings::update_with_teammates(&individual, 0, effects);
            without_history = ratings::update(&without_history, 0);
            history.observe(tide, 1.0 - odds);
            history.observe(gale, odds - 1.0);
        }
        let learned = history.team(tide);
        let separate = history.team([
            tide[0],
            Uuid::from_u128(40),
            Uuid::from_u128(41),
            Uuid::from_u128(42),
            Uuid::from_u128(43),
        ]);
        assert_eq!(separate.bonus, 0.0);
        assert_eq!(separate.weights[0], 1.0);
        assert!(learned.bonus > 10.0);
        assert!(individual[0].rating - 14.0 < 0.7 * (without_history[0].rating - 14.0));
        assert!(history.groups[tide.as_slice()].effect > 0.0);
        assert!(history.team(gale).bonus < 0.0);
    }

    #[test]
    fn favored_wins_teach_less_than_upsets_and_group_adjustments_are_bounded() {
        let team = lineup(1);
        let mut favored = History::default();
        let mut underdog = History::default();
        for _ in 0..120 {
            favored.observe(team, 0.005);
            underdog.observe(team, 0.9);
        }
        assert!(favored.team(team).bonus < 3.0);
        assert!((10.0..28.0).contains(&underdog.team(team).bonus));
    }
}
