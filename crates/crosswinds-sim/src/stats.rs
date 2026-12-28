//! Composable hero stat aggregation (`StatModifiers`, `StatContributor`, `EffectiveStats`).

use serde::{Deserialize, Serialize};

use crate::HeroDefinition;

/// Additive and multiplicative stat deltas contributed by any item, buff, zone, or passive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StatModifiers {
    pub flat_health: f32,
    pub flat_mana: f32,
    pub flat_mana_regen: f32,
    pub flat_attack_damage: f32,
    /// Additive bonus, e.g. `+0.15` => `1.15x` ability power scale.
    pub ability_power_mult: f32,
    /// LoL/Smite mitigation: `100 / (100 + armor)` for `armor >= 0`.
    pub armor: f32,
    /// LoL/Smite-2 style cooldown haste: `cd / (1 + haste / 100)`.
    pub cooldown_haste: f32,
    /// Additive movement speed bonus before slow/haste clamps.
    pub move_speed_mult: f32,
    /// Additive healing modifier, e.g. `-0.40` for 40% anti-heal.
    pub healing_received_mult: f32,
    /// Additive bonus interacting with `BodyPushable` / movable terrain.
    pub push_transfer_bonus: f32,
}

impl StatModifiers {
    /// Fold `other` into `self` additively.
    pub fn accumulate(&mut self, other: &Self) {
        self.flat_health += other.flat_health;
        self.flat_mana += other.flat_mana;
        self.flat_mana_regen += other.flat_mana_regen;
        self.flat_attack_damage += other.flat_attack_damage;
        self.ability_power_mult += other.ability_power_mult;
        self.armor += other.armor;
        self.cooldown_haste += other.cooldown_haste;
        self.move_speed_mult += other.move_speed_mult;
        self.healing_received_mult += other.healing_received_mult;
        self.push_transfer_bonus += other.push_transfer_bonus;
    }
}

/// Any gameplay source that modifies a hero's live stats (items, jungle buffs,
/// deployed zones, passives, or temporary debuffs).
pub trait StatContributor {
    fn contribute_stats(&self, out: &mut StatModifiers);
}

impl StatContributor for StatModifiers {
    fn contribute_stats(&self, out: &mut StatModifiers) {
        out.accumulate(self);
    }
}

/// Fully resolved combat statistics for a hero after folding all active [`StatContributor`]s.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EffectiveStats {
    pub max_health: f32,
    pub max_mana: f32,
    pub mana_regen: f32,
    pub attack_damage: f32,
    pub ability_power_scale: f32,
    pub armor: f32,
    pub cooldown_haste: f32,
    pub move_speed_scale: f32,
    pub healing_received_scale: f32,
    pub push_transfer: f32,
}

impl EffectiveStats {
    /// Resolve effective stats from a hero's base definition and accumulated modifiers.
    pub fn from_base(
        definition: &HeroDefinition,
        base_mana_regen: f32,
        base_push_transfer: f32,
        modifiers: StatModifiers,
    ) -> Self {
        Self {
            max_health: (definition.health + modifiers.flat_health).max(1.0),
            max_mana: (definition.mana + modifiers.flat_mana).max(0.0),
            mana_regen: (base_mana_regen + modifiers.flat_mana_regen).max(0.0),
            attack_damage: (definition.attack_damage + modifiers.flat_attack_damage).max(0.0),
            ability_power_scale: (1.0 + modifiers.ability_power_mult).max(0.1),
            armor: modifiers.armor,
            cooldown_haste: modifiers.cooldown_haste.max(0.0),
            move_speed_scale: (1.0 + modifiers.move_speed_mult).clamp(0.25, 2.5),
            healing_received_scale: (1.0 + modifiers.healing_received_mult).clamp(0.0, 2.5),
            push_transfer: (base_push_transfer + modifiers.push_transfer_bonus).clamp(0.0, 1.0),
        }
    }

    /// Apply LoL/Smite-style armor mitigation to raw incoming damage.
    ///
    /// Positive armor reduces damage by `100 / (100 + armor)`. Negative armor
    /// (armor shred, floored at `-50`) amplifies damage by `2 - 100 / (100 - armor)`.
    pub fn mitigate_damage(&self, raw: f32) -> f32 {
        let raw = raw.max(0.0);
        let armor = self.armor.max(-50.0);
        if armor >= 0.0 {
            raw * (100.0 / (100.0 + armor))
        } else {
            raw * (2.0 - 100.0 / (100.0 - armor))
        }
    }

    /// Scale a base cooldown using LoL/Smite-2 style cooldown haste: `cd / (1 + haste / 100)`.
    pub fn scaled_cooldown(&self, base_cd: f32) -> f32 {
        base_cd.max(0.0) / (1.0 + self.cooldown_haste.max(0.0) / 100.0)
    }

