//! Deterministic tests for Gale Reach neutral jungle camps, buffs, leash/respawn,
//! Tempest Leviathan CC immunity, Squall Herald -> Tempest Leviathan boss evolution,
//! Storm Barge summoning, dual Storm Bridge override, and pit-timer scouting.

use crosswinds_sim::{
    AbilityId, Allegiance, BossPitPhase, CAMPAIGN_TEAM_SIZE, CampBuffKind, CampId, CampLifecycle,
    CampTimerStatus, CcKind, CcOutcome, CombatBody, CrowdControllable, Damageable, Foe, Friend,
    HeroId, MATCH_TICK_SECONDS, MatchCommand, MatchState, NeutralKind, RandomSeed, SimEvent,
    StatContributor, StatModifiers, Team, TeamRole,
};
use glam::Vec3;

fn campaign_game(seed: &str) -> MatchState {
    MatchState::campaign_with_seed(
        [
            HeroId::Brann,
            HeroId::Sable,
            HeroId::Ione,
            HeroId::Pip,
            HeroId::Kestral,
        ],
        [
            HeroId::Sable,
            HeroId::Brann,
            HeroId::Ione,
            HeroId::Pip,
            HeroId::Kestral,
        ],
        RandomSeed::parse(seed).unwrap(),
    )
}

fn kill_all_camp_units(game: &mut MatchState, camp_id: CampId, attacker_is_tide: bool) {
    let attacker_id = if attacker_is_tide {
        game.hero.instance
    } else {
        game.enemy.instance
    };
    for _ in 0..4000 {
        let target = game
            .neutrals()
            .into_iter()
            .find(|unit| unit.camp == camp_id && unit.is_alive())
            .map(|unit| (unit.position, unit.radius()));
        let Some((pos, radius)) = target else {
            break;
        };
        let hero = if attacker_is_tide {
            &mut game.hero
        } else {
            &mut game.enemy
        };
        hero.position = pos + Vec3::new(radius + 0.9, 0.3, 0.0);
        hero.facing = Vec3::NEG_X;
        hero.health = hero.effective_stats().max_health;
        game.step_campaign([
            (
                attacker_id,
                MatchCommand::Aim {
                    direction: [-1.0, 0.0, 0.0],
                },
            ),
            (attacker_id, MatchCommand::BasicAttack),
        ]);
    }
    // Tick once more to process camp clear transition.
    game.tick(MATCH_TICK_SECONDS);
    assert!(
        game.neutrals()
            .into_iter()
            .all(|unit| unit.camp != camp_id || !unit.is_alive()),
        "expected camp {camp_id:?} to be fully cleared"
    );
}

#[test]
fn neutral_units_have_neutral_allegiance_and_take_damage_from_both_teams() {
    let mut game = campaign_game("neutral-allegiance");
    assert!(game.force_spawn_camp(CampId(5))); // Tide Reef Brute
    let brute = game
        .neutrals()
        .into_iter()
        .find(|u| u.camp == CampId(5))
        .expect("Reef Brute spawned");
    assert_eq!(brute.allegiance(), Allegiance::Neutral);
    assert!(!brute.is_friend_of(Team::Tide));
    assert!(!brute.is_friend_of(Team::Gale));
    assert!(brute.is_foe_of(Team::Tide));
    assert!(brute.is_foe_of(Team::Gale));
    assert!(Damageable::can_be_damaged_by(brute, Team::Tide));
    assert!(Damageable::can_be_damaged_by(brute, Team::Gale));

    let brute_id = brute.id;
    let brute_pos = brute.position;
    let initial_hp = brute.health;

    // Tide hero hits brute.
    let tide_id = game.hero.instance;
    game.hero.position = brute_pos + Vec3::new(1.8, 0.3, 0.0);
    game.hero.facing = Vec3::NEG_X;
    for _ in 0..35 {
        game.step_campaign([
            (
                tide_id,
                MatchCommand::Aim {
                    direction: [-1.0, 0.0, 0.0],
                },
            ),
            (tide_id, MatchCommand::BasicAttack),
        ]);
        if game.neutral(brute_id).unwrap().health < initial_hp {
            break;
        }
    }
    let after_tide = game.neutral(brute_id).unwrap().health;
    assert!(after_tide < initial_hp, "Tide should damage neutral unit");

    // Gale hero also hits brute.
    let gale_id = game.enemy.instance;
    game.enemy.position = brute_pos + Vec3::new(-1.8, 0.3, 0.0);
    game.enemy.facing = Vec3::X;
    for _ in 0..35 {
        game.step_campaign([
            (
                gale_id,
                MatchCommand::Aim {
                    direction: [1.0, 0.0, 0.0],
                },
            ),
            (gale_id, MatchCommand::BasicAttack),
        ]);
        if game.neutral(brute_id).unwrap().health < after_tide {
            break;
        }
    }
    let after_gale = game.neutral(brute_id).unwrap().health;
    assert!(after_gale < after_tide, "Gale should damage neutral unit");
}

