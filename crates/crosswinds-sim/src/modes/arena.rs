use std::{collections::HashSet, num::NonZeroU16};

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::{AnchorSite, AnchorState, Combatant, Death, MatchOutcome, Team};

mod barge;
pub use barge::{BARGE_RADIUS, BargeRules, BargeStatus};
pub(crate) use barge::{Barge, BargeObjective};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArenaSite {
    gates: [[f32; 3]; 2],
    pub gate_radius: f32,
    pub wave_interval: f32,
    pub respawn_interval: f32,
    pub minimum_respawn_wait: f32,
    pub starting_level: u32,
    pub starting_skill_points: u32,
    pub passive_xp_per_second: f32,
    first_bridge_open: f32,
    pub bridge_warning: f32,
    pub tickets: ArenaTuning,
    pub barge: Option<BargeRules>,
}

impl ArenaSite {
    pub fn gate(&self, team: Team) -> Vec3 {
        Vec3::from_array(self.gates[usize::from(team == Team::Gale)])
    }

    pub fn at_gate(&self, team: Team, feet: Vec3) -> bool {
        let offset = feet - self.gate(team);
        offset.y.abs() < 0.5 && offset.with_y(0.0).length_squared() <= self.gate_radius.powi(2)
    }

    pub(crate) fn respawn_at(&self, now: f32) -> f32 {
        ((now + self.minimum_respawn_wait) / self.respawn_interval).ceil() * self.respawn_interval
    }

