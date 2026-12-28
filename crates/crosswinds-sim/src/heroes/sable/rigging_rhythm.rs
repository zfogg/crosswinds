//! Sable's passive: Rigging Rhythm (Twin Rig + Tailwind haste).

use crate::{
    HeroId, HeroInstanceId, MatchState, PassiveMeta, PassiveTriggerKind, SimEvent, StatusEffect,
};

pub const PASSIVE: PassiveMeta = PassiveMeta {
    name: "Rigging Rhythm",
    description: "Every cast tunes the bowstring: next basic fires a 45% twin bolt within 3s. Hitting slowed foes grants 20% Tailwind haste for 0.8s.",
    icon_slug: "sable-passive",
};

#[derive(Clone, Copy, Debug, Default)]
pub struct SablePassiveState {
    pub twin_shot_until: f32,
}

impl MatchState {
    pub(crate) fn arm_sable_twin_shot(&mut self, sable_id: HeroInstanceId) {
        let now = self.time;
        let Some(hero) = self.hero_instance_mut(sable_id) else {
            return;
        };
        if hero.definition.id != HeroId::Sable {
            return;
        }
        let pos = hero.position;
        if let Some(state) = hero.sable_state_mut() {
            state.twin_shot_until = now + 3.0;
        }
        self.events.push(SimEvent::PassiveTriggered {
            owner: sable_id,
            kind: PassiveTriggerKind::SableTwinRigArmed,
            position: pos,
        });
    }

    pub(crate) fn on_sable_slowed_target_hit(&mut self, sable_id: HeroInstanceId) {
        let Some(hero) = self.hero_instance_mut(sable_id) else {
            return;
        };
        if hero.definition.id != HeroId::Sable {
            return;
        }
        let pos = hero.position;
        hero.statuses.push(StatusEffect::Haste {
            multiplier: 1.20,
            remaining: 0.8,
        });
        self.events.push(SimEvent::PassiveTriggered {
            owner: sable_id,
            kind: PassiveTriggerKind::SableTailwind,
            position: pos,
        });
    }
}