#[test]
fn camp_aggros_leashes_past_radius_and_regenerates_rapidly_to_full() {
    let mut game = campaign_game("camp-leash-reset");
    assert!(game.force_spawn_camp(CampId(5))); // Reef Brute (leash_radius 9.5m)
    let brute = game
        .neutrals()
        .into_iter()
        .find(|u| u.camp == CampId(5))
        .unwrap();
    let brute_id = brute.id;
    let home = brute.home;
    let max_hp = brute.max_health;

    // Engage brute with Tide hero and damage it.
    let tide_id = game.hero.instance;
    game.hero.position = home + Vec3::new(2.0, 0.3, 0.0);
    game.hero.facing = Vec3::NEG_X;
    for _ in 0..45 {
        game.step_campaign([
            (
                tide_id,
                MatchCommand::Aim {
                    direction: [-1.0, 0.0, 0.0],
                },
            ),
            (tide_id, MatchCommand::BasicAttack),
        ]);
    }
    let damaged_hp = game.neutral(brute_id).unwrap().health;
    assert!(damaged_hp < max_hp);
    assert_eq!(game.neutral(brute_id).unwrap().aggro_target, Some(tide_id));

    // Hero runs well outside leash radius + drop buffer -> brute enters leashing and regenerates.
    game.hero.position = home + Vec3::new(25.0, 0.3, 0.0);
    let mut saw_leashing = false;
    for _ in 0..360 {
        game.tick(MATCH_TICK_SECONDS);
        let unit = game.neutral(brute_id).unwrap();
        if unit.leashing {
            saw_leashing = true;
        }
        if saw_leashing && !unit.leashing && (unit.health - max_hp).abs() < 0.01 {
            break;
        }
    }
    assert!(saw_leashing, "camp unit must enter leashing state");
    let reset = game.neutral(brute_id).unwrap();
    assert!(!reset.leashing);
    assert_eq!(reset.aggro_target, None);
    assert!((reset.health - max_hp).abs() < 0.01);
    assert!(reset.position.distance(home) <= 0.7);
}

#[test]
fn camp_clear_grants_stat_contributor_buff_expires_and_respawns() {
    let mut game = campaign_game("camp-buff-respawn");
    assert!(game.force_spawn_camp(CampId(1))); // Tide Gale Wisp Choir -> GaleCrest

    let base_stats = game.hero.effective_stats();
    kill_all_camp_units(&mut game, CampId(1), true);

    assert!(
        game.hero.has_camp_buff(CampBuffKind::GaleCrest),
        "clearing Gale Wisp Choir must grant GaleCrest"
    );
    let buffed_stats = game.hero.effective_stats();
    assert!(buffed_stats.mana_regen > base_stats.mana_regen + 5.0);
    assert!(buffed_stats.cooldown_haste >= base_stats.cooldown_haste + 20.0);

    let camp = game
        .camps()
        .iter()
        .find(|c| c.site.id == CampId(1))
        .unwrap();
    let respawn_at = match camp.lifecycle {
        CampLifecycle::Respawning { respawn_at } => respawn_at,
        other => panic!("expected Respawning, got {other:?}"),
    };

    // Advance past GaleCrest 120s duration -> buff expires cleanly.
    for _ in 0..130 {
        game.tick(1.0);
    }
    assert!(
        !game.hero.has_camp_buff(CampBuffKind::GaleCrest),
        "GaleCrest must expire after duration"
    );
    assert!((game.hero.effective_stats().cooldown_haste - base_stats.cooldown_haste).abs() < 0.01);

    // Advance past respawn_at (180s) -> camp respawns with 3 wisps.
    while game.time < respawn_at + 1.0 {
        game.tick(1.0);
    }
    let camp = game
        .camps()
        .iter()
        .find(|c| c.site.id == CampId(1))
        .unwrap();
    assert_eq!(camp.lifecycle, CampLifecycle::Alive);
    assert_eq!(camp.units.len(), 3);
}

