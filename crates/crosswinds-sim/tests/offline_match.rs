mod common;

use crosswinds_sim::{
    AbilityId, HeroDefinition, HeroId, MATCH_TICK_SECONDS, MatchCommand, MatchOutcome, MatchState,
    Player, SimEvent, StatusEffect, Team, TowerLine,
};
use glam::Vec3;

#[test]
fn roster_has_unique_ids_and_includes_the_three_launch_roles() {
    let roster = HeroDefinition::roster();
    for (index, hero) in roster.iter().enumerate() {
        assert!(
            !roster[..index]
                .iter()
                .any(|previous| previous.id == hero.id),
            "duplicate hero ID {:?}",
            hero.id
        );
    }
    assert!(
        roster
            .iter()
            .any(|hero| hero.id == HeroId::Brann && hero.attack_range < 5.0)
    );
    assert!(
        roster
            .iter()
            .any(|hero| hero.id == HeroId::Sable && hero.attack_range > 10.0)
    );
    assert!(
        roster
            .iter()
            .any(|hero| hero.id == HeroId::Ione && hero.mana > 400.0)
    );
}

#[test]
fn ability_rejects_without_mana_and_casts_with_mana() {
    let mut state = MatchState::on_map(HeroId::Ione, common::arena());
    common::unlock(&mut state, AbilityId::IoneShield);
    state.hero.mana = 0.0;
    assert!(!state.cast(AbilityId::IoneShield));
    assert!(state.events.contains(&SimEvent::NotEnoughMana));
    state.hero.mana = 100.0;
    common::release(&mut state, AbilityId::IoneShield);
    assert!(
        state
            .events
            .contains(&SimEvent::AbilityReleased(AbilityId::IoneShield))
    );
}

#[test]
fn level_up_grants_a_skill_point() {
    let mut state = MatchState::on_map(HeroId::Sable, common::arena());
    assert_eq!(state.hero.skill_points, 1);
    state.grant_xp(100.0);
    assert_eq!(state.hero.level, 2);
    assert_eq!(state.hero.skill_points, 2);
}

#[test]
fn both_heroes_regenerate_mana_and_only_heal_at_their_own_core() {
    let map = common::arena();
    let mut state = MatchState::on_map(HeroId::Sable, map);
    state.hero.position = map.core_position(Team::Gale) + Vec3::Y;
    state.enemy.position = map.core_position(Team::Gale) + Vec3::Y;
    state.hero.health -= 20.0;
    state.enemy.health -= 20.0;
    state.hero.mana = 0.0;
    state.enemy.mana = 0.0;
    state.tick(0.5);
    assert_eq!(state.hero.health, state.hero.definition.health - 20.0);
    assert_eq!(state.enemy.health, state.enemy.definition.health);
    assert_eq!(state.hero.mana, 4.0);
    assert_eq!(state.enemy.mana, 4.0);

    state.hero.position = map.core_position(Team::Tide) + Vec3::Y;
    state.tick(0.25);
    assert_eq!(state.hero.health, state.hero.definition.health - 8.5);
    state.hero.health = 0.0;
    state.tick(0.5);
    assert_eq!(state.hero.health, 0.0);
    assert_eq!(state.hero.mana, 6.0);
}

#[test]
fn every_hero_kit_has_distinct_costs() {
    for hero in HeroDefinition::roster() {
        assert_eq!(hero.abilities.len(), 4);
        for (index, ability) in hero.abilities.iter().enumerate() {
            let cost = ability.mana;
            assert!(cost.is_finite() && cost > 0.0);
            assert!(
                hero.abilities[..index]
                    .iter()
                    .all(|other| other.id != ability.id && other.mana != cost)
            );
            let mut state = MatchState::on_map(hero.id, common::arena());
            let before = state.hero.mana;
            if ability.ranks[0].level > 1 {
                state.grant_xp(1500.0);
                assert!(state.apply_command(MatchCommand::RankUp {
                    ability: ability.id
                }));
            }
            let point = state.hero.position + Vec3::new(3.0, -1.0, 4.0);
            assert!(state.apply_command(MatchCommand::AimAt {
                point: point.to_array(),
            }));
            common::release(&mut state, ability.id);
            assert_eq!(state.hero.mana, before - cost);
        }
    }
}

#[test]
fn ability_behaviors_create_reusable_statuses() {
    let mut state = MatchState::on_map(HeroId::Ione, common::arena());
    common::release(&mut state, AbilityId::IoneShield);
    assert!(
        state
            .hero
            .statuses
            .iter()
            .any(|s| matches!(s, StatusEffect::Shield { .. }))
    );
    state.tick(4.1);
    assert!(state.hero.statuses.is_empty());
    assert!(state.apply_command(MatchCommand::AimAt {
        point: state.enemy.position.to_array()
    }));
    common::release(&mut state, AbilityId::IoneGroundSlow);
    state.tick(1.0 / 60.0);
    assert!(
        state
            .enemy
            .statuses
            .iter()
            .any(|s| matches!(s, StatusEffect::Slowed { .. }))
    );
}

#[test]
fn gale_reach_has_a_short_middle_route() {
    let terrain = crosswinds_sim::Terrain::gale_reach();
    assert_eq!(terrain.lanes.len(), 3);
    let length = |lane| {
        let route: Vec<_> = terrain
            .lane_route(lane, crosswinds_sim::Team::Tide)
            .collect();
        route
            .windows(2)
            .map(|edge| edge[0].distance(edge[1]))
            .sum::<f32>()
    };
    assert!(length(1) < length(0) && length(1) < length(2));
}

