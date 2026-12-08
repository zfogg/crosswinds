mod common;

use crosswinds_sim::{AbilityId, HeroId, MatchCommand, MatchState};
use glam::Vec3;

#[test]
fn charge_hits_along_the_dash_but_cannot_reach_through_cover() {
    let mut clear = MatchState::on_map(HeroId::Brann, common::arena());
    clear.enemy.position = clear.hero.position + Vec3::X * 2.5;
    let health = clear.enemy.health;
    common::release(&mut clear, AbilityId::BrannShoulderCharge);
    assert_eq!(clear.enemy.health, health - 45.0);

    let mut covered = MatchState::on_map(HeroId::Brann, common::arena());
    covered.hero.position = Vec3::new(-6.0, 1.0, -2.6);
    covered.enemy.position = Vec3::new(-3.2, 1.0, -2.6);
    common::release(&mut covered, AbilityId::BrannShoulderCharge);
    assert_eq!(covered.enemy.health, health);
    assert!(
        (-4.84..=-4.81).contains(&covered.hero.position.x),
        "Brann stopped at {}",
        covered.hero.position
    );
}

#[test]
fn anchor_sweep_hits_in_front_and_misses_behind() {
    let mut front = MatchState::on_map(HeroId::Brann, common::arena());
    front.enemy.position = front.hero.position + Vec3::new(2.0, 0.0, 1.0);
    let health = front.enemy.health;
    common::release(&mut front, AbilityId::BrannAnchorSweep);
    assert_eq!(front.enemy.health, health - 76.0);

    let mut back = MatchState::on_map(HeroId::Brann, common::arena());
    back.enemy.position = back.hero.position - Vec3::X * 2.0;
    common::release(&mut back, AbilityId::BrannAnchorSweep);
    assert_eq!(back.enemy.health, health);
}

#[test]
fn shockwave_travels_hits_once_and_cannot_push_a_target_through_a_wall() {
    let mut game = MatchState::on_map(HeroId::Brann, common::arena());
    game.hero.position = Vec3::new(-8.0, 1.0, -2.6);
    game.enemy.position = Vec3::new(-5.4, 1.0, -2.6);
    game.grant_xp(1500.0);
    let shockwave = AbilityId::BrannShockwave;
    assert!(game.apply_command(MatchCommand::RankUp { ability: shockwave }));
    common::release(&mut game, shockwave);
    let health = game.enemy.health;
    game.tick(0.05);
    assert_eq!(game.enemy.health, health);
    game.tick(0.2);
    assert_eq!(game.enemy.health, health - 90.0);
    assert!(
        (-4.76..=-4.73).contains(&game.enemy.position.x),
        "Sable stopped at {}",
        game.enemy.position
    );
    game.tick(0.2);
    assert_eq!(game.enemy.health, health - 90.0);
}
