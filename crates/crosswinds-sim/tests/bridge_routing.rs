use crosswinds_sim::{
    AnchorState, HERO_CAPSULE_RADIUS, HeroId, MatchCommand, MatchState, SimEvent, Team, Terrain,
};
use glam::Vec3;

const DT: f32 = 1.0 / 60.0;

#[test]
fn uncontested_capture_schedules_the_opening_for_the_next_tick() {
    let mut game = MatchState::new(HeroId::Sable);
    let site = &Terrain::gale_reach().anchor;
    let capture_position = Vec3::from_array(site.position) + Vec3::Y;
    game.hero.position = capture_position;
    game.enemy.position = capture_position;
    game.tick(site.capture_seconds);
    assert_eq!(game.anchor, AnchorState::Ready);

    game.enemy.position = Vec3::new(8.0, 1.0, 0.0);
    game.tick(site.capture_seconds);
    assert_eq!(game.anchor, AnchorState::Scheduled { team: Team::Tide });
    assert!(game.events.contains(&SimEvent::AnchorCaptured(Team::Tide)));
    game.hero.position = Vec3::new(-8.0, 1.0, 0.0);
    game.tick(DT);
    assert!(game.anchor.is_open());
    assert!(game.events.contains(&SimEvent::AnchorOpened));
}

#[test]
fn bridge_closure_bars_entry_and_lets_occupants_leave() {
    let mut game = MatchState::new(HeroId::Sable);
    let deck_edge = Terrain::gale_reach().anchor.deck.size[0] * 0.5;
    let east = MatchCommand::Move {
        direction: [1.0, 0.0, 0.0],
    };
    game.hero.position = Vec3::new(-3.0, 1.0, 0.0);
    for _ in 0..25 {
        game.apply_command(east);
    }
    assert!(game.hero.position.x < -deck_edge - HERO_CAPSULE_RADIUS);

    game.anchor = AnchorState::Open { remaining: 1.0 };
    for _ in 0..18 {
        game.apply_command(east);
    }
    assert!(game.hero.position.x.abs() < deck_edge);
    game.tick(1.0);
    assert!(game.events.contains(&SimEvent::AnchorClosed));
    for _ in 0..40 {
        game.apply_command(east);
    }
    assert!(game.hero.position.x > deck_edge + HERO_CAPSULE_RADIUS);
}

#[test]
fn a_wave_bound_for_the_bridge_replans_to_the_bypass_after_closure() {
    let mut game = MatchState::new(HeroId::Sable);
    game.anchor = AnchorState::Open { remaining: 5.0 };
    for _ in 0..60 * 8 {
        game.tick(DT);
    }
    assert!(!game.anchor.is_open());
    let corridor = game.minions().iter().filter(|unit| {
        unit.position.x.abs() < 7.5 && unit.position.z > 3.0 && unit.position.z < 6.0
    });
    assert_eq!(corridor.count(), 2);
}
