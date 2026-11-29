use glam::Vec3;
use serde::Deserialize;

use crate::{
    CombatBody, Combatant, HeroState, Hurtbox, Minion, Team, Terrain,
    projectiles::{BOLT_RADIUS, Bolt},
    terrain::TowerSite,
};

pub const TOWER_RADIUS: f32 = 0.9;
const HEALTH: f32 = 240.0;
const DAMAGE: f32 = 32.0;
const COOLDOWN: f32 = 1.1;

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

    fn take_damage(&mut self, amount: f32) {
        self.health = (self.health - amount).max(0.0);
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

    pub(crate) fn new(site: &TowerSite) -> Self {
        Self {
            team: site.team,
            line: site.line,
            position: Vec3::from_array(site.position) + Vec3::Y * TOWER_RADIUS,
            health: HEALTH,
            cooldown: 0.0,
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
        if self.cooldown > 0.0 {
            return None;
        }
        let range = self.attack_range();
        let can_target = |point: Vec3| {
            self.position.distance_squared(point) <= range * range
                && map
                    .sphere_cast(self.position.to_array(), point.to_array(), BOLT_RADIUS)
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
        let direction = (target - self.position).try_normalize()?;
        self.cooldown = COOLDOWN;
        Some(Bolt {
            team: self.team,
            source: Combatant::Tower { team: self.team },
            position: self.position,
            previous: self.position,
            direction,
            speed: 26.0,
            gravity: 0.0,
            remaining: self.position.distance(target) + 0.6,
            damage: DAMAGE,
            effect: Default::default(),
        })
    }
}
