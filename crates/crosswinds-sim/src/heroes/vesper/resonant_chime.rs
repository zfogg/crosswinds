//! Vesper Passive — Resonant Chime.
//!
//! Casting any ability tolls a resonant 6.5m chime aura granting Vesper and nearby allies
//! movement speed and cooldown haste while building Chime stacks (up to 3). Each stack also
//! contributes personal haste and speed via [`StatContributor`]; on the 3rd stack the chimes
//! crescendo into an immediate resonant heal for Vesper and nearby allies.

use crate::{
    CombatBody, HeroId, HeroInstanceId, MatchState, PassiveMeta, PassiveTriggerKind, SimEvent,
    StackingPassive, StatContributor, StatModifiers, heroes::vesper::VesperTransition,
    passives::StackCounter,
};

pub const RESONANT_CHIME_RADIUS: f32 = 6.5;
pub const RESONANT_CHIME_DURATION: f32 = 2.5;
pub const RESONANT_CHIME_STACK_DURATION: f32 = 6.0;
pub const RESONANT_CHIME_HEAL: f32 = 30.0;
pub const RESONANT_CHIME_MOD_TAG: &str = "vesper_resonant_chime";

pub static VESPER_PASSIVE: PassiveMeta = PassiveMeta {
    name: "Resonant Chime",
    description: "Every cast tolls a 6.5m chime aura (+12% speed, +12 haste 2.5s) and builds stacks; 3 stacks pulse a resonant ally heal.",
    icon_slug: "vesper-passive",
};

/// Aura stat modifiers granted to Vesper and nearby allies on each Resonant Chime toll.
#[derive(Clone, Copy, Debug, Default)]
pub struct ResonantChimeAura;

impl StatContributor for ResonantChimeAura {
    fn contribute_stats(&self, out: &mut StatModifiers) {
        out.move_speed_mult += 0.12;
        out.cooldown_haste += 12.0;
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct VesperState {
    pub chimes: StackCounter<3>,
}

impl VesperState {
    pub fn tick_decay(&mut self, now: f32) {
        self.chimes.tick_decay(now);
    }

    pub fn is_ready(&self) -> bool {
        self.chimes.stacks() >= 2
    }

    pub fn is_ready_at(&self, now: f32) -> bool {
        self.chimes.stacks() >= 2
            && (self.chimes.expires_at() == 0.0 || now < self.chimes.expires_at())
    }
}

impl StatContributor for VesperState {
    fn contribute_stats(&self, out: &mut StatModifiers) {
        let stacks = f32::from(self.chimes.stacks());
        if stacks > 0.0 {
            out.cooldown_haste += 5.0 * stacks;
            out.move_speed_mult += 0.04 * stacks;
        }
    }
}

impl MatchState {
    pub fn vesper_chime_stacks(&self, id: HeroInstanceId) -> u8 {
        self.hero_instance(id)
            .and_then(|hero| hero.vesper_state())
            .map_or(0, |state| state.chimes.stacks())
    }

    pub(crate) fn on_vesper_ability_cast(&mut self, vesper_id: HeroInstanceId) {
        let now = self.time;
        let Some((origin, team)) = self.hero_instance(vesper_id).and_then(|hero| {
            (hero.definition.id == HeroId::Vesper && hero.is_alive())
                .then_some((hero.position, hero.team))
        }) else {
            return;
        };

        let crescendo = self
            .hero_instance_mut(vesper_id)
            .and_then(|hero| hero.vesper_state_mut())
            .is_some_and(|state| {
                state
                    .chimes
                    .add_stack(1, now, RESONANT_CHIME_STACK_DURATION);
                state.chimes.consume_if_ready(now)
            });

        let mut aura_mods = StatModifiers::default();
        ResonantChimeAura.contribute_stats(&mut aura_mods);
        let radius_sq = RESONANT_CHIME_RADIUS * RESONANT_CHIME_RADIUS;
        for ally in self.heroes_mut() {
            if ally.team != team || !ally.is_alive() {
                continue;
            }
            if (ally.position.y - origin.y).abs() <= 3.0
                && (ally.position - origin).with_y(0.0).length_squared() <= radius_sq
            {
                ally.add_stat_mod(RESONANT_CHIME_MOD_TAG, aura_mods, RESONANT_CHIME_DURATION);
                if crescendo {
                    ally.heal(RESONANT_CHIME_HEAL);
                }
            }
        }

        if crescendo {
            self.events
                .push(SimEvent::Vesper(VesperTransition::ChimeCrescendo));
        }
        self.events.push(SimEvent::PassiveTriggered {
            owner: vesper_id,
            kind: PassiveTriggerKind::VesperResonantChime,
            position: origin,
        });
    }
}
