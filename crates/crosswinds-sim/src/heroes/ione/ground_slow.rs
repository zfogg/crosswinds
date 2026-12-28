//! Ione's secondary skill: Ground Slow.

use glam::Vec3;

use crate::{
    AbilityId, AbilityMeta, AbilityReach, Combatant, MatchState, PlacedZone, SimEvent, SkillShape,
    ZoneKind,
};

pub const META: AbilityMeta = AbilityMeta {
    id: AbilityId::IoneGroundSlow,
    telemetry_name: "ione_slow",
    metric_name: "ione_ground_slow",
    metric_index: 9,
    uses_ground_target: true,
    reach: AbilityReach::fixed(SkillShape::SlowZone, "16.5 m"),
    tooltip: "Call down a slick squall at 16.5m range, dragging at enemy footing while accelerating your bolts.",
    sound_cue: 9,
};

impl MatchState {
    pub(crate) fn cast_ione_ground_slow(&mut self, center: Vec3, power: f32, killer: Combatant) {
        self.zones
            .push(PlacedZone::new(ZoneKind::GroundSlow, center, power, killer));
        self.events.push(SimEvent::ZoneCreated);
    }
}