#[test]
fn reef_might_buff_applies_on_hit_slow_and_transfers_on_pvp_death() {
    let mut game = campaign_game("reef-might-transfer");
    assert!(game.force_spawn_camp(CampId(5))); // Tide Reef Brute -> ReefMight
    kill_all_camp_units(&mut game, CampId(5), true);
    assert!(game.hero.has_camp_buff(CampBuffKind::ReefMight));

    // Verify StatContributor adds attack damage & AP scale.
    let mut mods = StatModifiers::default();
    CampBuffKind::ReefMight.contribute_stats(&mut mods);
    assert!(mods.flat_attack_damage > 0.0);
    assert!(mods.ability_power_mult > 0.0);

    // Tide hero with ReefMight hits enemy hero -> enemy hero becomes slowed.
    let tide_id = game.hero.instance;
    let gale_id = game.enemy.instance;
    game.hero.position = Vec3::new(0.0, 1.0, 0.0);
    game.enemy.position = Vec3::new(1.6, 1.0, 0.0);
    game.hero.facing = Vec3::X;
    let mut enemy_slowed = false;
    for _ in 0..40 {
        game.step_campaign([
            (
                tide_id,
                MatchCommand::Aim {
                    direction: [1.0, 0.0, 0.0],
                },
            ),
            (tide_id, MatchCommand::BasicAttack),
        ]);
        if game.enemy.cc_mask().slowed {
            enemy_slowed = true;
            break;
        }
    }
    assert!(enemy_slowed, "ReefMight basic attack must slow target");

    // Enemy kills Tide hero -> ReefMight transfers to enemy hero with CampBuffGranted(transferred=true).
    game.hero.health = 10.0;
    game.enemy.facing = Vec3::NEG_X;
    let mut saw_transfer_event = false;
    for _ in 0..60 {
        game.step_campaign([
            (
                gale_id,
                MatchCommand::Aim {
                    direction: [-1.0, 0.0, 0.0],
                },
            ),
            (gale_id, MatchCommand::BasicAttack),
        ]);
        if game.events.iter().any(|ev| {
            matches!(
                ev,
                SimEvent::CampBuffGranted {
                    kind: CampBuffKind::ReefMight,
                    transferred: true,
                    ..
                }
            )
        }) {
            saw_transfer_event = true;
            break;
        }
    }
    assert!(
        saw_transfer_event,
        "PvP kill should emit CampBuffGranted(transferred=true)"
    );
    assert!(!game.hero.has_camp_buff(CampBuffKind::ReefMight));
    assert!(game.enemy.has_camp_buff(CampBuffKind::ReefMight));
}

