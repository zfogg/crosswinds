use crate::{AnchorState, HeroId, HorizontalFoeBoundary, MATCH_TICK_HZ, MatchState, test_arena};

use super::*;

#[test]
fn hero_projectile_marks_the_actual_minion_body() {
    let map = test_arena();
    let mut waves = Waves::default();
    waves.tick(2.0, map, &mut [], &mut Vec::new(), &mut [], &[]);
    waves.units.truncate(1);
    let unit = &mut waves.units[0];
    unit.team = Team::Gale;
    unit.position = Vec3::new(0.0, MINION_RADIUS, 0.0);
    unit.previous = unit.position;
    unit.facing = Vec3::NEG_X;
    let id = unit.id;
    let mut game = MatchState::on_map(HeroId::Pip, map);
    game.waves = waves;
    let mut bolt = crate::physics::projectiles::Bolt::basic(&game.hero, Vec3::X);
    bolt.position = Vec3::new(-1.0, MINION_RADIUS + crate::MINION_MODEL_LIFT, 0.0);
    game.bolts.push(bolt);
    game.advance_bolts(0.15);
    assert!(game.events.iter().any(|event| matches!(event,
        SimEvent::ImpactMark {
            target: crate::ImpactMarkTarget::Body(Combatant::Minion { id: actual, .. }),
            normal, ..
        } if *actual == id && normal.dot(Vec3::NEG_X) > 0.7
    )));
}

#[test]
fn minions_push_movable_cover_only_when_the_mode_enables_it() {
    fn push_distance(enabled: bool) -> f32 {
        let map = test_arena();
        let mut game = MatchState::on_map(HeroId::Sable, map);
        game.set_minions_can_push_movables(enabled);
        let wall = game
            .add_pushable_wall(
                crate::TerrainBox {
                    center: [-5.4, 0.5, -2.6],
                    size: [0.25, 1.0, 1.0],
                },
                0.25,
            )
            .unwrap();
        let mut waves = Waves::default();
        waves.tick(2.0, map, &mut [], &mut Vec::new(), &mut [], &[]);
        let unit = &mut waves.units[0];
        unit.position = Vec3::new(-6.0, MINION_RADIUS, -2.6);
        unit.facing = Vec3::X;
        let start = game.pushable_walls[wall].bounds().center[0];
        let mut events = Vec::new();
        let mut heroes = SeatMap::default();
        WaveWalk {
            before: &mut [],
            after: &mut [],
            heroes: &mut heroes,
            towers: &[],
            walls: &mut game.pushable_walls,
            minions_can_push: game.waves.minions_can_push_movables,
            time: 1.0,
            bridge_open: false,
        }
        .steer(
            unit,
            map,
            Vec3::new(-4.0, MINION_RADIUS, -2.6),
            0.1,
            false,
            &mut events,
        );
        let moved = game.pushable_walls[wall].bounds().center[0] - start;
        assert_eq!(unit.movable_pressure().is_some(), enabled);
        if enabled {
            assert!(
                events
                    .iter()
                    .any(|event| matches!(event, SimEvent::TerrainPushStarted { .. }))
            );
        }
        moved
    }
    assert_eq!(push_distance(false), 0.0);
    assert!(push_distance(true) > 0.01);
}

