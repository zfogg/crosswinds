use std::{collections::HashSet, num::NonZeroU16};

use serde::{Deserialize, Serialize};

use crate::{Combatant, Death, MatchOutcome, Team};

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ArenaTuning {
    pub starting_tickets: NonZeroU16,
    pub hero_cost: u16,
    pub minion_cost: u16,
    pub gate_cost: u16,
}

impl Default for ArenaTuning {
    fn default() -> Self {
        Self {
            starting_tickets: NonZeroU16::new(250).unwrap(),
            hero_cost: 5,
            minion_cost: 1,
            gate_cost: 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ArenaTickets {
    pub tide: u16,
    pub gale: u16,
    pub sudden_death: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArenaScoreEvent {
    Defeat(Death),
    MinionAtGate { id: u32, team: Team },
}

#[derive(Debug)]
pub struct ArenaScore {
    tuning: ArenaTuning,
    tickets: ArenaTickets,
    outcome: MatchOutcome,
    retired_minions: HashSet<u32>,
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
                    _ => continue,
                },
                ArenaScoreEvent::MinionAtGate { id, team } => {
                    arrivals.push((id, team));
                    continue;
                }
            };
            let index = usize::from(team == Team::Gale);
            losses[index] = losses[index].saturating_add(loss);
            decisive[index] |= ends_sudden_death;
        }
        for (id, team) in arrivals {
            if self.retired_minions.insert(id) {
                let opponent = usize::from(team.opponent() == Team::Gale);
                losses[opponent] = losses[opponent].saturating_add(self.tuning.gate_cost);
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