#[test]
fn tempest_leviathan_is_hard_cc_immune_while_minor_camps_accept_cc() {
    let mut game = campaign_game("boss-cc-immunity");
    // Advance to 725s so Tempest Eye evolves into Tempest Leviathan.
    game.time = 724.0;
    game.tick(1.0);
    assert_eq!(game.boss_pit_phase(), Some(BossPitPhase::TempestLeviathan));

    let leviathan = game
        .neutrals()
        .into_iter()
        .find(|u| u.kind == NeutralKind::TempestLeviathan)
        .expect("Tempest Leviathan spawned at 12:00");
    assert!(leviathan.cc_mask().cc_immune);

    // Verify CrowdControllable blocks hard CC on Tempest Leviathan.
    let mut leviathan_clone = leviathan.clone();
    assert_eq!(
        leviathan_clone.apply_cc(CcKind::Stun, 2.0),
        CcOutcome::BlockedByImmunity
    );
    assert_eq!(
        leviathan_clone.apply_cc(CcKind::Root, 2.0),
        CcOutcome::BlockedByImmunity
    );
    assert_eq!(
        leviathan_clone.apply_cc(CcKind::Silence, 2.0),
        CcOutcome::BlockedByImmunity
    );

    // Minor camp (Reef Brute) accepts hard CC cleanly and gets stunned by Brann's Shockwave.
    assert!(game.force_spawn_camp(CampId(5)));
    let brute = game
        .neutrals()
        .into_iter()
        .find(|u| u.camp == CampId(5))
        .unwrap();
    let brute_pos = brute.position;
    let brute_id = brute.id;
    let mut brute_clone = brute.clone();
    assert!(matches!(
        brute_clone.apply_cc(CcKind::Stun, 1.0),
        CcOutcome::Applied { .. }
    ));

    // Cast BrannShockwave next to Reef Brute -> damages and stuns the neutral creep!
    let tide_id = game.hero.instance;
    game.hero.level = 6;
    game.hero.skill_points = 1;
    game.hero.mana = game.hero.effective_stats().max_mana;
    game.hero.position = brute_pos + Vec3::new(1.5, 0.3, 0.0);
    game.step_campaign([
        (
            tide_id,
            MatchCommand::RankUp {
                ability: AbilityId::BrannShockwave,
            },
        ),
        (
            tide_id,
            MatchCommand::Cast {
                ability: AbilityId::BrannShockwave,
            },
        ),
    ]);
    let mut stunned = false;
    for _ in 0..60 {
        game.tick(MATCH_TICK_SECONDS);
        if game.neutral(brute_id).is_some_and(|u| u.cc_mask().stunned) {
            stunned = true;
            break;
        }
    }
    assert!(stunned, "Brann Shockwave inner ring should stun Reef Brute");
}

#[test]
fn tempest_eye_squall_herald_summons_barge_and_tempest_leviathan_grants_team_buff_and_dual_bridges()
{
    let mut game = campaign_game("boss-evolution-rewards");

    // 1. Early/Mid phase (180s): Squall Herald spawns.
    game.time = 179.5;
    game.tick(1.0);
    assert_eq!(game.boss_pit_phase(), Some(BossPitPhase::SquallHerald));
    assert!(
        game.neutrals()
            .iter()
            .any(|u| u.kind == NeutralKind::SquallHerald),
        "Squall Herald should spawn at 180s"
    );

    // Slay Squall Herald -> summons Campaign Storm Barge!
    kill_all_camp_units(&mut game, CampId(0), true);
    assert!(
        game.campaign_barge().is_some(),
        "Slaying Squall Herald must summon a Storm Barge siege ram"
    );

    // 2. Late phase (720s): Tempest Eye evolves to Tempest Leviathan.
    game.time = 719.5;
    game.tick(1.0);
    assert_eq!(game.boss_pit_phase(), Some(BossPitPhase::TempestLeviathan));
    assert!(
        game.neutrals()
            .iter()
            .any(|u| u.kind == NeutralKind::TempestLeviathan),
        "Tempest Leviathan should spawn at 720s"
    );

    // Slay Tempest Leviathan -> team-wide TempestBanner + 45s dual Storm Bridge override!
    kill_all_camp_units(&mut game, CampId(0), true);
    assert!(
        game.dual_bridge_override_active(),
        "Slaying Tempest Leviathan must activate 45s dual Storm Bridge override"
    );
    assert!(game.dual_bridge_override_remaining() > 40.0);
    let buffed_allies = game
        .heroes()
        .filter(|h| h.team == Team::Tide && h.has_camp_buff(CampBuffKind::TempestBanner))
        .count();
    assert_eq!(
        buffed_allies, CAMPAIGN_TEAM_SIZE,
        "all living Tide heroes must receive TempestBanner"
    );
    assert!(
        game.objective_events().iter().any(|ev| matches!(
            ev.kind,
            crosswinds_sim::ObjectiveKind::CampClaimed {
                kind: NeutralKind::TempestLeviathan,
                team: Team::Tide,
                ..
            }
        )),
        "Tempest Leviathan claim should be recorded in ObjectiveLog"
    );
}

