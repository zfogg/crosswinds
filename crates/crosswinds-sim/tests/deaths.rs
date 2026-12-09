mod common;

use crosswinds_sim::{
    Combatant, HERO_RESPAWN_SECONDS, HeroId, MatchCommand, MatchState, Player, SimEvent, Team,
};
use glam::Vec3;

const DT: f32 = 1.0 / 60.0;

#[test]
fn killing_blow_is_attributed_once_before_the_hero_respawns() {
    let mut game = MatchState::on_map(HeroId::Brann, common::arena());
    game.hero.position = Vec3::new(-1.0, 1.0, -4.8);
    game.enemy.position = game.hero.position + Vec3::X * 1.5;
    game.enemy.health = 1.0;
    assert!(game.apply_command(MatchCommand::Aim {
        direction: Vec3::X.to_array()
    }));
    assert!(game.apply_command(MatchCommand::BasicAttack));
    let death = (0..60)
        .find_map(|_| {
            game.tick(DT);
            game.events.iter().find_map(|event| match event {
                SimEvent::Death(death) => Some(*death),
                _ => None,
            })
        })
        .expect("the melee windup should release a killing blow");
    assert_eq!(
        death.killer,
        Combatant::Hero {
            id: crosswinds_sim::HeroInstanceId(0),
            team: Team::Tide,
            hero: HeroId::Brann
        }
    );
    assert_eq!(
        death.victim,
        Combatant::Hero {
            id: crosswinds_sim::TeamRole::Top.hero(Team::Gale),
            team: Team::Gale,
            hero: HeroId::Sable
        }
    );
    assert_eq!(death.position, game.enemy.position);
    assert_eq!(game.enemy.health, 0.0);
    assert_eq!(game.hero.stats.kills, 1);
    assert_eq!(game.enemy.stats.deaths, 1);
    assert!(game.enemy.respawn_time_remaining(game.time) >= HERO_RESPAWN_SECONDS - DT);
    for _ in 0..60 {
        game.tick(DT);
        assert_eq!(game.enemy.health, 0.0);
        assert!(
            !game
                .events
                .iter()
                .any(|event| matches!(event, SimEvent::Death(_)))
        );
    }
    let respawns = (0..100)
        .filter(|_| {
            game.tick(DT);
            game.events.contains(&SimEvent::HeroRespawned(Team::Gale))
        })
        .count();
    assert_eq!(respawns, 1);
    assert_eq!(game.enemy.health, game.enemy.definition.health);
}

#[test]
fn minion_duels_record_the_minion_that_landed_the_killing_blow() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    let mut credited = Vec::new();
    for _ in 0..60 * 17 {
        game.tick(DT);
        for event in &game.events {
            if let SimEvent::Death(death) = event
                && matches!(death.killer, Combatant::Minion { .. })
                && matches!(death.victim, Combatant::Minion { .. })
            {
                assert_ne!(death.killer.team(), death.victim.team());
                assert!(!credited.contains(&death.victim));
                credited.push(death.victim);
            }
        }
    }
    assert!(credited.len() >= 2);
}
