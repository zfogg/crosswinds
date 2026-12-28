//! Deterministic, fixed-capacity combat ledger unifying assist attribution and Death Recap.

use serde::{Deserialize, Serialize};

use crate::{CcKind, Combatant, DamageKind, HeroInstanceId, SEAT_COUNT};

/// Rolling lookback window for assist credit and Death Recap breakdown.
pub const LEDGER_WINDOW_SECONDS: f32 = 10.0;
/// Fixed ring-buffer capacity per hero (zero heap allocations on the 60 Hz hot path).
pub const LEDGER_CAPACITY: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LedgerEntry {
    pub time: f32,
    pub source: Combatant,
    pub payload: LedgerPayload,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LedgerPayload {
    Damage {
        kind: DamageKind,
        dealt: f32,
        mitigated: f32,
    },
    CrowdControl {
        kind: CcKind,
        duration: f32,
    },
}

/// Aggregated damage contribution from a single `(source, kind)` pair in a [`DeathRecap`].
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DeathRecapEntry {
    pub source: Combatant,
    pub kind: DamageKind,
    pub total_damage: f32,
    pub total_mitigated: f32,
    pub hit_count: u16,
}

/// Authoritative combat breakdown generated when a hero dies.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DeathRecap {
    pub victim: HeroInstanceId,
    pub killer: Combatant,
    pub window_seconds: f32,
    pub total_cc_seconds: f32,
    /// Contributors sorted deterministically by `total_damage` descending.
    pub breakdown: Vec<DeathRecapEntry>,
}

impl DeathRecap {
    pub fn total_damage(&self) -> f32 {
        self.breakdown.iter().map(|entry| entry.total_damage).sum()
    }

    pub fn total_mitigated(&self) -> f32 {
        self.breakdown
            .iter()
            .map(|entry| entry.total_mitigated)
            .sum()
    }
}

/// Fixed-capacity deterministic ring buffer recording incoming damage and CC for one hero.
///
/// Replaces the legacy `recent_attackers` timestamp array so assist credit and Death Recap
/// always read from a single authoritative source of truth.
#[derive(Clone, Debug)]
pub struct CombatLedger {
    entries: [Option<LedgerEntry>; LEDGER_CAPACITY],
    cursor: usize,
}

impl Default for CombatLedger {
    fn default() -> Self {
        Self {
            entries: [None; LEDGER_CAPACITY],
            cursor: 0,
        }
    }
}

impl CombatLedger {
    pub fn record(&mut self, entry: LedgerEntry) {
        self.entries[self.cursor] = Some(entry);
        self.cursor = (self.cursor + 1) % LEDGER_CAPACITY;
    }

    pub fn record_damage(
        &mut self,
        time: f32,
        source: Combatant,
        kind: DamageKind,
        dealt: f32,
        mitigated: f32,
    ) {
        if dealt <= 0.0 && mitigated <= 0.0 {
            return;
        }
        self.record(LedgerEntry {
            time,
            source,
            payload: LedgerPayload::Damage {
                kind,
                dealt: dealt.max(0.0),
                mitigated: mitigated.max(0.0),
            },
        });
    }

    pub fn record_cc(&mut self, time: f32, source: Combatant, kind: CcKind, duration: f32) {
        if duration <= 0.0 {
            return;
        }
        self.record(LedgerEntry {
            time,
            source,
            payload: LedgerPayload::CrowdControl { kind, duration },
        });
    }

    /// Iterate over all recorded entries still present in the ring buffer.
    pub fn entries(&self) -> impl Iterator<Item = &LedgerEntry> {
        self.entries.iter().flatten()
    }

