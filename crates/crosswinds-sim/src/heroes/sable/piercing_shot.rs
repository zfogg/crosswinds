//! Sable's primary skill: Piercing Shot.

use glam::Vec3;

use crate::{
    AbilityId, AbilityMeta, AbilityReach, HeroInstanceId, MatchState, SkillShape,
    physics::projectiles::{Bolt, BoltEffect},
};

pub const META: AbilityMeta = AbilityMeta {
    id: AbilityId::SablePiercingShot,
    telemetry_name: "sable_shot",
    metric_name: "sable_piercing_shot",
    metric_index: 4,
    uses_ground_target: false,
    reach: AbilityReach::AttackRange(SkillShape::LineShot),
    tooltip: "Loose a high-tension bolt that punches straight through every enemy lined in its path.",
    sound_cue: 4,
};

impl MatchState {
    pub(crate) fn cast_sable_piercing_shot(
        &mut self,
        id: HeroInstanceId,
        origin: Vec3,
        point: Option<Vec3>,
        direction: Vec3,
        power: f32,
    ) {
        let direction = Bolt::direction_to(origin, point, direction);
        let mut bolt = Bolt::basic(self.hero_instance(id).expect("active caster"), direction);
        bolt.damage *= 1.65 * power;
        bolt.ability = Some(AbilityId::SablePiercingShot);
        bolt.speed = 38.0;
        bolt.effect = BoltEffect::Pierce {
            hit_heroes: Vec::new(),
            hit_minions: Vec::new(),
        };
        self.bolts.push(bolt);
    }
}
