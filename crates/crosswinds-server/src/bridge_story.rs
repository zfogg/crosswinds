use crosswinds_protocol::{
    ServerTick,
    campaign_result::{BridgeCrossing, BridgeOpening, BridgeTowerFall},
};
use crosswinds_sim::{BridgeContact, CombatBody, Combatant, MatchState, SimEvent, TowerLine};

use crate::lobby::SEAT_COUNT;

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
    previous: [Option<BridgeContact>; SEAT_COUNT],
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
        for (order, hero) in sim.heroes().enumerate() {
            let index = usize::from(hero.instance.0);
            if !hero.is_alive() {
                self.attempts[index] = None;
                self.previous[index] = None;
                continue;
            }
            let contact = map.bridge_contact(hero.position);
            let previous = std::mem::replace(&mut self.previous[index], contact);
            if contact == Some(BridgeContact::Deck) {
                if self.attempts[index].is_none()
                    && let Some(BridgeContact::Landing(entry)) = previous
                    && let Some(opening) = was_open.or(self.open)
                {
                    self.attempts[index] = Some(Attempt { opening, entry });
                }
            } else if let Some(attempt) = self.attempts[index].take()
                && let Some(BridgeContact::Landing(exit)) = contact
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

#[cfg(test)]
mod tests {
    use super::*;
    use crosswinds_protocol::Team as ResultTeam;
    use crosswinds_sim::{AnchorState, HeroId, MatchCommand, Team};
    use glam::Vec3;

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
        assert_eq!(story.openings[0].crossings.len(), 1);
        let crossing = &story.openings[0].crossings[0];
        assert_eq!(story.openings[0].team, ResultTeam::Gale);
        assert_eq!(crossing.team, ResultTeam::Tide);
        assert!(crossing.tick > story.openings[0].closed.unwrap());
        sim.events = vec![SimEvent::AnchorCaptured(Team::Gale), SimEvent::AnchorOpened];
        story.capture(3001, &sim);
        assert_eq!(story.openings.len(), 2);
        assert!(story.openings[1].crossings.is_empty());
    }
    #[test]
    fn retreating_and_dying_end_a_crossing_attempt() {
        let mut sim = MatchState::campaign([HeroId::Sable; 5], [HeroId::Sable; 5]);
        let [left, right] = sim
            .terrain()
            .shortcut_endpoints()
            .map(|point| point + Vec3::Y);
        let direction = (right - left).normalize();
        let entry = left + direction * 10.0;
        let exit = right - direction * 4.0;
        let deck = left.lerp(right, 0.5);
        let mut story = BridgeStory::default();
        sim.hero.position = entry;
        sim.events = vec![SimEvent::AnchorCaptured(Team::Gale), SimEvent::AnchorOpened];
        story.capture(1, &sim);
        sim.events.clear();

        sim.hero.position = deck;
        story.capture(2, &sim);
        assert!(story.attempts[0].is_some());
        sim.hero.position = entry;
        story.capture(3, &sim);
        assert!(story.attempts[0].is_none());
        assert!(story.openings[0].crossings.is_empty());

        sim.hero.position = deck;
        story.capture(4, &sim);
        assert!(story.attempts[0].is_some());
        sim.hero.health = 0.0;
        story.capture(5, &sim);
        assert!(story.attempts[0].is_none());
        sim.hero.health = 1.0;
        sim.hero.position = exit;
        story.capture(6, &sim);
        assert!(story.openings[0].crossings.is_empty());
    }
}
