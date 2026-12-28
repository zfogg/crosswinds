//! Sable's ultimate skill: Volley.

use glam::Vec3;

use crate::{
    AbilityId, AbilityMeta, AbilityReach, HeroInstanceId, MatchState, SkillShape,
    physics::projectiles::Bolt,
};

pub const META: AbilityMeta = AbilityMeta {
    id: AbilityId::SableVolley,
    telemetry_name: "sable_volley",
    metric_name: "sable_volley",
    metric_index: 7,
    uses_ground_target: false,
    reach: AbilityReach::AttackRange(SkillShape::FanArea),
    tooltip: "Fan five feathered bolts across the wind, raking a wide cone with rapid piercing fire.",
    sound_cue: 7,
};

impl MatchState {
    pub(crate) fn cast_sable_volley(
        &mut self,
        id: HeroInstanceId,
        origin: Vec3,
        point: Option<Vec3>,
        direction: Vec3,
        power: f32,
    ) {
        let direction = Bolt::direction_to(origin, point, direction);
        for angle in [-0.24_f32, -0.12, 0.0, 0.12, 0.24] {
            let direction = glam::Quat::from_rotation_y(angle) * direction;
            let mut bolt = Bolt::basic(self.hero_instance(id).expect("active caster"), direction);
            bolt.damage *= 0.85 * power;
            bolt.ability = Some(AbilityId::SableVolley);
            self.bolts.push(bolt);
        }
    }
}
