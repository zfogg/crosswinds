//! Brann's secondary skill: Guard Stance.

use crate::{
    AbilityId, AbilityMeta, AbilityReach, HeroInstanceId, MatchState, SimEvent, SkillShape,
    StatusEffect,
};

pub const META: AbilityMeta = AbilityMeta {
    id: AbilityId::BrannGuardStance,
    telemetry_name: "brann_guard",
    metric_name: "brann_guard_stance",
    metric_index: 1,
    uses_ground_target: false,
    reach: AbilityReach::fixed(SkillShape::SelfShield, "shield"),
    tooltip: "Brace behind hull-plate resolve, raising a temporary shield that absorbs incoming strikes.",
    sound_cue: 1,
};

impl MatchState {
    pub(crate) fn cast_brann_guard_stance(&mut self, id: HeroInstanceId, power: f32) {
        let hero = self.hero_instance_mut(id).expect("active caster");
        let amount = hero.definition.health * 0.18 * power;
        hero.statuses.push(StatusEffect::Shield {
            amount,
            remaining: 2.5,
        });
        self.events.push(SimEvent::ShieldApplied);
        self.events.push(SimEvent::AbilityShield {
            ability: AbilityId::BrannGuardStance,
            amount,
        });
    }
}
