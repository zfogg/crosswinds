use crosswinds_sim::{HeroId, MatchCommand, MatchState, Team};
use glam::Vec3;

const DT: f32 = 1.0 / 60.0;

#[test]
fn enemy_tower_defends_its_lane_with_projectiles() {
    let mut game = MatchState::new(HeroId::Sable);
    game.hero.position = Vec3::new(9.0, 1.0, -6.0);
    let health = game.hero.health;
    game.tick(DT);
    assert_eq!(game.hero.health, health);
    assert_eq!(game.bolt_positions().count(), 1);
    for _ in 0..30 {
        game.tick(DT);
    }
    assert!(game.hero.health < health);
}

#[test]
fn player_can_destroy_a_tower_and_rematch_restores_it() {
    let mut game = MatchState::new(HeroId::Sable);
    let index = game
        .towers()
        .iter()
        .position(|tower| tower.team == Team::Gale && tower.position.z < 0.0)
        .unwrap();
    let position = game.towers()[index].position;
    let health = game.towers()[index].health;
    game.hero.position = position - Vec3::X * 7.0;
    game.apply_command(MatchCommand::Aim {
        direction: Vec3::X.to_array(),
    });
    for _ in 0..60 * 6 {
        game.apply_command(MatchCommand::BasicAttack);
        game.tick(DT);
        if game.towers()[index].health == 0.0 {
            break;
        }
    }
    assert_eq!(game.towers()[index].health, 0.0);
    assert!(game.apply_command(MatchCommand::Rematch));
    assert_eq!(game.towers()[index].health, health);
}
