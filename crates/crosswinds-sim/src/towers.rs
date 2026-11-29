use glam::Vec3;

use crate::{
    Combatant, HeroState, Minion, Team, Terrain,
    projectiles::{BOLT_RADIUS, Bolt},
    terrain::TowerSite,
};

pub const TOWER_RADIUS: f32 = 0.9;
const RANGE: f32 = 4.8;
const HEALTH: f32 = 240.0;
const DAMAGE: f32 = 32.0;
const COOLDOWN: f32 = 1.1;

#[derive(Debug)]
pub struct Tower {
    pub team: Team,
    pub position: Vec3,
    pub health: f32,
    cooldown: f32,
}

impl Tower {
    pub(crate) fn new(site: &TowerSite) -> Self {
        Self {
            team: site.team,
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
        let can_target = |point: Vec3| {
            self.position.distance_squared(point) <= RANGE * RANGE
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
