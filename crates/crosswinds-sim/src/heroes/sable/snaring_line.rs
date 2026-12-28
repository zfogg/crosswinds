//! Sable's tertiary skill: Snaring Line.

use glam::Vec3;

use crate::{
    AbilityId, AbilityMeta, AbilityReach, HeroInstanceId, MatchState, SkillShape,
    physics::projectiles::{Bolt, BoltEffect},
};

pub const META: AbilityMeta = AbilityMeta {
    id: AbilityId::SableSnaringLine,
    telemetry_name: "sable_snare",
    metric_name: "sable_snaring_line",
    metric_index: 6,
    uses_ground_target: false,
    reach: AbilityReach::AttackRange(SkillShape::LineShot),
    tooltip: "Thread a weighted line downrange, dealing damage and slowing the first enemy it binds.",
    sound_cue: 6,
};

impl MatchState {
    pub(crate) fn cast_sable_snaring_line(
        &mut self,
        id: HeroInstanceId,
        origin: Vec3,
        point: Option<Vec3>,
        direction: Vec3,
        power: f32,
    ) {
        let direction = Bolt::direction_to(origin, point, direction);
        let mut bolt = Bolt::basic(self.hero_instance(id).expect("active caster"), direction);
        bolt.damage *= 0.7 * power;
        bolt.ability = Some(AbilityId::SableSnaringLine);
        bolt.effect = BoltEffect::Snare(2.0 * power);
        self.bolts.push(bolt);
    }
}
