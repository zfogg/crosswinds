use crosswinds_sim::{
    AnchorState, Combatant, HeroId, MatchCommand, MatchState, SimEvent, Team, Terrain,
};
use glam::Vec3;

const DT: f32 = 1.0 / 60.0;

#[test]
fn uncontested_capture_schedules_the_opening_for_the_next_tick() {
    let mut game = MatchState::new(HeroId::Sable);
    let map = Terrain::gale_reach();
    let site = map.anchor();
    let capture_position = Vec3::from_array(site.position) + Vec3::Y;
    game.hero.position = capture_position;
    game.enemy.position = capture_position;
    game.tick(site.capture_seconds);
    assert_eq!(game.anchor, AnchorState::Ready);

    game.enemy.position = map.hero_spawn(Team::Gale);
    game.tick(site.capture_seconds);
    assert_eq!(game.anchor, AnchorState::Scheduled { team: Team::Tide });
    assert!(game.events.contains(&SimEvent::AnchorCaptured(Team::Tide)));
    game.hero.position = map.hero_spawn(Team::Tide);
    game.tick(DT);
    assert!(game.anchor.is_open());
    assert!(game.events.contains(&SimEvent::AnchorOpened));
}

#[test]
fn bridge_closure_bars_entry_and_lets_occupants_leave() {
    let mut game = MatchState::new(HeroId::Sable);
    let map = Terrain::gale_reach();
    let [left, right] = map.shortcut_endpoints().map(|p| p + Vec3::Y);
    let across = MatchCommand::Move {
        direction: (right - left).to_array(),
    };
    game.hero.position = left;
    for _ in 0..80 {
        game.apply_command(across);
    }
    assert!(!map.on_bridge(game.hero.position));
    assert!(game.hero.position.distance(left) < 12.0);

    game.anchor = AnchorState::Open { remaining: 0.5 };
    for _ in 0..150 {
        game.apply_command(across);
    }
    assert!(map.on_bridge(game.hero.position));
    game.tick(0.5);
    assert!(game.events.contains(&SimEvent::AnchorClosed));
    for _ in 0..2500 {
        game.apply_command(across);
        if game.hero.position.distance(right) < 1.0 {
            break;
        }
    }
    assert!(!map.on_bridge(game.hero.position));
    assert!(
        game.hero.position.distance(right) < 4.0,
        "crossing ended at {}, landing is at {right}",
        game.hero.position
    );
}

#[test]
fn shortcut_landings_join_high_road_and_low_docks_outside_tower_cover() {
    let game = MatchState::new(HeroId::Sable);
    let map = Terrain::gale_reach();
    let [high, docks] = map.shortcut_endpoints();
    for (landing, lane_index) in [(high, 0), (docks, 2)] {
        let lane = &map.lanes[lane_index];
        assert!(map.connections.iter().any(|path| {
            path.contains(&landing.to_array())
                && path.iter().any(|point| lane.waypoints.contains(point))
        }));
        assert!(game.towers().iter().all(|tower| {
            tower.position.distance(landing + Vec3::Y) > tower.attack_range() + 2.5
        }));
    }
}

#[test]
fn the_main_waves_keep_the_same_permanent_routes_with_the_shortcut_open() {
    let seed = crosswinds_sim::RandomSeed::parse("bridge-routing").unwrap();
    let mut closed = MatchState::new_with_seed(HeroId::Sable, seed);
    let mut open = MatchState::new_with_seed(HeroId::Sable, seed);
    closed.anchor = AnchorState::Cooling { remaining: 60.0 };
    open.anchor = AnchorState::Open { remaining: 60.0 };
    for _ in 0..60 * 10 {
        closed.tick(DT);
        open.tick(DT);
    }
    let positions = |game: &MatchState| {
        game.minions()
            .iter()
            .map(|minion| minion.position)
            .collect::<Vec<_>>()
    };
    assert_eq!(positions(&closed), positions(&open));
    assert_eq!(closed.minions().len(), 36);
}

#[test]
fn opposite_waves_meet_on_each_of_the_three_elevations() {
    let mut game = MatchState::new(HeroId::Sable);
    game.anchor = AnchorState::Cooling { remaining: 220.0 };
    let mut engagements = [false; 3];
    for _ in 0..60 * 200 {
        game.tick(DT);
        for event in &game.events {
            if let SimEvent::Damage(hit) = event
                && matches!(hit.source, Combatant::Minion { .. })
                && matches!(hit.target, Combatant::Minion { .. })
            {
                let lane = if hit.position.y > 5.0 {
                    0
                } else if hit.position.y < -1.0 {
                    2
                } else {
                    1
                };
                engagements[lane] = true;
            }
        }
        if engagements == [true; 3] {
            break;
        }
    }
    assert_eq!(engagements, [true; 3]);
}