#[test]
fn unscouted_minor_camp_timer_updates_only_after_enemy_scouts_empty_pit() {
    let mut game = campaign_game("pit-timer-scouting");
    assert!(game.force_spawn_camp(CampId(1)));
    let camp_pos = Vec3::from_array(
        game.camps()
            .iter()
            .find(|c| c.site.id == CampId(1))
            .unwrap()
            .site
            .position,
    );

    // Tide clears CampId(1) while all Gale heroes remain far away at Gale spawn.
    kill_all_camp_units(&mut game, CampId(1), true);

    let tide_timer = game
        .camp_timers_for_team(Some(Team::Tide))
        .into_iter()
        .find(|t| t.camp == CampId(1))
        .unwrap();
    assert!(matches!(
        tide_timer.status,
        CampTimerStatus::Respawning { .. }
    ));

    let gale_timer_before = game
        .camp_timers_for_team(Some(Team::Gale))
        .into_iter()
        .find(|t| t.camp == CampId(1))
        .unwrap();
    assert_eq!(
        gale_timer_before.status,
        CampTimerStatus::Alive,
        "unscouted minor camp must still look Alive to enemy team"
    );

    // Gale walks near the empty pit -> timer updates to Respawning.
    game.enemy.position = camp_pos + Vec3::new(3.0, 1.0, 0.0);
    game.tick(MATCH_TICK_SECONDS);
    let gale_timer_after = game
        .camp_timers_for_team(Some(Team::Gale))
        .into_iter()
        .find(|t| t.camp == CampId(1))
        .unwrap();
    assert!(matches!(
        gale_timer_after.status,
        CampTimerStatus::Respawning { .. }
    ));
}

#[test]
fn jungle_camp_simulation_is_deterministic_for_identical_seed() {
    let run = || {
        let mut game = campaign_game("deterministic-jungle-seed");
        game.time = 34.5;
        for _ in 0..120 {
            game.tick(MATCH_TICK_SECONDS);
        }
        let snapshot: Vec<(u32, CampId, NeutralKind, [f32; 3], f32)> = game
            .neutrals()
            .into_iter()
            .map(|u| (u.id, u.camp, u.kind, u.position.to_array(), u.health))
            .collect();
        let _ = TeamRole::Jungler;
        snapshot
    };
    let a = run();
    let b = run();
    assert!(!a.is_empty(), "camps should spawn at 35s");
    assert_eq!(a, b, "jungle simulation must be bit-deterministic");
}

#[test]
fn campaign_barge_respects_ram_cooldown_and_emits_death_on_lethal_recoil() {
    let mut game = campaign_game("barge-ram-cooldown");
    game.time = 179.5;
    game.tick(1.0);
    kill_all_camp_units(&mut game, CampId(0), true);
    assert!(game.campaign_barge().is_some());

    // Position the summoned Tide barge right next to a live Gale tower.
    let (tower_id, tower_pos, initial_tower_hp) = game
        .towers()
        .iter()
        .find(|t| t.team == Team::Gale && t.is_alive())
        .map(|t| (t.id, t.position, t.health))
        .expect("Gale tower");
    game.campaign_barge_mut().unwrap().body.position = tower_pos + Vec3::new(1.0, 0.0, 0.0);

    // Tick 1: first ram hits for 150 and puts ram on cooldown (2.5s), leaving 45% barge HP.
    game.tick(MATCH_TICK_SECONDS);
    let hp_after_first = game
        .towers()
        .iter()
        .find(|t| t.id == tower_id)
        .unwrap()
        .health;
    assert!(
        (initial_tower_hp - hp_after_first - 150.0).abs() < 0.01,
        "first ram should deal exactly 150 damage (was {} -> {})",
        initial_tower_hp,
        hp_after_first
    );
    assert!(
        game.campaign_barge().is_some(),
        "barge should survive first ram at 45% HP"
    );

    // Tick 2 (16.7ms later): must NOT double-ram while on cooldown!
    game.tick(MATCH_TICK_SECONDS);
    let hp_after_second_tick = game
        .towers()
        .iter()
        .find(|t| t.id == tower_id)
        .unwrap()
        .health;
    assert_eq!(
        hp_after_second_tick, hp_after_first,
        "barge must not double-ram tower on consecutive 60Hz tick"
    );

    // Advance past 2.5s ram cooldown -> second ram lands and lethal recoil emits SimEvent::Death!
    let mut saw_barge_death = false;
    for _ in 0..200 {
        game.tick(MATCH_TICK_SECONDS);
        if game.events.iter().any(|ev| {
            matches!(
                ev,
                SimEvent::Death(death)
                    if matches!(death.victim, crosswinds_sim::Combatant::Barge { .. })
            )
        }) {
            saw_barge_death = true;
            break;
        }
    }
    assert!(
        saw_barge_death,
        "lethal tower recoil must emit SimEvent::Death for CampaignBarge"
    );
    assert!(game.campaign_barge().is_none());
}

