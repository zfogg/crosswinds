//! Ione's tertiary skill: Gale Shield.

use crate::{
    AbilityId, AbilityMeta, AbilityReach, HeroInstanceId, MatchState, SimEvent, SkillShape,
    StatusEffect,
};

pub const META: AbilityMeta = AbilityMeta {
    id: AbilityId::IoneShield,
    telemetry_name: "ione_shield",
    metric_name: "ione_shield",
    metric_index: 10,
    uses_ground_target: false,
    reach: AbilityReach::fixed(SkillShape::SelfShield, "shield"),
    tooltip: "Wrap yourself in a humming gale-ward, absorbing incoming damage behind crackling air.",
    sound_cue: 10,
};

impl MatchState {
    pub(crate) fn cast_ione_shield(&mut self, id: HeroInstanceId, power: f32) {
        let hero = self.hero_instance_mut(id).expect("active caster");
        let amount = hero.definition.health * 0.18 * power;
        hero.statuses.push(StatusEffect::Shield {
            amount,
            remaining: 2.5,
        });
        self.events.push(SimEvent::ShieldApplied);
        self.events.push(SimEvent::AbilityShield {
            ability: AbilityId::IoneShield,
            amount,
        });
    }
}
