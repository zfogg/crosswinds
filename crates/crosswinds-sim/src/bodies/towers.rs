use glam::{Vec3, Vec3Swizzles};
use serde::Deserialize;

use crate::{
    BodyUnpushable, CollisionFootprint, CombatBody, Combatant, Foe, HeroInstanceId,
    HorizontalCollider, Hurtbox, MINION_MODEL_LIFT, Minion, Player, Team, Terrain,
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
    charging: Option<Charge>,
}

#[derive(Debug)]
struct Charge {
    remaining: f32,
    aim: Vec3,
    hero: Option<HeroInstanceId>,
}

impl CombatBody for Tower {
    fn combatant(&self) -> Combatant {
        Combatant::Tower {
            team: self.team,
            id: self.id,
        }
    }

    fn hurtbox(&self) -> Hurtbox {
        Hurtbox::from_team(self.position, TOWER_RADIUS, self.team)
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

    fn take_damage_detailed(
        &mut self,
        amount: f32,
        _events: &mut Vec<crate::SimEvent>,
    ) -> (f32, f32) {
        if self.spawn_guard {
            return (0.0, amount.max(0.0));
        }
        (self.take_damage(amount), 0.0)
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

    pub fn in_attack_range(&self, target: Vec3) -> bool {
        self.position.xz().distance_squared(target.xz()) <= self.range * self.range
    }

    pub fn muzzle(&self) -> Vec3 {
        self.position + Vec3::Y * (1.46 - TOWER_RADIUS)
    }

    pub fn attack_telegraph(&self) -> Option<(Vec3, f32)> {
        self.charging
            .as_ref()
            .map(|charge| (charge.aim, 1.0 - charge.remaining / CHARGE))
    }

    pub(crate) fn mirror(&mut self, health: f32, telegraph: Option<(Vec3, f32)>) {
        self.health = health;
        self.charging = telegraph.map(|(aim, pose)| Charge {
            remaining: (1.0 - pose) * CHARGE,
            aim,
            hero: None,
        });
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
        let mut heroes = heroes.into_iter();
        if let Some(mut charge) = self.charging.take() {
            if let Some(target) = charge.hero
                && !heroes.any(|hero| {
                    hero.instance_id() == target
                        && hero.is_alive()
                        && self.in_attack_range(hero.position())
                })
            {
                self.cooldown = 0.0;
                return None;
            }
            charge.remaining -= dt;
            if charge.remaining > 0.0 {
                self.charging = Some(charge);
                return None;
            }
            let origin = self.muzzle();
            let offset = charge.aim - origin;
            return Some(Bolt {
                ability: None,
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
                delivery: None,
            });
        }
        if self.cooldown > 0.0 {
            return None;
        }
        let origin = self.muzzle();
        let clear = |point: Vec3| {
            map.sphere_cast(origin.to_array(), point.to_array(), BOLT_RADIUS)
                .is_none()
        };
        let can_target = |point: Vec3| self.in_attack_range(point) && clear(point);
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
                (if clear(lead) { lead } else { target }, None)
            })
            .or_else(|| {
                heroes
                    .filter(|hero| {
                        hero.is_foe_of(self.team) && hero.is_alive() && can_target(hero.position())
                    })
                    .min_by(|a, b| {
                        self.position
                            .distance_squared(a.position())
                            .total_cmp(&self.position.distance_squared(b.position()))
                    })
                    .map(|hero| (hero.position(), Some(hero.instance_id())))
            })?;
        self.charging = Some(Charge {
            remaining: CHARGE,
            aim: target.0,
            hero: target.1,
        });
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
    use crate::{HeroId, HeroState, MATCH_TICK_SECONDS, MatchState, SimEvent};

    use super::*;

    // Screen pixels in the perspective camera vary with depth. Use a 100 px/unit
    // top-down projection for deterministic sub-unit boundary tests.
    const ONE_PIXEL: f32 = 1.0 / 100.0;
    const TEST_RANGE: f32 = 6.0;

    fn range_test_match() -> MatchState {
        let mut game = MatchState::on_map(HeroId::Sable, crate::test_arena());
        game.towers = vec![Tower::new(
            &TowerSite {
                team: Team::Gale,
                line: TowerLine::Outer,
                lane: None,
                position: [0.0, 0.0, 0.0],
                range: TEST_RANGE,
            },
            0,
        )];
        game.hero.position = Vec3::new(0.0, 1.0, TEST_RANGE + ONE_PIXEL);
        game
    }

    #[test]
    fn one_pixel_inside_tower_range_starts_a_charge_and_deals_damage() {
        let mut game = range_test_match();
        let health = game.hero.health;
        for _ in 0..60 {
            game.tick(MATCH_TICK_SECONDS);
            assert!(game.towers[0].attack_telegraph().is_none());
            assert!(game.bolt_positions().next().is_none());
            assert_eq!(game.hero.health, health);
        }
        game.hero.position.z = TEST_RANGE - ONE_PIXEL;
        game.tick(MATCH_TICK_SECONDS);
        assert!(game.towers[0].attack_telegraph().is_some());
        assert!((0..60).any(|_| {
            game.tick(MATCH_TICK_SECONDS);
            game.bolt_positions().next().is_some()
        }));
        assert!((0..40).any(|_| {
            game.tick(MATCH_TICK_SECONDS);
            game.events.iter().any(|event| {
                matches!(event, SimEvent::Damage(hit)
                    if hit.source == game.towers[0].combatant()
                        && hit.target == game.hero.combatant())
            })
        }));
        assert_eq!(game.hero.health, health - DAMAGE);
    }

    #[test]
    fn one_pixel_outside_tower_range_cancels_a_charge_and_avoids_a_fired_bolt() {
        for leave_after_launch in [false, true] {
            let mut game = range_test_match();
            let health = game.hero.health;
            game.hero.position.z = TEST_RANGE - ONE_PIXEL;
            game.tick(MATCH_TICK_SECONDS);
            assert!(game.towers[0].attack_telegraph().is_some());
            if leave_after_launch {
                assert!((0..60).any(|_| {
                    game.tick(MATCH_TICK_SECONDS);
                    game.bolt_positions().next().is_some()
                }));
            }
            game.hero.position.z = TEST_RANGE + ONE_PIXEL;
            for _ in 0..90 {
                game.tick(MATCH_TICK_SECONDS);
                assert!(game.towers[0].attack_telegraph().is_none());
                assert_eq!(game.hero.health, health);
                if !leave_after_launch {
                    assert!(game.bolt_positions().next().is_none());
                }
            }
            assert!(game.bolt_positions().next().is_none());
        }
    }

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
