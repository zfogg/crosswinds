mod common;

use std::collections::HashSet;
use std::num::NonZeroU16;

use crosswinds_sim::{
    AnchorState, Combatant, HeroId, MATCH_TICK_HZ, MatchCommand, MatchOutcome, MatchState, Player,
    RandomSeed, SimEvent, StatusEffect, Team, TeamRole, Terrain,
    modes::arena::{ArenaTuning, BargeStatus},
};
use glam::Vec3;

const DT: f32 = 1.0 / 60.0;

#[test]
fn bot_shoots_through_the_normal_projectile_loop() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    game.hero.position = Vec3::new(1.0, 1.0, 0.0);
    let player_aim = game.hero.aim_direction();
    let hit = (0..60 * 6).any(|_| {
        game.tick(DT);
        game.events.iter().any(|event| {
            matches!(event, SimEvent::Damage(hit)
                if hit.source == (Combatant::Hero { id: crosswinds_sim::TeamRole::Top.hero(Team::Gale), team: Team::Gale, hero: HeroId::Sable })
                && hit.target == (Combatant::Hero { id: crosswinds_sim::HeroInstanceId(0), team: Team::Tide, hero: HeroId::Sable }))
        })
    });
    assert!(hit);
    assert_eq!(game.hero.aim_direction(), player_aim);
}

#[test]
fn bot_windup_announces_the_direction_of_the_released_bolt() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    game.hero.position = Vec3::new(1.0, 1.0, 0.0);
    let mut direction = None;
    for _ in 0..60 * 6 {
        game.tick(DT);
        if game.events.iter().any(|event| {
            matches!(
                event,
                SimEvent::AttackStarted {
                    source: Combatant::Hero {
                        team: Team::Gale,
                        ..
                    },
                    ..
                }
            )
        }) {
            let windup = game.basic_windup(Team::Gale, 0.0).unwrap();
            assert!(windup.progress < 0.2);
            assert!(game.basic_windup(Team::Tide, 0.0).is_none());
            direction = Some(windup.direction);
        }
        if game.events.iter().any(|event| {
            matches!(
                event,
                SimEvent::AttackReleased {
                    source: Combatant::Hero {
                        team: Team::Gale,
                        ..
                    },
                    ..
                }
            )
        }) {
            let shot = game
                .projectile_frames()
                .find(|shot| shot.team == Team::Gale)
                .unwrap();
            assert_eq!(Vec3::from_array(shot.direction), direction.unwrap());
            assert!(game.basic_windup(Team::Gale, 0.0).is_none());
            return;
        }
    }
    panic!("the bot never released its basic attack");
}

#[test]
fn bot_leads_a_player_strafing_across_its_aim() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    game.hero.position = Vec3::new(1.0, 1.0, -3.5);
    for _ in 0..228 {
        game.tick(DT);
    }
    let hit = (0..48).any(|_| {
        assert!(game.apply_command(MatchCommand::Move {
            direction: Vec3::Z.to_array(),
        }));
        game.tick(DT);
        game.events.iter().any(|event| {
            matches!(event, SimEvent::Damage(hit)
                if matches!(hit.source, Combatant::Hero { team: Team::Gale, .. })
                && matches!(hit.target, Combatant::Hero { team: Team::Tide, .. }))
        })
    });
    assert!(hit, "the bot's first shot missed a steady strafe");
}

#[test]
fn wounded_bot_retreats_to_its_core_and_recovers() {
    let mut game = MatchState::on_map(HeroId::Brann, common::arena());
    game.enemy.health = 60.0;
    let start = game.enemy.position;
    for _ in 0..60 * 7 {
        game.tick(DT);
    }
    assert!(
        game.enemy.position.x > start.x + 5.0,
        "bot stopped at {} with {} HP",
        game.enemy.position,
        game.enemy.health
    );
    assert!(game.enemy.health > 60.0);
}

