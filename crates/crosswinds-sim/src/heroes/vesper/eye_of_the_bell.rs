//! Vesper Ultimate — Eye of the Bell (`SkillShape::BuffDebuffZone`).
//!
//! Plants a destructible bell sanctuary (`DeployedZone<SanctuaryBehavior>`, implementing
//! [`crate::GroundArea`] and [`crate::Damageable`]) that simultaneously buffs allies and
//! debuffs enemies via [`StatContributor`], pulses healing/damage every second, and tolls an
//! initial silence on enemies caught inside.

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::{
    AbilityId, AbilityMeta, AbilityReach, CcKind, CcOutcome, CombatBody, Combatant, Damageable,
    DeployedZone, HeroId, HeroInstanceId, MatchState, SimEvent, SkillId, SkillShape,
    StatContributor, StatModifiers, Team, ZoneBehavior, heroes::vesper::VesperTransition,
};

pub const SANCTUARY_RADIUS: f32 = 5.5;
pub const SANCTUARY_RANGE: f32 = 16.0;
pub const SANCTUARY_BELL_RADIUS: f32 = 0.45;
pub const SANCTUARY_DURATION: f32 = 6.0;
pub const SANCTUARY_HEALTH: f32 = 240.0;
pub const SANCTUARY_PULSE_INTERVAL: f32 = 1.0;
pub const SANCTUARY_ALLY_HEAL: f32 = 18.0;
pub const SANCTUARY_ENEMY_DAMAGE: f32 = 20.0;
pub const SANCTUARY_SILENCE_SECONDS: f32 = 0.8;
const SANCTUARY_ALLY_MOD_TAG: &str = "vesper_sanctuary_ally";
const SANCTUARY_ENEMY_MOD_TAG: &str = "vesper_sanctuary_enemy";
const SANCTUARY_AURA_REFRESH_SECONDS: f32 = 0.25;

pub const EYE_OF_THE_BELL_META: AbilityMeta = AbilityMeta {
    id: AbilityId::VesperEyeOfTheBell,
    telemetry_name: "vesper_bell",
    metric_name: "vesper_eye_of_the_bell",
    metric_index: 23,
    uses_ground_target: true,
    reach: AbilityReach::fixed(SkillShape::BuffDebuffZone, "16 m"),
    tooltip: "Plant a brass sanctuary within 16m: allies gain armor, haste, and healing while foes suffer silence, shred, and anti-heal.",
    sound_cue: 23,
};

/// Allied stat aura granted inside Vesper's Eye of the Bell sanctuary.
#[derive(Clone, Copy, Debug, Default)]
pub struct SanctuaryAllyAura;

impl StatContributor for SanctuaryAllyAura {
    fn contribute_stats(&self, out: &mut StatModifiers) {
        out.armor += 25.0;
        out.cooldown_haste += 20.0;
        out.move_speed_mult += 0.15;
    }
}

/// Hostile stat debuff applied to enemies inside Vesper's Eye of the Bell sanctuary.
#[derive(Clone, Copy, Debug, Default)]
pub struct SanctuaryEnemyAura;

impl StatContributor for SanctuaryEnemyAura {
    fn contribute_stats(&self, out: &mut StatModifiers) {
        out.armor -= 15.0;
        out.healing_received_mult -= 0.35;
        out.move_speed_mult -= 0.20;
    }
}

#[derive(Debug, Clone)]
pub struct SanctuaryBehavior {
    pub(crate) power: f32,
    pub(crate) until_pulse: f32,
}

impl ZoneBehavior for SanctuaryBehavior {
    fn prop_radius(&self) -> f32 {
        SANCTUARY_BELL_RADIUS
    }

    fn prop_height(&self) -> f32 {
        2.2
    }

    fn destroyed_event(&self) -> SimEvent {
        SimEvent::Vesper(VesperTransition::SanctuaryDestroyed)
    }

    fn skill_source(&self) -> Option<SkillId> {
        Some(SkillId::VesperEyeOfTheBell)
    }
}

pub type SanctuaryZone = DeployedZone<SanctuaryBehavior>;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct SanctuaryZoneFrame {
    pub owner: u8,
    pub team: Team,
    pub center: [f32; 3],
    pub radius: f32,
    pub health: f32,
    pub max_health: f32,
    pub remaining: f32,
}

impl SanctuaryZone {
    pub fn frame(&self) -> SanctuaryZoneFrame {
        SanctuaryZoneFrame {
            owner: self.owner.0,
            team: self.team,
            center: self.center.to_array(),
            radius: self.radius,
            health: self.health,
            max_health: self.max_health,
            remaining: self.remaining,
        }
    }