#[test]
fn closed_pushable_wall_blocks_scouting_empty_camp_pit() {
    let mut game = campaign_game("wall-blocks-pit-scout");
    assert!(game.force_spawn_camp(CampId(5))); // Tide Reef Brute behind Breach Gate
    let pit_pos = Vec3::from_array(
        game.camps()
            .iter()
            .find(|c| c.site.id == CampId(5))
            .unwrap()
            .site
            .position,
    );

    // Tide clears Reef Brute while Gale stays far away.
    kill_all_camp_units(&mut game, CampId(5), true);
    assert_eq!(
        game.camp_timers_for_team(Some(Team::Gale))
            .into_iter()
            .find(|t| t.camp == CampId(5))
            .unwrap()
            .status,
        CampTimerStatus::Alive
    );

    // Place a pushable wall flush on the amphitheater deck between Gale hero and the empty pit.
    let wall_center = pit_pos + Vec3::new(3.5, 2.0, 0.0);
    assert!(
        game.add_pushable_wall(
            crosswinds_sim::TerrainBox {
                center: wall_center.to_array(),
                size: [1.2, 4.0, 4.0],
            },
            0.12,
        )
        .is_some()
    );
    game.enemy.position = pit_pos + Vec3::new(7.0, 1.0, 0.0);
    game.tick(MATCH_TICK_SECONDS);
    assert_eq!(
        game.camp_timers_for_team(Some(Team::Gale))
            .into_iter()
            .find(|t| t.camp == CampId(5))
            .unwrap()
            .status,
        CampTimerStatus::Alive,
        "closed pushable wall must block scouting an empty camp pit"
    );

    // Move Gale past the wall with clear LOS -> now Gale scouts the empty pit!
    game.enemy.position = pit_pos + Vec3::new(1.5, 1.0, 0.0);
    game.tick(MATCH_TICK_SECONDS);
    assert!(matches!(
        game.camp_timers_for_team(Some(Team::Gale))
            .into_iter()
            .find(|t| t.camp == CampId(5))
            .unwrap()
            .status,
        CampTimerStatus::Respawning { .. }
    ));
}

#[test]
fn non_pvp_hero_execution_clears_camp_buffs_immediately() {
    let mut game = campaign_game("non-pvp-clears-buff");
    assert!(game.force_spawn_camp(CampId(1)));
    kill_all_camp_units(&mut game, CampId(1), true);
    assert!(game.hero.has_camp_buff(CampBuffKind::GaleCrest));

    // Spawn Reef Brute and let it execute Tide hero at low HP (neutral execution, non-PvP).
    assert!(game.force_spawn_camp(CampId(5)));
    let brute = game
        .neutrals()
        .into_iter()
        .find(|u| u.camp == CampId(5))
        .unwrap();
    let brute_pos = brute.position;
    let tide_id = game.hero.instance;
    game.hero.position = brute_pos + Vec3::new(1.6, 0.3, 0.0);
    game.hero.facing = Vec3::NEG_X;
    // Aggro the brute, then drop hero HP so the brute kills the hero.
    for _ in 0..25 {
        game.step_campaign([
            (
                tide_id,
                MatchCommand::Aim {
                    direction: [-1.0, 0.0, 0.0],
                },
            ),
            (tide_id, MatchCommand::BasicAttack),
        ]);
    }
    game.hero.health = 5.0;
    for _ in 0..120 {
        game.tick(MATCH_TICK_SECONDS);
        if !game.hero.is_alive() {
            break;
        }
    }
    assert!(
        !game.hero.is_alive(),
        "Reef Brute should execute low-HP hero"
    );
    assert!(
        !game.hero.has_camp_buff(CampBuffKind::GaleCrest),
        "camp buffs must clear immediately on non-PvP execution before respawn"
    );
}