#[test]
fn mode_setting_reaches_minion_ai_on_simulation_ticks() {
    fn moved(enabled: bool) -> f32 {
        let mut game = MatchState::on_map(HeroId::Sable, test_arena());
        game.tick(2.0);
        game.set_minions_can_push_movables(enabled);
        game.hero.position = Vec3::new(-14.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(14.0, 1.0, 0.0);
        game.waves
            .units
            .retain(|unit| unit.team == Team::Tide && unit.lane == 0);
        game.waves.units.truncate(1);
        let unit = &mut game.waves.units[0];
        unit.position = Vec3::new(-6.0, MINION_RADIUS, -7.0);
        unit.previous = unit.position;
        unit.waypoint = 1;
        let wall = game
            .add_pushable_wall(
                crate::TerrainBox {
                    center: [-6.6, 0.5, -7.0],
                    size: [0.25, 1.0, 1.0],
                },
                0.25,
            )
            .unwrap();
        let before = game.pushable_walls[wall].bounds().center[0];
        game.tick(0.1);
        before - game.pushable_walls[wall].bounds().center[0]
    }
    assert_eq!(moved(false), 0.0);
    assert!(moved(true) > 0.01);
}

#[test]
fn enabled_minion_push_cannot_drive_a_wall_through_fixed_cover() {
    let map = test_arena();
    let mut game = MatchState::on_map(HeroId::Sable, map);
    let wall = game
        .add_pushable_wall(
            crate::TerrainBox {
                center: [-5.4, 0.5, -2.6],
                size: [0.25, 1.0, 1.0],
            },
            0.25,
        )
        .unwrap();
    let mut waves = Waves::default();
    waves.tick(2.0, map, &mut [], &mut Vec::new(), &mut [], &[]);
    let unit = &mut waves.units[0];
    unit.position = Vec3::new(-6.0, MINION_RADIUS, -2.6);
    unit.facing = Vec3::X;
    for tick in 0..100 {
        let mut heroes = SeatMap::default();
        WaveWalk {
            before: &mut [],
            after: &mut [],
            heroes: &mut heroes,
            towers: &[],
            walls: &mut game.pushable_walls,
            minions_can_push: true,
            time: tick as f32 * 0.1,
            bridge_open: false,
        }
        .steer(
            unit,
            map,
            Vec3::new(2.0, MINION_RADIUS, -2.6),
            0.1,
            false,
            &mut Vec::new(),
        );
    }
    let moved = &game.pushable_walls[wall];
    assert!(moved.bounds().center[0] > -5.3);
    assert!(moved.bounds().center[0] <= -4.625);
    assert!(
        !moved
            .collision_footprint()
            .unwrap()
            .overlaps(unit.collision_footprint().unwrap())
    );
}

#[test]
fn full_waves_alternate_three_warrior_and_two_ranged_layouts_per_lane() {
    let map = Terrain::gale_reach();
    let mut waves = Waves::default();
    let mut events = Vec::new();
    let dt = 1.0 / 60.0;
    for (wave, expected) in [(0, [3, 2, 1]), (1, [3, 1, 2])] {
        let first_id = waves.next_id;
        for _ in 0..(WAVE_INTERVAL as usize + 2) * 60 {
            waves.tick(dt, map, &mut [], &mut events, &mut [], &[]);
            if waves.next_id == first_id + 36 {
                break;
            }
        }
        for lane in 0..map.lanes.len() {
            for team in [Team::Tide, Team::Gale] {
                let row = |kind| {
                    waves
                        .units
                        .iter()
                        .filter(|unit| {
                            unit.id >= first_id
                                && unit.wave == wave
                                && unit.team == team
                                && unit.lane == lane
                                && unit.kind == kind
                        })
                        .count()
                };
                assert_eq!(
                    [
                        row(MinionKind::Warrior),
                        row(MinionKind::Mage),
                        row(MinionKind::Archer)
                    ],
                    expected,
                );
            }
        }
    }
}

#[test]
fn ranged_minions_fire_at_a_distance_and_back_away_from_close_targets() {
    let map = test_arena();
    let mut waves = Waves::default();
    let mut events = Vec::new();
    waves.tick(2.0, map, &mut [], &mut events, &mut [], &[]);
    waves.units.retain(|unit| unit.lane == 1);
    waves.units[0].kind = MinionKind::Mage;
    waves.units[1].kind = MinionKind::Archer;
    waves.units[0].position = Vec3::new(-2.0, MINION_RADIUS, 0.0);
    waves.units[1].position = Vec3::new(2.0, MINION_RADIUS, 0.0);
    let starting_positions = [waves.units[0].position, waves.units[1].position];
    let dt = 1.0 / 60.0;
    for _ in 0..16 {
        waves.tick(dt, map, &mut [], &mut events, &mut [], &[]);
    }
    assert_eq!(waves.units[0].position, starting_positions[0]);
    assert_eq!(waves.units[1].position, starting_positions[1]);
    assert_eq!(waves.units[0].health, 83.625);
    assert_eq!(waves.units[1].health, 82.5);

    waves.units[0].position.x = -0.6;
    waves.units[1].position.x = 0.6;
    for _ in 0..20 {
        waves.tick(dt, map, &mut [], &mut events, &mut [], &[]);
    }
    assert!(waves.units[0].position.x < -1.3);
    assert!(waves.units[1].position.x > 1.3);
}

#[test]
fn opposing_waves_fight_in_separate_front_and_back_rows() {
    let arena = include_str!("../../../testdata/combat_arena.ron")
        .replace("minions_per_wave: 1", "minions_per_wave: 6")
        .replace("minion_health: 90.0", "minion_health: 900.0");
    let map = &Terrain::from_ron(&arena).unwrap();
    let mut waves = Waves::default();
    let mut events = Vec::new();
    let dt = 1.0 / 60.0;
    let mut saw_strikes = [[false; 2]; 2];
    for tick in 0..560 {
        waves.tick(dt, map, &mut [], &mut events, &mut [], &[]);
        let mid: Vec<_> = waves.units.iter().filter(|unit| unit.lane == 1).collect();
        for (i, unit) in mid.iter().enumerate() {
            for other in &mid[i + 1..] {
                assert!(
                    !unit
                        .collision_footprint()
                        .unwrap()
                        .overlaps(other.collision_footprint().unwrap()),
                    "overlap at {tick}: {unit:?} and {other:?}",
                );
            }
        }
        for event in events.drain(..) {
            if let SimEvent::MinionStrike {
                id,
                position,
                landed: true,
                ..
            } = event
                && let Some(unit) = mid.iter().find(|unit| unit.id == id)
            {
                let team = usize::from(unit.team == Team::Gale);
                let ranged = unit.kind != MinionKind::Warrior;
                saw_strikes[team][usize::from(ranged)] = true;
                if ranged {
                    assert!(unit.position.distance(position) >= RANGED_RETREAT_DISTANCE - 0.2);
                }
            }
        }
    }
    assert_eq!(saw_strikes, [[true; 2]; 2]);
    for team in [Team::Tide, Team::Gale] {
        let warrior_front = waves
            .units
            .iter()
            .filter(|unit| unit.lane == 1 && unit.team == team && unit.kind == MinionKind::Warrior)
            .map(|unit| unit.position.x.abs())
            .fold(f32::INFINITY, f32::min);
        for ranged in waves
            .units
            .iter()
            .filter(|unit| unit.lane == 1 && unit.team == team && unit.kind != MinionKind::Warrior)
        {
            assert!(ranged.position.x.abs() > warrior_front + 1.5, "{ranged:?}");
        }
    }
}

#[test]
fn gale_reach_warrior_bodies_stay_separate_through_the_first_stormway_fight() {
    let mut game = MatchState::new(HeroId::Sable);
    game.enemy.health = 0.0;
    game.enemy.respawn_at = Some(f32::INFINITY);
    let mut warrior_ids = std::collections::HashSet::new();
    let mut hits = [0; 2];
    for tick in 0..MATCH_TICK_HZ * 113 {
        game.step([]);
        let warrior: Vec<_> = game
            .minions()
            .iter()
            .filter(|unit| unit.lane == 1 && unit.kind == MinionKind::Warrior)
            .collect();
        warrior_ids.extend(warrior.iter().map(|unit| unit.id));
        for (i, unit) in warrior.iter().enumerate() {
            let body = unit.collision_footprint().unwrap();
            for other in &warrior[i + 1..] {
                assert!(
                    !body.overlaps(other.collision_footprint().unwrap()),
                    "Stormway warrior minions {} and {} intersected at tick {tick}",
                    unit.id,
                    other.id,
                );
            }
        }
        for event in &game.events {
            if let SimEvent::Damage(hit) = event
                && let Combatant::Minion { id: source, team } = hit.source
                && let Combatant::Minion { id: target, .. } = hit.target
                && warrior_ids.contains(&source)
                && warrior_ids.contains(&target)
            {
                hits[usize::from(team == Team::Gale)] += 1;
            }
        }
    }
    assert!(
        hits.into_iter().all(|hits| hits >= 3),
        "warrior hits by team: {hits:?}"
    );
}

#[test]
fn alternate_target_ranks_fall_off_and_can_converge_on_a_teammates_target() {
    let mut counts = [0; 5];
    for roll in 0..100 {
        counts[target_rank(roll, 5)] += 1;
    }
    assert_eq!(counts, [72, 14, 8, 4, 2]);
    assert_eq!(target_rank(99, 3), 0);

    let seed = crate::RandomSeed::parse("minion-target-test")
        .unwrap()
        .as_u64();
    let mut used = [false; 5];
    for strike in 0..128 {
        used[target_rank(target_roll(17, strike, seed), 5)] = true;
    }
    assert_eq!(used, [true; 5]);

    // Adjacent columns can prefer different opponents and still pick a shared target.
    let first = [11, 12, 13, 14, 15];
    let second = [12, 11, 13, 14, 15];
    assert!((0..128).any(|strike| {
        first[target_rank(target_roll(17, strike, seed), 5)]
            == second[target_rank(target_roll(18, strike, seed), 5)]
    }));

    // Distinct match seeds produce distinct minion target rolls.
    let other_seed = crate::RandomSeed::parse("minion-target-other")
        .unwrap()
        .as_u64();
    assert!(
        (0..32).any(|strike| target_roll(17, strike, seed) != target_roll(17, strike, other_seed))
    );
}

#[test]
fn walking_minions_push_both_heroes_and_other_minions_without_overlap() {
    let map = test_arena();
    let mut game = MatchState::on_map(HeroId::Sable, map);
    game.hero.position = Vec3::new(0.0, 1.0, 4.0);
    game.hero.facing = Vec3::X;
    let mut waves = Waves::default();
    waves.tick(2.0, map, &mut [], &mut Vec::new(), &mut [], &[]);
    let (mover, rest) = waves.units.split_first_mut().unwrap();
    let other = &mut rest[0];
    for (hero_x, minion_x, start, expected_minion, expected_hero) in
        [(4.0, 0.0, -0.92, 0.04, 4.0), (0.0, 4.0, -0.70, 4.0, 0.02)]
    {
        game.hero.position.x = hero_x;
        mover.position = Vec3::new(start, MINION_RADIUS, 4.0);
        other.position = Vec3::new(minion_x, MINION_RADIUS, 4.0);
        let mut heroes = SeatMap::default();
        WaveWalk {
            before: &mut [],
            after: std::slice::from_mut(other),
            heroes: &mut {
                heroes.insert(game.hero.instance, &mut game.hero);
                heroes
            },
            towers: &[],
            walls: &mut [],
            minions_can_push: false,
            time: 0.0,
            bridge_open: false,
        }
        .steer(
            mover,
            map,
            Vec3::new(5.0, MINION_RADIUS, 4.0),
            0.03,
            false,
            &mut Vec::new(),
        );
        assert!(
            (other.position.x - expected_minion).abs() < 0.002,
            "{other:?}"
        );
        assert!((game.hero.position.x - expected_hero).abs() < 0.002);
        let footprint = mover.collision_footprint().unwrap();
        for target in [
            other.collision_footprint().unwrap(),
            game.hero.collision_footprint().unwrap(),
        ] {
            assert!(!footprint.overlaps(target));
        }
    }
}

#[test]
fn minions_can_attack_a_core_from_outside_its_footprint() {
    let map = test_arena();
    let mut waves = Waves::default();
    let mut events = Vec::new();
    waves.tick(2.0, map, &mut [], &mut events, &mut [], &[]);
    waves.units.truncate(1);
    let unit = &mut waves.units[0];
    let team = unit.team;
    let core = map.core_position(team.opponent());
    unit.position = core + Vec3::new(-3.0, MINION_RADIUS, 0.0);
    unit.waypoint = map.lane_route(unit.lane, team).count() - 1;
    let mut dealt = 0.0;
    for _ in 0..100 {
        let damage = waves.tick(1.0 / 60.0, map, &mut [], &mut events, &mut [], &[]);
        dealt += if team == Team::Tide {
            damage.gale_core
        } else {
            damage.tide_core
        };
    }
    let unit = &waves.units[0];
    assert!(dealt > 0.0);
    assert!((unit.position - core).xz().length() >= CORE_RADIUS + MINION_RADIUS);
}

#[test]
fn same_lane_minions_close_on_an_offset_wave_before_striking() {
    let map = test_arena();
    let mut waves = Waves::default();
    let mut events = Vec::new();
    waves.tick(2.0, map, &mut [], &mut events, &mut [], &[]);
    waves.units.retain(|unit| unit.lane == 1);
    let start = Vec3::new(0.0, MINION_RADIUS, 0.0);
    let offset = Vec3::new(0.0, MINION_RADIUS, 1.8);
    waves.units[0].position = start;
    waves.units[1].position = offset;

    waves.tick(1.0 / 60.0, map, &mut [], &mut events, &mut [], &[]);
    assert!(waves.units[0].position.z > start.z);
    assert!(waves.units[1].position.z < offset.z);
    assert!(events.is_empty(), "approaching is outside the strike reach");

    for _ in 0..40 {
        waves.tick(1.0 / 60.0, map, &mut [], &mut events, &mut [], &[]);
    }
    assert!(
        waves
            .units
            .iter()
            .all(|unit| unit.health < map.minion_health)
    );
}

#[test]
fn gale_reach_deploys_spaced_rows_on_a_shared_cadence() {
    let map = Terrain::gale_reach();
    let mut game = MatchState::new(HeroId::Sable);
    let dt = 1.0 / 60.0;
    for (ticks, count) in [(144, 18), (60, 36), (1830, 36), (24, 54)] {
        for _ in 0..ticks {
            game.tick(dt);
        }
        assert_eq!(game.minions().len(), count);
    }
    for lane in 0..map.lanes.len() {
        for team in [Team::Tide, Team::Gale] {
            let front: Vec<_> = game
                .minions()
                .iter()
                .filter(|unit| unit.id < 18 && unit.team == team && unit.lane == lane)
                .collect();
            assert_eq!(front.len(), 3);
            for (i, first) in front.iter().enumerate() {
                for second in &front[i + 1..] {
                    assert!(first.position.distance(second.position) > 2.0 * MINION_RADIUS);
                }
            }
        }
    }
}

#[test]
fn opening_the_shortcut_preserves_mirrored_travel_to_the_first_wave_fights() {
    let map = Terrain::gale_reach();
    let engagement_ticks = |anchor| {
        let mut game = MatchState::new(HeroId::Sable);
        game.anchor = anchor;
        // Keep the hero bot out of the test so it cannot delay one of the waves.
        game.enemy.health = 0.0;
        game.enemy.respawn_at = Some(f32::INFINITY);
        let mut first_strikes = vec![[None; 2]; map.lanes.len()];
        for tick in 1..=MATCH_TICK_HZ * 200 {
            game.step([]);
            for event in &game.events {
                let SimEvent::Damage(hit) = event else {
                    continue;
                };
                if let Combatant::Minion { team, id } = hit.source
                    && matches!(hit.target, Combatant::Minion { .. })
                    && let Some(unit) = game.minion(id)
                {
                    let side = usize::from(team == Team::Gale);
                    first_strikes[unit.lane][side].get_or_insert(tick);
                }
            }
            if first_strikes.iter().flatten().all(Option::is_some) {
                break;
            }
        }
        assert_eq!(game.anchor.is_open(), anchor.is_open());
        first_strikes
            .into_iter()
            .zip(&map.lanes)
            .map(|([tide, gale], lane)| {
                let tide = tide.unwrap_or_else(|| panic!("Tide did not reach {}", lane.name));
                let gale = gale.unwrap_or_else(|| panic!("Gale did not reach {}", lane.name));
                assert!(
                    tide.abs_diff(gale) <= 1,
                    "{} first strikes were at ticks {tide} and {gale}",
                    lane.name
                );
                [tide, gale]
            })
            .collect::<Vec<_>>()
    };

    let closed = engagement_ticks(AnchorState::Cooling { remaining: 220.0 });
    let open = engagement_ticks(AnchorState::Open { remaining: 220.0 });
    assert_eq!(open, closed);
}

#[test]
fn marching_reinforcements_wait_for_space_instead_of_stacking() {
    let map = test_arena();
    let mut waves = Waves::default();
    let mut events = Vec::new();
    waves.tick(2.0, map, &mut [], &mut events, &mut [], &[]);
    waves.until_next = 0.0;
    waves.tick(0.01, map, &mut [], &mut events, &mut [], &[]);
    waves
        .units
        .retain(|unit| unit.team == Team::Tide && unit.lane == 1);
    let front = Vec3::new(-11.0, MINION_RADIUS, 0.0);
    let rear = front - Vec3::X * 0.95;
    waves.units[0].position = front;
    waves.units[1].position = rear;
    waves.tick(0.02, map, &mut [], &mut events, &mut [], &[]);
    assert!(waves.units[0].position.x > front.x);
    assert_eq!(waves.units[1].position, rear);
    waves.units[0].health = 0.0;
    waves.tick(0.02, map, &mut [], &mut events, &mut [], &[]);
    assert!(waves.units[1].position.x > rear.x);
}

#[test]
fn hitting_a_minion_ahead_of_cover_does_not_pull_an_engaged_wave() {
    let map = test_arena();
    let mut state = MatchState::on_map(HeroId::Brann, map);
    let mut waves = Waves::default();
    let mut events = Vec::new();
    waves.tick(2.0, map, &mut [], &mut events, &mut [], &[]);
    waves.units.retain(|unit| unit.lane == 1);
    waves.units[0].position = Vec3::new(0.0, MINION_RADIUS, 4.0);
    waves.units[1].position = Vec3::new(0.95, MINION_RADIUS, 4.0);
    state.hero.position = Vec3::new(1.75, 1.0, 4.0);
    waves.units[1].receive_hit(state.hero.combatant(), 10.0, &mut events);
    for event in &events {
        if let SimEvent::Damage(damage) = *event {
            waves.retaliate(map, damage, state.hero.position);
        }
    }
    waves.tick(0.02, map, &mut [&mut state.hero], &mut events, &mut [], &[]);
    assert_eq!(waves.units[1].focused_hero(), None);
    assert!(
        matches!(waves.units[1].attack, Some((WaveTarget::Minion(id), _)) if id == waves.units[0].id)
    );
}

#[test]
fn a_ranged_minion_can_shoot_a_close_hero_before_backing_off() {
    let map = test_arena();
    let mut game = MatchState::on_map(HeroId::Sable, map);
    let mut waves = Waves::default();
    let mut events = Vec::new();
    waves.tick(2.0, map, &mut [], &mut events, &mut [], &[]);
    waves
        .units
        .retain(|unit| unit.team == Team::Gale && unit.lane == 1);
    let origin = Vec3::new(2.0, MINION_RADIUS, 4.0);
    waves.units[0].position = origin;
    waves.units[0].kind = MinionKind::Mage;
    game.hero.position = Vec3::new(-1.5, 1.0, 4.0);
    waves.tick(0.02, map, &mut [&mut game.hero], &mut events, &mut [], &[]);
    assert!(waves.units[0].attack.is_none());

    waves.units[0].position = origin;
    game.hero.position = Vec3::new(0.5, 1.0, 4.0);
    waves.tick(0.02, map, &mut [&mut game.hero], &mut events, &mut [], &[]);
    assert!(matches!(
        waves.units[0].attack,
        Some((WaveTarget::NearbyHero(_), _))
    ));
    waves.tick(
        ATTACK_WINDUP,
        map,
        &mut [&mut game.hero],
        &mut events,
        &mut [],
        &[],
    );
    assert_eq!(game.hero.health, game.hero.definition.health - 12.0);
    assert_eq!(waves.units[0].position, origin);
    waves.tick(0.10, map, &mut [&mut game.hero], &mut events, &mut [], &[]);
    assert!(waves.units[0].position.x > origin.x + 0.2);
}

fn territorial_wave(attacker: Team) -> Waves {
    let mut waves = Waves::default();
    waves.tick(2.0, test_arena(), &mut [], &mut Vec::new(), &mut [], &[]);
    waves
        .units
        .retain(|unit| unit.team != attacker || unit.lane == 1);
    let direction = if attacker == Team::Tide { 1.0 } else { -1.0 };
    for unit in &mut waves.units {
        let (x, z) = if unit.team == attacker {
            (-2.4, 0.6)
        } else {
            [(0.0, 0.0), (3.0, 0.0), (2.4, 4.0)][unit.lane]
        };
        unit.position = Vec3::new(x * direction, MINION_RADIUS, z);
        if unit.team == attacker || unit.lane < 2 {
            unit.lane = 1;
        }
    }
    waves
}

fn hero_hit(attacker: &HeroState, victim: &HeroState) -> Damage {
    Damage {
        kind: crate::DamageKind::BasicAttack,
        mitigated: 0.0,
        source: attacker.combatant(),
        target: victim.combatant(),
        position: victim.position,
        amount: 20.0,
        tick_fraction: 1.0,
    }
}

#[test]
fn last_hits_do_not_draw_aggro_on_either_side_of_the_wave() {
    let map = test_arena();
    let game = MatchState::on_map(HeroId::Sable, map);
    for (hero, direction) in [(&game.hero, 1.0), (&game.enemy, -1.0)] {
        for x in [-3.0, -1.0, 1.0] {
            let mut waves = territorial_wave(hero.team);
            let victim = waves
                .units
                .iter_mut()
                .find(|u| u.team != hero.team && u.position.x == 0.0)
                .unwrap();
            let hit = Damage {
                target: victim.combatant(),
                position: victim.position,
                ..hero_hit(hero, &game.enemy)
            };
            victim.health = 0.0;
            waves.retaliate(map, hit, Vec3::new(x * direction, 1.0, 0.0));
            assert!(waves.units.iter().all(|unit| unit.focused_hero().is_none()));
        }
    }
}

#[test]
fn hero_hits_draw_aggro_on_either_side_from_either_base() {
    let map = test_arena();
    let mut game = MatchState::on_map(HeroId::Sable, map);
    for direction in [1.0, -1.0] {
        let (attacker, victim) = if direction > 0.0 {
            (&mut game.hero, &mut game.enemy)
        } else {
            (&mut game.enemy, &mut game.hero)
        };
        victim.position = Vec3::new(2.4 * direction, 1.0, 0.4);
        let hit = hero_hit(attacker, victim);
        for x in [-3.0, -0.2, 0.0, 0.8] {
            let mut waves = territorial_wave(attacker.team);
            attacker.position = Vec3::new(x * direction, 1.0, -0.4);
            waves.retaliate(map, hit, attacker.position);
            for unit in &waves.units {
                let eligible = unit.team == victim.team && unit.lane == 1;
                assert_eq!(
                    unit.focused_hero(),
                    eligible.then_some(attacker.team),
                    "attacker {:?} at {x}, minion {} in lane {}",
                    attacker.team,
                    unit.id,
                    unit.lane
                );
            }
        }
    }
}

#[test]
fn crossing_the_foe_front_and_hitting_the_hero_reforms_the_defending_wave() {
    use crate::{MatchCommand, presentation::MinionView};

    let map = test_arena();
    let mut game = MatchState::on_map(HeroId::Sable, map);
    // Keep both heroes under manual control while using the normal match tick and attack path.
    game.bots.clear();
    game.other_heroes.insert(
        HeroInstanceId(2),
        HeroState::at_spawn(HeroInstanceId(2), HeroId::Sable, Team::Tide, map),
    );
    game.towers.clear();
    game.waves.until_next = 30.0;
    game.hero.position = Vec3::new(-0.45, 1.0, -1.75);
    game.enemy.position = Vec3::new(2.1, 1.0, -0.75);
    let attacker = game.hero.combatant();
    let defender = game.enemy.combatant();
    let formation = [
        (Team::Tide, MinionKind::Warrior, -2.2, 0.0),
        (Team::Gale, MinionKind::Warrior, 0.0, -0.4),
        (Team::Gale, MinionKind::Warrior, 0.0, 0.78),
        (Team::Gale, MinionKind::Warrior, 0.18, 1.96),
        (Team::Gale, MinionKind::Mage, 3.0, -2.1),
        (Team::Gale, MinionKind::Archer, 6.3, -0.8),
        (Team::Gale, MinionKind::Mage, 7.4, -2.7),
    ];
    for (id, (team, kind, x, z)) in formation.into_iter().enumerate() {
        let position = Vec3::new(x, MINION_RADIUS, z);
        let mut unit = Minion::replica(MinionView {
            id: id as u32,
            team,
            kind,
            position,
            previous: position,
            facing: if team == Team::Tide {
                Vec3::X
            } else {
                Vec3::NEG_X
            },
            health: 900.0,
            pose: 0.0,
            slowed: false,
        });
        unit.lane = 1;
        unit.waypoint = 1;
        unit.replica_pose = None;
        game.waves.units.push(unit);
    }
    let foe_boundary = |game: &MatchState| {
        game.waves
            .wave_boundary(map, &game.waves.units[1], Team::Tide)
            .unwrap()
    };
    assert!(!foe_boundary(&game).is_on_foe_side(game.hero.position.xz()));
    for _ in 0..10 {
        assert!(game.apply_command(MatchCommand::Move {
            direction: Vec3::X.to_array()
        }));
    }
    assert!(foe_boundary(&game).is_on_foe_side(game.hero.position.xz()));
    assert!(
        game.minions()
            .iter()
            .all(|unit| unit.focused_hero().is_none())
    );

    let aim = MatchCommand::AimAt {
        point: game.enemy.position.to_array(),
    };
    game.step([aim, MatchCommand::BasicAttack]);
    let mut struck_hero = false;
    let mut formation_at_hit = [Vec3::ZERO; 7];
    for _ in 0..60 {
        game.step([]);
        if game.events.iter().any(|event| {
            matches!(event, SimEvent::Damage(hit) if hit.source == attacker && hit.target == defender)
        }) {
            struck_hero = true;
            for unit in game.minions() {
                formation_at_hit[unit.id() as usize] = unit.position;
                assert_eq!(
                    unit.focused_hero(),
                    (unit.team == Team::Gale).then_some(Team::Tide),
                    "defending unit {} ({:?}) did not react",
                    unit.id(),
                    unit.kind,
                );
            }
            break;
        }
    }
    assert!(
        struck_hero,
        "the player's basic attack must damage the defender"
    );
    for unit in &game.minions()[1..] {
        let reach = unit.kind.reach() - MINION_RADIUS + game.hero.hurtbox().radius;
        assert_eq!(
            unit.position.distance(game.hero.position) <= reach,
            unit.id() == 4,
            "unit {} started at the wrong range for this scenario",
            unit.id(),
        );
    }
    let mut first_hit = [None; 7];
    for tick in 0..150 {
        game.step([]);
        let minions = game.minions();
        for (index, unit) in minions.iter().enumerate() {
            for neighbor in &minions[index + 1..] {
                assert!(
                    !unit
                        .collision_footprint()
                        .unwrap()
                        .overlaps(neighbor.collision_footprint().unwrap()),
                    "units {} and {} overlap at tick {tick}",
                    unit.id(),
                    neighbor.id(),
                );
            }
        }
        for event in &game.events {
            if let SimEvent::Damage(hit) = event
                && hit.target == attacker
                && let Combatant::Minion {
                    id,
                    team: Team::Gale,
                } = hit.source
            {
                let position = game.minion(id).unwrap().position;
                first_hit[id as usize].get_or_insert((tick, position));
            }
        }
    }
    let (prompt, mage_position) = first_hit[4].expect("the in-range Mage fires");
    assert!(prompt < 30, "the in-range Mage took {prompt} ticks to fire");
    assert!(mage_position.distance(formation_at_hit[4]) < 0.12);
    for id in 1..=6 {
        assert!(
            first_hit[id].is_some(),
            "defender {id} never hit the intruding hero"
        );
        if id != 4 {
            let (tick, position) = first_hit[id].unwrap();
            assert!(
                tick > prompt,
                "defender {id} hit before the stationary Mage"
            );
            assert!(
                position.distance(formation_at_hit[id]) > 0.25,
                "defender {id} did not leave its starting formation to attack",
            );
        }
    }
}

#[test]
fn hero_retaliation_survives_cover_and_expires() {
    let mut game = MatchState::on_map(HeroId::Sable, test_arena());
    let mut waves = territorial_wave(Team::Tide);
    let friendly = waves
        .units
        .iter_mut()
        .find(|unit| unit.team == Team::Tide)
        .unwrap();
    friendly.position.x = 1.5;
    game.hero.position = Vec3::new(0.8, 1.0, -0.4);
    game.enemy.position = Vec3::new(2.4, 1.0, 0.4);
    waves.retaliate(
        test_arena(),
        hero_hit(&game.hero, &game.enemy),
        game.hero.position,
    );
    let mut events = Vec::new();
    waves.tick(
        0.02,
        test_arena(),
        &mut [&mut game.hero],
        &mut events,
        &mut [],
        &[],
    );
    assert!(
        waves
            .units
            .iter()
            .any(|unit| unit.focused_hero() == Some(Team::Tide))
    );
    waves.tick(
        AGGRO_SECONDS,
        test_arena(),
        &mut [&mut game.hero],
        &mut events,
        &mut [],
        &[],
    );
    assert!(waves.units.iter().all(|unit| unit.focused_hero().is_none()));
}

#[test]
fn crossing_the_front_does_not_drop_hero_priority_before_two_seconds() {
    let map = test_arena();
    let mut game = MatchState::on_map(HeroId::Sable, map);
    let mut waves = territorial_wave(Team::Tide);
    waves
        .units
        .retain(|unit| unit.team == Team::Tide || unit.position.x == 0.0);
    let friendly = waves
        .units
        .iter_mut()
        .find(|unit| unit.team == Team::Tide)
        .unwrap();
    friendly.position = Vec3::new(-0.7, MINION_RADIUS, 0.55);
    let ally_id = friendly.id;
    let foe_id = waves
        .units
        .iter()
        .find(|unit| unit.team == Team::Gale)
        .unwrap()
        .id;
    game.hero.position = Vec3::new(0.8, 1.0, -0.4);
    game.enemy.position = Vec3::new(2.0, 1.0, 0.4);
    waves.retaliate(map, hero_hit(&game.hero, &game.enemy), game.hero.position);
    let mut events = Vec::new();
    for x in [0.8, -0.2, -0.7] {
        game.hero.position.x = x;
        waves.tick(0.02, map, &mut [&mut game.hero], &mut events, &mut [], &[]);
        let foe = waves.units.iter().find(|unit| unit.id == foe_id).unwrap();
        assert_eq!(foe.focused_hero(), Some(Team::Tide), "at x={x}");
        assert!(matches!(foe.attack, Some((WaveTarget::Hero(_), _))));
    }
    game.hero.position.x = -0.9;
    for _ in 0..95 {
        waves.tick(0.02, map, &mut [&mut game.hero], &mut events, &mut [], &[]);
    }
    let foe = waves.units.iter().find(|unit| unit.id == foe_id).unwrap();
    assert_eq!(foe.focused_hero(), Some(Team::Tide));
    for _ in 0..4 {
        waves.tick(0.02, map, &mut [&mut game.hero], &mut events, &mut [], &[]);
    }
    let foe = waves.units.iter().find(|unit| unit.id == foe_id).unwrap();
    assert_eq!(foe.focused_hero(), None);
    assert!(!matches!(foe.attack, Some((WaveTarget::Hero(_), _))));
    assert!(waves.units.iter().any(|u| u.id == ally_id));
}

#[test]
fn crossing_the_friendly_line_far_from_the_wave_does_not_clear_aggro() {
    let map = test_arena();
    let mut game = MatchState::on_map(HeroId::Sable, map);
    let mut waves = territorial_wave(Team::Tide);
    waves
        .units
        .retain(|unit| unit.team == Team::Tide || unit.position.x == 0.0);
    game.hero.position = Vec3::new(0.8, 1.0, -0.4);
    game.enemy.position = Vec3::new(2.0, 1.0, 0.4);
    waves.retaliate(map, hero_hit(&game.hero, &game.enemy), game.hero.position);
    let friendly = waves
        .units
        .iter_mut()
        .find(|unit| unit.team == Team::Tide)
        .unwrap();
    friendly.position = Vec3::new(-0.7, MINION_RADIUS, 8.5);
    game.hero.position.x = -0.9;
    waves.tick(
        0.02,
        map,
        &mut [&mut game.hero],
        &mut Vec::new(),
        &mut [],
        &[],
    );
    assert_eq!(
        waves
            .units
            .iter()
            .find(|unit| unit.team == Team::Gale)
            .unwrap()
            .focused_hero(),
        Some(Team::Tide)
    );
}

#[test]
fn hero_fights_in_another_lane_or_between_waves_do_not_share_aggro() {
    let map = test_arena();
    let mut game = MatchState::on_map(HeroId::Sable, map);
    game.hero.position = Vec3::new(0.8, 1.0, -0.4);
    game.enemy.position = Vec3::new(2.4, 1.0, 4.0);
    for same_lane in [false, true] {
        let mut waves = territorial_wave(Team::Tide);
        if same_lane {
            let other = waves
                .units
                .iter_mut()
                .find(|unit| unit.team == Team::Gale && unit.lane == 2)
                .unwrap();
            other.lane = 1;
            other.wave += 1;
        }
        waves.retaliate(map, hero_hit(&game.hero, &game.enemy), game.hero.position);
        assert!(waves.units.iter().all(|unit| unit.focused_hero().is_none()));
    }
}

#[test]
fn alone_a_hero_draws_retaliation_without_allied_minions() {
    let map = test_arena();
    let mut game = MatchState::on_map(HeroId::Sable, map);
    game.hero.position = Vec3::new(0.85, 1.0, 0.0);
    game.enemy.position = Vec3::new(2.4, 1.0, 0.4);
    let hit = hero_hit(&game.hero, &game.enemy);
    let mut waves = territorial_wave(Team::Tide);
    waves
        .units
        .retain(|unit| unit.team == Team::Gale && unit.position.x == 0.0);
    waves.retaliate(map, hit, game.hero.position);
    let mut events = Vec::new();
    waves.tick(0.02, map, &mut [&mut game.hero], &mut events, &mut [], &[]);
    assert!(matches!(
        waves.units[0].attack,
        Some((WaveTarget::Hero(_), _))
    ));
    waves.tick(
        ATTACK_WINDUP,
        map,
        &mut [&mut game.hero],
        &mut events,
        &mut [],
        &[],
    );
    assert!(game.hero.health < game.hero.definition.health);
    assert_eq!(waves.units[0].focused_hero(), Some(Team::Tide));
}

#[test]
fn retaliating_minions_return_to_the_wave_when_the_last_hero_hit_expires() {
    let map = test_arena();
    let mut state = MatchState::on_map(HeroId::Brann, map);
    let mut waves = Waves::default();
    let mut events = Vec::new();
    waves.tick(2.0, map, &mut [], &mut events, &mut [], &[]);
    waves.units.retain(|unit| unit.lane == 1);
    waves.units[0].position = Vec3::new(0.0, MINION_RADIUS, 4.0);
    waves.units[1].position = Vec3::new(0.95, MINION_RADIUS, 4.0);
    waves.units[0].health = 900.0;
    waves.units[1].health = 900.0;
    state.hero.position = Vec3::new(1.75, 1.0, 4.0);
    state.enemy.position = Vec3::new(1.2, 1.0, 4.9);
    let hit = Damage {
        kind: crate::DamageKind::BasicAttack,
        mitigated: 0.0,
        source: state.hero.combatant(),
        target: state.enemy.combatant(),
        amount: 20.0,
        position: state.enemy.position,
        tick_fraction: 1.0,
    };
    waves.retaliate(map, hit, state.hero.position);
    let ticks = (AGGRO_SECONDS * 60.0) as usize;
    for tick in 0..ticks + 90 {
        if tick == 30 {
            waves.retaliate(map, hit, state.hero.position);
        }
        waves.tick(
            1.0 / 60.0,
            map,
            &mut [&mut state.hero],
            &mut events,
            &mut [],
            &[],
        );
        if tick == ticks {
            assert_eq!(waves.units[1].focused_hero(), Some(Team::Tide));
            // Hitting a minion must not restart the hero timer.
            let minion_hit = Damage {
                target: waves.units[1].combatant(),
                position: waves.units[1].position,
                ..hit
            };
            waves.retaliate(map, minion_hit, state.hero.position);
        }
    }
    assert_eq!(waves.units[1].focused_hero(), None);
    assert!(state.hero.health < state.hero.definition.health);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, SimEvent::Damage(hit)
        if matches!(hit.source, Combatant::Minion { team: Team::Gale, .. })
            && matches!(hit.target, Combatant::Minion { team: Team::Tide, .. })))
    );
}