    pub fn from_frame(frame: SanctuaryZoneFrame) -> Self {
        DeployedZone {
            id: 0,
            owner: HeroInstanceId(frame.owner),
            team: frame.team,
            center: Vec3::from_array(frame.center),
            radius: frame.radius,
            health: frame.health,
            max_health: frame.max_health,
            remaining: frame.remaining,
            behavior: SanctuaryBehavior {
                power: 1.0,
                until_pulse: SANCTUARY_PULSE_INTERVAL,
            },
        }
    }

    pub fn ally_stat_contributor(&self) -> SanctuaryAllyAura {
        SanctuaryAllyAura
    }

    pub fn enemy_stat_contributor(&self) -> SanctuaryEnemyAura {
        SanctuaryEnemyAura
    }
}

impl MatchState {
    pub fn sanctuary_zones(&self) -> &[SanctuaryZone] {
        &self.sanctuary_zones
    }

    pub fn can_scout_sanctuary_zone(&self, team: Team, zone: &SanctuaryZone) -> bool {
        self.can_scout_ground_area(team, zone)
    }

    /// Validate the entire snapshot before replacing any visible sanctuary zone state.
    pub fn set_replica_sanctuary_zones(&mut self, frames: &[SanctuaryZoneFrame]) -> bool {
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
                || !frame.radius.is_finite()
                || frame.radius <= 0.0
                || frame.radius > SANCTUARY_RADIUS * 1.5
                || !frame.max_health.is_finite()
                || frame.max_health <= 0.0
                || frame.max_health > SANCTUARY_HEALTH * 4.0
                || !frame.health.is_finite()
                || frame.health <= 0.0
                || frame.health > frame.max_health
                || !frame.remaining.is_finite()
                || frame.remaining <= 0.0
                || frame.remaining > SANCTUARY_DURATION
            {
                return false;
            }
            zones.push(SanctuaryZone::from_frame(*frame));
        }
        self.sanctuary_zones = zones;
        true
    }

    pub fn plant_sanctuary_zone(
        &mut self,
        owner: HeroInstanceId,
        center: Vec3,
        power: f32,
    ) -> bool {
        let Some((team, killer, ap_scale)) = self
            .hero_instance(owner)
            .filter(|hero| hero.is_alive())
            .map(|hero| {
                (
                    hero.team,
                    hero.combatant(),
                    hero.effective_stats().ability_power_scale,
                )
            })
        else {
            return false;
        };
        if !center.is_finite() {
            return false;
        }
        self.sanctuary_zones.retain(|zone| zone.owner != owner);
        let scaled_power = power * ap_scale;
        let mut zone = DeployedZone::new(
            owner,
            team,
            center,
            SANCTUARY_RADIUS,
            SANCTUARY_HEALTH,
            SANCTUARY_DURATION,
            SanctuaryBehavior {
                power: scaled_power,
                until_pulse: SANCTUARY_PULSE_INTERVAL,
            },
        );
        zone.id = self.alloc_effect_id();

        let mut ally_mods = StatModifiers::default();
        zone.ally_stat_contributor()
            .contribute_stats(&mut ally_mods);
        let mut enemy_mods = StatModifiers::default();
        zone.enemy_stat_contributor()
            .contribute_stats(&mut enemy_mods);

        // Initial bell toll: immediately apply aura modifiers and silence enemies inside.
        let mut events = std::mem::take(&mut self.events);
        for hero in self.heroes_mut() {
            if !hero.is_alive() || !zone.contains(hero.position) {
                continue;
            }
            if hero.team == team {
                hero.add_stat_mod(
                    SANCTUARY_ALLY_MOD_TAG,
                    ally_mods,
                    SANCTUARY_AURA_REFRESH_SECONDS,
                );
            } else {
                hero.add_stat_mod(
                    SANCTUARY_ENEMY_MOD_TAG,
                    enemy_mods,
                    SANCTUARY_AURA_REFRESH_SECONDS,
                );
                if matches!(
                    hero.apply_cc_with_events(
                        killer,
                        CcKind::Silence,
                        SANCTUARY_SILENCE_SECONDS,
                        &mut events,
                    ),
                    CcOutcome::Applied { .. }
                ) {
                    events.push(SimEvent::AbilityControl(AbilityId::VesperEyeOfTheBell));
                }
            }
        }
        self.events = events;
        self.sanctuary_zones.push(zone);
        self.events
            .push(SimEvent::Vesper(VesperTransition::SanctuaryPlanted));
        true
    }

    pub(crate) fn step_sanctuary_zones(&mut self, dt: f32) {
        let mut zones = std::mem::take(&mut self.sanctuary_zones);
        let mut ally_mods = StatModifiers::default();
        SanctuaryAllyAura.contribute_stats(&mut ally_mods);
        let mut enemy_mods = StatModifiers::default();
        SanctuaryEnemyAura.contribute_stats(&mut enemy_mods);

        zones.retain_mut(|zone| {
            zone.remaining = (zone.remaining - dt).max(0.0);
            if !zone.is_active() {
                return false;
            }
            zone.behavior.until_pulse -= dt;
            let mut pulses = 0;
            while zone.behavior.until_pulse <= 0.0 {
                zone.behavior.until_pulse += SANCTUARY_PULSE_INTERVAL;
                pulses += 1;
            }
            let killer = Combatant::Hero {
                id: zone.owner,
                team: zone.team,
                hero: HeroId::Vesper,
            };
            let heal = SANCTUARY_ALLY_HEAL * zone.behavior.power;
            let damage = SANCTUARY_ENEMY_DAMAGE * zone.behavior.power;

            let mut events = std::mem::take(&mut self.events);
            for hero in self.heroes_mut() {
                if !hero.is_alive() || !zone.contains(hero.position) {
                    continue;
                }
                if hero.team == zone.team {
                    hero.add_stat_mod(
                        SANCTUARY_ALLY_MOD_TAG,
                        ally_mods,
                        SANCTUARY_AURA_REFRESH_SECONDS,
                    );
                    for _ in 0..pulses {
                        hero.heal(heal);
                    }
                } else {
                    hero.add_stat_mod(
                        SANCTUARY_ENEMY_MOD_TAG,
                        enemy_mods,
                        SANCTUARY_AURA_REFRESH_SECONDS,
                    );
                    for _ in 0..pulses {
                        hero.receive_ability_hit(
                            killer,
                            damage,
                            AbilityId::VesperEyeOfTheBell,
                            &mut events,
                        );
                    }
                }
            }
            if pulses > 0 {
                for unit in &mut self.waves.units {
                    if !Damageable::can_be_damaged_by(unit, zone.team)
                        || !zone.contains(unit.position)
                    {
                        continue;
                    }
                    for _ in 0..pulses {
                        unit.receive_ability_hit(
                            killer,
                            damage,
                            AbilityId::VesperEyeOfTheBell,
                            &mut events,
                        );
                    }
                }
            }
            self.events = events;
            zone.is_active()
        });
        self.sanctuary_zones = zones;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_arena;

    #[test]
    fn set_replica_sanctuary_zones_validates_bounds_and_uniqueness() {
        let mut game = MatchState::on_map(HeroId::Vesper, test_arena());
        let valid = SanctuaryZoneFrame {
            owner: game.hero.instance.0,
            team: Team::Tide,
            center: [1.0, 0.0, 2.0],
            radius: SANCTUARY_RADIUS,
            health: SANCTUARY_HEALTH,
            max_health: SANCTUARY_HEALTH,
            remaining: SANCTUARY_DURATION,
        };
        assert!(game.set_replica_sanctuary_zones(&[valid]));
        assert_eq!(game.sanctuary_zones().len(), 1);

        let mut bad_nan = valid;
        bad_nan.center[0] = f32::NAN;
        assert!(!game.set_replica_sanctuary_zones(&[bad_nan]));

        let mut wrong_team = valid;
        wrong_team.team = Team::Gale;
        assert!(!game.set_replica_sanctuary_zones(&[wrong_team]));

        assert!(!game.set_replica_sanctuary_zones(&[valid, valid]));

        let mut bad_health = valid;
        bad_health.health = SANCTUARY_HEALTH + 1.0;
        assert!(!game.set_replica_sanctuary_zones(&[bad_health]));

        let mut bad_remaining = valid;
        bad_remaining.remaining = SANCTUARY_DURATION + 0.5;
        assert!(!game.set_replica_sanctuary_zones(&[bad_remaining]));

        let mut bad_radius = valid;
        bad_radius.radius = 0.0;
        assert!(!game.set_replica_sanctuary_zones(&[bad_radius]));

        assert_eq!(game.sanctuary_zones().len(), 1);
        assert!(game.set_replica_sanctuary_zones(&[]));
        assert!(game.sanctuary_zones().is_empty());
    }
}