#[test]
fn bot_attacks_the_wave_when_the_player_is_out_of_range() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    game.hero.position = Vec3::new(-19.0, 1.0, -8.0);
    game.anchor = AnchorState::Cooling { remaining: 20.0 };
    let farmed = (0..60 * 14).any(|_| {
        game.tick(DT);
        game.events.iter().any(|event| {
            matches!(event, SimEvent::Damage(hit)
            if matches!(hit.source, Combatant::Hero { team: Team::Gale, .. })
            && matches!(hit.target, Combatant::Minion { team: Team::Tide, .. }))
        })
    });
    assert_eq!(game.hero.health, game.hero.definition.health);
    assert!(farmed);
}

#[test]
fn bot_reaches_the_anchor_by_navigating_a_closed_crossing() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    game.hero.position = Vec3::new(-19.0, 1.0, -8.0);
    let site = common::arena().anchor();
    for _ in 0..60 * 20 {
        game.tick(DT);
        if game.anchor.is_open() {
            break;
        }
    }
    assert!(matches!(game.anchor, AnchorState::Open { .. }));
    assert!(
        game.enemy
            .position
            .distance(Vec3::from_array(site.position).with_y(1.0))
            <= site.radius
    );
}

#[test]
fn bot_can_replan_to_the_anchor_from_the_middle_of_a_gale_reach_causeway() {
    let map = crosswinds_sim::Terrain::gale_reach();
    let stormway = map.lanes.iter().find(|lane| lane.id == "stormway").unwrap();
    let mut game = MatchState::new(HeroId::Sable);
    let [a, b] = [stormway.waypoints[8], stormway.waypoints[9]].map(Vec3::from_array);
    game.enemy.position = a.lerp(b, 0.5) + Vec3::Y;
    for _ in 0..60 * 70 {
        game.tick(DT);
        if game.anchor.is_open() {
            break;
        }
    }
    assert!(
        game.anchor.is_open(),
        "the bot reached {} without capturing the anchor",
        game.enemy.position
    );
}

