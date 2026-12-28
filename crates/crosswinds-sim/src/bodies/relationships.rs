//! Shared statistics for relationships between combat bodies.

use crate::{CAMPAIGN_TEAM_SIZE, HeroInstanceId};

const SEATS: usize = 2 * CAMPAIGN_TEAM_SIZE;
pub const RELATIONSHIP_WINDOW_DAYS: i64 = 180;
const HALF_LIFE_DAYS: f64 = 14.0;

fn recency(age_days: f64) -> f64 {
    0.5_f64.powf(age_days.max(0.0) / HALF_LIFE_DAYS)
}

pub trait Besties {
    fn shared_assists(&self) -> u32;
    fn party_occasions(&self) -> u32;

    fn besties_score(&self, age_days: f64) -> f64 {
        recency(age_days)
            * (f64::from(self.shared_assists()) + 2.0 * f64::from(self.party_occasions()))
    }
}

pub trait Haters {
    fn opposing_matches(&self) -> u32;
    fn kills_either_way(&self) -> u32;

    fn haters_score(&self, age_days: f64) -> f64 {
        recency(age_days)
            * (f64::from(self.opposing_matches()) + 3.0 * f64::from(self.kills_either_way()))
    }
}

#[derive(Default)]
pub struct RelationshipEvidence {
    pub shared_assists: u32,
    pub party_occasions: u32,
    pub opposing_matches: u32,
    pub kills_either_way: u32,
}

impl Besties for RelationshipEvidence {
    fn shared_assists(&self) -> u32 {
        self.shared_assists
    }
    fn party_occasions(&self) -> u32 {
        self.party_occasions
    }
}

impl Haters for RelationshipEvidence {
    fn opposing_matches(&self) -> u32 {
        self.opposing_matches
    }
    fn kills_either_way(&self) -> u32 {
        self.kills_either_way
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PairCombat {
    pub shared_assists: u32,
    pub first_kills: u32,
    pub second_kills: u32,
}

#[derive(Debug, Default)]
pub struct CombatRelationships([[PairCombat; SEATS]; SEATS]);

impl CombatRelationships {
    pub(crate) fn record_takedown(
        &mut self,
        killer: HeroInstanceId,
        victim: HeroInstanceId,
        participants: &[HeroInstanceId],
    ) {
        let (killer, victim) = (usize::from(killer.0), usize::from(victim.0));
        if killer < victim {
            self.0[killer][victim].first_kills += 1;
        } else {
            self.0[victim][killer].second_kills += 1;
        }
        for (index, first) in participants.iter().enumerate() {
            for second in &participants[index + 1..] {
                let (first, second) = (usize::from(first.0), usize::from(second.0));
                self.0[first.min(second)][first.max(second)].shared_assists += 1;
            }
        }
    }

    pub fn pairs(&self) -> impl Iterator<Item = (u8, u8, PairCombat)> + '_ {
        self.0.iter().enumerate().flat_map(|(first, row)| {
            row.iter()
                .enumerate()
                .skip(first + 1)
                .filter_map(move |(second, &stats)| {
                    (stats != PairCombat::default()).then_some((first as u8, second as u8, stats))
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CombatBody, Death, HeroId, MatchState, Team, TeamRole};
    use glam::Vec3;

    #[test]
    fn records_the_same_shared_takedowns_that_award_assists() {
        let mut game = MatchState::campaign([HeroId::Sable; 5], [HeroId::Sable; 5]);
        let killer = game.hero.combatant();
        let victim = game.enemy.combatant();
        game.time = 15.0;
        for (role, hit_at) in [
            (TeamRole::Jungler, 14.0),
            (TeamRole::Mid, 10.0),
            (TeamRole::Support, 1.0),
        ] {
            let source = game
                .hero_instance(role.hero(Team::Tide))
                .unwrap()
                .combatant();
            game.enemy.combat_ledger.record_damage(
                hit_at,
                source,
                crate::DamageKind::BasicAttack,
                25.0,
                0.0,
            );
        }
        game.record_defeat(Death {
            killer,
            victim,
            position: Vec3::ZERO,
        });
        game.record_defeat(Death {
            killer: victim,
            victim: killer,
            position: Vec3::ZERO,
        });
        let assists = |role: TeamRole| {
            game.hero_instance(role.hero(Team::Tide))
                .unwrap()
                .stats
                .assists
        };
        assert_eq!(
            (
                assists(TeamRole::Jungler),
                assists(TeamRole::Mid),
                assists(TeamRole::Support)
            ),
            (1, 1, 0)
        );
        let paired = game.combat_relationships.pairs().collect::<Vec<_>>();
        assert_eq!(
            paired
                .iter()
                .filter(|(_, _, pair)| pair.shared_assists == 1)
                .count(),
            3
        );
        assert!(paired.iter().any(|(first, second, pair)| (
            *first,
            *second,
            pair.first_kills,
            pair.second_kills
        ) == (0, 5, 1, 1)));
    }

    #[test]
    fn recent_parties_and_direct_kills_matter() {
        let recent = RelationshipEvidence {
            party_occasions: 3,
            ..Default::default()
        };
        let old = RelationshipEvidence {
            party_occasions: 50,
            ..Default::default()
        };
        assert!(recent.besties_score(3.0) > old.besties_score(90.0));
        let frequent = RelationshipEvidence {
            opposing_matches: 4,
            ..Default::default()
        };
        let rival = RelationshipEvidence {
            opposing_matches: 1,
            kills_either_way: 2,
            ..Default::default()
        };
        assert!(rival.haters_score(2.0) > frequent.haters_score(2.0));
    }
}
