mod common;

use crosswinds_sim::{
    AbilityId, AttackOutcome, HeroId, MatchCommand, MatchState, SimEvent, Slowable, StatusEffect,
    Team,
};
use glam::Vec3;

#[test]
fn piercing_shot_passes_through_a_minion_and_hits_a_hero_once() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    game.anchor = crosswinds_sim::AnchorState::Open { remaining: 18.0 };
    for _ in 0..210 {
        game.tick(1.0 / 60.0);
    }
    game.hero.position = Vec3::new(6.0, 0.65, 0.0);
    game.enemy.position = Vec3::new(12.0, 0.65, 0.0);
    let health = game.enemy.health;
    common::release(&mut game, AbilityId::SablePiercingShot);
    for _ in 0..16 {
        game.tick(1.0 / 60.0);
    }
    assert!(game.minions().iter().any(|unit| {
        unit.team == Team::Gale && unit.position.z.abs() < 0.1 && unit.health < 90.0
    }));
    assert!(
        (game.enemy.health - (health - game.hero.definition.attack_damage * 1.65)).abs() < 0.001
    );
}

#[test]
fn sidestep_uses_aim_updated_during_the_windup() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    let player = game.hero.instance;
    let ability = AbilityId::SableSidestep;
    common::unlock(&mut game, ability);
    let start = game.hero.position;
    game.step_campaign([
        (
            player,
            MatchCommand::Aim {
                direction: Vec3::X.to_array(),
            },
        ),
        (player, MatchCommand::Cast { ability }),
    ]);
    game.step_campaign([(
        player,
        MatchCommand::Aim {
            direction: Vec3::Z.to_array(),
        },
    )]);
    for _ in 0..10 {
        if game.events.contains(&SimEvent::AbilityReleased(ability)) {
            break;
        }
        game.step_campaign([]);
    }
    assert!(game.events.contains(&SimEvent::AbilityReleased(ability)));
    let moved = game.hero.position - start;
    assert!(
        moved.x < -1.0,
        "sidestep did not follow the updated aim: {moved:?}"
    );
    assert!(moved.z.abs() < 0.01);
}

#[test]
fn snaring_line_applies_on_contact_and_cover_blocks_it() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    game.hero.position = Vec3::new(-8.0, 1.0, -2.6);
    game.enemy.position = Vec3::new(0.0, 1.0, -2.6);
    common::release(&mut game, AbilityId::SableSnaringLine);
    assert!(game.enemy.statuses.is_empty());
    game.tick(0.4);
    assert!(common::resolved(&game, AttackOutcome::Blocked));
    assert!(game.enemy.statuses.is_empty());
    assert!(!game.enemy.is_slowed());

    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    game.enemy.position = Vec3::new(0.0, 1.0, 0.0);
    common::release(&mut game, AbilityId::SableSnaringLine);
    game.tick(0.4);
    assert!(game.enemy.is_slowed());
    assert!(
        game.enemy
            .statuses
            .iter()
            .any(|status| matches!(status, StatusEffect::Slowed { .. }))
    );
}

#[test]
fn volley_releases_a_fan_around_the_aim_direction() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    game.grant_xp(1500.0);
    assert!(game.apply_command(MatchCommand::RankUp {
        ability: AbilityId::SableVolley
    }));
    assert!(game.apply_command(MatchCommand::Aim {
        direction: Vec3::Z.to_array()
    }));
    common::release(&mut game, AbilityId::SableVolley);
    let directions: Vec<_> = game
        .projectile_frames()
        .map(|frame| Vec3::from_array(frame.direction))
        .collect();
    assert_eq!(directions.len(), 5);
    assert_eq!(directions[2], Vec3::Z);
    assert!(directions[0].x < 0.0 && directions[4].x > 0.0);
}
