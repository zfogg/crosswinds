use crosswinds_sim::{HeroId, MatchState, Terrain};
use glam::Vec3;

fn fixture(seed: u64) -> MatchState {
    let map = Terrain::the_bellring();
    MatchState::arena_on_map_with_seed(
        [HeroId::Sable; 5],
        [HeroId::Sable; 5],
        map,
        map.arena_site().unwrap().tickets,
        seed,
    )
}

#[test]
fn cover_layout_is_seeded_uneven_and_changes_infrequently() {
    let game = fixture(24);
    let map = game.terrain();
    let mut counts = [0; 4];
    let mut raised = map.cover_heights().unwrap().map(|height| height > 0.01);
    for (slot, active) in map.cover().iter().zip(raised) {
        let quadrant = usize::from(slot.center[0] > 0.0) * 2 + usize::from(slot.center[2] > 0.0);
        counts[quadrant] += usize::from(active);
    }
    counts.sort();
    assert_eq!(counts, [1, 2, 3, 4]);
    assert_ne!(map.cover_heights(), fixture(25).terrain().cover_heights());

    let mut changed = 0;
    for time in 0..=300 {
        game.set_replica_cover(24, time as f32);
        let next = map.cover_heights().unwrap().map(|height| height > 0.01);
        changed += raised.iter().zip(next).filter(|(a, b)| **a != *b).count();
        raised = next;
    }
    assert!((4..=6).contains(&changed), "{changed}");
    let reconnect = fixture(999);
    reconnect.set_replica_cover(24, 300.0);
    assert_eq!(map.cover_heights(), reconnect.terrain().cover_heights());
}

#[test]
fn a_flat_block_is_walkable_and_a_raised_block_stops_motion_and_shots() {
    let game = fixture(24);
    let map = game.terrain();
    let from = Vec3::new(-12.0, 1.0, 34.0);
    let to = Vec3::new(-4.0, 1.0, 34.0);
    assert_eq!(map.cover_heights().unwrap()[9], 0.0);
    assert!(map.predict_hero_movement(from, Vec3::X, 1.1, 1.0, false).x > -5.0);
    assert!(
        map.sphere_cast(from.to_array(), to.to_array(), 0.08)
            .is_none()
    );
    game.set_replica_cover(24, 53.0);
    assert!(map.cover_heights().unwrap()[9] > 3.0);
    assert!(map.predict_hero_movement(from, Vec3::X, 1.1, 1.0, false).x < -10.5);
    assert!(
        map.sphere_cast(from.to_array(), to.to_array(), 0.08)
            .is_some()
    );
}

#[test]
fn rider_lifts_slides_to_the_nearest_edge_and_falls_without_a_snap() {
    let mut game = fixture(24);
    let start = Vec3::new(-8.0, 1.0, 34.0);
    game.hero.position = start;
    game.tick(47.95);
    let mut previous = game.hero.position;
    let mut peak = previous.y;
    let mut saw_fall = false;
    for _ in 0..240 {
        game.step([]);
        let current = game.hero.position;
        assert!((current - previous).with_y(0.0).length() < 0.034);
        assert!((current.y - previous.y).abs() < 0.08);
        peak = peak.max(current.y);
        saw_fall |= current.y < previous.y;
        previous = current;
    }
    assert!(peak > 1.25, "{peak}");
    assert!(saw_fall);
    assert_eq!(previous.y, 1.0);
    assert!((previous.x - start.x).abs() < 0.01);
    assert!((previous.z - start.z).abs() > 2.2);
}
