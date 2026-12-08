use glam::Vec3;
use serde::Deserialize;

use crate::{
    BodyUnpushable, CollisionFootprint, CombatBody, Combatant, Foe, HorizontalCollider, Hurtbox,
    MINION_MODEL_LIFT, Minion, Player, Team, Terrain,
    physics::projectiles::{BOLT_RADIUS, Bolt, intercept, tracked_velocity},
    terrain::TowerSite,
};

pub const TOWER_RADIUS: f32 = 0.9;
pub(crate) const MAX_HEALTH: f32 = 240.0;
const DAMAGE: f32 = 32.0;
const COOLDOWN: f32 = 1.45;
const CHARGE: f32 = 0.32;
const BOLT_SPEED: f32 = 26.0;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub enum TowerLine {
    Outer,
    Middle,
    Inner,
    CoreGuard,
}

#[derive(Debug)]
pub struct Tower {
    pub id: u32,
    pub team: Team,
    pub line: TowerLine,
    pub position: Vec3,
    pub health: f32,
    pub(crate) spawn_guard: bool,
    range: f32,
    cooldown: f32,
    charging: Option<(f32, Vec3)>,
}

impl CombatBody for Tower {
    fn combatant(&self) -> Combatant {
        Combatant::Tower {
            team: self.team,
            id: self.id,
        }
    }

    fn hurtbox(&self) -> Hurtbox {
        Hurtbox {
            position: self.position,
            radius: TOWER_RADIUS,
            team: self.team,
        }
    }

    fn health(&self) -> f32 {
        self.health
    }

    fn is_alive(&self) -> bool {
        self.health > 0.0
    }

    fn take_damage(&mut self, amount: f32) -> f32 {
        if self.spawn_guard {
            return 0.0;
        }
        let previous = self.health;
        self.health = (self.health - amount).max(0.0);
        previous - self.health
    }
}

pub(crate) fn core_protected(towers: &[Tower], team: Team) -> bool {
    towers
        .iter()
        .any(|tower| tower.team == team && tower.line == TowerLine::CoreGuard && tower.is_alive())
}

impl Tower {
    pub fn attack_range(&self) -> f32 {
        self.range
    }

    pub fn muzzle(&self) -> Vec3 {
        self.position + Vec3::Y * (1.46 - TOWER_RADIUS)
    }

    pub fn attack_telegraph(&self) -> Option<(Vec3, f32)> {
        self.charging
            .map(|(remaining, target)| (target, 1.0 - remaining / CHARGE))
    }

    pub(crate) fn mirror(&mut self, health: f32, telegraph: Option<(Vec3, f32)>) {
        self.health = health;
        self.charging = telegraph.map(|(target, pose)| ((1.0 - pose) * CHARGE, target));
    }

    pub(crate) fn new(site: &TowerSite, id: u32) -> Self {
        Self {
            id,
            team: site.team,
            line: site.line,
            position: Vec3::from_array(site.position) + Vec3::Y * TOWER_RADIUS,
            health: MAX_HEALTH,
            spawn_guard: false,
            range: site.range,
            cooldown: 0.0,
            charging: None,
        }
    }

    pub(crate) fn shoot<'a, P: Player + 'a>(
        &mut self,
        dt: f32,
        map: &Terrain,
        heroes: impl IntoIterator<Item = &'a P>,
        minions: &[Minion],
    ) -> Option<Bolt> {
        if self.health <= 0.0 {
            return None;
        }
        self.cooldown = (self.cooldown - dt).max(0.0);
        if let Some((remaining, target)) = self.charging {
            let remaining = remaining - dt;
            if remaining > 0.0 {
                self.charging = Some((remaining, target));
                return None;
            }
            self.charging = None;
            let origin = self.muzzle();
            let offset = target - origin;
            return Some(Bolt {
                id: 0,
                team: self.team,
                source: self.combatant(),
                position: origin,
                previous: origin,
                direction: offset.try_normalize()?,
                speed: BOLT_SPEED,
                gravity: 0.0,
                remaining: offset.length() + 0.6,
                flight_remaining: None,
                damage: DAMAGE,
                effect: Default::default(),
            });
        }
        if self.cooldown > 0.0 {
            return None;
        }
        let range = self.attack_range();
        let origin = self.muzzle();
        let clear = |point: Vec3| {
            map.sphere_cast(origin.to_array(), point.to_array(), BOLT_RADIUS)
                .is_none()
        };
        let can_target =
            |point: Vec3| self.position.distance_squared(point) <= range * range && clear(point);
        let minion = minions
            .iter()
            .filter(|unit| {
                !self.spawn_guard
                    && unit.is_foe_of(self.team)
                    && unit.health > 0.0
                    && can_target(unit.position + Vec3::Y * MINION_MODEL_LIFT)
            })
            .min_by(|a, b| {
                self.position
                    .distance_squared(a.position)
                    .total_cmp(&self.position.distance_squared(b.position))
            });
        let target = minion
            .map(|unit| {
                let velocity = tracked_velocity(unit.position - unit.previous_position(), dt);
                let target = unit.position + Vec3::Y * MINION_MODEL_LIFT;
                let lead = intercept(origin, target, velocity, CHARGE, BOLT_SPEED);
                if clear(lead) { lead } else { target }
            })
            .or_else(|| {
                heroes
                    .into_iter()
                    .filter(|hero| {
                        hero.is_foe_of(self.team) && hero.is_alive() && can_target(hero.position())
                    })
                    .min_by(|a, b| {
                        self.position
                            .distance_squared(a.position())
                            .total_cmp(&self.position.distance_squared(b.position()))
                    })
                    .map(Player::position)
            })?;
        self.charging = Some((CHARGE, target));
        self.cooldown = COOLDOWN;
        None
    }
}

