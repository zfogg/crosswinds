//! Kestral's passive: Ambush Lash and three-beat melee cadence.

use glam::Vec3;

use super::{KestralTransition, cross_cut::CROSS_CUT_COOLDOWN_REFUND};
use crate::{
    AbilityId, CombatBody, Damageable, HeroId, HeroInstanceId, MatchState, PassiveMeta, SimEvent,
    Slowable, concealment_bushes, physics::locomotion::BodyInteraction,
};

const AMBUSH_LASH_BONUS_DAMAGE: f32 = 25.0;
const AMBUSH_LASH_LUNGE: f32 = 1.6;
const ELEVATION_DROP_THRESHOLD: f32 = 0.9;

pub const PASSIVE: PassiveMeta = PassiveMeta {
    name: "Ambush Lash",
    description: "Out of sight, first to strike: entering bush, dropping height, or vaulting primes your next melee hit (+25 dmg, 35% slow 1.25s).",
    icon_slug: "kestral-passive",
};

#[derive(Clone, Copy, Debug, Default)]
pub struct KestralState {
    pub ambush_lash_ready: bool,
    pub cadence_reset_at: f32,
    pub was_in_bush: bool,
    pub highest_y: f32,
}

impl MatchState {
    pub(super) fn update_kestral_passives(&mut self) {
        let now = self.time;
        let ids: Vec<HeroInstanceId> = self
            .heroes()
            .filter(|hero| hero.definition.id == HeroId::Kestral)
            .map(|hero| hero.instance)
            .collect();
        for id in ids {
            let Some(hero) = self.hero_instance(id) else {
                continue;
            };
            if !hero.is_alive() {
                if let Some(hero) = self.hero_instance_mut(id) {
                    let y = hero.position.y;
                    if let Some(kestral) = hero.kestral_state_mut() {
                        kestral.ambush_lash_ready = false;
                        kestral.was_in_bush = false;
                        kestral.highest_y = y;
                    }
                }
                continue;
            }
            let pos = hero.position;
            let in_bush = concealment_bushes(&self.map).any(|bush| bush.contains(pos));
            let mut primed = false;
            if let Some(hero) = self.hero_instance_mut(id)
                && let Some(kestral) = hero.kestral_state_mut()
            {
                if !kestral.was_in_bush && in_bush {
                    kestral.ambush_lash_ready = true;
                    primed = true;
                }
                kestral.was_in_bush = in_bush;
                if pos.y > kestral.highest_y {
                    kestral.highest_y = pos.y;
                } else if kestral.highest_y - pos.y >= ELEVATION_DROP_THRESHOLD {
                    kestral.ambush_lash_ready = true;
                    kestral.highest_y = pos.y;
                    primed = true;
                }
                if now >= kestral.cadence_reset_at && kestral.cadence_reset_at > 0.0 {
                    kestral.cadence_reset_at = 0.0;
                    hero.attack_serial = 0;
                }
            }
            if primed {
                self.events
                    .push(SimEvent::Kestral(KestralTransition::AmbushPrimed));
            }
        }
    }

    pub(crate) fn apply_kestral_melee_post_hit(
        &mut self,
        attacker_id: HeroInstanceId,
        target_hero: Option<HeroInstanceId>,
        direction: Vec3,
    ) {
        let Some(attacker) = self.hero_instance(attacker_id) else {
            return;
        };
        if attacker.definition.id != HeroId::Kestral {
            return;
        }
        let beat = attacker.attack_serial % 3;
        let ambush = attacker
            .kestral_state()
            .is_some_and(|kestral| kestral.ambush_lash_ready);
        let origin = attacker.position;
        let team = attacker.team;
        let killer = attacker.combatant();
        let in_mooring_center = self
            .tempest_moorings
            .iter()
            .find(|m| m.owner == attacker_id && m.is_active() && m.contains(origin))
            .map(|m| m.center);

        if ambush {
            let step = direction.with_y(0.0).normalize_or(attacker.facing) * AMBUSH_LASH_LUNGE;
            let next = self.hero_motion(attacker, step, false, BodyInteraction::Block);
            if let Some(hero_mut) = self.hero_instance_mut(attacker_id) {
                hero_mut.position = next;
            }
        }

        let now = self.time;
        if let Some(hero_mut) = self.hero_instance_mut(attacker_id) {
            if let Some(kestral) = hero_mut.kestral_state_mut() {
                kestral.ambush_lash_ready = false;
                kestral.cadence_reset_at = now + 4.0;
            }
            if in_mooring_center.is_some() {
                hero_mut.attack_cooldown *= 0.70;
            }
        }

        // Beat 1 (Backhand Sweep) cleaves nearby enemy minions/heroes in front.
        if beat == 1 {
            let cleave_damage = 35.0;
            let mut events = std::mem::take(&mut self.events);
            for unit in &mut self.waves.units {
                if Damageable::can_be_damaged_by(unit, team)
                    && (unit.position - origin).with_y(0.0).length() <= 3.3
                    && (unit.position - origin)
                        .with_y(0.0)
                        .normalize_or_zero()
                        .dot(direction)
                        >= 0.25
                {
                    unit.receive_hit(killer, cleave_damage, &mut events);
                }
            }
            self.events = events;
        }

        if let Some(target_id) = target_hero {
            // Refund 0.5s on Cross-Cut when hitting an enemy hero.
            if let Some(hero_mut) = self.hero_instance_mut(attacker_id)
                && let Some(idx) = hero_mut.ability_index(AbilityId::KestralCrossCut)
            {
                hero_mut.ability_states[idx].cooldown =
                    (hero_mut.ability_states[idx].cooldown - CROSS_CUT_COOLDOWN_REFUND).max(0.0);
            }

            let mut bonus = if beat == 2 { 15.0 } else { 0.0 };
            if ambush {
                bonus += AMBUSH_LASH_BONUS_DAMAGE;
            }
            let mut events = std::mem::take(&mut self.events);
            if let Some(target) = self.hero_instance_mut(target_id) {
                if bonus > 0.0 {
                    target.receive_hit(killer, bonus, &mut events);
                }
                if ambush {
                    target.apply_slow(0.65, 1.25);
                }
            }
            self.events = events;

            // Beat 2 (Riptide Finisher) inside Tempest Mooring tethers the enemy back toward center.
            if beat == 2
                && let Some(center) = in_mooring_center
            {
                let mut events = std::mem::take(&mut self.events);
                if let Some(target) = self.hero_instance_mut(target_id) {
                    target.receive_ability_hit(
                        killer,
                        30.0,
                        AbilityId::KestralTempestMooring,
                        &mut events,
                    );
                }
                self.events = events;
                self.pull_hero(target_id, center, 1.8);
                self.events
                    .push(SimEvent::Kestral(KestralTransition::MooringTethered));
            }
        }
    }
}
