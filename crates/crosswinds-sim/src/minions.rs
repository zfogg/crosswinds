use glam::Vec3;

use crate::{Team, Terrain};

const WAVE_INTERVAL: f32 = 12.0;
const MINION_SPEED: f32 = 2.7;
const REACH: f32 = 1.2;
pub const MINION_RADIUS: f32 = 0.45;
pub const CORE_RADIUS: f32 = 1.15;

#[derive(Debug)]
pub struct Minion {
    pub position: Vec3,
    pub team: Team,
    pub health: f32,
    pub(crate) previous: Vec3,
    lane: usize,
    waypoint: usize,
    attack_cooldown: f32,
}

#[derive(Debug)]
pub(crate) struct Waves {
    pub units: Vec<Minion>,
    until_next: f32,
    damage: Vec<f32>,
}

impl Default for Waves {
    fn default() -> Self {
        Self {
            units: Vec::new(),
            until_next: 2.0,
            damage: Vec::new(),
        }
    }
}

impl Waves {
    pub fn tick(&mut self, dt: f32, map: &Terrain) -> (f32, f32) {
        self.until_next -= dt;
        if self.until_next <= 0.0 {
            self.until_next += WAVE_INTERVAL;
            for lane in 0..map.lanes.len() {
                for team in [Team::Tide, Team::Gale] {
                    let position = map.core_position(team) + Vec3::Y * MINION_RADIUS;
                    self.units.push(Minion {
                        position,
                        previous: position,
                        team,
                        health: 90.0,
                        lane,
                        waypoint: 1,
                        attack_cooldown: 0.0,
                    });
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
            unit.attack_cooldown = (unit.attack_cooldown - dt).max(0.0);
            let mut route = map.lane_route(unit.lane, unit.team);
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
                        delta.clamp_length_max(MINION_SPEED * dt),
                        true,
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