#[test]
fn five_v_five_gale_reach_bots_distribute_across_all_three_lanes_without_stalling() {
    let seed = RandomSeed::parse("gale-reach-5v5-lanes").unwrap();
    let roster = [
        HeroId::Brann,   // Top -> High Road
        HeroId::Kestral, // Jungler -> Roam / Anchor
        HeroId::Ione,    // Mid -> Stormway
        HeroId::Pip,     // Support -> Low Docks (escort ADC)
        HeroId::Sable,   // ADC -> Low Docks
    ];
    let mut game = MatchState::campaign_with_seed(roster, roster, seed);
    for team in [Team::Tide, Team::Gale] {
        for role in TeamRole::ALL {
            game.give_control_to_bot(role.hero(team));
        }
    }

    let map = Terrain::gale_reach();
    let lane_index_near = |pos: Vec3| -> usize {
        let mut best_lane = 1;
        let mut best_d2 = f32::INFINITY;
        for (idx, lane) in map.lanes.iter().enumerate() {
            for wp in &lane.waypoints {
                let d2 = Vec3::from_array(*wp).distance_squared(pos);
                if d2 < best_d2 {
                    best_d2 = d2;
                    best_lane = idx;
                }
            }
        }
        best_lane
    };

    let mut visited_high_road = [false; 2];
    let mut visited_stormway = [false; 2];
    let mut visited_low_docks_adc = [false; 2];
    let mut visited_low_docks_support = [false; 2];
    let mut jungler_approached_anchor = [false; 2];
    let mut max_distance_from_spawn = [0.0_f32; crosswinds_sim::SEAT_COUNT];
    let mut cast_heroes = HashSet::new();
    let shrine = Vec3::from_array(map.anchor().position) + Vec3::Y;

    // Simulate 155 seconds of 5v5 Campaign gameplay so bots traverse all three lanes
    // (~240m Stormway, ~450m High Road / Low Docks at 4.2 m/s), contest the Storm Anchor,
    // clash with opposing waves/heroes, and cast abilities across kits.
    for _ in 0..MATCH_TICK_HZ * 155 {
        game.step_campaign([]);
        for event in &game.events {
            if let SimEvent::CastEnded {
                caster,
                released: true,
                ..
            } = *event
                && let Some(hero) = game.hero_instance(caster)
            {
                cast_heroes.insert(hero.definition.id);
            }
        }
        for hero in game.heroes() {
            let spawn = map.hero_spawn(hero.team);
            let dist = hero.position.distance(spawn);
            let slot = usize::from(hero.instance.0);
            if dist > max_distance_from_spawn[slot] {
                max_distance_from_spawn[slot] = dist;
            }
        }
        for (ti, team) in [Team::Tide, Team::Gale].into_iter().enumerate() {
            let core = map.core_position(team);
            let top = game.hero_instance(TeamRole::Top.hero(team)).unwrap();
            if top.position.distance(core) > 70.0 && lane_index_near(top.position) == 0 {
                visited_high_road[ti] = true;
            }
            let mid = game.hero_instance(TeamRole::Mid.hero(team)).unwrap();
            if mid.position.distance(core) > 70.0 && lane_index_near(mid.position) == 1 {
                visited_stormway[ti] = true;
            }
            let adc = game.hero_instance(TeamRole::Adc.hero(team)).unwrap();
            if adc.position.distance(core) > 70.0 && lane_index_near(adc.position) == 2 {
                visited_low_docks_adc[ti] = true;
            }
            let support = game.hero_instance(TeamRole::Support.hero(team)).unwrap();
            if support.position.distance(core) > 70.0 && lane_index_near(support.position) == 2 {
                visited_low_docks_support[ti] = true;
            }
            let jungler = game.hero_instance(TeamRole::Jungler.hero(team)).unwrap();
            if jungler.position.distance(shrine) < 60.0 {
                jungler_approached_anchor[ti] = true;
            }
        }
    }

    // Confirm every single hero left spawn and advanced deep into the map without stalling.
    for hero in game.heroes() {
        let slot = usize::from(hero.instance.0);
        assert!(
            max_distance_from_spawn[slot] > 100.0,
            "{:?} ({:?}) stalled near spawn (max dist {:.1}m)",
            hero.instance.team_role(),
            hero.definition.id,
            max_distance_from_spawn[slot]
        );
    }
    assert_eq!(
        visited_high_road,
        [true, true],
        "Top bots must deploy down High Road"
    );
    assert_eq!(
        visited_stormway,
        [true, true],
        "Mid bots must deploy down Stormway"
    );
    assert_eq!(
        visited_low_docks_adc,
        [true, true],
        "ADC bots must deploy down Low Docks"
    );
    assert_eq!(
        visited_low_docks_support,
        [true, true],
        "Support bots must escort ADC down Low Docks"
    );
    assert!(
        jungler_approached_anchor.iter().any(|&v| v),
        "Jungler bots should rotate toward the Storm Anchor"
    );
    assert!(
        cast_heroes.len() >= 3,
        "Expected multiple distinct hero kits casting abilities in 5v5; got {cast_heroes:?}"
    );
}

