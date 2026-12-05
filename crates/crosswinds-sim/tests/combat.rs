mod common;

#[test]
fn target_health_is_reported_for_the_first_visible_contact() {
    let mut game =
        crosswinds_sim::MatchState::on_map(crosswinds_sim::HeroId::Sable, common::arena());
    let from = [-8.0, 1.0, -2.6];
    let end = [1.0, 1.0, -2.6];
    game.enemy.position = glam::Vec3::new(0.0, 1.0, -2.6);
    assert!(game.aim_contact(from, end).target.is_none());
    game.enemy.position.x = -6.0;
    game.enemy.health = 185.0;
    let visible = game.aim_contact(from, end).target.unwrap();
    assert!(
        matches!(visible.kind, crosswinds_sim::TargetKind::Hero(id) if id == game.enemy.instance)
    );
    assert_eq!(visible.health, 185.0);
    assert_eq!(visible.max_health, game.enemy.definition.health);
}

use crosswinds_sim::{AttackOutcome, HeroId, MatchCommand, MatchState, SimEvent};
use glam::Vec3;

#[test]
fn melee_damage_lands_once_at_the_end_of_windup() {
    let mut game = MatchState::on_map(HeroId::Brann, common::arena());
    game.hero.position = Vec3::new(-1.0, 1.0, -4.8);
    game.enemy.position = game.hero.position + Vec3::X * 2.0;
    let before = game.enemy.health;
    let windup = game.hero.definition.attack_windup;
    assert!(game.apply_command(MatchCommand::BasicAttack));
    assert!(!game.apply_command(MatchCommand::BasicAttack));
    assert!(
        game.events
            .iter()
            .any(|event| matches!(event, SimEvent::AttackStarted { .. }))
    );

    game.tick(windup * 0.5);
    assert_eq!(game.enemy.health, before);
    assert!(
        !game
            .events
            .iter()
            .any(|event| matches!(event, SimEvent::AttackReleased { .. }))
    );
    game.tick(windup * 0.5);
    let after = before - game.hero.definition.attack_damage;
    assert_eq!(game.enemy.health, after);
    assert!(
        game.events
            .iter()
            .any(|event| matches!(event, SimEvent::AttackReleased { .. }))
    );
    assert!(common::resolved(&game, AttackOutcome::Hit));
    game.tick(1.0 / 60.0);
    assert_eq!(game.enemy.health, after);
}

#[test]
fn melee_target_can_leave_range_during_windup() {
    let mut game = MatchState::on_map(HeroId::Brann, common::arena());
    game.enemy.position = game.hero.position + Vec3::X * 2.0;
    let before = game.enemy.health;
    assert!(game.apply_command(MatchCommand::BasicAttack));
    game.enemy.position += Vec3::X * 3.0;
    game.tick(game.hero.definition.attack_windup);
    assert_eq!(game.enemy.health, before);
    assert!(common::resolved(&game, AttackOutcome::Missed));
}

#[test]
fn ranged_bolt_crossing_an_enemy_between_samples_hits() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    game.enemy.position = game.hero.position + Vec3::X * 10.0;
    let before = game.enemy.health;
    assert!(game.apply_command(MatchCommand::BasicAttack));
    game.tick(game.hero.definition.attack_windup);
    assert_eq!(game.bolt_positions().count(), 1);
    assert_eq!(game.enemy.health, before);
    game.tick(0.5);
    assert_eq!(game.bolt_positions().count(), 0);
    assert_eq!(
        game.enemy.health,
        before - game.hero.definition.attack_damage
    );
    assert!(common::resolved(&game, AttackOutcome::Hit));
}