#[test]
fn commands_are_the_client_server_boundary() {
    let mut state = MatchState::on_map(HeroId::Sable, common::arena());
    let start = state.hero.position;
    let movement = MatchCommand::Move {
        direction: [1.0, 0.0, 0.0],
    };
    let mut single_move = MatchState::on_map(HeroId::Sable, common::arena());
    single_move.step([movement]);
    state.step([
        movement,
        movement,
        MatchCommand::Aim {
            direction: [0.0, 0.0, -1.0],
        },
        MatchCommand::BasicAttack,
    ]);
    assert_eq!(state.time, MATCH_TICK_SECONDS);
    assert!(state.hero.position.x > start.x);
    assert_eq!(state.hero.position, single_move.hero.position);
    assert_eq!(state.hero.aim_direction(), glam::Vec3::NEG_Z);
    assert!(
        state
            .events
            .iter()
            .any(|event| matches!(event, SimEvent::AttackStarted { .. }))
    );
}

#[test]
fn core_break_ends_match_and_rematch_resets_it() {
    let mut state = MatchState::on_map(HeroId::Sable, common::arena());
    let core = common::arena().core_position(Team::Gale) + Vec3::Y * crosswinds_sim::CORE_RADIUS;
    let guards: Vec<_> = state
        .towers()
        .iter()
        .enumerate()
        .filter(|(_, tower)| tower.team == Team::Gale && tower.line == TowerLine::CoreGuard)
        .map(|(index, tower)| (index, tower.position))
        .collect();
    let start = Vec3::new(20.0, 1.0, 0.0);
    let aim_from = |state: &mut MatchState, position: Vec3, target: Vec3| {
        state.hero.position = position;
        assert!(state.apply_command(MatchCommand::AimAt {
            point: target.to_array()
        }));
    };
    aim_from(&mut state, start, core);
    for _ in 0..60 {
        state.apply_command(MatchCommand::BasicAttack);
        state.tick(1.0 / 60.0);
    }
    assert_eq!(state.gale_core, 1000.0);
    for (index, guard) in guards {
        assert!(state.core_is_protected(Team::Gale));
        aim_from(
            &mut state,
            Vec3::new(20.0, 1.0, guard.z.signum() * 7.5),
            guard,
        );
        for _ in 0..60 * 7 {
            state.apply_command(MatchCommand::BasicAttack);
            state.tick(1.0 / 60.0);
            if state.towers()[index].health <= 0.0 {
                break;
            }
        }
        assert_eq!(state.towers()[index].health, 0.0);
        aim_from(&mut state, start, core);
        for _ in 0..60 {
            state.apply_command(MatchCommand::BasicAttack);
            state.tick(1.0 / 60.0);
        }
        assert_eq!(
            state.gale_core == 1000.0,
            state.core_is_protected(Team::Gale)
        );
    }
    for _ in 0..60 * 30 {
        state.apply_command(MatchCommand::BasicAttack);
        state.tick(1.0 / 60.0);
        if state.outcome != MatchOutcome::InProgress {
            break;
        }
    }
    assert_eq!(state.outcome, MatchOutcome::TideVictory);
    assert!(state.apply_command(MatchCommand::Rematch));
    assert_eq!(state.outcome, MatchOutcome::InProgress);
    assert_eq!(state.gale_core, 1000.0);
    assert!(state.core_is_protected(Team::Gale));
    assert!(state.minions().is_empty());
}

#[test]
fn waves_spawn_on_all_lanes_without_granting_timer_damage() {
    let mut state = MatchState::on_map(HeroId::Sable, common::arena());
    state.hero.position.z = 4.8;
    for _ in 0..60 * 12 {
        state.tick(1.0 / 60.0);
        if state.minions().iter().any(|unit| unit.health < 90.0) {
            break;
        }
    }
    assert_eq!(state.gale_core, 1000.0);
    assert_eq!(state.tide_core, 1000.0);
    assert_eq!(state.minions().len(), 6);
    assert!(state.minions().iter().any(|unit| unit.health < 90.0));
}

#[test]
fn clearing_the_middle_lane_lets_allied_minions_attack_the_outer_tower() {
    let mut state = MatchState::on_map(HeroId::Brann, common::arena());
    let site = common::arena().anchor();
    state.hero.position = glam::Vec3::from_array(site.position) + glam::Vec3::Y;
    for _ in 0..180 {
        state.tick(1.0 / 60.0);
        if state.anchor.is_open() {
            break;
        }
    }
    assert!(state.anchor.is_open());
    // Attack across the lane while leaving a path for the allied wave.
    state.hero.position = Vec3::new(0.0, 1.0, 1.35);
    let tower = state
        .towers()
        .iter()
        .position(|tower| {
            tower.team == Team::Gale
                && tower.line == TowerLine::Outer
                && tower.position.z.abs() < 2.0
        })
        .unwrap();
    let health = state.towers()[tower].health;
    for _ in 0..60 * 30 {
        // Keep the bot out of the middle-lane fight while exercising the minion push.
        state.enemy.position = Vec3::new(18.5, 1.0, 8.5);
        if let Some(target) = state
            .minions()
            .iter()
            .filter(|unit| unit.team == Team::Gale && unit.position.z.abs() < 1.0)
            .min_by(|a, b| {
                a.position
                    .distance_squared(state.hero.position)
                    .total_cmp(&b.position.distance_squared(state.hero.position))
            })
            .map(|unit| unit.position)
            .filter(|position| position.distance(state.hero.position) < 2.4)
        {
            state.apply_command(MatchCommand::AimAt {
                point: target.to_array(),
            });
            state.apply_command(MatchCommand::BasicAttack);
        }
        state.tick(1.0 / 60.0);
        if state.towers()[tower].health < health {
            break;
        }
    }
    assert!(state.towers()[tower].health < health);
    assert_eq!(state.gale_core, 1000.0);
    assert_eq!(state.tide_core, 1000.0);
}