    /// Deduplicated hero attackers who dealt damage or applied CC within
    /// [`LEDGER_WINDOW_SECONDS`] of `now`, excluding `killer`, in deterministic seat order.
    pub fn assisters(
        &self,
        now: f32,
        killer: Option<HeroInstanceId>,
    ) -> impl Iterator<Item = HeroInstanceId> + '_ {
        let earliest = now - LEDGER_WINDOW_SECONDS;
        let mut seen = [false; SEAT_COUNT];
        for entry in self.entries.iter().flatten() {
            if entry.time < earliest {
                continue;
            }
            if let Combatant::Hero { id, .. } = entry.source
                && Some(id) != killer
                && let Some(slot) = seen.get_mut(usize::from(id.0))
            {
                *slot = true;
            }
        }
        seen.into_iter()
            .enumerate()
            .filter_map(|(seat, credited)| credited.then_some(HeroInstanceId(seat as u8)))
    }

    /// Aggregate incoming damage and crowd control within [`LEDGER_WINDOW_SECONDS`] of `now`
    /// into a deterministic [`DeathRecap`].
    pub fn build_death_recap(
        &self,
        now: f32,
        victim: HeroInstanceId,
        killer: Combatant,
    ) -> DeathRecap {
        let earliest = now - LEDGER_WINDOW_SECONDS;
        let mut earliest_hit: Option<f32> = None;
        let mut total_cc_seconds = 0.0_f32;
        let mut breakdown: Vec<DeathRecapEntry> = Vec::new();

        for entry in self.entries.iter().flatten() {
            if entry.time < earliest {
                continue;
            }
            earliest_hit = Some(match earliest_hit {
                Some(prev) => prev.min(entry.time),
                None => entry.time,
            });
            match entry.payload {
                LedgerPayload::Damage {
                    kind,
                    dealt,
                    mitigated,
                } => {
                    if let Some(existing) = breakdown
                        .iter_mut()
                        .find(|row| row.source == entry.source && row.kind == kind)
                    {
                        existing.total_damage += dealt;
                        existing.total_mitigated += mitigated;
                        existing.hit_count = existing.hit_count.saturating_add(1);
                    } else {
                        breakdown.push(DeathRecapEntry {
                            source: entry.source,
                            kind,
                            total_damage: dealt,
                            total_mitigated: mitigated,
                            hit_count: 1,
                        });
                    }
                }
                LedgerPayload::CrowdControl { duration, .. } => {
                    total_cc_seconds += duration;
                }
            }
        }

        breakdown.sort_by(|a, b| {
            b.total_damage
                .total_cmp(&a.total_damage)
                .then_with(|| b.total_mitigated.total_cmp(&a.total_mitigated))
                .then_with(|| b.hit_count.cmp(&a.hit_count))
                .then_with(|| source_sort_key(a.source).cmp(&source_sort_key(b.source)))
                .then_with(|| a.kind.label().cmp(b.kind.label()))
        });

        let window_seconds =
            earliest_hit.map_or(0.0, |first| (now - first).clamp(0.0, LEDGER_WINDOW_SECONDS));

        DeathRecap {
            victim,
            killer,
            window_seconds,
            total_cc_seconds,
            breakdown,
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

fn source_sort_key(source: Combatant) -> (u8, u32) {
    match source {
        Combatant::Hero { id, .. } => (0, u32::from(id.0)),
        Combatant::Tower { id, .. } => (1, id),
        Combatant::Minion { id, .. } => (2, id),
        Combatant::Barge { id, .. } => (3, id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AbilityId, HeroId, SkillId, Team};

    fn hero(id: u8, team: Team, hero: HeroId) -> Combatant {
        Combatant::Hero {
            id: HeroInstanceId(id),
            team,
            hero,
        }
    }

    #[test]
    fn assisters_deduplicate_exclude_killer_and_respect_window() {
        let mut ledger = CombatLedger::default();
        let killer = hero(0, Team::Tide, HeroId::Brann);
        let ally_a = hero(1, Team::Tide, HeroId::Sable);
        let ally_b = hero(2, Team::Tide, HeroId::Ione);
        let expired = hero(3, Team::Tide, HeroId::Pip);
        let tower = Combatant::Tower {
            team: Team::Tide,
            id: 4,
        };

        ledger.record_damage(2.0, expired, DamageKind::BasicAttack, 40.0, 0.0);
        ledger.record_damage(
            8.0,
            ally_b,
            DamageKind::Ability(AbilityId::IoneArcingOrb),
            70.0,
            5.0,
        );
        ledger.record_damage(9.0, ally_a, DamageKind::BasicAttack, 30.0, 0.0);
        ledger.record_damage(10.0, ally_a, DamageKind::BasicAttack, 35.0, 0.0);
        ledger.record_cc(11.0, ally_b, CcKind::Root, 1.0);
        ledger.record_damage(11.5, tower, DamageKind::Tower, 32.0, 0.0);
        ledger.record_damage(
            12.0,
            killer,
            DamageKind::Passive(SkillId::BrannDeadweightMomentum),
            20.0,
            0.0,
        );

        let assisters: Vec<HeroInstanceId> =
            ledger.assisters(15.0, Some(HeroInstanceId(0))).collect();
        assert_eq!(assisters, vec![HeroInstanceId(1), HeroInstanceId(2)]);
    }

    #[test]
    fn death_recap_aggregates_sorts_and_sums_cc_deterministically() {
        let mut ledger = CombatLedger::default();
        let brann = hero(0, Team::Tide, HeroId::Brann);
        let sable = hero(1, Team::Tide, HeroId::Sable);
        let tower = Combatant::Tower {
            team: Team::Tide,
            id: 1,
        };

        // Outside window at now=20.0 (earliest=10.0)
        ledger.record_damage(5.0, sable, DamageKind::BasicAttack, 999.0, 0.0);
        ledger.record_cc(5.0, brann, CcKind::Stun, 4.0);

        // Inside window
        ledger.record_damage(12.0, sable, DamageKind::BasicAttack, 40.0, 10.0);
        ledger.record_damage(14.0, sable, DamageKind::BasicAttack, 45.0, 12.0);
        ledger.record_damage(
            15.0,
            brann,
            DamageKind::Ability(AbilityId::BrannShockwave),
            110.0,
            20.0,
        );
        ledger.record_cc(15.0, brann, CcKind::Stun, 0.6);
        ledger.record_cc(17.0, sable, CcKind::Root, 0.85);
        ledger.record_damage(19.0, tower, DamageKind::Tower, 32.0, 0.0);

        let recap = ledger.build_death_recap(20.0, HeroInstanceId(5), brann);
        assert_eq!(recap.victim, HeroInstanceId(5));
        assert_eq!(recap.killer, brann);
        assert!((recap.window_seconds - 8.0).abs() < 1e-4);
        assert!((recap.total_cc_seconds - 1.45).abs() < 1e-4);
        assert_eq!(recap.breakdown.len(), 3);

        // Sorted descending by total_damage: Brann Shockwave (110), Sable Basic (85), Tower (32)
        assert_eq!(recap.breakdown[0].source, brann);
        assert_eq!(
            recap.breakdown[0].kind,
            DamageKind::Ability(AbilityId::BrannShockwave)
        );
        assert_eq!(recap.breakdown[0].total_damage, 110.0);
        assert_eq!(recap.breakdown[0].total_mitigated, 20.0);
        assert_eq!(recap.breakdown[0].hit_count, 1);

        assert_eq!(recap.breakdown[1].source, sable);
        assert_eq!(recap.breakdown[1].kind, DamageKind::BasicAttack);
        assert_eq!(recap.breakdown[1].total_damage, 85.0);
        assert_eq!(recap.breakdown[1].total_mitigated, 22.0);
        assert_eq!(recap.breakdown[1].hit_count, 2);

        assert_eq!(recap.breakdown[2].source, tower);
        assert_eq!(recap.breakdown[2].kind, DamageKind::Tower);
        assert_eq!(recap.breakdown[2].total_damage, 32.0);
    }

    #[test]
    fn ring_buffer_overwrites_oldest_entries_beyond_capacity() {
        let mut ledger = CombatLedger::default();
        let old_attacker = hero(1, Team::Tide, HeroId::Sable);
        let new_attacker = hero(2, Team::Tide, HeroId::Ione);

        ledger.record_damage(10.0, old_attacker, DamageKind::BasicAttack, 50.0, 0.0);
        for i in 0..LEDGER_CAPACITY {
            ledger.record_damage(
                10.0 + i as f32 * 0.1,
                new_attacker,
                DamageKind::BasicAttack,
                10.0,
                0.0,
            );
        }

        // Old entry at cursor 0 was overwritten after LEDGER_CAPACITY subsequent inserts.
        let recap = ledger.build_death_recap(15.0, HeroInstanceId(5), new_attacker);
        assert_eq!(recap.breakdown.len(), 1);
        assert_eq!(recap.breakdown[0].source, new_attacker);
        assert_eq!(recap.breakdown[0].hit_count, LEDGER_CAPACITY as u16);
        assert_eq!(
            recap.breakdown[0].total_damage,
            LEDGER_CAPACITY as f32 * 10.0
        );
        assert!(
            ledger
                .assisters(15.0, Some(HeroInstanceId(2)))
                .next()
                .is_none()
        );
    }
}
