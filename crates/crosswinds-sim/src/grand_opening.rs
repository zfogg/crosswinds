//! Server-authoritative lifecycle of Pip's delivery banner.

use glam::Vec3;
use serde::{Deserialize, Serialize};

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

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DeliveryZoneFrame {
    pub owner: u8,
    pub team: Team,
    pub center: [f32; 3],
    pub health: f32,
    pub remaining: f32,
    pub gust_available: bool,
}

impl From<&DeliveryZone> for DeliveryZoneFrame {
    fn from(zone: &DeliveryZone) -> Self {
        Self {
            owner: zone.owner.0,
            team: zone.team,
            center: zone.center.to_array(),
            health: zone.health,
            remaining: zone.remaining,
            gust_available: zone.gust_available,
        }
    }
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

    pub fn can_scout_delivery_zone(&self, team: Team, zone: &DeliveryZone) -> bool {
        self.can_scout_point(team, zone.center + Vec3::Y, None)
    }

    /// Validate the entire snapshot before replacing any visible zone state.
    pub fn set_replica_delivery_zones(&mut self, frames: &[DeliveryZoneFrame]) -> bool {
        if frames.len() > crate::CAMPAIGN_TEAM_SIZE * 2 {
            return false;
        }
        let mut owners = std::collections::HashSet::new();
        let mut zones = Vec::with_capacity(frames.len());
        for frame in frames {
            let owner = HeroInstanceId(frame.owner);
            let center = Vec3::from_array(frame.center);
            if !owners.insert(owner)
                || owner.team_role().is_none_or(|(team, _)| team != frame.team)
                || !center.is_finite()
                || !(0.0..=HEALTH).contains(&frame.health)
                || frame.health == 0.0
                || !(0.0..=DURATION).contains(&frame.remaining)
                || frame.remaining == 0.0
            {
                return false;
            }
            zones.push(DeliveryZone {
                owner,
                team: frame.team,
                center,
                radius: RADIUS,
                health: frame.health,
                remaining: frame.remaining,
                gust_available: frame.gust_available,
            });
        }
        self.delivery_zones = zones;
        true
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
    use crate::{AbilityId, HeroId, MatchCommand};

    #[test]
    fn cast_plants_after_windup_at_latest_aim_and_refreshes_screen() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.campaign_bots.clear();
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.hero.definition.abilities[0].id = AbilityId::PipFoldaway;
        game.hero.ability_states[0].cooldown = 9.0;
        let ultimate = &mut game.hero.definition.abilities[3];
        ultimate.id = AbilityId::PipGrandOpening;
        ultimate.windup = 0.5;
        ultimate.mana = 50.0;
        game.hero.ability_states[3].rank = 1;
        let mana = game.hero.mana;
        assert!(game.apply_command(MatchCommand::AimAt {
            point: [0.0, 0.0, 5.0]
        }));
        assert!(game.cast(AbilityId::PipGrandOpening));
        let id = game.hero.instance;
        game.advance_cast_for(id, 0.25);
        assert!(game.delivery_zones().is_empty());
        assert!(game.apply_command(MatchCommand::AimAt {
            point: [2.0, 0.0, 5.0]
        }));
        game.time = 0.51;
        game.advance_cast_for(id, 0.26);
        assert_eq!(game.delivery_zones().len(), 1);
        assert!((game.delivery_zones()[0].center.x - 2.0).abs() < 0.01);
        assert_eq!(game.hero.ability_states[0].cooldown, 0.0);
        assert_eq!(game.hero.mana, mana - 50.0);
    }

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
    fn replica_rejects_invalid_and_duplicate_frames_without_partial_replacement() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        let frame = DeliveryZoneFrame {
            owner: game.hero.instance.0,
            team: game.hero.team,
            center: [1.0, 0.0, 2.0],
            health: 100.0,
            remaining: 4.0,
            gust_available: true,
        };
        assert!(game.set_replica_delivery_zones(std::slice::from_ref(&frame)));
        let mut bad = frame.clone();
        bad.center[0] = f32::NAN;
        assert!(!game.set_replica_delivery_zones(&[bad]));
        assert!(!game.set_replica_delivery_zones(&[frame.clone(), frame]));
        assert_eq!(game.delivery_zones()[0].center, Vec3::new(1.0, 0.0, 2.0));
        assert!(game.set_replica_delivery_zones(&[]));
        assert!(game.delivery_zones().is_empty());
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