    pub(crate) fn bridge(&self, now: f32, site: &AnchorSite) -> AnchorState {
        if now < self.first_bridge_open {
            return AnchorState::Cooling {
                remaining: self.first_bridge_open - now,
            };
        }
        let period = site.open_seconds + site.cooldown_seconds;
        let phase = (now - self.first_bridge_open) % period;
        if phase < site.open_seconds {
            AnchorState::Open {
                remaining: site.open_seconds - phase,
            }
        } else {
            AnchorState::Cooling {
                remaining: period - phase,
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ArenaTuning {
    pub starting_tickets: NonZeroU16,
    pub hero_cost: u16,
    pub minion_cost: u16,
    pub gate_cost: u16,
    pub barge_cost: u16,
}

impl Default for ArenaTuning {
    fn default() -> Self {
        Self {
            starting_tickets: NonZeroU16::new(250).unwrap(),
            hero_cost: 5,
            minion_cost: 1,
            gate_cost: 2,
            barge_cost: 18,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ArenaTickets {
    pub tide: u16,
    pub gale: u16,
    pub sudden_death: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArenaScoreEvent {
    Defeat(Death),
    MinionAtGate { id: u32, team: Team },
    BargeAtGate { id: u32, team: Team },
}

#[derive(Debug)]
pub struct ArenaScore {
    tuning: ArenaTuning,
    tickets: ArenaTickets,
    outcome: MatchOutcome,
    retired_minions: HashSet<u32>,
    retired_barges: HashSet<u32>,
}

impl ArenaScore {
    pub fn new(tuning: ArenaTuning) -> Self {
        let starting_tickets = tuning.starting_tickets.get();
        Self {
            tuning,
            tickets: ArenaTickets {
                tide: starting_tickets,
                gale: starting_tickets,
                sudden_death: false,
            },
            outcome: MatchOutcome::InProgress,
            retired_minions: HashSet::new(),
            retired_barges: HashSet::new(),
        }
    }

    pub const fn tickets(&self) -> ArenaTickets {
        self.tickets
    }

    /// Resolves one tick after combat. A minion that dies this tick cannot score at a gate.
    pub fn resolve_tick(
        &mut self,
        events: impl IntoIterator<Item = ArenaScoreEvent>,
    ) -> MatchOutcome {
        if self.outcome != MatchOutcome::InProgress {
            return self.outcome;
        }
        let mut defeated_heroes = HashSet::new();
        let mut arrivals = Vec::new();
        let mut losses = [0_u16; 2];
        let mut decisive = [false; 2];
        for event in events {
            let (team, loss, ends_sudden_death) = match event {
                ArenaScoreEvent::Defeat(death) => match death.victim {
                    Combatant::Hero { id, team, .. } if defeated_heroes.insert(id.0) => {
                        (team, self.tuning.hero_cost, true)
                    }
                    Combatant::Minion { id, team } if self.retired_minions.insert(id) => {
                        if !matches!(death.killer, Combatant::Hero { team: killer, .. } if killer != team)
                        {
                            continue;
                        }
                        (team, self.tuning.minion_cost, false)
                    }
                    Combatant::Barge { id, .. } => {
                        self.retired_barges.insert(id);
                        continue;
                    }
                    _ => continue,
                },
                ArenaScoreEvent::MinionAtGate { id, team } => {
                    arrivals.push((id, team, false));
                    continue;
                }
                ArenaScoreEvent::BargeAtGate { id, team } => {
                    arrivals.push((id, team, true));
                    continue;
                }
            };
            let index = usize::from(team == Team::Gale);
            losses[index] = losses[index].saturating_add(loss);
            decisive[index] |= ends_sudden_death;
        }
        for (id, team, barge) in arrivals {
            let (retired, cost) = if barge {
                (&mut self.retired_barges, self.tuning.barge_cost)
            } else {
                (&mut self.retired_minions, self.tuning.gate_cost)
            };
            if retired.insert(id) {
                let opponent = usize::from(team.opponent() == Team::Gale);
                losses[opponent] = losses[opponent].saturating_add(cost);
                decisive[opponent] = true;
            }
        }

        if self.tickets.sudden_death {
            self.outcome = match decisive {
                [true, false] => MatchOutcome::GaleVictory,
                [false, true] => MatchOutcome::TideVictory,
                _ => MatchOutcome::InProgress,
            };
            return self.outcome;
        }
        self.tickets.tide = self.tickets.tide.saturating_sub(losses[0]);
        self.tickets.gale = self.tickets.gale.saturating_sub(losses[1]);
        self.outcome = match (self.tickets.tide, self.tickets.gale) {
            (0, 0) => {
                self.tickets.sudden_death = true;
                MatchOutcome::InProgress
            }
            (0, _) => MatchOutcome::GaleVictory,
            (_, 0) => MatchOutcome::TideVictory,
            _ => MatchOutcome::InProgress,
        };
        self.outcome
    }
}

#[cfg(test)]
mod tests {
    use crate::{HeroId, MATCH_TICK_SECONDS, MatchState};

    use super::*;

    #[test]
    fn a_live_wave_scores_at_the_gate_and_never_enters_tower_coverage() {
        let mut state = MatchState::arena([HeroId::Sable; 5], [HeroId::Sable; 5]);
        let site = state.terrain().arena_site().unwrap();
        let mut scored_id = None;
        for _ in 0..1500 {
            state.tick(MATCH_TICK_SECONDS);
            // Give Tide lane priority while keeping normal pathing and scoring.
            state.waves.units.retain(|unit| unit.team == Team::Tide);
            scored_id = scored_id.or_else(|| state.minions().first().map(|unit| unit.id()));
            if state.arena_tickets().unwrap().gale < 250 {
                break;
            }
        }
        assert_eq!(state.arena_tickets().unwrap().gale, 248);
        assert!(state.minion(scored_id.unwrap()).is_none());
        for tower in state
            .towers()
            .iter()
            .filter(|tower| tower.team == Team::Gale)
        {
            assert!(
                tower.position.distance(site.gate(Team::Gale) + Vec3::Y)
                    > tower.attack_range() + site.gate_radius
            );
            assert!(tower.attack_telegraph().is_none());
        }
        state.tick(MATCH_TICK_SECONDS);
        assert_eq!(state.arena_tickets().unwrap().gale, 248);
    }
}