#[test]
fn minion_windups_do_not_deal_damage_until_release_and_trades_are_simultaneous() {
    let map = test_arena();
    let mut waves = Waves::default();
    let mut events = Vec::new();
    waves.tick(2.0, map, &mut [], &mut events, &mut [], &[]);
    waves.units.retain(|unit| unit.lane == 1);
    for (index, unit) in waves.units.iter_mut().enumerate() {
        unit.position = Vec3::new(index as f32 * 0.9, MINION_RADIUS, 4.0);
        unit.previous = unit.position;
    }
    waves.tick(0.02, map, &mut [], &mut events, &mut [], &[]);
    assert!(
        waves
            .units
            .iter()
            .all(|unit| unit.attack.is_some() && unit.health == 90.0)
    );
    assert!(events.is_empty());
    waves.tick(2.0 * ATTACK_WINDUP, map, &mut [], &mut events, &mut [], &[]);
    assert!(
        waves
            .units
            .iter()
            .all(|unit| unit.health == 80.625 && unit.attack_pose(ATTACK_WINDUP) > 0.98)
    );
    for unit in &waves.units {
        assert!(events.iter().any(|event| matches!(event,
            SimEvent::MinionStrike { id, landed: true, tick_fraction, .. }
                if *id == unit.id && *tick_fraction == 0.5
        )));
    }
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, SimEvent::Damage(hit) if hit.tick_fraction == 0.5))
            .count(),
        2
    );
}

