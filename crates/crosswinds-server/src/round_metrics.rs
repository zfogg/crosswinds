use crosswinds_protocol::{RoomMode, TEAM_SIZE};
use crosswinds_sim::{
    AbilityId, AbilityRejection, AttackOutcome, Combatant, MatchOutcome, SimEvent,
};
use gotel::opentelemetry::{
    KeyValue,
    metrics::{Counter, Histogram},
};

const SEATS: usize = 2 * TEAM_SIZE;
const ABILITIES: [(AbilityId, &str); 20] = [
    (AbilityId::BrannShoulderCharge, "brann_shoulder_charge"),
    (AbilityId::BrannGuardStance, "brann_guard_stance"),
    (AbilityId::BrannAnchorSweep, "brann_anchor_sweep"),
    (AbilityId::BrannShockwave, "brann_shockwave"),
    (AbilityId::SablePiercingShot, "sable_piercing_shot"),
    (AbilityId::SableSidestep, "sable_sidestep"),
    (AbilityId::SableSnaringLine, "sable_snaring_line"),
    (AbilityId::SableVolley, "sable_volley"),
    (AbilityId::IoneArcingOrb, "ione_arcing_orb"),
    (AbilityId::IoneGroundSlow, "ione_ground_slow"),
    (AbilityId::IoneShield, "ione_shield"),
    (AbilityId::IoneStormZone, "ione_storm_zone"),
    (AbilityId::PipFoldaway, "pip_foldaway"),
    (AbilityId::PipExpressRoute, "pip_express_route"),
    (AbilityId::PipParcelPost, "pip_parcel_post"),
    (AbilityId::PipGrandOpening, "pip_grand_opening"),
    (AbilityId::KestralBelayLine, "kestral_belay_line"),
    (AbilityId::KestralCrossCut, "kestral_cross_cut"),
    (AbilityId::KestralLeewardVault, "kestral_leeward_vault"),
    (AbilityId::KestralTempestMooring, "kestral_tempest_mooring"),
];

// The simulation thread only updates these fixed-size aggregates.
// Matching seat indices never appear in exported attributes.
#[derive(Default)]
struct AbilityStats {
    attempts: u64,
    started: u64,
    released: u64,
    cancelled: u64,
    ranked: u64,
    locked: u64,
    controls: u64,
    cooldown: u64,
    mana_rejected: u64,
    placement: u64,
    hits: u64,

    damage: f64,
    mana: f64,
    shield: f64,
    windup_seconds: f64,
    dash_distance: f64,
    dashes: u64,
}

#[derive(Default)]
struct CombatStats {
    damage: [f64; 4],
    hits: [u64; 4],
    attacks: [u64; 3],
    takedowns: u64,
    respawns: u64,
    last_hits: u64,
    assists: u64,
    revenge: u64,
    last_killer: [Option<usize>; SEATS],
    cooperations: [[u64; SEATS]; SEATS],
    duels: [[f64; SEATS]; SEATS],
}

#[derive(Default)]
struct RoundStats {
    abilities: [AbilityStats; ABILITIES.len()],
    combat: CombatStats,
}

fn ability_index(ability: AbilityId) -> usize {
    match ability {
        AbilityId::BrannShoulderCharge => 0,
        AbilityId::BrannGuardStance => 1,
        AbilityId::BrannAnchorSweep => 2,
        AbilityId::BrannShockwave => 3,
        AbilityId::SablePiercingShot => 4,
        AbilityId::SableSidestep => 5,
        AbilityId::SableSnaringLine => 6,
        AbilityId::SableVolley => 7,
        AbilityId::IoneArcingOrb => 8,
        AbilityId::IoneGroundSlow => 9,
        AbilityId::IoneShield => 10,
        AbilityId::IoneStormZone => 11,
        AbilityId::PipFoldaway => 12,
        AbilityId::PipExpressRoute => 13,
        AbilityId::PipParcelPost => 14,
        AbilityId::PipGrandOpening => 15,
        AbilityId::KestralBelayLine => 16,
        AbilityId::KestralCrossCut => 17,
        AbilityId::KestralLeewardVault => 18,
        AbilityId::KestralTempestMooring => 19,
    }
}

