//! Kestral's ultimate skill: Tempest Mooring (deployable capstan ring trap).

use glam::Vec3;
use serde::{Deserialize, Serialize};

use super::KestralTransition;
use crate::{
    AbilityId, AbilityMeta, AbilityReach, CombatBody, Combatant, DeployedZone, HeroId,
    HeroInstanceId, MatchState, SimEvent, SkillShape, Slowable, Team, ZoneBehavior,
};

pub const MOORING_RADIUS: f32 = 6.5;
pub const MOORING_CAPSTAN_RADIUS: f32 = 0.42;
const MOORING_DURATION: f32 = 7.5;
const MOORING_HEALTH: f32 = 220.0;
const MOORING_SNAP_DAMAGE: f32 = 50.0;
const MOORING_SNAP_COOLDOWN: f32 = 2.0;

pub const META: AbilityMeta = AbilityMeta {
    id: AbilityId::KestralTempestMooring,
    telemetry_name: "kestral_tempest_mooring",
    metric_name: "kestral_tempest_mooring",
    metric_index: 19,
    uses_ground_target: true,
    reach: AbilityReach::fixed(SkillShape::RingTrap, "16.5 m"),
    tooltip: "Plant a capstan ring within 16.5m; foes crossing its taut mooring lines snap them for burst damage.",
    sound_cue: 19,
};

#[derive(Debug, Clone)]
pub struct TempestMooringBehavior {
    snapped_until: Vec<(HeroInstanceId, f32)>,
}

impl ZoneBehavior for TempestMooringBehavior {
    fn prop_radius(&self) -> f32 {
        MOORING_CAPSTAN_RADIUS
    }

    fn prop_height(&self) -> f32 {
        2.0
    }

    fn destroyed_event(&self) -> SimEvent {
        SimEvent::Kestral(KestralTransition::MooringDestroyed)
    }

    fn skill_source(&self) -> Option<crate::SkillId> {
        Some(crate::SkillId::KestralTempestMooring)
    }
}

pub type TempestMooring = DeployedZone<TempestMooringBehavior>;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct TempestMooringFrame {
    pub owner: u8,
    pub team: Team,
    pub center: [f32; 3],
    pub radius: f32,
    pub health: f32,
    pub max_health: f32,
    pub remaining: f32,
}

impl TempestMooring {
    pub fn frame(&self) -> TempestMooringFrame {
        TempestMooringFrame {
            owner: self.owner.0,
            team: self.team,
            center: self.center.to_array(),
            radius: self.radius,
            health: self.health,
            max_health: self.max_health,
            remaining: self.remaining,
        }
    }

    pub fn from_frame(frame: TempestMooringFrame) -> Self {
        DeployedZone {
            id: 0,
            owner: HeroInstanceId(frame.owner),
            team: frame.team,
            center: Vec3::from_array(frame.center),
            radius: frame.radius,
            health: frame.health,
            max_health: frame.max_health,
            remaining: frame.remaining,
            behavior: TempestMooringBehavior {
                snapped_until: Vec::new(),
            },
        }
    }
}

impl MatchState {
    pub fn tempest_moorings(&self) -> &[TempestMooring] {
        &self.tempest_moorings
    }

    pub fn can_scout_tempest_mooring(&self, team: Team, zone: &TempestMooring) -> bool {
        self.can_scout_ground_area(team, zone)
    }

    /// Validate the entire snapshot before replacing any visible mooring state.
    pub fn set_replica_tempest_moorings(&mut self, frames: &[TempestMooringFrame]) -> bool {
        if frames.len() > crate::CAMPAIGN_TEAM_SIZE * 2 {
            return false;
        }
        let mut owners = std::collections::HashSet::new();
        let mut moorings = Vec::with_capacity(frames.len());
        for frame in frames {
            let owner = HeroInstanceId(frame.owner);
            let center = Vec3::from_array(frame.center);
            if !owners.insert(owner)
                || owner.team_role().is_none_or(|(team, _)| team != frame.team)
                || !center.is_finite()
                || !frame.radius.is_finite()
                || frame.radius <= 0.0
                || frame.radius > MOORING_RADIUS * 1.5
                || !frame.max_health.is_finite()
                || frame.max_health <= 0.0
                || frame.max_health > MOORING_HEALTH * 4.0
                || !frame.health.is_finite()
                || frame.health <= 0.0
                || frame.health > frame.max_health
                || !frame.remaining.is_finite()
                || frame.remaining <= 0.0
                || frame.remaining > MOORING_DURATION
            {
                return false;
            }
            moorings.push(TempestMooring::from_frame(*frame));
        }
        self.tempest_moorings = moorings;
        true
    }

