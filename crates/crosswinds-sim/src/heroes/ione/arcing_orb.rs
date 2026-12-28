//! Ione's primary skill: Arcing Orb.

use glam::Vec3;

use crate::{
    AbilityId, AbilityMeta, AbilityReach, HeroInstanceId, MatchState, SkillShape,
    physics::projectiles::{Bolt, OrbArc},
};

pub const META: AbilityMeta = AbilityMeta {
    id: AbilityId::IoneArcingOrb,
    telemetry_name: "ione_orb",
    metric_name: "ione_arcing_orb",
    metric_index: 8,
    uses_ground_target: true,
    reach: AbilityReach::fixed(SkillShape::ArcShot, "16.5 m"),
    tooltip: "Arc a condensed thunderhead 16.5m to a target point, detonating in crackling lightning on impact.",
    sound_cue: 8,
};

impl MatchState {
    pub(crate) fn cast_ione_arcing_orb(
        &mut self,
        id: HeroInstanceId,
        origin: Vec3,
        center: Vec3,
        power: f32,
    ) {
        let arc = OrbArc::new(origin, center);
        let mut bolt = Bolt::arcing_orb(self.hero_instance(id).expect("active caster"), arc, power);
        bolt.ability = Some(AbilityId::IoneArcingOrb);
        self.bolts.push(bolt);
    }
}