impl RoundStats {
    fn observe(&mut self, event: SimEvent) {
        let abilities = &mut self.abilities;
        let combat = &mut self.combat;
        match event {
            SimEvent::AbilityAttempt(id) => abilities[ability_index(id)].attempts += 1,
            SimEvent::AbilityControl(id) => abilities[ability_index(id)].controls += 1,
            SimEvent::AbilityStarted(id) => abilities[ability_index(id)].started += 1,
            SimEvent::AbilityReleased(id) => abilities[ability_index(id)].released += 1,
            SimEvent::AbilityCanceled(id) => abilities[ability_index(id)].cancelled += 1,
            SimEvent::AbilityRanked(id) => abilities[ability_index(id)].ranked += 1,
            SimEvent::AbilityLocked(id) => abilities[ability_index(id)].locked += 1,
            SimEvent::InvalidPlacement(id) => abilities[ability_index(id)].placement += 1,
            SimEvent::AbilityRejected { ability, reason } => {
                let stats = &mut abilities[ability_index(ability)];
                match reason {
                    AbilityRejection::Cooldown => stats.cooldown += 1,
                    AbilityRejection::Mana => stats.mana_rejected += 1,
                }
            }
            SimEvent::AbilityCost {
                ability,
                windup_s,
                mana,
            } => {
                let stats = &mut abilities[ability_index(ability)];
                stats.windup_seconds += f64::from(windup_s);
                stats.mana += f64::from(mana);
            }
            SimEvent::AbilityShield { ability, amount } => {
                abilities[ability_index(ability)].shield += f64::from(amount);
            }
            SimEvent::AbilityDash { ability, distance } => {
                let stats = &mut abilities[ability_index(ability)];
                stats.dash_distance += f64::from(distance);
                stats.dashes += 1;
            }
            SimEvent::AssistCredited { killer, assistant } => {
                combat.assists += 1;
                let (a, b) = pair(killer.0, assistant.0);
                combat.cooperations[a][b] += 1;
            }
            SimEvent::HeroRespawned(_) => combat.respawns += 1,
            SimEvent::AttackResolved(attack) => {
                combat.attacks[match attack.outcome {
                    AttackOutcome::Hit => 0,
                    AttackOutcome::Blocked => 1,
                    AttackOutcome::Missed => 2,
                }] += 1;
            }
            SimEvent::Damage(hit) => {
                let damage = f64::from(hit.amount);
                if let Some(ability) = hit.ability {
                    let stats = &mut abilities[ability_index(ability)];
                    stats.hits += 1;
                    stats.damage += damage;
                }
                let target = match hit.target {
                    Combatant::Hero { .. } => 0,
                    Combatant::Minion { .. } => 1,
                    Combatant::Tower { .. } => 2,
                    Combatant::Barge { .. } => 3,
                };
                combat.hits[target] += 1;
                combat.damage[target] += damage;
                if let (
                    Combatant::Hero { id: from, team, .. },
                    Combatant::Hero {
                        id: to,
                        team: opposing,
                        ..
                    },
                ) = (hit.source, hit.target)
                    && team != opposing
                {
                    let (a, b) = pair(from.0, to.0);
                    combat.duels[a][b] += damage;
                }
            }
            SimEvent::Death(death) if death.killer.team() != death.victim.team() => {
                if let Combatant::Hero { id: killer, .. } = death.killer {
                    match death.victim {
                        Combatant::Hero { id: victim, .. } => {
                            combat.takedowns += 1;
                            let killer = usize::from(killer.0);
                            let victim = usize::from(victim.0);
                            if combat.last_killer[killer] == Some(victim) {
                                combat.revenge += 1;
                                combat.last_killer[killer] = None;
                            }
                            combat.last_killer[victim] = Some(killer);
                        }
                        Combatant::Minion { .. } => combat.last_hits += 1,
                        _ => {}
                    }
                } else if let Combatant::Hero { id, .. } = death.victim {
                    combat.last_killer[usize::from(id.0)] = None;
                }
            }
            _ => {}
        }
    }
}

fn pair(a: u8, b: u8) -> (usize, usize) {
    (usize::from(a.min(b)), usize::from(a.max(b)))
}

struct Instruments {
    attempts: Counter<u64>,
    started: Counter<u64>,
    released: Counter<u64>,
    cancelled: Counter<u64>,
    ranked: Counter<u64>,
    locked: Counter<u64>,
    controls: Counter<u64>,
    cooldown: Counter<u64>,
    mana_rejected: Counter<u64>,
    placement: Counter<u64>,
    hits: Counter<u64>,

