mod common;

use crosswinds_sim::{AbilityId, Combatant, HeroId, MatchCommand, MatchState, SimEvent, Team};
use glam::Vec3;

#[test]
fn passing_an_enemy_wave_does_not_draw_minion_aggro() {
    let mut game = MatchState::on_map(HeroId::Brann, common::arena());
    game.hero.position = Vec3::new(14.0, 1.0, 0.0);
    for _ in 0..175 {
        game.tick(1.0 / 60.0);
        assert!(!game.events.iter().any(|event| {
            matches!(event, SimEvent::Damage(hit)
                if matches!(hit.source, Combatant::Minion { .. })
                && matches!(hit.target, Combatant::Hero { .. }))
        }));
    }
}

#[test]
fn a_player_can_hit_back_and_a_minion_hit_consumes_shield() {
    let mut game = MatchState::on_map(HeroId::Brann, common::arena());
    for _ in 0..148 {
        game.tick(1.0 / 60.0);
    }
    assert!(game.apply_command(MatchCommand::Aim {
        direction: Vec3::X.to_array(),
    }));
    common::release(&mut game, AbilityId::BrannGuardStance);
    while game.cast_view(0.0).is_some() {
        game.tick(1.0 / 60.0);
    }
    let before = game.hero.shield_amount();
    assert!(before > 0.0);
    let minion = game
        .minions()
        .iter()
        .filter(|unit| unit.team == Team::Gale)
        .min_by(|a, b| a.position.z.abs().total_cmp(&b.position.z.abs()))
        .unwrap();
    let minion_id = minion.id();
    game.hero.position = minion.position.with_y(1.0) - Vec3::X * 2.2;
    game.enemy.position = game.hero.position + Vec3::new(2.1, 0.0, 0.9);
    let health = game.enemy.health;
    common::release(&mut game, AbilityId::BrannAnchorSweep);
    assert!(game.enemy.health < health);
    assert!(
        game.minion(minion_id)
            .is_some_and(|unit| unit.health < 90.0)
    );
    let mut retaliation = false;
    for _ in 0..55 {
        game.tick(1.0 / 60.0);
        retaliation |= game.events.iter().any(|event| {
            matches!(event, SimEvent::Damage(hit)
                if matches!(hit.source, Combatant::Minion { team: Team::Gale, .. })
                && matches!(hit.target, Combatant::Hero { team: Team::Tide, .. }))
        });
    }
    assert!(retaliation);
    assert!(game.hero.shield_amount() < before);
    game.tick(2.5);
    assert_eq!(game.hero.shield_amount(), 0.0);
}