    /// Scale an incoming heal by `healing_received_scale` (e.g. anti-heal).
    pub fn scaled_heal(&self, raw_heal: f32) -> f32 {
        raw_heal.max(0.0) * self.healing_received_scale
    }

    /// Scale base ability damage or shield magnitude by `ability_power_scale`.
    pub fn scaled_ability_power(&self, base_power: f32) -> f32 {
        base_power.max(0.0) * self.ability_power_scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HeroId;

    fn brann_def() -> &'static HeroDefinition {
        HeroDefinition::catalog().get(HeroId::Brann).unwrap()
    }

    #[test]
    fn armor_mitigation_handles_positive_zero_negative_and_floor() {
        let base = EffectiveStats::from_base(brann_def(), 8.0, 0.32, StatModifiers::default());
        assert!((base.mitigate_damage(100.0) - 100.0).abs() < 0.001);

        let tank = EffectiveStats::from_base(
            brann_def(),
            8.0,
            0.32,
            StatModifiers {
                armor: 100.0,
                ..Default::default()
            },
        );
        assert!((tank.mitigate_damage(100.0) - 50.0).abs() < 0.001);

        let shredded = EffectiveStats::from_base(
            brann_def(),
            8.0,
            0.32,
            StatModifiers {
                armor: -25.0,
                ..Default::default()
            },
        );
        // 2 - 100 / 125 = 1.2
        assert!((shredded.mitigate_damage(100.0) - 120.0).abs() < 0.001);

        let over_shredded = EffectiveStats::from_base(
            brann_def(),
            8.0,
            0.32,
            StatModifiers {
                armor: -200.0,
                ..Default::default()
            },
        );
        // Clamped at -50 => 2 - 100 / 150 = 1.3333...
        let expected = 100.0 * (2.0 - 100.0 / 150.0);
        assert!((over_shredded.mitigate_damage(100.0) - expected).abs() < 0.001);
    }

    #[test]
    fn cooldown_haste_scales_asymptotically_and_ignores_negative_values() {
        let zero = EffectiveStats::from_base(brann_def(), 8.0, 0.32, StatModifiers::default());
        assert!((zero.scaled_cooldown(10.0) - 10.0).abs() < 0.001);

        let haste_25 = EffectiveStats::from_base(
            brann_def(),
            8.0,
            0.32,
            StatModifiers {
                cooldown_haste: 25.0,
                ..Default::default()
            },
        );
        assert!((haste_25.scaled_cooldown(10.0) - 8.0).abs() < 0.001);

        let haste_100 = EffectiveStats::from_base(
            brann_def(),
            8.0,
            0.32,
            StatModifiers {
                cooldown_haste: 100.0,
                ..Default::default()
            },
        );
        assert!((haste_100.scaled_cooldown(10.0) - 5.0).abs() < 0.001);

        let negative = EffectiveStats::from_base(
            brann_def(),
            8.0,
            0.32,
            StatModifiers {
                cooldown_haste: -50.0,
                ..Default::default()
            },
        );
        assert!((negative.scaled_cooldown(10.0) - 10.0).abs() < 0.001);
    }

    #[test]
    fn stat_modifiers_fold_deterministically_across_multiple_contributors() {
        struct ItemBuff(StatModifiers);
        impl StatContributor for ItemBuff {
            fn contribute_stats(&self, out: &mut StatModifiers) {
                out.accumulate(&self.0);
            }
        }

        let item = ItemBuff(StatModifiers {
            flat_health: 150.0,
            flat_attack_damage: 18.0,
            armor: 30.0,
            cooldown_haste: 15.0,
            move_speed_mult: 0.10,
            push_transfer_bonus: 0.10,
            ..Default::default()
        });
        let anti_heal = ItemBuff(StatModifiers {
            healing_received_mult: -0.40,
            armor: -10.0,
            ..Default::default()
        });

        let mut mods = StatModifiers::default();
        item.contribute_stats(&mut mods);
        anti_heal.contribute_stats(&mut mods);

        let effective = EffectiveStats::from_base(brann_def(), 8.0, 0.32, mods);
        assert!((effective.max_health - (brann_def().health + 150.0)).abs() < 0.001);
        assert!((effective.attack_damage - (brann_def().attack_damage + 18.0)).abs() < 0.001);
        assert!((effective.armor - 20.0).abs() < 0.001);
        assert!((effective.cooldown_haste - 15.0).abs() < 0.001);
        assert!((effective.move_speed_scale - 1.10).abs() < 0.001);
        assert!((effective.healing_received_scale - 0.60).abs() < 0.001);
        assert!((effective.scaled_heal(100.0) - 60.0).abs() < 0.001);
        assert!((effective.push_transfer - 0.42).abs() < 0.001);
    }
}