    ability_damage: Counter<f64>,
    ability_mana: Counter<f64>,
    ability_shield: Counter<f64>,
    ability_windup: Histogram<f64>,
    ability_dash: Histogram<f64>,
    combat_damage: Counter<f64>,
    combat_hits: Counter<u64>,
    attacks: Counter<u64>,
    takedowns: Counter<u64>,
    respawns: Counter<u64>,
    last_hits: Counter<u64>,
    assists: Counter<u64>,
    revenge: Counter<u64>,
    cooperation: Histogram<u64>,
    duel: Histogram<f64>,
}

pub(crate) struct RoundMetrics {
    mode: &'static str,
    completed: bool,
    stats: RoundStats,
    instruments: Instruments,
}

impl RoundMetrics {
    pub(crate) fn new(mode: RoomMode) -> Option<Self> {
        let meter = gotel::process::meter("crosswinds")?;
        Some(Self {
            mode: match mode {
                RoomMode::Arena => "arena",
                RoomMode::Campaign => "campaign",
                RoomMode::Coop => "coop",
            },
            completed: false,
            stats: RoundStats::default(),
            instruments: Instruments {
                attempts: meter.u64_counter("ability.attempts").build(),
                started: meter.u64_counter("ability.starts").build(),
                released: meter.u64_counter("ability.releases").build(),
                cancelled: meter.u64_counter("ability.cancels").build(),
                ranked: meter.u64_counter("ability.rank_ups").build(),
                locked: meter.u64_counter("ability.rejected.locked").build(),
                controls: meter
                    .u64_counter("ability.hero_control_applications")
                    .build(),
                cooldown: meter.u64_counter("ability.rejected.cooldown").build(),
                mana_rejected: meter.u64_counter("ability.rejected.mana").build(),
                placement: meter.u64_counter("ability.rejected.placement").build(),
                hits: meter.u64_counter("ability.hits").build(),

                ability_damage: meter.f64_counter("ability.health_damage").build(),
                ability_mana: meter.f64_counter("ability.mana_spent").build(),
                ability_shield: meter.f64_counter("ability.shield_granted").build(),
                ability_windup: meter
                    .f64_histogram("ability.round_mean_windup")
                    .with_boundaries(vec![0.05, 0.1, 0.2, 0.35, 0.5, 0.75, 1.0])
                    .with_unit("s")
                    .build(),
                ability_dash: meter
                    .f64_histogram("ability.round_mean_dash_distance")
                    .with_boundaries(vec![0.5, 1.0, 2.0, 3.0, 4.0, 5.0, 8.0, 12.0])
                    .with_unit("m")
                    .build(),
                combat_damage: meter.f64_counter("combat.health_damage").build(),
                combat_hits: meter.u64_counter("combat.hits").build(),
                attacks: meter.u64_counter("combat.attack_resolutions").build(),
                takedowns: meter.u64_counter("combat.hero_takedowns").build(),
                respawns: meter.u64_counter("combat.hero_respawns").build(),
                last_hits: meter.u64_counter("combat.minion_last_hits").build(),
                assists: meter.u64_counter("combat.assists").build(),
                revenge: meter.u64_counter("combat.hater.revenge_kills").build(),
                cooperation: meter
                    .u64_histogram("combat.bestie.shared_takedowns")
                    .build(),
                duel: meter.f64_histogram("combat.hater.pair_damage").build(),
            },
        })
    }

    pub(crate) fn observe(&mut self, events: &[SimEvent], outcome: MatchOutcome) {
        for &event in events {
            self.stats.observe(event);
        }
        self.completed = outcome != MatchOutcome::InProgress;
    }
}