    pub(crate) fn plant_tempest_mooring(
        &mut self,
        owner: HeroInstanceId,
        center: Vec3,
        power: f32,
    ) -> bool {
        let Some(hero) = self.hero_instance(owner).filter(|hero| hero.is_alive()) else {
            return false;
        };
        let team = hero.team;
        let max_health = MOORING_HEALTH * power;
        self.tempest_moorings.retain(|zone| zone.owner != owner);
        let mut zone = DeployedZone::new(
            owner,
            team,
            center,
            MOORING_RADIUS,
            max_health,
            MOORING_DURATION,
            TempestMooringBehavior {
                snapped_until: Vec::new(),
            },
        );
        zone.id = self.alloc_effect_id();
        self.tempest_moorings.push(zone);
        self.events
            .push(SimEvent::Kestral(KestralTransition::MooringPlanted));
        true
    }

    pub(super) fn step_tempest_moorings(&mut self, dt: f32) {
        let now = self.time;
        let mut moorings = std::mem::take(&mut self.tempest_moorings);
        moorings.retain_mut(|zone| {
            zone.remaining -= dt;
            if zone.health <= 0.0 {
                self.events
                    .push(SimEvent::Kestral(KestralTransition::MooringDestroyed));
                return false;
            }
            if zone.remaining <= 0.0 {
                return false;
            }
            zone.snapped_until.retain(|(_, until)| *until > now);
            let killer = Combatant::Hero {
                id: zone.owner,
                team: zone.team,
                hero: HeroId::Kestral,
            };
            let crossing: Vec<HeroInstanceId> = self
                .heroes()
                .filter(|hero| {
                    hero.team != zone.team
                        && hero.is_alive()
                        && !zone
                            .snapped_until
                            .iter()
                            .any(|(id, _)| *id == hero.instance)
                        && (hero.position - zone.center).with_y(0.0).length() >= zone.radius - 0.55
                        && (hero.position - zone.center).with_y(0.0).length() <= zone.radius + 0.75
                        && (hero.previous_position - zone.center).with_y(0.0).length()
                            <= zone.radius + 0.55
                })
                .map(|hero| hero.instance)
                .collect();
            for target_id in crossing {
                zone.snapped_until
                    .push((target_id, now + MOORING_SNAP_COOLDOWN));
                let mut events = std::mem::take(&mut self.events);
                if let Some(target) = self.hero_instance_mut(target_id) {
                    target.receive_ability_hit(
                        killer,
                        MOORING_SNAP_DAMAGE,
                        AbilityId::KestralTempestMooring,
                        &mut events,
                    );
                    target.apply_slow(0.50, 1.25);
                }
                self.events = events;
                self.events
                    .push(SimEvent::Kestral(KestralTransition::MooringLineSnapped));
            }
            true
        });
        self.tempest_moorings = moorings;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_arena;

    #[test]
    fn set_replica_tempest_moorings_validates_bounds_and_uniqueness() {
        let mut game = MatchState::on_map(HeroId::Kestral, test_arena());
        let valid = TempestMooringFrame {
            owner: 0,
            team: Team::Tide,
            center: [1.0, 0.0, 2.0],
            radius: MOORING_RADIUS,
            health: MOORING_HEALTH,
            max_health: MOORING_HEALTH,
            remaining: MOORING_DURATION,
        };
        assert!(game.set_replica_tempest_moorings(&[valid]));
        assert_eq!(game.tempest_moorings().len(), 1);

        // Reject NaN center, wrong team for owner slot, duplicate owners, out-of-bounds health/remaining/radius
        let mut bad_nan = valid;
        bad_nan.center[0] = f32::NAN;
        assert!(!game.set_replica_tempest_moorings(&[bad_nan]));

        let mut wrong_team = valid;
        wrong_team.team = Team::Gale;
        assert!(!game.set_replica_tempest_moorings(&[wrong_team]));

        assert!(!game.set_replica_tempest_moorings(&[valid, valid]));

        let mut bad_health = valid;
        bad_health.health = bad_health.max_health + 1.0;
        assert!(!game.set_replica_tempest_moorings(&[bad_health]));

        let mut bad_remaining = valid;
        bad_remaining.remaining = MOORING_DURATION + 1.0;
        assert!(!game.set_replica_tempest_moorings(&[bad_remaining]));

        let mut bad_radius = valid;
        bad_radius.radius = 0.0;
        assert!(!game.set_replica_tempest_moorings(&[bad_radius]));

        // Previous valid state was preserved across rejected snapshots
        assert_eq!(game.tempest_moorings().len(), 1);
        assert!(game.set_replica_tempest_moorings(&[]));
        assert!(game.tempest_moorings().is_empty());
    }
}
