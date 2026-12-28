use serde::{Deserialize, Serialize};

use crate::{
    BridgeContact, CAMPAIGN_TEAM_SIZE, CampId, CombatBody, Combatant, MatchOutcome, MatchState,
    NeutralKind, SimEvent, Team,
};

const MAX_EVENTS: usize = 48;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct ObjectiveEvent {
    pub seconds: u32,
    pub kind: ObjectiveKind,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub enum ObjectiveKind {
    BridgeOpened {
        opening: u16,
        team: Team,
    },
    FirstCrossing {
        opening: u16,
        team: Team,
    },
    TowerFell {
        id: u32,
        team: Team,
        opening: Option<u16>,
    },
    BridgeClosed {
        opening: u16,
    },
    CampClaimed {
        camp: CampId,
        kind: NeutralKind,
        team: Team,
        stolen: bool,
    },
    CoreFell(Team),
}

#[derive(Clone, Copy, Debug)]
struct Crossing {
    opening: u16,
    entry: usize,
}

#[derive(Default, Debug)]
pub(crate) struct ObjectiveLog {
    events: Vec<ObjectiveEvent>,
    captured_by: Option<Team>,
    opening: u16,
    crossing: [Option<Crossing>; CAMPAIGN_TEAM_SIZE * 2],
}

impl ObjectiveLog {
    fn push(&mut self, seconds: u32, kind: ObjectiveKind) {
        if self.events.len() == MAX_EVENTS {
            self.events.remove(0);
        }
        self.events.push(ObjectiveEvent { seconds, kind });
    }

    fn first_crossing(&mut self, seconds: u32, crossing: Crossing, team: Team) {
        let kind = ObjectiveKind::FirstCrossing {
            opening: crossing.opening,
            team,
        };
        if !self.events.iter().any(|event| event.kind == kind) {
            self.push(seconds, kind);
        }
    }
}

impl MatchState {
    pub fn objective_events(&self) -> &[ObjectiveEvent] {
        &self.objective_log.events
    }

    pub fn set_replica_objectives(&mut self, events: &[ObjectiveEvent]) {
        self.objective_log.events = events.iter().rev().take(MAX_EVENTS).copied().collect();
        self.objective_log.events.reverse();
    }

    pub(crate) fn record_objectives(&mut self, was_open: bool) {
        let seconds = self.time as u32;
        let log = &mut self.objective_log;
        for event in &self.events {
            match *event {
                SimEvent::AnchorCaptured(team) => log.captured_by = Some(team),
                SimEvent::AnchorOpened => {
                    if let Some(team) = log.captured_by.take() {
                        log.opening = log.opening.saturating_add(1);
                        log.push(
                            seconds,
                            ObjectiveKind::BridgeOpened {
                                opening: log.opening,
                                team,
                            },
                        );
                    }
                }
                SimEvent::AnchorClosed if log.opening > 0 => {
                    log.push(
                        seconds,
                        ObjectiveKind::BridgeClosed {
                            opening: log.opening,
                        },
                    );
                }
                SimEvent::Death(death) => {
                    if let Combatant::Tower { id, team } = death.victim {
                        let opening =
                            (self.anchor.is_open() && log.opening > 0).then_some(log.opening);
                        log.push(seconds, ObjectiveKind::TowerFell { id, team, opening });
                    }
                }
                SimEvent::CampCleared {
                    camp,
                    kind,
                    killer_team,
                    stolen,
                    ..
                } if kind.is_boss() => {
                    log.push(
                        seconds,
                        ObjectiveKind::CampClaimed {
                            camp,
                            kind,
                            team: killer_team,
                            stolen,
                        },
                    );
                }
                _ => {}
            }
        }

        for hero in [&self.hero, &self.enemy]
            .into_iter()
            .chain(self.other_heroes.values())
        {
            let slot = usize::from(hero.instance.0);
            let Some(crossing) = log.crossing.get_mut(slot) else {
                continue;
            };
            if !hero.is_alive() {
                *crossing = None;
                continue;
            }
            let contact = self.map.bridge_contact(hero.position);
            if contact == Some(BridgeContact::Deck) {
                if crossing.is_none()
                    && log.opening > 0
                    && (was_open || self.anchor.is_open())
                    && let Some(BridgeContact::Landing(entry)) =
                        self.map.bridge_contact(hero.previous_position)
                {
                    *crossing = Some(Crossing {
                        opening: log.opening,
                        entry,
                    });
                }
            } else if let Some(transit) = crossing.take()
                && contact == Some(BridgeContact::Landing(1 - transit.entry))
            {
                log.first_crossing(seconds, transit, hero.team);
            }
        }

        match self.outcome {
            MatchOutcome::TideVictory => log.push(seconds, ObjectiveKind::CoreFell(Team::Gale)),
            MatchOutcome::GaleVictory => log.push(seconds, ObjectiveKind::CoreFell(Team::Tide)),
            MatchOutcome::InProgress => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_crossing_is_per_opening_and_per_team() {
        let mut log = ObjectiveLog::default();
        let opening = Crossing {
            opening: 1,
            entry: 0,
        };
        log.first_crossing(20, opening, Team::Tide);
        log.first_crossing(21, opening, Team::Tide);
        log.first_crossing(22, opening, Team::Gale);
        log.first_crossing(
            41,
            Crossing {
                opening: 2,
                entry: 1,
            },
            Team::Tide,
        );
        assert_eq!(
            log.events
                .iter()
                .map(|event| event.seconds)
                .collect::<Vec<_>>(),
            [20, 22, 41]
        );
    }

    #[test]
    fn landing_requires_feet_at_deck_height() {
        let map = crate::Terrain::gale_reach();
        let [left, right] = map.shortcut_endpoints().map(|point| point + glam::Vec3::Y);
        let direction = (right - left).normalize();
        assert_eq!(
            map.bridge_contact(left + direction * 10.0),
            Some(BridgeContact::Landing(0))
        );
        assert_eq!(
            map.bridge_contact(right - direction * 4.0),
            Some(BridgeContact::Landing(1))
        );
        assert_eq!(
            map.bridge_contact(left.lerp(right, 0.5)),
            Some(BridgeContact::Deck)
        );
        assert_eq!(
            map.bridge_contact(right - direction * 4.0 - glam::Vec3::Y * 5.0),
            None
        );
    }
}
