mod common;

use std::num::NonZeroU16;

use crosswinds_sim::{
    AnchorState, Combatant, Death, HeroId, HeroInstanceId, MATCH_TICK_SECONDS, MatchCommand,
    MatchOutcome, MatchState, SimEvent, Team,
    modes::arena::{ArenaScore, ArenaScoreEvent, ArenaTickets, ArenaTuning, BargeStatus},
};
use glam::Vec3;

fn hero(team: Team) -> Combatant {
    Combatant::Hero {
        id: HeroInstanceId(if team == Team::Tide { 0 } else { 5 }),
        hero: HeroId::Sable,
        team,
    }
}

fn defeat(killer: Combatant, victim: Combatant) -> ArenaScoreEvent {
    ArenaScoreEvent::Defeat(Death {
        killer,
        victim,
        position: Vec3::ZERO,
    })
}

fn score_with(tickets: u16) -> ArenaScore {
    ArenaScore::new(ArenaTuning {
        starting_tickets: NonZeroU16::new(tickets).unwrap(),
        ..ArenaTuning::default()
    })
}

#[test]
fn hero_defeats_credited_minion_kills_and_gate_arrivals_cost_their_own_amounts() {
    let mut score = score_with(250);
    let hero_defeat = defeat(hero(Team::Tide), hero(Team::Gale));
    let minion_defeat = defeat(
        hero(Team::Tide),
        Combatant::Minion {
            team: Team::Gale,
            id: 1,
        },
    );
    let minion_skirmish = defeat(
        Combatant::Minion {
            team: Team::Gale,
            id: 2,
        },
        Combatant::Minion {
            team: Team::Tide,
            id: 3,
        },
    );
    let gate = ArenaScoreEvent::MinionAtGate {
        id: 2,
        team: Team::Gale,
    };
    assert_eq!(
        score.resolve_tick([hero_defeat, minion_defeat, minion_skirmish, gate]),
        MatchOutcome::InProgress
    );
    assert_eq!(
        score.tickets(),
        ArenaTickets {
            tide: 248,
            gale: 244,
            sudden_death: false
        }
    );
}

#[test]
fn duplicate_events_do_not_charge_twice_and_combat_precedes_arrivals() {
    let mut score = score_with(250);
    let hero_defeat = defeat(hero(Team::Tide), hero(Team::Gale));
    let gate = ArenaScoreEvent::MinionAtGate {
        id: 4,
        team: Team::Gale,
    };
    let blocked_gate = ArenaScoreEvent::MinionAtGate {
        id: 5,
        team: Team::Gale,
    };
    let killed_at_gate = defeat(
        hero(Team::Tide),
        Combatant::Minion {
            id: 5,
            team: Team::Gale,
        },
    );
    score.resolve_tick([
        hero_defeat,
        hero_defeat,
        gate,
        gate,
        blocked_gate,
        killed_at_gate,
        killed_at_gate,
    ]);
    score.resolve_tick([gate, blocked_gate, killed_at_gate]);
    assert_eq!(
        score.tickets(),
        ArenaTickets {
            tide: 248,
            gale: 244,
            sudden_death: false
        }
    );

    // The same hero can die again after respawning.
    score.resolve_tick([hero_defeat]);
    assert_eq!(score.tickets().gale, 239);
}

#[test]
fn simultaneous_zero_waits_for_a_later_unilateral_hero_defeat_or_gate() {
    let lost_tide = defeat(hero(Team::Gale), hero(Team::Tide));
    let lost_gale = defeat(hero(Team::Tide), hero(Team::Gale));
    for opening in [[lost_tide, lost_gale], [lost_gale, lost_tide]] {
        let mut score = score_with(3);
        assert_eq!(score.resolve_tick(opening), MatchOutcome::InProgress);
        assert_eq!(
            score.tickets(),
            ArenaTickets {
                tide: 0,
                gale: 0,
                sudden_death: true
            }
        );
        let minion_defeat = defeat(
            hero(Team::Tide),
            Combatant::Minion {
                team: Team::Gale,
                id: 1,
            },
        );
        assert_eq!(
            score.resolve_tick([minion_defeat]),
            MatchOutcome::InProgress
        );
        assert_eq!(
            score.resolve_tick([lost_tide, lost_gale]),
            MatchOutcome::InProgress
        );
        let gate = ArenaScoreEvent::MinionAtGate {
            id: 2,
            team: Team::Tide,
        };
        assert_eq!(
            score.resolve_tick([gate, lost_tide]),
            MatchOutcome::InProgress
        );
        assert_eq!(score.resolve_tick([gate]), MatchOutcome::InProgress);
        let later_gate = ArenaScoreEvent::MinionAtGate {
            id: 3,
            team: Team::Tide,
        };
        assert_eq!(score.resolve_tick([later_gate]), MatchOutcome::TideVictory);
        assert_eq!(score.resolve_tick([lost_tide]), MatchOutcome::TideVictory);
    }
    let mut score = score_with(3);
    score.resolve_tick([lost_tide, lost_gale]);
    assert_eq!(score.resolve_tick([lost_tide]), MatchOutcome::GaleVictory);
}