#[test]
fn a_minion_can_finish_a_swing_without_landing_a_hit() {
    let map = test_arena();
    let mut waves = Waves::default();
    let mut events = Vec::new();
    waves.tick(2.0, map, &mut [], &mut events, &mut [], &[]);
    waves.units.retain(|unit| unit.lane == 1);
    for (index, unit) in waves.units.iter_mut().enumerate() {
        unit.position = Vec3::new(index as f32 * 0.9, MINION_RADIUS, 4.0);
    }
    waves.tick(0.02, map, &mut [], &mut events, &mut [], &[]);
    assert!(waves.units.iter().all(|unit| unit.attack.is_some()));
    waves.units[1].position.x += 2.0;
    waves.tick(ATTACK_WINDUP, map, &mut [], &mut events, &mut [], &[]);
    assert_eq!(events.len(), 2);
    for unit in &waves.units {
        assert_eq!(unit.health, map.minion_health);
        assert!(events.iter().any(|event| matches!(event,
            SimEvent::MinionStrike { id, landed: false, .. } if *id == unit.id
        )));
    }
}

#[test]
fn defending_a_hero_overrides_minion_targets_until_the_aggressor_leaves() {
    let map = test_arena();
    let mut state = MatchState::on_map(HeroId::Brann, map);
    let mut waves = Waves::default();
    let mut events = Vec::new();
    waves.tick(2.0, map, &mut [], &mut events, &mut [], &[]);
    waves.units.retain(|unit| unit.lane == 1);
    for (index, unit) in waves.units.iter_mut().enumerate() {
        unit.position = Vec3::new(index as f32 * 0.9, MINION_RADIUS, 4.0);
        unit.previous = unit.position;
    }
    state.hero.position = Vec3::new(1.8, 1.0, 4.0);
    state.enemy.position = Vec3::new(1.8, 1.0, 4.8);
    waves.tick(
        0.02,
        map,
        &mut [&mut state.hero, &mut state.enemy],
        &mut events,
        &mut [],
        &[],
    );
    let g = waves
        .units
        .iter()
        .position(|unit| unit.team == Team::Gale)
        .unwrap();
    assert!(matches!(
        waves.units[g].attack,
        Some((WaveTarget::Minion(_), _))
    ));
    waves.retaliate(
        map,
        Damage {
            kind: crate::DamageKind::BasicAttack,
            mitigated: 0.0,
            source: state.hero.combatant(),
            target: state.enemy.combatant(),
            position: state.enemy.position,
            amount: 20.0,
            tick_fraction: 1.0,
        },
        state.hero.position,
    );
    waves.tick(
        0.02,
        map,
        &mut [&mut state.hero, &mut state.enemy],
        &mut events,
        &mut [],
        &[],
    );
    assert!(matches!(
        waves.units[g].attack,
        Some((WaveTarget::Hero(HeroInstanceId(0)), _))
    ));

    let mut ally = state.hero.clone();
    ally.instance = HeroInstanceId(2);
    state.hero.position = Vec3::new(-12.0, 1.0, 6.0);
    waves.tick(
        ATTACK_WINDUP,
        map,
        &mut [&mut ally, &mut state.hero, &mut state.enemy],
        &mut events,
        &mut [],
        &[],
    );
    assert_eq!(waves.units[g].focused_hero(), None);
    assert_eq!(state.hero.health, state.hero.definition.health);
    assert_eq!(ally.health, ally.definition.health);
    assert!(matches!(
        waves.units[g].attack,
        Some((WaveTarget::Minion(_), _))
    ));
}