#[test]
fn ranged_impact_keeps_the_terminal_contact_step_for_rendering() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    game.hero.position = Vec3::new(-2.0, 1.0, -4.8);
    game.enemy.position = game.hero.position + Vec3::X * 4.0;
    assert!(game.apply_command(MatchCommand::BasicAttack));
    game.tick(game.hero.definition.attack_windup);
    game.tick(0.2);
    let hit = game
        .events
        .iter()
        .find_map(|event| match event {
            SimEvent::ProjectileImpact(hit) => Some(hit),
            _ => None,
        })
        .expect("a hit exposes the terminal sweep");
    assert!(hit.stopped);
    assert_eq!(hit.outcome, AttackOutcome::Hit);
    assert_eq!(hit.from, game.hero.position);
    assert!(hit.center.x > game.enemy.position.x - 0.4);
    assert!(hit.center.x < game.enemy.position.x);
    assert!((0.0..1.0).contains(&hit.tick_fraction));
    let damage = game
        .events
        .iter()
        .find_map(|event| match event {
            SimEvent::Damage(damage) => Some(damage),
            _ => None,
        })
        .expect("the contact damages the enemy");
    assert_eq!(damage.tick_fraction, hit.tick_fraction);
    assert_eq!(game.bolt_positions().count(), 0);
}

#[test]
fn cover_stops_a_bolt_before_it_reaches_a_hero_in_the_same_sweep() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    game.hero.position = Vec3::new(-8.0, 1.0, -2.6);
    game.enemy.position = Vec3::new(0.0, 1.0, -2.6);
    let before = game.enemy.health;
    assert!(game.apply_command(MatchCommand::BasicAttack));
    game.tick(game.hero.definition.attack_windup);
    game.tick(0.5);
    assert_eq!(game.enemy.health, before);
    assert_eq!(game.bolt_positions().count(), 0);
    assert!(common::resolved(&game, AttackOutcome::Blocked));
    assert!(game.events.iter().any(|event| {
        matches!(event, SimEvent::ProjectileImpact(impact) if impact.outcome == AttackOutcome::Blocked)
    }));
}

#[test]
fn a_ranged_miss_keeps_its_last_step_and_expires_at_its_range_limit() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    let start = Vec3::new(-15.0, 1.0, 0.0);
    game.hero.position = start;
    assert!(game.apply_command(MatchCommand::Aim {
        direction: Vec3::Z.to_array()
    }));
    assert!(game.apply_command(MatchCommand::BasicAttack));
    game.tick(game.hero.definition.attack_windup);
    game.tick(0.75);
    let miss = game
        .events
        .iter()
        .find_map(|event| match event {
            SimEvent::ProjectileImpact(impact) if impact.outcome == AttackOutcome::Missed => {
                Some(impact)
            }
            _ => None,
        })
        .expect("a missed bolt should expose its final step");
    assert!(miss.stopped);
    assert_eq!(miss.from, start);
    assert_eq!(
        miss.center,
        start + Vec3::Z * game.hero.definition.attack_range
    );
    assert!((miss.tick_fraction - 0.80).abs() < 0.0001);
    assert!(common::resolved(&game, AttackOutcome::Missed));
}

#[test]
fn a_hero_in_front_of_cover_is_hit_before_the_wall() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    game.hero.position = Vec3::new(-8.0, 1.0, -2.6);
    game.enemy.position = Vec3::new(-6.0, 1.0, -2.6);
    let before = game.enemy.health;
    assert!(game.apply_command(MatchCommand::BasicAttack));
    game.tick(game.hero.definition.attack_windup);
    game.tick(0.5);
    assert_eq!(
        game.enemy.health,
        before - game.hero.definition.attack_damage
    );
    assert!(common::resolved(&game, AttackOutcome::Hit));
}

#[test]
fn a_clear_camera_ray_cannot_shoot_around_cover_from_the_hero_origin() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    game.hero.position = Vec3::new(-5.8, 1.0, -2.6);
    game.enemy.position = Vec3::new(-1.0, 1.0, -2.6);
    let camera = Vec3::new(-5.8, 1.0, -6.0);
    let ray_end = camera + (game.enemy.position - camera) * 4.0;
    let aim = Vec3::from_array(game.aim_point(camera.to_array(), ray_end.to_array()));
    assert!(aim.distance(game.enemy.position) < 0.8);

    let health = game.enemy.health;
    game.apply_command(MatchCommand::Aim {
        direction: (aim - game.hero.position).to_array(),
    });
    assert!(game.apply_command(MatchCommand::BasicAttack));
    game.tick(game.hero.definition.attack_windup);
    game.tick(0.5);
    assert_eq!(game.enemy.health, health);
    assert!(common::resolved(&game, AttackOutcome::Blocked));
}