#[test]
fn an_arena_match_uses_its_combat_events_and_ignores_core_health_for_victory() {
    let mut game = MatchState::arena_on_map(
        [HeroId::Brann; 5],
        [HeroId::Sable; 5],
        common::arena(),
        ArenaTuning {
            starting_tickets: NonZeroU16::new(5).unwrap(),
            ..ArenaTuning::default()
        },
    );
    assert_eq!(game.heroes().count(), 10);
    game.tide_core = 0.0;
    game.tick(1.0 / 60.0);
    assert_eq!(game.outcome, MatchOutcome::InProgress);
    game.hero.position = Vec3::new(-1.0, 1.0, -4.8);
    game.enemy.position = game.hero.position + Vec3::X * 2.0;
    game.enemy.health = 1.0;
    assert!(game.attack());
    game.tick(game.hero.definition.attack_windup);
    assert_eq!(game.outcome, MatchOutcome::TideVictory);
    assert_eq!(game.arena_tickets().unwrap().gale, 0);
}

#[test]
fn bellring_spawn_guards_hurt_intruders_and_survive_return_fire() {
    let mut game = MatchState::arena([HeroId::Brann; 5], [HeroId::Sable; 5]);
    let guard = game
        .towers()
        .iter()
        .find(|tower| tower.team == Team::Gale)
        .unwrap();
    let original_health = guard.health;
    let guard_id = guard.id;
    game.hero.position = guard.position + Vec3::NEG_X * 1.8 + Vec3::Y * 0.1;
    assert!(game.attack());
    let hits_hero = (0..70).any(|_| {
        game.tick(MATCH_TICK_SECONDS);
        game.events.iter().any(|event| {
            matches!(event, SimEvent::Damage(hit)
                if hit.source == (Combatant::Tower { id: guard_id, team: Team::Gale })
                && matches!(hit.target, Combatant::Hero { id, .. } if id == game.hero.instance))
        })
    });
    assert!(hits_hero);
    assert_eq!(game.towers()[guard_id as usize].health, original_health);
}

#[test]
fn heroes_start_with_points_gain_passive_xp_and_respawn_on_the_same_wave() {
    let mut game = MatchState::arena([HeroId::Sable; 5], [HeroId::Ione; 5]);
    assert!(
        game.heroes()
            .all(|hero| hero.skill_points == 3 && hero.level == 5)
    );
    game.hero.health = 0.0;
    game.tick(1.0);
    game.enemy.health = 0.0;
    game.tick(3.0);
    assert_eq!(game.hero.respawn_time_remaining(game.time), 4.0);
    assert_eq!(game.enemy.respawn_time_remaining(game.time), 4.0);
    assert!(game.heroes().all(|hero| hero.xp == 32.0));
    game.tick(3.9);
    assert_eq!((game.hero.health, game.enemy.health), (0.0, 0.0));
    game.tick(0.11);
    assert!(game.hero.health > 0.0 && game.enemy.health > 0.0);
    assert!(game.events.contains(&SimEvent::HeroRespawned(Team::Tide)));
    assert!(game.events.contains(&SimEvent::HeroRespawned(Team::Gale)));
}

#[test]
fn a_closed_bellring_bridge_keeps_its_crossing_support_for_heroes_already_on_it() {
    let mut game = MatchState::arena([HeroId::Sable; 5], [HeroId::Sable; 5]);
    let map = game.terrain();
    let start = Vec3::new(-10.0, 1.0, -16.0);
    game.tick(30.0);
    assert_eq!(game.anchor, AnchorState::Cooling { remaining: 2.0 });
    assert!(map.predict_hero_movement(start, Vec3::X, 1.5, 1.0, false).x < -9.0);
    game.tick(2.0);
    assert!(game.events.contains(&SimEvent::AnchorOpened));
    let middle = map.predict_hero_movement(start, Vec3::X, 1.5, 1.0, game.anchor.is_open());
    assert!(map.on_bridge(middle));
    game.hero.position = middle;
    game.tick(18.0);
    assert!(game.events.contains(&SimEvent::AnchorClosed));
    assert!(!game.anchor.is_open());
    assert!(game.shortcut_active());
    let landing = map.predict_hero_movement(middle, Vec3::X, 1.7, 1.0, false);
    assert!(
        landing.x >= 10.0 && !map.on_bridge(landing),
        "landing={landing:?}"
    );
}

