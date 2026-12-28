//! Ione's passive: Static Charge (3 stacks -> Arc Flash chain detonation + mana refund).

use crate::{
    CombatBody, Damageable, HeroId, HeroInstanceId, MatchState, PassiveMeta, PassiveTriggerKind,
    SeatMap, SimEvent, StackingPassive, passives::StackCounter,
};

pub const PASSIVE: PassiveMeta = PassiveMeta {
    name: "Static Charge",
    description: "Storms remember every spark: 3 hits trigger Arc Flash (+35 dmg, 20 chain dmg within 4.5m, +15 mana). Own zones speed bolts 1.35x.",
    icon_slug: "ione-passive",
};

#[derive(Clone, Copy, Debug, Default)]
pub struct IonePassiveState {
    pub charges: SeatMap<StackCounter<3>>,
}

impl IonePassiveState {
    pub fn counter_for_mut(&mut self, target: HeroInstanceId) -> Option<&mut StackCounter<3>> {
        self.charges
            .entry_or_insert_with(target, StackCounter::default)
    }

    pub fn stacks_for(&self, target: HeroInstanceId, now: f32) -> u8 {
        self.charges
            .get(target)
            .filter(|counter| counter.expires_at == 0.0 || now < counter.expires_at)
            .map_or(0, |counter| counter.count)
    }

    pub fn tick_decay(&mut self, now: f32) {
        for counter in self.charges.values_mut() {
            counter.tick_decay(now);
        }
    }
}

impl MatchState {
    pub fn ione_static_stacks(&self, ione_id: HeroInstanceId, target: HeroInstanceId) -> u8 {
        self.hero_instance(ione_id)
            .and_then(|hero| hero.ione_state())
            .map_or(0, |state| state.stacks_for(target, self.time))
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
            let Some(counter) = state.counter_for_mut(target_id) else {
                return;
            };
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
