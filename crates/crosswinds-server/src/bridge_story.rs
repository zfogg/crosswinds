use crosswinds_protocol::{
    ServerTick,
    campaign_result::{BridgeCrossing, BridgeOpening, BridgeTowerFall},
};
use crosswinds_sim::{CombatBody, Combatant, MatchState, SimEvent, TowerLine};
use glam::Vec3;

use crate::lobby::SEAT_COUNT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Position {
    Landing(usize),
    Bridge,
    Elsewhere,
}

#[derive(Clone, Copy)]
struct Attempt {
    opening: usize,
    entry: usize,
}

#[derive(Default)]
pub(crate) struct BridgeStory {
    pub openings: Vec<BridgeOpening>,
    open: Option<usize>,
    started_at: Option<ServerTick>,
    opening_team: Option<crosswinds_protocol::Team>,
    previous: [Option<Position>; SEAT_COUNT],
    attempts: [Option<Attempt>; SEAT_COUNT],
}

impl BridgeStory {
    pub fn capture(&mut self, tick: ServerTick, sim: &MatchState) {
        let tick = tick.saturating_sub(*self.started_at.get_or_insert(tick));
        let was_open = self.open;
        for (ordinal, event) in sim.events.iter().enumerate() {
            match *event {
                SimEvent::AnchorCaptured(team) => self.opening_team = Some(team.into()),
                SimEvent::AnchorOpened => {
                    if let Some(team) = self.opening_team.take() {
                        self.open = Some(self.openings.len());
                        self.openings.push(BridgeOpening {
                            team,
                            opened: tick,
                            closed: None,
                            closed_ordinal: None,
                            crossings: Vec::new(),
                            towers: Vec::new(),
                        });
                    }
                }
                SimEvent::AnchorClosed => {
                    if let Some(opening) = self.open.take() {
                        self.openings[opening].closed = Some(tick);
                        self.openings[opening].closed_ordinal = Some(ordinal as u16);
                    }
                }
                SimEvent::Death(death) => match death.victim {
                    Combatant::Hero { id, .. } => {
                        self.attempts[usize::from(id.0)] = None;
                        self.previous[usize::from(id.0)] = None;
                    }
                    Combatant::Tower { id, team } => {
                        if let Some(opening) = self.open
                            && let Some(tower) = sim.towers().iter().find(|tower| tower.id == id)
                            && let Some(site) = sim.terrain().towers.get(id as usize)
                            && let Some(lane) = sim
                                .terrain()
                                .lanes
                                .iter()
                                .find(|lane| Some(lane.id.as_str()) == site.lane.as_deref())
                            && Some(&lane.id) != sim.terrain().lanes.get(1).map(|middle| &middle.id)
                        {
                            let line = match tower.line {
                                TowerLine::Outer => "outer",
                                TowerLine::Middle => "middle",
                                TowerLine::Inner => "inner",
                                TowerLine::CoreGuard => continue,
                            };
                            self.openings[opening].towers.push(BridgeTowerFall {
                                team: team.into(),
                                lane: lane.name.clone(),
                                line: line.into(),
                                tick,
                                ordinal: ordinal as u16,
                            });
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        let map = sim.terrain();
        let ends = map.shortcut_endpoints();
        for (order, hero) in sim.heroes().enumerate() {
            let index = usize::from(hero.instance.0);
            if !hero.is_alive() {
                self.attempts[index] = None;
                self.previous[index] = None;
                continue;
            }
            let position = if map.on_bridge(hero.position) {
                Position::Bridge
            } else if let Some(landing) = landing(ends, hero.position) {
                Position::Landing(landing)
            } else {
                Position::Elsewhere
            };
            let previous = self.previous[index].replace(position);
            if position == Position::Bridge {
                if self.attempts[index].is_none()
                    && let Some(Position::Landing(entry)) = previous
                    && let Some(opening) = was_open.or(self.open)
                {
                    self.attempts[index] = Some(Attempt { opening, entry });
                }
            } else if let Some(attempt) = self.attempts[index].take()
                && let Position::Landing(exit) = position
                && exit != attempt.entry
            {
                let team = hero.team.into();
                let crossings = &mut self.openings[attempt.opening].crossings;
                if !crossings.iter().any(|crossing| crossing.team == team) {
                    crossings.push(BridgeCrossing {
                        team,
                        tick,
                        ordinal: (sim.events.len() + order) as u16,
                    });
                }
            }
        }
    }
}

fn landing(ends: [Vec3; 2], position: Vec3) -> Option<usize> {
    let distances = ends.map(|end| end.distance_squared(position - Vec3::Y));
    let nearest = usize::from(distances[1] < distances[0]);
    (distances[nearest] <= 36.0).then_some(nearest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosswinds_protocol::Team as ResultTeam;
    use crosswinds_sim::{AnchorState, HeroId, MatchCommand, Team};

    #[test]
    fn only_side_lane_towers_that_fall_during_an_opening_are_recorded() {
        let mut sim = MatchState::campaign([HeroId::Sable; 5], [HeroId::Sable; 5]);
        let death = |lane: &str| {
            let id = sim
                .terrain()
                .towers
                .iter()
                .position(|site| {
                    site.lane.as_deref() == Some(lane) && site.line == TowerLine::Outer
                })
                .unwrap();
            let tower = &sim.towers()[id];
            SimEvent::Death(crosswinds_sim::Death {
                killer: sim.hero.combatant(),
                victim: tower.combatant(),
                position: tower.position,
            })
        };
        let outer = death("low_docks");
        let mid = death("stormway");
        let mut story = BridgeStory::default();
        sim.events = vec![
            SimEvent::AnchorCaptured(Team::Tide),
            SimEvent::AnchorOpened,
            mid,
            outer,
        ];
        story.capture(20, &sim);
        sim.events = vec![SimEvent::AnchorClosed, outer];
        story.capture(21, &sim);
        assert_eq!(story.openings[0].towers.len(), 1);
        let fall = &story.openings[0].towers[0];
        assert_eq!(fall.lane, "Low Docks");
        assert_eq!(fall.line, "outer");
        assert_eq!(fall.ordinal, 3);
    }

    #[test]
    fn openings_track_first_crossings_and_allow_an_occupant_to_finish_after_closing() {
        let mut sim = MatchState::campaign([HeroId::Sable; 5], [HeroId::Sable; 5]);
        let [entry, exit] = sim
            .terrain()
            .shortcut_endpoints()
            .map(|point| point + Vec3::Y);
        let move_across = MatchCommand::Move {
            direction: (exit - entry).to_array(),
        };
        sim.hero.position = entry;
        sim.anchor = AnchorState::Open { remaining: 16.0 };
        sim.events = vec![SimEvent::AnchorCaptured(Team::Gale), SimEvent::AnchorOpened];
        let mut story = BridgeStory::default();
        story.capture(1, &sim);
        sim.events.clear();
        for tick in 2..=150 {
            sim.apply_command(move_across);
            story.capture(tick, &sim);
        }
        assert!(sim.terrain().on_bridge(sim.hero.position));
        sim.anchor = AnchorState::Cooling { remaining: 8.0 };
        sim.events.push(SimEvent::AnchorClosed);
        story.capture(151, &sim);
        sim.events.clear();
        for tick in 152..3000 {
            sim.apply_command(move_across);
            story.capture(tick, &sim);
            if sim.hero.position.distance(exit) < 1.0 {
                break;
            }
        }
        let crossing = &story.openings[0].crossings[0];
        assert_eq!(story.openings[0].team, ResultTeam::Gale);
        assert_eq!(crossing.team, ResultTeam::Tide);
        assert!(crossing.tick > story.openings[0].closed.unwrap());
        sim.events = vec![SimEvent::AnchorCaptured(Team::Gale), SimEvent::AnchorOpened];
        story.capture(3001, &sim);
        assert_eq!(story.openings.len(), 2);
        assert!(story.openings[1].crossings.is_empty());
    }
}
