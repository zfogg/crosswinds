//! Brann's passive: Deadweight Momentum (Ballast stacks -> Anchor Slam).

use crate::{
    AbilityId, CombatBody, HeroId, HeroInstanceId, MatchState, PassiveMeta, PassiveTriggerKind,
    SimEvent, Slowable, StackingPassive, passives::StackCounter,
};

pub const PASSIVE: PassiveMeta = PassiveMeta {
    name: "Deadweight Momentum",
    description: "Iron weighs the tide: 3 hits arm Anchor Slam (+20 dmg, 35% slow 1s, -1s Guard CD). Steadfast halves knockback while shielded.",
    icon_slug: "brann-passive",
};

#[derive(Clone, Copy, Debug, Default)]
pub struct BrannPassiveState {
    pub ballast: StackCounter<3>,
}

impl MatchState {
    pub fn brann_ballast_stacks(&self, id: HeroInstanceId) -> u8 {
        self.hero_instance(id)
            .and_then(|hero| hero.brann_state())
            .map_or(0, |state| state.ballast.stacks())
    }

    pub(crate) fn on_brann_hero_hit(
        &mut self,
        brann_id: HeroInstanceId,
        target_id: HeroInstanceId,
        is_basic_attack: bool,
    ) {
        let now = self.time;
        let Some(brann) = self.hero_instance(brann_id) else {
            return;
        };
        if brann.definition.id != HeroId::Brann {
            return;
        }
        let killer = brann.combatant();
        let origin = brann.position;

        if is_basic_attack {
            let consumed = self
                .hero_instance_mut(brann_id)
                .and_then(|hero| hero.brann_state_mut())
                .is_some_and(|state| state.ballast.consume_if_ready(now));
            if consumed {
                let mut events = std::mem::take(&mut self.events);
                let target_pos = if let Some(target) = self.hero_instance_mut(target_id) {
                    target.receive_hit(killer, 20.0, &mut events);
                    target.apply_slow(0.65, 1.0);
                    target.position
                } else {
                    origin
                };
                self.events = events;
                if let Some(hero) = self.hero_instance_mut(brann_id)
                    && let Some(idx) = hero.ability_index(AbilityId::BrannGuardStance)
                {
                    hero.ability_states[idx].cooldown =
                        (hero.ability_states[idx].cooldown - 1.0).max(0.0);
                }
                self.events.push(SimEvent::PassiveTriggered {
                    owner: brann_id,
                    kind: PassiveTriggerKind::BrannAnchorSlam,
                    position: target_pos,
                });
                return;
            }
        }

        let next = self
            .hero_instance_mut(brann_id)
            .and_then(|hero| hero.brann_state_mut())
            .map_or(0, |state| state.ballast.add_stack(1, now, 4.0));
        if next >= 3 {
            self.events.push(SimEvent::PassiveTriggered {
                owner: brann_id,
                kind: PassiveTriggerKind::BrannBallastReady,
                position: origin,
            });
        }
    }
}