#[test]
fn defending_minions_hold_briefly_when_an_aggressor_breaks_sight() {
    let map = test_arena();
    let mut state = MatchState::on_map(HeroId::Brann, map);
    let mut waves = Waves::default();
    let mut events = Vec::new();
    waves.tick(2.0, map, &mut [], &mut events, &mut [], &[]);
    waves.units.retain(|unit| unit.lane == 1);
    let position = Vec3::new(2.5, MINION_RADIUS, 2.6);
    waves.units[0].position = Vec3::new(0.8, MINION_RADIUS, -2.0);
    waves.units[1].position = position;
    state.enemy.position = position + Vec3::Y;
    let hit = Damage {
        kind: crate::DamageKind::BasicAttack,
        mitigated: 0.0,
        source: state.hero.combatant(),
        target: state.enemy.combatant(),
        position: state.enemy.position,
        amount: 20.0,
        tick_fraction: 1.0,
    };
    waves.retaliate(map, hit, Vec3::new(-12.0, 1.0, 2.6));
    assert_eq!(waves.units[1].focused_hero(), None);

    state.hero.position = Vec3::new(3.0, 1.0, -2.0);
    waves.retaliate(map, hit, state.hero.position);
    assert_eq!(waves.units[1].focused_hero(), Some(Team::Tide));
    state.hero.position = Vec3::new(5.5, 1.0, 2.6);
    waves.tick(0.20, map, &mut [&mut state.hero], &mut events, &mut [], &[]);
    assert_eq!(waves.units[1].focused_hero(), Some(Team::Tide));
    assert_eq!(waves.units[1].position, position);
    waves.tick(0.25, map, &mut [&mut state.hero], &mut events, &mut [], &[]);
    assert_eq!(waves.units[1].focused_hero(), None);
}