#[test]
fn five_v_five_bellring_all_hero_bots_complete_a_match_deterministically() {
    let run = || {
        let seed = RandomSeed::parse("bellring-5v5-all-heroes").unwrap();
        let roster = [
            HeroId::Brann,
            HeroId::Kestral,
            HeroId::Ione,
            HeroId::Pip,
            HeroId::Sable,
        ];
        let mut game = MatchState::arena_on_map_with_seed(
            roster,
            roster,
            Terrain::the_bellring(),
            ArenaTuning {
                starting_tickets: NonZeroU16::new(35).unwrap(),
                ..ArenaTuning::default()
            },
            seed.as_u64(),
        );
        for team in [Team::Tide, Team::Gale] {
            for role in TeamRole::ALL {
                game.give_control_to_bot(role.hero(team));
            }
        }
        let mut cast_by_hero = HashSet::new();
        let mut saw_barge_activity = false;
        for _ in 0..MATCH_TICK_HZ * 240 {
            game.step_campaign([]);
            for event in &game.events {
                if let SimEvent::CastEnded {
                    caster,
                    released: true,
                    ..
                } = *event
                    && let Some(hero) = game.hero_instance(caster)
                {
                    cast_by_hero.insert(hero.definition.id);
                }
            }
            saw_barge_activity |= matches!(
                game.arena_barge(),
                Some(BargeStatus::Available { .. } | BargeStatus::UnderTow { .. })
            );
            if game.outcome != MatchOutcome::InProgress {
                break;
            }
        }
        let positions: Vec<Vec3> = game.heroes().map(|h| h.position).collect();
        (
            game.outcome,
            game.time,
            cast_by_hero,
            saw_barge_activity,
            positions,
        )
    };

    let (outcome_a, time_a, casts_a, _barge_a, positions_a) = run();
    let (outcome_b, time_b, casts_b, _barge_b, positions_b) = run();

    assert_ne!(
        outcome_a,
        MatchOutcome::InProgress,
        "5v5 Bellring bot match stalled after {time_a:.1}s"
    );
    assert_eq!(
        outcome_a, outcome_b,
        "identical seeds must produce identical outcomes"
    );
    assert_eq!(
        time_a, time_b,
        "identical seeds must finish on the same tick"
    );
    assert_eq!(
        positions_a, positions_b,
        "identical seeds must match bit-for-bit"
    );
    assert_eq!(
        casts_a, casts_b,
        "identical seeds must cast the exact same hero kits"
    );
    assert_eq!(
        casts_a.len(),
        HeroId::ALL.len(),
        "All 5 heroes should cast abilities in 5v5 Bellring; got {casts_a:?}"
    );
}

#[test]
fn bot_respects_bush_concealment_until_revealed() {
    let seed = RandomSeed::parse("bot-bush-stealth").unwrap();
    let mut game = MatchState::new_with_seed(HeroId::Sable, seed);
    let bush = crosswinds_sim::concealment_bushes(game.terrain())
        .next()
        .expect("Gale Reach has concealment bushes");
    // Place Tide hero at standing height inside the bush and Gale bot 7m outside the bush.
    let hidden_pos = bush.center + Vec3::Y;
    let bot_pos = hidden_pos + Vec3::new(7.0, 0.0, 0.0);
    game.hero.position = hidden_pos;
    game.enemy.position = bot_pos;
    game.anchor = AnchorState::Cooling { remaining: 60.0 };
    game.time = 4.0;

    // While concealed in bush, Gale bot must not shoot at Tide hero.
    let mut shot_while_hidden = false;
    for _ in 0..60 * 2 {
        game.hero.position = hidden_pos;
        game.enemy.position = bot_pos;
        game.tick(DT);
        shot_while_hidden |= game.events.iter().any(|event| match *event {
            SimEvent::AttackStarted {
                source: Combatant::Hero {
                    team: Team::Gale, ..
                },
                ..
            } => true,
            SimEvent::CastStarted { caster, .. } => caster == game.enemy.instance,
            _ => false,
        });
    }
    assert!(
        !shot_while_hidden,
        "bot should not attack a hero concealed inside a bush"
    );

    // Once revealed, Gale bot immediately spots and attacks Tide hero.
    game.hero.statuses.push(StatusEffect::Revealed {
        to: Team::Gale,
        remaining: 5.0,
    });
    let mut attacked_when_revealed = false;
    for _ in 0..60 * 3 {
        game.hero.position = hidden_pos;
        game.enemy.position = bot_pos;
        game.tick(DT);
        attacked_when_revealed |= game.events.iter().any(|event| match *event {
            SimEvent::AttackStarted {
                source: Combatant::Hero {
                    team: Team::Gale, ..
                },
                ..
            } => true,
            SimEvent::CastStarted { caster, .. } => caster == game.enemy.instance,
            _ => false,
        });
        if attacked_when_revealed {
            break;
        }
    }
    assert!(
        attacked_when_revealed,
        "bot should attack a revealed hero in a bush"
    );
}