impl Drop for RoundMetrics {
    fn drop(&mut self) {
        let meters = &self.instruments;
        let mode = KeyValue::new("game.mode", self.mode);
        let outcome = KeyValue::new(
            "round.outcome",
            if self.completed {
                "completed"
            } else {
                "abandoned"
            },
        );
        let round = [mode.clone(), outcome.clone()];
        for (&(_, name), stats) in ABILITIES.iter().zip(&self.stats.abilities) {
            if stats.attempts == 0 && stats.ranked == 0 {
                continue;
            }
            let attrs = [
                mode.clone(),
                outcome.clone(),
                KeyValue::new("ability", name),
            ];
            add(&meters.attempts, stats.attempts, &attrs);
            add(&meters.started, stats.started, &attrs);
            add(&meters.released, stats.released, &attrs);
            add(&meters.cancelled, stats.cancelled, &attrs);
            add(&meters.ranked, stats.ranked, &attrs);
            add(&meters.locked, stats.locked, &attrs);
            add(&meters.controls, stats.controls, &attrs);
            add(&meters.cooldown, stats.cooldown, &attrs);
            add(&meters.mana_rejected, stats.mana_rejected, &attrs);
            add(&meters.placement, stats.placement, &attrs);
            add(&meters.hits, stats.hits, &attrs);

            add_amount(&meters.ability_damage, stats.damage, &attrs);
            add_amount(&meters.ability_mana, stats.mana, &attrs);
            add_amount(&meters.ability_shield, stats.shield, &attrs);
            if stats.released > 0 {
                meters
                    .ability_windup
                    .record(stats.windup_seconds / stats.released as f64, &attrs);
            }
            if stats.dashes > 0 {
                meters
                    .ability_dash
                    .record(stats.dash_distance / stats.dashes as f64, &attrs);
            }
        }

        let combat = &self.stats.combat;
        for (i, target) in ["hero", "minion", "tower", "barge"].into_iter().enumerate() {
            let attrs = [
                mode.clone(),
                outcome.clone(),
                KeyValue::new("target.kind", target),
            ];
            add(&meters.combat_hits, combat.hits[i], &attrs);
            add_amount(&meters.combat_damage, combat.damage[i], &attrs);
        }
        for (i, resolution) in ["hit", "blocked", "missed"].into_iter().enumerate() {
            let attrs = [
                mode.clone(),
                outcome.clone(),
                KeyValue::new("attack.outcome", resolution),
            ];
            add(&meters.attacks, combat.attacks[i], &attrs);
        }
        add(&meters.takedowns, combat.takedowns, &round);
        add(&meters.respawns, combat.respawns, &round);
        add(&meters.last_hits, combat.last_hits, &round);
        add(&meters.assists, combat.assists, &round);
        add(&meters.revenge, combat.revenge, &round);
        for a in 0..SEATS {
            for b in a + 1..SEATS {
                if combat.cooperations[a][b] != 0 {
                    meters.cooperation.record(combat.cooperations[a][b], &round);
                }
                if combat.duels[a][b] > 0.0 {
                    meters.duel.record(combat.duels[a][b], &round);
                }
            }
        }
    }
}

fn add(metric: &Counter<u64>, value: u64, attrs: &[KeyValue]) {
    if value != 0 {
        metric.add(value, attrs);
    }
}

fn add_amount(metric: &Counter<f64>, value: f64, attrs: &[KeyValue]) {
    if value > 0.0 {
        metric.add(value, attrs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosswinds_sim::{Damage, Death, HeroId, HeroInstanceId, Team};

    #[test]
    fn round_statistics_keep_ability_provenance_and_fold_pairs_without_double_counting() {
        for (index, &(ability, _)) in ABILITIES.iter().enumerate() {
            assert_eq!(ability_index(ability), index);
        }
        let hero = |seat, team| Combatant::Hero {
            id: HeroInstanceId(seat),
            team,
            hero: HeroId::Sable,
        };
        let tide = hero(0, Team::Tide);
        let gale = hero(5, Team::Gale);
        let ability = AbilityId::SablePiercingShot;
        let mut stats = RoundStats::default();

        stats.observe(SimEvent::AbilityAttempt(ability));
        stats.observe(SimEvent::AbilityReleased(ability));
        stats.observe(SimEvent::AbilityCost {
            ability,
            windup_s: 0.25,
            mana: 40.0,
        });
        for (source, target, amount, ability) in
            [(tide, gale, 40.0, Some(ability)), (gale, tide, 20.0, None)]
        {
            stats.observe(SimEvent::Damage(Damage {
                source,
                target,
                amount,
                ability,
                position: Default::default(),
                tick_fraction: 0.5,
            }));
        }
        for (killer, victim) in [(tide, gale), (gale, tide), (gale, tide)] {
            stats.observe(SimEvent::Death(Death {
                killer,
                victim,
                position: Default::default(),
            }));
        }
        for (killer, assistant) in [(0, 1), (1, 0)] {
            stats.observe(SimEvent::AssistCredited {
                killer: HeroInstanceId(killer),
                assistant: HeroInstanceId(assistant),
            });
        }
        let cast = &stats.abilities[ability_index(ability)];
        assert_eq!((cast.attempts, cast.released, cast.hits), (1, 1, 1));
        assert_eq!(
            (cast.mana, cast.windup_seconds, cast.damage),
            (40.0, 0.25, 40.0)
        );
        assert_eq!(stats.combat.duels[0][5], 60.0);
        assert_eq!(stats.combat.cooperations[0][1], 2);
        assert_eq!(stats.combat.revenge, 1);
        assert_eq!(stats.combat.takedowns, 3);
    }
}
