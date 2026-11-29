mod common;

use crosswinds_sim::{AbilityId, HeroId, MatchCommand, MatchState, SimEvent, ZoneKind};
use glam::Vec3;

#[test]
fn orb_rises_then_falls_into_target() {
    let mut game = MatchState::on_map(HeroId::Ione, common::arena());
    game.enemy.position = Vec3::new(4.0, 1.0, 0.0);
    assert!(game.apply_command(MatchCommand::AimAt {
        point: game.enemy.position.to_array()
    }));
    common::release(&mut game, AbilityId::IoneArcingOrb);
    game.tick(0.25);
    let rising = game.projectile_frames().next().unwrap();
    assert!(rising.position[1] > 1.0 && rising.direction[1] > 0.0);
    game.tick(0.35);
    assert!(game.projectile_frames().next().unwrap().direction[1] < 0.0);
    let health = game.enemy.health;
    for _ in 0..35 {
        game.tick(1.0 / 60.0);
    }
    assert!(game.enemy.health < health);
}

#[test]
fn storm_has_repeated_pulses_and_releases_targets_that_leave() {
    let mut game = MatchState::on_map(HeroId::Ione, common::arena());
    game.grant_xp(1500.0);
    game.enemy.position = Vec3::new(1.0, 1.0, 0.0);
    let storm = AbilityId::IoneStormZone;
    assert!(game.apply_command(MatchCommand::RankUp { ability: storm }));
    assert!(game.apply_command(MatchCommand::AimAt {
        point: game.enemy.position.to_array()
    }));
    common::release(&mut game, storm);
    assert_eq!(game.zones()[0].kind, ZoneKind::Storm);
    let health = game.enemy.health;
    game.tick(0.1);
    assert!(game.enemy.health < health);
    let once = game.enemy.health;
    game.tick(0.5);
    assert!(game.enemy.health < once);
    game.enemy.position.z += 7.0;
    let outside = game.enemy.health;
    game.tick(0.6);
    assert_eq!(game.enemy.health, outside);
}

#[test]
fn obstructed_ground_placement_does_not_spend_mana() {
    let mut game = MatchState::on_map(HeroId::Ione, common::arena());
    game.hero.position.z = -2.6;
    let blocked = game
        .preview_placement(AbilityId::IoneGroundSlow, Vec3::new(0.0, 0.0, -2.6))
        .unwrap();
    assert!(!blocked.ready);
    assert!(game.apply_command(MatchCommand::AimAt {
        point: [0.0, 0.0, -2.6]
    }));
    let mana = game.hero.mana;
    assert!(!game.cast(AbilityId::IoneGroundSlow));
    assert_eq!(game.hero.mana, mana);
    assert!(game.zones().is_empty());
    assert!(
        game.events
            .contains(&SimEvent::InvalidPlacement(AbilityId::IoneGroundSlow))
    );
}

#[test]
fn a_valid_preview_matches_the_spawned_zone() {
    let mut game = MatchState::on_map(HeroId::Ione, common::arena());
    let aim = Vec3::new(-4.0, 0.0, 1.0);
    let skill = AbilityId::IoneGroundSlow;
    let preview = game.preview_placement(skill, aim).unwrap();
    assert!(preview.ready);
    assert!(game.apply_command(MatchCommand::AimAt {
        point: aim.to_array()
    }));
    common::release(&mut game, skill);
    assert_eq!(game.zones()[0].center, preview.center);
    assert_eq!(game.zones()[0].radius, preview.radius);
    assert!(!game.preview_placement(skill, aim).unwrap().ready);
}
