//! Vesper Slot 1 — Tolling Bolt (`SkillShape::LineShot`).
//!
//! Fires an aimed resonant bolt downrange:
//! - On enemy hero/minion hit: deals ability damage and applies `CcKind::Root` via
//!   [`crate::CrowdControllable`] (respecting diminishing returns and CC immunity).
//! - On allied hero hit: heals the ally via [`crate::HeroState::heal`] (respecting
//!   `EffectiveStats::healing_received_scale`) and grants brief chime haste.

use glam::Vec3;

use crate::{
    AbilityId, AbilityMeta, AbilityReach, HeroInstanceId, MatchState, SkillShape,
    physics::projectiles::{Bolt, BoltEffect},
};

pub const TOLLING_BOLT_DAMAGE: f32 = 48.0;
pub const TOLLING_BOLT_HEAL: f32 = 55.0;
pub const TOLLING_BOLT_ROOT_SECONDS: f32 = 0.95;
pub const TOLLING_BOLT_SPEED: f32 = 32.0;
pub const TOLLING_BOLT_ALLY_HASTE: f32 = 1.18;
pub const TOLLING_BOLT_ALLY_HASTE_SECONDS: f32 = 1.5;

pub const TOLLING_BOLT_META: AbilityMeta = AbilityMeta {
    id: AbilityId::VesperTollingBolt,
    telemetry_name: "vesper_bolt",
    metric_name: "vesper_tolling_bolt",
    metric_index: 20,
    uses_ground_target: false,
    reach: AbilityReach::AttackRange(SkillShape::LineShot),
    tooltip: "Fire a resonant bolt downrange: roots and damages the first enemy hit, or heals and hastens an allied hero.",
    sound_cue: 20,
};

impl MatchState {
    pub(crate) fn cast_tolling_bolt(
        &mut self,
        id: HeroInstanceId,
        origin: Vec3,
        aim_point: Option<Vec3>,
        direction: Vec3,
        power: f32,
        ap_scale: f32,
    ) {
        let direction = Bolt::direction_to(origin, aim_point, direction);
        let scaled = power * ap_scale;
        let mut bolt = Bolt::basic(self.hero_instance(id).expect("active caster"), direction);
        bolt.damage = TOLLING_BOLT_DAMAGE * scaled;
        bolt.ability = Some(AbilityId::VesperTollingBolt);
        bolt.speed = TOLLING_BOLT_SPEED;
        bolt.effect = BoltEffect::TollingBolt {
            heal: TOLLING_BOLT_HEAL * scaled,
            root_duration: TOLLING_BOLT_ROOT_SECONDS,
        };
        self.bolts.push(bolt);
    }
}
