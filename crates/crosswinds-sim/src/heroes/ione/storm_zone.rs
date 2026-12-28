//! Ione's ultimate skill: Storm Zone.

use glam::Vec3;

use crate::{
    AbilityId, AbilityMeta, AbilityReach, Combatant, MatchState, PlacedZone, SimEvent, SkillShape,
    ZoneKind,
};

pub const META: AbilityMeta = AbilityMeta {
    id: AbilityId::IoneStormZone,
    telemetry_name: "ione_storm",
    metric_name: "ione_storm_zone",
    metric_index: 11,
    uses_ground_target: true,
    reach: AbilityReach::fixed(SkillShape::DamageZone, "16.5 m"),
    tooltip: "Anchor a raging tempest within 16.5m, shocking enemies over time and supercharging your attacks.",
    sound_cue: 11,
};

impl MatchState {
    pub(crate) fn cast_ione_storm_zone(&mut self, center: Vec3, power: f32, killer: Combatant) {
        self.zones
            .push(PlacedZone::new(ZoneKind::Storm, center, power, killer));
        self.events.push(SimEvent::ZoneCreated);
    }
}
