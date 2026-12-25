//! Shared passive traits and per-hero passive implementations.

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::{
    AbilityId, CAMPAIGN_TEAM_SIZE, CombatBody, Combatant, Damageable, HeroId, HeroInstanceId,
    MatchState, SimEvent, Slowable, StatusEffect, ZoneKind,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub enum PassiveTriggerKind {
    BrannBallastReady,
    BrannAnchorSlam,
    SableTwinRigArmed,
    SableTwinRigFired,
    SableTailwind,
    IoneArcFlash,
}

/// Shared contract for passives that accumulate bounded stacks with an expiration timer.
pub trait StackingPassive {
    fn max_stacks(&self) -> u8;
    fn stacks(&self) -> u8;
    fn set_stacks(&mut self, stacks: u8);
    fn expires_at(&self) -> f32;
    fn set_expires_at(&mut self, time: f32);

    fn add_stack(&mut self, amount: u8, now: f32, duration: f32) -> u8 {
        if self.expires_at() > 0.0 && now >= self.expires_at() {
            self.set_stacks(0);
        }
        let next = self.stacks().saturating_add(amount).min(self.max_stacks());
        self.set_stacks(next);
        self.set_expires_at(now + duration);
        next
    }

    fn consume_if_ready(&mut self, now: f32) -> bool {
        if self.expires_at() > 0.0 && now >= self.expires_at() {
            self.set_stacks(0);
            self.set_expires_at(0.0);
            return false;
        }
        if self.stacks() >= self.max_stacks() {
            self.set_stacks(0);
            self.set_expires_at(0.0);
            true
        } else {
            false
        }
    }

    fn tick_decay(&mut self, now: f32) {
        if self.stacks() > 0 && self.expires_at() > 0.0 && now >= self.expires_at() {
            self.set_stacks(0);
            self.set_expires_at(0.0);
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StackCounter<const MAX: u8> {
    pub count: u8,
    pub expires_at: f32,
}

impl<const MAX: u8> StackingPassive for StackCounter<MAX> {
    fn max_stacks(&self) -> u8 {
        MAX
    }
    fn stacks(&self) -> u8 {
        self.count
    }
    fn set_stacks(&mut self, stacks: u8) {
        self.count = stacks;
    }
    fn expires_at(&self) -> f32 {
        self.expires_at
    }
    fn set_expires_at(&mut self, time: f32) {
        self.expires_at = time;
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BrannPassiveState {
    pub ballast: StackCounter<3>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SablePassiveState {
    pub twin_shot_until: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct IonePassiveState {
    pub charges: [(u8, StackCounter<3>); CAMPAIGN_TEAM_SIZE * 2],
}

impl IonePassiveState {
    pub fn counter_for_mut(&mut self, target: HeroInstanceId) -> &mut StackCounter<3> {
        let seat = usize::from(target.0) % self.charges.len();
        if self.charges[seat].0 != target.0 {
            self.charges[seat] = (target.0, StackCounter::default());
        }
        &mut self.charges[seat].1
    }

    pub fn stacks_for(&self, target: HeroInstanceId, now: f32) -> u8 {
        let seat = usize::from(target.0) % self.charges.len();
        let (id, counter) = self.charges[seat];
        if id == target.0 && (counter.expires_at == 0.0 || now < counter.expires_at) {
            counter.count
        } else {
            0
        }
    }

    #[allow(dead_code)]
    pub fn tick_decay(&mut self, now: f32) {
        for (_, counter) in &mut self.charges {
            counter.tick_decay(now);
        }
    }
}

impl MatchState {
    pub fn brann_ballast_stacks(&self, id: HeroInstanceId) -> u8 {
        self.hero_instance(id)
            .and_then(|hero| hero.brann_state())
            .map_or(0, |state| state.ballast.stacks())
    }

    pub fn sable_twin_shot_ready(&self, id: HeroInstanceId) -> bool {
        self.hero_instance(id)
            .and_then(|hero| hero.sable_state())
            .is_some_and(|state| state.twin_shot_until >= self.time)
    }

    pub fn ione_static_stacks(&self, ione_id: HeroInstanceId, target: HeroInstanceId) -> u8 {
        self.hero_instance(ione_id)
            .and_then(|hero| hero.ione_state())
            .map_or(0, |state| state.stacks_for(target, self.time))
    }

    pub fn ione_in_own_zone(&self, ione_id: HeroInstanceId) -> bool {
        let Some(hero) = self.hero_instance(ione_id) else {
            return false;
        };
        if hero.definition.id != HeroId::Ione {
            return false;
        }
        let bridge = self.shortcut_active();
        self.zones().iter().any(|zone| {
            matches!(zone.owner, Combatant::Hero { id, .. } if id == ione_id)
                && matches!(zone.kind, ZoneKind::GroundSlow | ZoneKind::Storm)
                && zone.remaining > 0.0
                && zone.reaches(&self.map, hero.position - Vec3::Y, bridge)
        })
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

    pub(crate) fn apply_ione_static(
        &mut self,
        ione_id: HeroInstanceId,
        target_id: HeroInstanceId,
        stacks: u8,
    ) {
        let now = self.time;
        let Some(ione) = self.hero_instance(ione_id) else {
            return;
        };
        if ione.definition.id != HeroId::Ione {
            return;
        }
        let killer = ione.combatant();
        let ione_team = ione.team;

        let detonated = {
            let Some(hero) = self.hero_instance_mut(ione_id) else {
                return;
            };
            let Some(state) = hero.ione_state_mut() else {
                return;
            };
            let counter = state.counter_for_mut(target_id);
            counter.add_stack(stacks, now, 5.0);
            counter.consume_if_ready(now)
        };

        if !detonated {
            return;
        }

        let mut events = std::mem::take(&mut self.events);
        let target_pos = if let Some(target) = self.hero_instance_mut(target_id) {
            target.receive_hit(killer, 35.0, &mut events);
            target.position
        } else {
            return;
        };
        self.events = events;

        // Chain a 20-damage zap to the nearest other enemy hero or minion within 4.5m.
        let nearest_hero = self
            .heroes()
            .filter(|other| {
                other.instance != target_id
                    && Damageable::can_be_damaged_by(*other, ione_team)
                    && other.position.distance_squared(target_pos) <= 4.5_f32.powi(2)
            })
            .min_by(|a, b| {
                a.position
                    .distance_squared(target_pos)
                    .total_cmp(&b.position.distance_squared(target_pos))
            })
            .map(|other| (other.instance, other.position.distance_squared(target_pos)));

        let nearest_minion = self
            .waves
            .units
            .iter()
            .enumerate()
            .filter(|(_, unit)| {
                Damageable::can_be_damaged_by(*unit, ione_team)
                    && unit.position.distance_squared(target_pos) <= 4.5_f32.powi(2)
            })
            .min_by(|(_, a), (_, b)| {
                a.position
                    .distance_squared(target_pos)
                    .total_cmp(&b.position.distance_squared(target_pos))
            })
            .map(|(idx, unit)| (idx, unit.position.distance_squared(target_pos)));

        let mut events = std::mem::take(&mut self.events);
        match (nearest_hero, nearest_minion) {
            (Some((hid, hd)), Some((_mid, md))) if hd <= md => {
                if let Some(other) = self.hero_instance_mut(hid) {
                    other.receive_hit(killer, 20.0, &mut events);
                }
            }
            (_, Some((mid, _))) => {
                self.waves.units[mid].receive_hit(killer, 20.0, &mut events);
            }
            (Some((hid, _)), None) => {
                if let Some(other) = self.hero_instance_mut(hid) {
                    other.receive_hit(killer, 20.0, &mut events);
                }
            }
            (None, None) => {}
        }
        self.events = events;

        if let Some(ione_mut) = self.hero_instance_mut(ione_id) {
            ione_mut.mana = (ione_mut.mana + 15.0).min(ione_mut.definition.mana);
        }
        self.events.push(SimEvent::PassiveTriggered {
            owner: ione_id,
            kind: PassiveTriggerKind::IoneArcFlash,
            position: target_pos,
        });
    }
}