#[test]
fn defending_minions_do_not_aggro_across_an_open_gap() {
    let arena = include_str!("../../../testdata/combat_arena.ron").replace(
        "(start: (-21.0, 0.0, 0.0), end: (21.0, 0.0, 0.0), width: 20.0, thickness: 1.0)",
        "(start: (-21.0, 0.0, 0.0), end: (-1.0, 0.0, 0.0), width: 20.0, thickness: 1.0),
         (start: (1.0, 0.0, 0.0), end: (21.0, 0.0, 0.0), width: 20.0, thickness: 1.0)",
    );
    let map = &Terrain::from_ron(&arena).unwrap();
    let mut waves = Waves::default();
    waves.tick(2.0, map, &mut [], &mut Vec::new(), &mut [], &[]);
    waves.units.retain(|unit| unit.lane == 0);
    waves.units[0].position = Vec3::new(3.0, MINION_RADIUS, 0.0);
    let unit = waves
        .units
        .iter_mut()
        .find(|unit| unit.team == Team::Gale)
        .unwrap();
    let id = unit.id;
    unit.position = Vec3::new(-2.5, MINION_RADIUS, 0.0);
    let damage = Damage {
        kind: crate::DamageKind::BasicAttack,
        mitigated: 0.0,
        source: Combatant::Hero {
            id: HeroInstanceId(0),
            team: Team::Tide,
            hero: HeroId::Sable,
        },
        target: Combatant::Hero {
            id: HeroInstanceId(1),
            team: Team::Gale,
            hero: HeroId::Sable,
        },
        position: Vec3::new(-2.0, 1.0, 0.5),
        amount: 20.0,
        tick_fraction: 1.0,
    };
    let across = Vec3::new(1.5, 1.0, 0.0);
    assert!(
        map.sphere_cast(unit.position.to_array(), across.to_array(), 0.03)
            .is_none()
    );
    waves.retaliate(map, damage, across);
    let focus = |waves: &Waves| {
        waves
            .units
            .iter()
            .find(|unit| unit.id == id)
            .unwrap()
            .focused_hero()
    };
    assert_eq!(focus(&waves), None);
    waves.units[0].position = Vec3::new(-4.5, MINION_RADIUS, 0.0);
    waves.retaliate(map, damage, Vec3::new(-1.55, 1.0, 0.0));
    assert_eq!(focus(&waves), Some(Team::Tide));
    waves.tick(0.02, map, &mut [], &mut Vec::new(), &mut [], &[]);
    assert_eq!(focus(&waves), None);
}

