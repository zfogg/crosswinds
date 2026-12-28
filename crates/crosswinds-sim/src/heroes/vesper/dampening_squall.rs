//! Vesper Slot 2 — Dampening Squall (`SkillShape::DebuffZone`).
//!
//! Ground-targeted enemy debuff zone that silences foes on entry via [`crate::CrowdControllable`]
//! and suppresses enemy healing (`-40%`) and movement speed (`-18%`) via [`StatContributor`].

use crate::{AbilityId, AbilityMeta, AbilityReach, SkillShape, StatContributor, StatModifiers};

pub const DAMPENING_SQUALL_RADIUS: f32 = 3.4;
pub const DAMPENING_SQUALL_RANGE: f32 = 16.0;
pub const DAMPENING_SQUALL_DURATION: f32 = 4.0;
pub const DAMPENING_SQUALL_SILENCE_SECONDS: f32 = 1.1;
pub const DAMPENING_SQUALL_ANTI_HEAL: f32 = -0.40;
pub const DAMPENING_SQUALL_SLOW_MOD: f32 = -0.18;
pub const DAMPENING_SQUALL_MOD_TAG: &str = "vesper_dampening_squall";

pub const DAMPENING_SQUALL_META: AbilityMeta = AbilityMeta {
    id: AbilityId::VesperDampeningSquall,
    telemetry_name: "vesper_squall",
    metric_name: "vesper_dampening_squall",
    metric_index: 21,
    uses_ground_target: true,
    reach: AbilityReach::fixed(SkillShape::DebuffZone, "16 m"),
    tooltip: "Call a muted squall up to 16m away, silencing foes on entry while cutting their healing by 40% and slowing movement.",
    sound_cue: 21,
};

/// Stat debuff contributed to enemies standing inside Vesper's Dampening Squall.
#[derive(Clone, Copy, Debug, Default)]
pub struct DampeningSquallDebuff;

impl StatContributor for DampeningSquallDebuff {
    fn contribute_stats(&self, out: &mut StatModifiers) {
        out.healing_received_mult += DAMPENING_SQUALL_ANTI_HEAL;
        out.move_speed_mult += DAMPENING_SQUALL_SLOW_MOD;
    }
}
