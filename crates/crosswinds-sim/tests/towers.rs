mod common;

use crosswinds_sim::{
    Combatant, HeroId, MatchCommand, MatchState, SimEvent, Team, Terrain, TowerLine,
};
use glam::Vec3;

const DT: f32 = 1.0 / 60.0;

#[test]
fn three_towers_per_lane_and_two_core_guards_per_team() {
    let map = Terrain::gale_reach();
    assert_eq!(map.lanes.len(), 3);
    assert_eq!(map.towers.len(), 22);
    for team in [Team::Tide, Team::Gale] {
        let own: Vec<_> = map.towers.iter().filter(|site| site.team == team).collect();
        assert_eq!(own.len(), 11);
        assert_eq!(
            own.iter()
                .filter(|site| site.lane.is_none() && site.line == TowerLine::CoreGuard)
                .count(),
            2
        );
        for lane in &map.lanes {
            for line in [TowerLine::Outer, TowerLine::Middle, TowerLine::Inner] {
                assert_eq!(
                    own.iter()
                        .filter(|site| site.lane.as_deref() == Some(&lane.id) && site.line == line)
                        .count(),
                    1
                );
            }
        }
        for site in own {
            let [x, y, z] = site.position;
            assert!(map.towers.iter().any(|other| other.team == team.opponent()
                && other.line == site.line
                && other.range == site.range
                && other.position == [-x, y, -z]));
        }
    }
}

#[test]
fn gale_reach_outer_tower_can_defend_against_a_hero_eight_meters_away() {
    let mut game = MatchState::new(HeroId::Sable);
    let site = Terrain::gale_reach()
        .towers
        .iter()
        .find(|site| {
            site.team == Team::Gale
                && site.line == TowerLine::Outer
                && site.lane.as_deref() == Some("stormway")
        })
        .unwrap();
    game.hero.position = Vec3::from_array(site.position) + Vec3::new(-8.0, 1.0, 2.0);
    let hit = (0..60).any(|_| {
        game.tick(DT);
        game.events.iter().any(|event| {
            matches!(event, SimEvent::Damage(hit)
                if matches!(hit.source, Combatant::Tower { team: Team::Gale, .. })
                && matches!(hit.target, Combatant::Hero { team: Team::Tide, .. }))
        })
    });
    assert!(hit);
}

#[test]
fn enemy_tower_defends_its_lane_with_projectiles() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
    game.hero.position = Vec3::new(9.5, 1.0, -9.5);
    let health = game.hero.health;
    game.tick(DT);
    assert_eq!(game.hero.health, health);
    assert_eq!(game.bolt_positions().count(), 0);
    assert_eq!(
        game.towers()
            .iter()
            .filter(|tower| tower.attack_telegraph().is_some())
            .count(),
        1
    );
    for _ in 0..60 {
        game.tick(DT);
    }
    assert!(game.hero.health < health);
}

#[test]
fn player_can_destroy_a_tower_and_rematch_restores_it() {
    let mut game = MatchState::on_map(HeroId::Sable, common::arena());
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