#[test]
fn unassisted_gale_reach_waves_clear_before_reinforcements() {
    check_wave_timing(Terrain::gale_reach());
}

#[test]
fn unassisted_bellring_waves_clear_before_reinforcements() {
    check_wave_timing(Terrain::the_bellring());
}

fn check_wave_timing(map: &'static Terrain) {
    let seed = crate::RandomSeed::parse("unassisted-wave-timing").unwrap();
    let mut game = MatchState::on_map_with_seed(HeroId::Sable, map, seed);
    game.enemy.health = 0.0;
    game.enemy.respawn_at = Some(f32::INFINITY);
    let mut starts = vec![vec![None; map.lanes.len()]; 3];
    let mut finished = vec![vec![false; map.lanes.len()]; 3];
    for tick in 1..=MATCH_TICK_HZ * 265 {
        game.step([]);
        for event in &game.events {
            if let SimEvent::Damage(hit) = event
                && let Combatant::Minion { id, .. } = hit.source
                && matches!(hit.target, Combatant::Minion { .. })
                && let Some(unit) = game.minion(id)
                && unit.wave < 3
            {
                if unit.wave > 0 {
                    assert!(
                        finished[unit.wave as usize - 1][unit.lane],
                        "wave {} joined an unfinished fight in lane {}",
                        unit.wave,
                        unit.lane
                    );
                }
                starts[unit.wave as usize][unit.lane].get_or_insert(tick);
            }
        }
        for (wave, lanes) in starts.iter().enumerate() {
            for (lane, start) in lanes.iter().enumerate() {
                let Some(start) = start else { continue };
                if finished[wave][lane] {
                    continue;
                }
                let seconds = (tick - start) as f32 / MATCH_TICK_HZ as f32;
                assert!(
                    seconds <= 27.0,
                    "wave {wave} lane {lane} still fighting after {seconds}s"
                );
                if game
                    .minions()
                    .iter()
                    .all(|u| u.wave as usize != wave || u.lane != lane)
                {
                    assert!(
                        seconds >= 16.0,
                        "wave {wave} lane {lane} cleared in {seconds}s"
                    );
                    finished[wave][lane] = true;
                }
            }
        }
        if finished.iter().flatten().all(|done| *done) {
            return;
        }
    }
    panic!("unresolved fights {finished:?}");
}

