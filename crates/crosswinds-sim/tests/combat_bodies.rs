mod common;

use crosswinds_sim::{
    AbilityId, Combatant, HeroId, MatchCommand, MatchState, SimEvent, StatusEffect, Team,
};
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
    game.hero.position = Vec3::new(11.4, 1.0, 0.4);
    game.enemy.position = Vec3::new(12.7, 1.0, 0.6);
    let health = game.enemy.health;
    assert!(game.apply_command(MatchCommand::Aim {
        direction: Vec3::X.to_array(),
    }));
    common::release(&mut game, AbilityId::BrannGuardStance);
    while game.cast_view(0.0).is_some() {
        game.tick(1.0 / 60.0);
    }
    let shield = |game: &MatchState| match game.hero.statuses[0] {
        StatusEffect::Shield { amount, .. } => amount,
        _ => panic!("expected an active shield"),
    };
    let before = shield(&game);
    common::release(&mut game, AbilityId::BrannAnchorSweep);
    assert!(game.enemy.health < health);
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
    assert!(shield(&game) < before);
    assert!(
        game.minions()
            .iter()
            .any(|minion| minion.team == Team::Gale && minion.health < 90.0)
    );
}
