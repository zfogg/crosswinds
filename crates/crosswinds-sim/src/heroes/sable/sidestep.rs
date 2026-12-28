//! Sable's secondary skill: Sidestep.

use glam::Vec3;

use crate::{
    AbilityId, AbilityMeta, AbilityReach, HeroInstanceId, MatchState, SimEvent, SkillShape,
    physics::locomotion::BodyInteraction,
};

pub const META: AbilityMeta = AbilityMeta {
    id: AbilityId::SableSidestep,
    telemetry_name: "sable_step",
    metric_name: "sable_sidestep",
    metric_index: 5,
    uses_ground_target: false,
    reach: AbilityReach::fixed(SkillShape::Dash, "3 m"),
    tooltip: "Vault lightly off the leeward rail, dashing 3m to your right to slip incoming fire.",
    sound_cue: 5,
};

impl MatchState {
    pub(crate) fn cast_sable_sidestep(
        &mut self,
        id: HeroInstanceId,
        origin: Vec3,
        forward: Vec3,
        power: f32,
    ) {
        let direction = forward.cross(Vec3::Y);
        let start = origin;
        let end = self.hero_motion(
            self.hero_instance(id).expect("active caster"),
            direction * 3.0 * power,
            false,
            BodyInteraction::PassThrough,
        );
        self.hero_instance_mut(id).expect("active caster").position = end;
        self.events.push(SimEvent::Dash);
        self.events.push(SimEvent::AbilityDash {
            ability: AbilityId::SableSidestep,
            distance: start.distance(end),
        });
    }
}
