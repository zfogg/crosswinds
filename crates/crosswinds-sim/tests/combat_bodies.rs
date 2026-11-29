mod common;

use crosswinds_sim::{AbilityId, HeroId, MatchCommand, MatchState, StatusEffect, Team};
use glam::Vec3;

#[test]
fn minions_hit_hostile_heroes_but_leave_friendly_heroes_alone() {
    let mut game = MatchState::on_map(HeroId::Brann, common::arena());
    game.hero.position = Vec3::new(14.0, 1.0, 0.0);
    let before = game.hero.health;
    for _ in 0..140 {
        game.tick(1.0 / 60.0);
    }
    assert!(game.hero.health < before);

    let mut game = MatchState::on_map(HeroId::Brann, common::arena());
    game.hero.position = Vec3::new(-14.0, 1.0, 0.0);
    for _ in 0..140 {
        game.tick(1.0 / 60.0);
    }
    assert_eq!(game.hero.health, before);
}

#[test]
fn a_player_can_hit_back_and_a_minion_hit_consumes_shield() {
    let mut game = MatchState::on_map(HeroId::Brann, common::arena());
    game.hero.position = Vec3::new(13.7, 1.0, 0.55);
    for _ in 0..115 {
        game.tick(1.0 / 60.0);
    }
    assert!(game.cast(AbilityId::BrannGuardStance));
    let shield = |game: &MatchState| match game.hero.statuses[0] {
        StatusEffect::Shield { amount, .. } => amount,
        _ => panic!("expected an active shield"),
    };
    let before = shield(&game);
    let health = game.hero.health;
    assert!(game.apply_command(MatchCommand::BasicAttack));
    for _ in 0..35 {
        game.tick(1.0 / 60.0);
    }
    assert_eq!(game.hero.health, health);
    assert!(shield(&game) < before);
    assert!(
        game.minions()
            .iter()
            .any(|minion| minion.team == Team::Gale && minion.health < 90.0)
    );
}
