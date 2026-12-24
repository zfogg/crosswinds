//! Server-authoritative lifecycle of Pip's delivery banner.

use glam::Vec3;

use crate::{CombatBody, HeroInstanceId, MatchState, SimEvent, Team};

const RADIUS: f32 = 7.0;
const DURATION: f32 = 8.0;
const HEALTH: f32 = 220.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DeliveryZoneTransition {
    Created,
    Replaced,
    Expired,
    Destroyed,
}

#[derive(Clone, Debug)]
pub struct DeliveryZone {
    pub owner: HeroInstanceId,
    pub team: Team,
    pub center: Vec3,
    pub radius: f32,
    pub health: f32,
    pub remaining: f32,
    gust_available: bool,
}

impl DeliveryZone {
    fn new(owner: HeroInstanceId, team: Team, center: Vec3) -> Self {
        Self {
            owner,
            team,
            center,
            radius: RADIUS,
            health: HEALTH,
            remaining: DURATION,
            gust_available: true,
        }
    }

    pub fn contains(&self, point: Vec3) -> bool {
        self.health > 0.0
            && self.remaining > 0.0
            && point.is_finite()
            && (point.y - self.center.y).abs() <= 3.0
            && point.with_y(0.0).distance_squared(self.center.with_y(0.0))
                <= self.radius * self.radius
    }

    pub fn gust_available(&self) -> bool {
        self.gust_available
    }

    /// Consume the one gust while the banner is alive.
    pub(crate) fn take_gust(&mut self) -> bool {
        if self.health <= 0.0 || self.remaining <= 0.0 || !self.gust_available {
            return false;
        }
        self.gust_available = false;
        true
    }

    /// Only the opposing team can damage the banner.
    pub(crate) fn damage(&mut self, attacker: Team, amount: f32) -> bool {
        if attacker == self.team
            || !amount.is_finite()
            || amount <= 0.0
            || self.health <= 0.0
            || self.remaining <= 0.0
        {
            return false;
        }
        self.health = (self.health - amount).max(0.0);
        true
    }
}

impl MatchState {
    pub fn delivery_zones(&self) -> &[DeliveryZone] {
        &self.delivery_zones
    }

    pub(crate) fn plant_delivery_zone(&mut self, owner: HeroInstanceId, point: Vec3) -> bool {
        let Some(hero) = self.hero_instance(owner).filter(|hero| hero.is_alive()) else {
            return false;
        };
        let team = hero.team;
        let Some(center) = point
            .is_finite()
            .then(|| self.map.ground_point(point, self.anchor.is_open()))
            .flatten()
        else {
            return false;
        };
        let previous = self.delivery_zones.len();
        self.delivery_zones.retain(|zone| zone.owner != owner);
        if self.delivery_zones.len() != previous {
            self.events
                .push(SimEvent::DeliveryZone(DeliveryZoneTransition::Replaced));
        }
        self.delivery_zones
            .push(DeliveryZone::new(owner, team, center));
        self.events
            .push(SimEvent::DeliveryZone(DeliveryZoneTransition::Created));
        true
    }

    pub(crate) fn advance_delivery_zones(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let events = &mut self.events;
        self.delivery_zones.retain_mut(|zone| {
            zone.remaining = (zone.remaining - dt).max(0.0);
            let alive = zone.remaining > 0.0 && zone.health > 0.0;
            if !alive {
                events.push(SimEvent::DeliveryZone(if zone.health <= 0.0 {
                    DeliveryZoneTransition::Destroyed
                } else {
                    DeliveryZoneTransition::Expired
                }));
            }
            alive
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HeroId;

    #[test]
    fn banner_rejects_friendly_damage_and_allows_one_gust() {
        let mut zone = DeliveryZone::new(HeroInstanceId(0), Team::Tide, Vec3::ZERO);
        assert!(!zone.damage(Team::Tide, 100.0));
        assert!(!zone.damage(Team::Gale, f32::NAN));
        assert!(zone.damage(Team::Gale, 20.0));
        assert_eq!(zone.health, HEALTH - 20.0);
        assert!(zone.contains(Vec3::new(3.0, 0.0, 4.0)));
        assert!(!zone.contains(Vec3::new(0.0, 4.0, 0.0)));
        assert!(zone.take_gust());
        assert!(!zone.take_gust());
    }

    #[test]
    fn banners_expire_and_replacing_one_preserves_other_owners() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        let a = game.hero.instance;
        let b = game.enemy.instance;
        assert!(game.plant_delivery_zone(a, game.hero.position));
        assert!(game.plant_delivery_zone(b, game.enemy.position));
        assert!(game.plant_delivery_zone(a, game.hero.position));
        assert_eq!(game.delivery_zones().len(), 2);
        assert!(
            game.events
                .contains(&SimEvent::DeliveryZone(DeliveryZoneTransition::Replaced))
        );
        game.advance_delivery_zones(DURATION - 0.1);
        assert_eq!(game.delivery_zones().len(), 2);
        game.advance_delivery_zones(0.2);
        assert!(game.delivery_zones().is_empty());
        assert_eq!(
            game.events
                .iter()
                .filter(|event| **event == SimEvent::DeliveryZone(DeliveryZoneTransition::Expired))
                .count(),
            2
        );
    }
}