#[test]
fn barge_contests_and_escort_changes_are_independent_of_bridge_openings() {
    let mut game = MatchState::arena([HeroId::Sable; 5], [HeroId::Sable; 5]);
    game.hero.position = Vec3::Y;
    game.enemy.position = Vec3::Y + Vec3::Z * 2.0;
    game.tick(110.0);
    assert_eq!(
        game.arena_barge(),
        Some(BargeStatus::Available {
            claiming: None,
            progress: 0.0,
            contested: true
        })
    );
    game.enemy.position = game.terrain().hero_spawn(Team::Gale);
    game.tick(4.0);
    let Some(BargeStatus::UnderTow {
        position,
        team: Team::Tide,
        ..
    }) = game.arena_barge()
    else {
        panic!("Tide failed to take the barge");
    };
    game.hero.position = game.terrain().hero_spawn(Team::Tide);
    game.tick(1.0);
    assert!(matches!(game.arena_barge(), Some(BargeStatus::UnderTow {
        position: current, escorted: false, ..
    }) if current == position));
    game.hero.position = Vec3::Y;
    game.enemy.position = Vec3::Y + Vec3::Z * 2.0;
    game.tick(1.0);
    assert!(matches!(game.arena_barge(), Some(BargeStatus::UnderTow {
        position: current, escorted: true, contested: true, ..
    }) if current == position));
    game.enemy.position = game.terrain().hero_spawn(Team::Gale);
    let before = game.arena_tickets().unwrap().gale;
    for _ in 0..32 {
        let Some(BargeStatus::UnderTow { position, .. }) = game.arena_barge() else {
            break;
        };
        game.hero.position = Vec3::from_array(position) + Vec3::Z;
        game.tick(0.5);
    }
    assert!(matches!(
        game.arena_barge(),
        Some(BargeStatus::Waiting { .. })
    ));
    assert_eq!(game.arena_tickets().unwrap().gale, before - 18);
    game.tick(0.1);
    assert_eq!(game.arena_tickets().unwrap().gale, before - 18);
}

#[test]
fn enemies_can_destroy_the_barge_with_standard_projectiles() {
    let mut game = MatchState::arena([HeroId::Sable; 5], [HeroId::Sable; 5]);
    game.hero.position = Vec3::Y;
    game.tick(110.0);
    game.tick(4.0);
    let Some(BargeStatus::UnderTow { id, position, .. }) = game.arena_barge() else {
        panic!("missing barge");
    };
    game.hero.position = game.terrain().hero_spawn(Team::Tide);
    game.enemy.position = Vec3::new(0.0, 1.0, 3.0);
    let attacker = game.enemy.instance;
    let before = game.arena_tickets().unwrap().gale;
    let destroyed = (0..900).any(|_| {
        game.step_campaign([
            (attacker, MatchCommand::AimAt { point: position }),
            (attacker, MatchCommand::BasicAttack),
        ]);
        game.events.iter().any(|event| match event {
            SimEvent::Death(death) => {
                death.victim
                    == (Combatant::Barge {
                        team: Team::Tide,
                        id,
                    })
            }
            _ => false,
        })
    });
    assert!(destroyed);
    assert!(!matches!(
        game.arena_barge(),
        Some(BargeStatus::UnderTow { .. })
    ));
    assert_eq!(game.arena_tickets().unwrap().gale, before);
}

#[test]
#[ignore = "plays two complete five-on-five bot matches at production ticket totals"]
fn bellring_bot_playtests_with_and_without_the_barge() {
    for with_barge in [false, true] {
        let mut game = MatchState::arena_practice(HeroId::Sable);
        game.give_control_to_bot(game.hero.instance);
        if !with_barge {
            game.disable_arena_barge();
        }
        let mut crossed = [false; 2];
        let mut engaged = [false; 2];
        let mut saw_tow = false;
        for _ in 0..crosswinds_sim::MATCH_TICK_HZ * 60 * 20 {
            game.step_campaign([]);
            for hero in game.heroes() {
                let index = usize::from(hero.team == Team::Gale);
                crossed[index] |= game.terrain().on_bridge(hero.position);
                engaged[index] |= hero.stats.kills > 0 || hero.stats.minion_kills > 0;
            }
            saw_tow |= matches!(game.arena_barge(), Some(BargeStatus::UnderTow { .. }));
            if game.outcome != MatchOutcome::InProgress {
                break;
            }
        }
        println!(
            "barge={with_barge}: time={:.1}s {:?} {:?}, crossings {crossed:?}, combat {engaged:?}, tow {saw_tow}",
            game.time,
            game.outcome,
            game.arena_tickets().unwrap()
        );
        assert_ne!(game.outcome, MatchOutcome::InProgress);
        assert_eq!(engaged, [true, true]);
        assert_eq!(crossed, [true, true]);
        assert!(
            (600.0..=900.0).contains(&game.time),
            "Arena finished at {:.1}s",
            game.time
        );
        assert_eq!(saw_tow, with_barge);
    }
}