impl HorizontalCollider for Tower {
    fn collision_footprint(&self) -> Option<CollisionFootprint> {
        self.is_alive()
            .then(|| CollisionFootprint::tower(self.position))
    }
}

impl BodyUnpushable for Tower {}

#[cfg(test)]
mod tests {
    use crate::{HeroId, HeroState, MatchState, SimEvent};

    use super::*;

    #[test]
    fn tower_bolt_intercepts_a_marching_minion_while_a_hero_is_closer() {
        let mut game = MatchState::on_map(HeroId::Sable, crate::test_arena());
        let dt = 1.0 / 60.0;
        for _ in 0..125 {
            game.tick(dt);
        }
        let unit = game
            .minions()
            .iter()
            .find(|unit| unit.team == Team::Tide && unit.position.z.abs() < 0.05)
            .unwrap();
        let id = unit.id();
        let position = unit.position.with_y(0.0) + Vec3::Z * 8.0;
        game.waves.units.retain(|unit| unit.id() == id);
        game.hero.position = position + Vec3::Y + Vec3::X * 2.0;
        game.towers.clear();
        game.towers.push(Tower::new(
            &TowerSite {
                team: Team::Gale,
                line: TowerLine::Outer,
                lane: None,
                position: position.to_array(),
                range: 12.0,
            },
            0,
        ));
        let health = game.hero.health;
        let hit = (0..60).any(|_| {
            game.tick(dt);
            game.events.iter().any(|event| {
                matches!(event, SimEvent::Damage(hit)
                    if hit.source == (Combatant::Tower { team: Team::Gale, id: 0 })
                    && hit.target == (Combatant::Minion { team: Team::Tide, id }))
            })
        });
        assert!(hit);
        assert_eq!(game.hero.health, health);
    }

    #[test]
    fn the_tower_telegraphs_a_minion_even_when_a_hero_is_closer() {
        let map = crate::test_arena();
        let mut game = MatchState::on_map(HeroId::Sable, map);
        game.tick(2.0);
        let unit = game
            .minions()
            .iter()
            .find(|unit| unit.team == Team::Tide)
            .unwrap();
        let mut tower = Tower::new(
            &TowerSite {
                team: Team::Gale,
                line: TowerLine::Outer,
                lane: None,
                position: (unit.position + Vec3::X * 2.0).with_y(0.0).to_array(),
                range: 3.2,
            },
            0,
        );
        let mut hero = game.hero.clone();
        hero.position = tower.position - Vec3::X * 0.8;
        assert!(
            tower
                .shoot(1.0 / 60.0, map, [&hero], std::slice::from_ref(unit))
                .is_none()
        );
        let target = unit.position + Vec3::Y * MINION_MODEL_LIFT;
        assert_eq!(tower.attack_telegraph().unwrap().0, target);
        let bolt = tower.shoot(CHARGE, map, [&hero], &[]).unwrap();
        assert_eq!(bolt.position, tower.muzzle());
        assert!(bolt.direction.dot((target - bolt.position).normalize()) > 0.999);
    }

    #[test]
    fn the_tower_considers_every_living_opponent_in_range() {
        let map = crate::test_arena();
        let mut tower = Tower::new(
            &TowerSite {
                team: Team::Gale,
                line: TowerLine::Outer,
                lane: None,
                position: [1.0, 0.0, 0.0],
                range: 9.0,
            },
            0,
        );
        let mut ally =
            HeroState::at_spawn(crate::HeroInstanceId(0), HeroId::Brann, Team::Gale, map);
        ally.position = tower.position + Vec3::Z;
        let mut opponent =
            HeroState::at_spawn(crate::HeroInstanceId(1), HeroId::Brann, Team::Tide, map);
        opponent.position = tower.position + Vec3::Z * 3.0;
        let mut nearer = opponent.clone();
        nearer.instance = crate::HeroInstanceId(2);
        nearer.position = tower.position + Vec3::Z * 2.0;
        assert!(
            tower
                .shoot(0.02, map, [&opponent, &ally, &nearer], &[])
                .is_none()
        );
        assert_eq!(tower.attack_telegraph().unwrap().0, nearer.position);
    }
}
