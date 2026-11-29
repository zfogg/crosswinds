use glam::Vec3;

use crate::{Team, Terrain};

const WAVE_INTERVAL: f32 = 12.0;
const MINION_SPEED: f32 = 2.7;
const REACH: f32 = 1.2;
pub const MINION_RADIUS: f32 = 0.45;
pub const CORE_RADIUS: f32 = 1.15;

#[derive(Debug)]
pub struct Minion {
    pub(crate) id: u32,
    pub(crate) slow_remaining: f32,
    pub position: Vec3,
    pub team: Team,
    pub health: f32,
    pub(crate) previous: Vec3,
    lane: usize,
    waypoint: usize,
    bridge_route: bool,
    attack_cooldown: f32,
}

#[derive(Debug)]
pub(crate) struct Waves {
    pub units: Vec<Minion>,
    until_next: f32,
    damage: Vec<f32>,
    next_id: u32,
}

impl Default for Waves {
    fn default() -> Self {
        Self {
            units: Vec::new(),
            until_next: 2.0,
            damage: Vec::new(),
            next_id: 0,
        }
    }
}

impl Waves {
    pub fn tick(&mut self, dt: f32, map: &Terrain, bridge_open: bool) -> (f32, f32) {
        self.until_next -= dt;
        if self.until_next <= 0.0 {
            self.until_next += WAVE_INTERVAL;
            for lane in 0..map.lanes.len() {
                for team in [Team::Tide, Team::Gale] {
                    let position = map.core_position(team) + Vec3::Y * MINION_RADIUS;
                    self.units.push(Minion {
                        id: self.next_id,
                        slow_remaining: 0.0,
                        position,
                        previous: position,
                        team,
                        health: 90.0,
                        lane,
                        waypoint: 1,
                        bridge_route: bridge_open,
                        attack_cooldown: 0.0,
                    });
                    self.next_id += 1;
                }
            }
        }

        // Resolve minion damage together so the iteration order cannot favor either team.
        self.damage.clear();
        self.damage.resize(self.units.len(), 0.0);
        let mut tide_damage = 0.0;
        let mut gale_damage = 0.0;
        for i in 0..self.units.len() {
            let unit = &self.units[i];
            let target = self.units.iter().enumerate().find_map(|(j, other)| {
                (other.team != unit.team
                    && other.health > 0.0
                    && other.lane == unit.lane
                    && unit.position.distance_squared(other.previous) <= REACH * REACH)
                    .then_some(j)
            });
            let unit = &mut self.units[i];
            unit.slow_remaining = (unit.slow_remaining - dt).max(0.0);
            unit.attack_cooldown = (unit.attack_cooldown - dt).max(0.0);
            if map.lanes[unit.lane].bypass.is_some() {
                let own_side =
                    (unit.position.x < map.anchor.deck.center[0]) == (unit.team == Team::Tide);
                if !bridge_open && unit.bridge_route && own_side && !map.on_bridge(unit.position) {
                    unit.bridge_route = false;
                    unit.waypoint = 1;
                } else if bridge_open && unit.waypoint == 1 {
                    unit.bridge_route = true;
                }
            }
            let mut route = map.routed_lane(unit.lane, unit.team, unit.bridge_route);
            let destination = route
                .nth(unit.waypoint)
                .map(|point| point + Vec3::Y * MINION_RADIUS);
            if let Some(j) = target {
                if unit.attack_cooldown <= 0.0 {
                    self.damage[j] += 30.0;
                    unit.attack_cooldown = 0.8;
                }
            } else if let Some(destination) = destination {
                let delta = destination - unit.position;
                if delta.length() <= 0.06 {
                    unit.waypoint += 1;
                } else {
                    unit.position = map.move_capsule(
                        unit.position,
                        delta.clamp_length_max(
                            MINION_SPEED * dt * if unit.slow_remaining > 0.0 { 0.45 } else { 1.0 },
                        ),
                        true,
                        bridge_open,
                    );
                }
            } else if unit.attack_cooldown <= 0.0 {
                unit.attack_cooldown = 0.8;
                match unit.team {
                    Team::Tide => gale_damage += 45.0,
                    Team::Gale => tide_damage += 45.0,
                }
            }
        }
        for (unit, damage) in self.units.iter_mut().zip(&self.damage) {
            unit.health -= damage;
        }
        (tide_damage, gale_damage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_minion_already_crossing_reaches_the_far_landing_after_closure() {
        let map = Terrain::gale_reach();
        let lane = map
            .lanes
            .iter()
            .position(|lane| lane.bypass.is_some())
            .unwrap();
        let position = Vec3::new(-0.5, MINION_RADIUS, 0.0);
        let mut waves = Waves {
            units: vec![Minion {
                id: 0,
                slow_remaining: 0.0,
                position,
                previous: position,
                team: Team::Tide,
                health: 90.0,
                lane,
                waypoint: 2,
                bridge_route: true,
                attack_cooldown: 0.0,
            }],
            until_next: 12.0,
            damage: Vec::new(),
            next_id: 1,
        };
        for _ in 0..60 * 3 {
            waves.tick(1.0 / 60.0, map, false);
        }
        let unit = &waves.units[0];
        assert!(unit.bridge_route);
        assert!(unit.position.x >= 7.0);
        assert_eq!(unit.position.z, 0.0);
    }
}