#[test]
#[ignore = "sixteen minutes of lane traffic at match tick rate"]
fn sustained_gale_reach_traffic_keeps_friendly_waves_separate() {
    let mut game = MatchState::new(HeroId::Sable);
    game.enemy.health = 0.0;
    game.enemy.respawn_at = Some(f32::INFINITY);
    for tick in 1..=MATCH_TICK_HZ * 960 {
        game.step([]);
        if tick % MATCH_TICK_HZ == 0 {
            for unit in game.minions() {
                assert!(
                    !game.minions().iter().any(|other| other.team == unit.team
                        && other.lane == unit.lane
                        && other.wave != unit.wave
                        && other.position.distance_squared(unit.position) < 12.0_f32.powi(2)),
                    "friendly waves bunched in lane {} at tick {tick}",
                    unit.lane
                );
            }
        }
    }
    assert!(game.time > 959.0);
}

#[test]
fn minion_crowd_control_blocks_marching_and_attacks_and_respects_immunity_and_cleanse() {
    let map = test_arena();
    let mut state = MatchState::on_map(HeroId::Brann, map);
    let mut waves = Waves::default();
    let mut events = Vec::new();
    waves.tick(2.0, map, &mut [], &mut events, &mut [], &[]);
    assert!(!waves.units.is_empty());

    // Root stops marching while keeping the unit alive.
    let start = waves.units[0].position;
    assert!(matches!(
        waves.units[0].apply_cc(CcKind::Root, 1.0),
        CcOutcome::Applied { .. }
    ));
    assert!(waves.units[0].cc_mask().rooted);
    waves.tick(0.2, map, &mut [], &mut events, &mut [], &[]);
    assert_eq!(
        waves.units[0].position, start,
        "rooted minion must not march"
    );

    // Cleanse HardCcOnly clears root and lets the minion march again.
    assert_eq!(waves.units[0].cleanse(CleanseFilter::HardCcOnly), 1);
    assert!(!waves.units[0].cc_mask().rooted);

    // Stun cancels in-flight attacks and prevents movement or damage to a nearby hero.
    waves.units[0].position = Vec3::new(0.0, MINION_RADIUS, 0.0);
    state.enemy.position = Vec3::new(0.8, 1.0, 0.0);
    waves.units[0].team = Team::Tide;
    waves.units[0].attack = Some((WaveTarget::Hero(state.enemy.instance), 0.05));
    assert!(matches!(
        waves.units[0].apply_cc(CcKind::Stun, 1.0),
        CcOutcome::Applied { .. }
    ));
    let hp_before = state.enemy.health;
    waves.tick(0.1, map, &mut [&mut state.enemy], &mut events, &mut [], &[]);
    assert_eq!(
        state.enemy.health, hp_before,
        "stunned minion must not strike"
    );
    assert_eq!(
        waves.units[0].position,
        Vec3::new(0.0, MINION_RADIUS, 0.0),
        "stunned minion must not move"
    );

    // Immunity blocks both slows and hard CC on minions.
    waves.units[0].cleanse(CleanseFilter::AllCc);
    waves.units[0].grant_cc_immunity(2.0);
    assert_eq!(
        waves.units[0].apply_cc(CcKind::Slow { multiplier: 0.5 }, 1.0),
        CcOutcome::BlockedByImmunity
    );
    assert_eq!(
        waves.units[0].apply_cc(CcKind::Stun, 1.0),
        CcOutcome::BlockedByImmunity
    );
}
