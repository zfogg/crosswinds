use glam::Vec3;
use serde::Deserialize;

use crate::{
    CombatBody, Combatant, HeroState, Hurtbox, Minion, Team, Terrain,
    projectiles::{BOLT_RADIUS, Bolt},
    terrain::TowerSite,
};

pub const TOWER_RADIUS: f32 = 0.9;
pub(crate) const MAX_HEALTH: f32 = 240.0;
const DAMAGE: f32 = 32.0;
const COOLDOWN: f32 = 1.1;
const CHARGE: f32 = 0.32;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub enum TowerLine {
    Outer,
    Middle,
    Inner,
    CoreGuard,
}

#[derive(Debug)]
pub struct Tower {
    pub team: Team,
    pub line: TowerLine,
    pub position: Vec3,
    pub health: f32,
    cooldown: f32,
    charging: Option<(f32, Vec3)>,
}

impl CombatBody for Tower {
    fn combatant(&self) -> Combatant {
        Combatant::Tower { team: self.team }
    }

    fn hurtbox(&self) -> Hurtbox {
        Hurtbox {
            position: self.position,
            radius: TOWER_RADIUS,
            team: self.team,
        }
    }

    fn is_alive(&self) -> bool {
        self.health > 0.0
    }

    fn take_damage(&mut self, amount: f32) -> f32 {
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
        match self.line {
            TowerLine::Outer => 3.2,
            TowerLine::Middle | TowerLine::Inner => 3.65,
            TowerLine::CoreGuard => 4.1,
        }
    }

    pub fn muzzle(&self) -> Vec3 {
        self.position + Vec3::Y * (1.46 - TOWER_RADIUS)
    }

    pub fn attack_telegraph(&self) -> Option<(Vec3, f32)> {
        self.charging
            .map(|(remaining, target)| (target, 1.0 - remaining / CHARGE))
    }

    pub(crate) fn new(site: &TowerSite) -> Self {
        Self {
            team: site.team,
            line: site.line,
            position: Vec3::from_array(site.position) + Vec3::Y * TOWER_RADIUS,
            health: MAX_HEALTH,
            cooldown: 0.0,
            charging: None,
        }
    }

    pub(crate) fn shoot(
        &mut self,
        dt: f32,
        map: &Terrain,
        hero: &HeroState,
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
                team: self.team,
                source: self.combatant(),
                position: origin,
                previous: origin,
                direction: offset.try_normalize()?,
                speed: 26.0,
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
        let can_target = |point: Vec3| {
            self.position.distance_squared(point) <= range * range
                && map
                    .sphere_cast(self.muzzle().to_array(), point.to_array(), BOLT_RADIUS)
                    .is_none()
        };
        let minion = minions
            .iter()
            .filter(|unit| unit.team != self.team && unit.health > 0.0 && can_target(unit.position))
            .min_by(|a, b| {
                self.position
                    .distance_squared(a.position)
                    .total_cmp(&self.position.distance_squared(b.position))
            });
        let target = minion.map(|unit| unit.position).or_else(|| {
            (hero.health > 0.0 && can_target(hero.position)).then_some(hero.position)
        })?;
        self.charging = Some((CHARGE, target));
        self.cooldown = COOLDOWN;
        None
    }
}

#[cfg(test)]
mod tests {
    use crate::{HeroId, MatchState};

    use super::*;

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
        let mut tower = Tower::new(&TowerSite {
            team: Team::Gale,
            line: TowerLine::Outer,
            lane: None,
            position: (unit.position + Vec3::X * 2.0).with_y(0.0).to_array(),
        });
        let mut hero = game.hero.clone();
        hero.position = tower.position - Vec3::X * 0.8;
        assert!(
            tower
                .shoot(1.0 / 60.0, map, &hero, std::slice::from_ref(unit))
                .is_none()
        );
        assert_eq!(tower.attack_telegraph().unwrap().0, unit.position);
        let bolt = tower.shoot(CHARGE, map, &hero, &[]).unwrap();
        assert_eq!(bolt.position, tower.muzzle());
        assert!(
            bolt.direction
                .dot((unit.position - bolt.position).normalize())
                > 0.999
        );
    }
}
