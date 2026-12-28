//! Pip's tertiary skill: Parcel Post.

use glam::Vec3;

use crate::{
    AbilityId, AbilityMeta, AbilityReach, HeroInstanceId, MatchState, SkillShape,
    physics::projectiles::{Bolt, BoltEffect},
};

pub const META: AbilityMeta = AbilityMeta {
    id: AbilityId::PipParcelPost,
    telemetry_name: "pip_parcel_post",
    metric_name: "pip_parcel_post",
    metric_index: 14,
    uses_ground_target: false,
    reach: AbilityReach::AttackRange(SkillShape::LineShot),
    tooltip: "Hurl a sealed parcel downrange to shield an ally, slow a foe, or shove heavy cover aside.",
    sound_cue: 13,
};

impl MatchState {
    pub(crate) fn cast_pip_parcel_post(
        &mut self,
        id: HeroInstanceId,
        origin: Vec3,
        point: Option<Vec3>,
        direction: Vec3,
        power: f32,
    ) {
        let direction = Bolt::direction_to(origin, point, direction);
        let mut bolt = Bolt::basic(self.hero_instance(id).expect("active caster"), direction);
        bolt.damage = 65.0 * power;
        bolt.ability = Some(AbilityId::PipParcelPost);
        bolt.speed = 26.0;
        bolt.effect = BoltEffect::Parcel(power);
        self.bolts.push(bolt);
    }
}
