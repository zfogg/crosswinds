use glam::Vec3;

use crate::{CombatBody, HeroState, StatusEffect};

const MANA_PER_SECOND: f32 = 8.0;
const CORE_HEAL_RADIUS: f32 = 2.0;
const CORE_HEAL_PER_SECOND: f32 = 46.0;

impl HeroState {
    pub(crate) fn tick_vitals(&mut self, dt: f32, home: Vec3) {
        self.attack_cooldown = (self.attack_cooldown - dt).max(0.0);
        for state in &mut self.ability_states {
            state.cooldown = (state.cooldown - dt).max(0.0);
        }
        self.statuses.retain_mut(|status| match status {
            StatusEffect::Slowed { remaining, .. } | StatusEffect::Shield { remaining, .. } => {
                *remaining -= dt;
                *remaining > 0.0
            }
        });
        if !self.is_alive() {
            return;
        }
        self.mana = (self.mana + MANA_PER_SECOND * dt).min(self.definition.mana);
        if self.position.distance_squared(home) < CORE_HEAL_RADIUS * CORE_HEAL_RADIUS {
            self.health = (self.health + CORE_HEAL_PER_SECOND * dt).min(self.definition.health);
        }
    }
}
