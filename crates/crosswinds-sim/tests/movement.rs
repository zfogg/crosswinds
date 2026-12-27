mod common;

use crosswinds_sim::{AbilityId, HERO_CAPSULE_RADIUS, HeroId, MatchCommand, MatchState};
use glam::Vec3;

#[test]
fn walking_into_cover_preserves_motion_along_the_wall() {
    let mut game = MatchState::on_map(HeroId::Brann, common::arena());
    game.hero.position = Vec3::new(-5.2, 1.0, -3.4);
    game.hero.facing = Vec3::NEG_Z;
    for _ in 0..10 {
        game.apply_command(MatchCommand::Move {
            direction: [1.0, 0.0, 1.0],
        });
    }
    assert!(game.hero.position.x <= -4.5 - HERO_CAPSULE_RADIUS);
    assert!(game.hero.position.z > -2.75);
}

#[test]
fn a_charge_uses_aim_and_stops_at_cover() {
    let mut game = MatchState::on_map(HeroId::Brann, common::arena());
    common::unlock(&mut game, AbilityId::BrannShoulderCharge);
    game.hero.position = Vec3::new(-4.0, 1.0, -6.0);
    game.apply_command(MatchCommand::Aim {
        direction: Vec3::Z.to_array(),
    });
    assert!(game.apply_command(MatchCommand::Cast {
        ability: AbilityId::BrannShoulderCharge,
    }));
    common::wait_for_release(&mut game, AbilityId::BrannShoulderCharge);
    assert_eq!(game.hero.position.x, -4.0);
    assert!(game.hero.position.z > -5.0);
    assert!(game.hero.position.z <= -3.9 - HERO_CAPSULE_RADIUS);
}

#[test]
fn capsule_stays_on_the_graybox_deck_at_its_edge() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    game.hero.position = Vec3::new(20.3, 1.0, 0.0);
    game.apply_command(MatchCommand::Move {
        direction: [1.0, 1.0, 0.0],
    });
    assert_eq!(
        game.hero.position,
        Vec3::new(21.0 - HERO_CAPSULE_RADIUS, 1.0, 0.0)
    );
}
