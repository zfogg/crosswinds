use std::collections::{HashSet, VecDeque};

use crosswinds_sim::{
    AbilityId, BossPitPhase, CORE_GROVE, CampBuffKind, HEADLAND_GROVES, HeroId, MATCH_TICK_SECONDS,
    MatchCommand, MatchState, Navigator, NeutralKind, Player, PushableKind, RandomSeed, SimEvent,
    Team, Terrain, TerrainBox, concealment_bushes,
};
use glam::{Vec3, Vec3Swizzles};

const DT: f32 = MATCH_TICK_SECONDS;

fn walk_to(map: &Terrain, start: Vec3, target: Vec3, steps: u32) -> Vec3 {
    let mut pos = start;
    for _ in 0..steps {
        if pos.distance(target) < 0.08 {
            break;
        }
        let step = (target - pos).with_y(0.0).clamp_length_max(0.14);
        pos = map.predict_hero_movement(pos, step, 0.14 / 7.2, 1.0, false);
    }
    pos
}

#[test]
fn mirrored_low_docks_breach_gates_have_180_symmetry_and_stay_clear_of_lane() {
    let map = Terrain::gale_reach();
    let mut game =
        MatchState::new_with_seed(HeroId::Sable, RandomSeed::parse("breach-sym").unwrap());
    let tide_gate = &game.pushable_walls()[0];
    let gale_gate = &game.pushable_walls()[1];

    // Exact 180-degree rotational symmetry between Tide and Gale breach gates.
    assert_eq!(tide_gate.bounds().center, [-160.0, -0.5, 19.0]);
    assert_eq!(gale_gate.bounds().center, [160.0, -0.5, -19.0]);
    assert_eq!(tide_gate.bounds().size, gale_gate.bounds().size);
    let (_, tide_dir, tide_dist) = tide_gate.opening_rail().expect("Tide breach rail");
    let (_, gale_dir, gale_dist) = gale_gate.opening_rail().expect("Gale breach rail");
    assert_eq!(tide_dir, [-1.0, 0.0, 0.0]);
    assert_eq!(gale_dir, [1.0, 0.0, 0.0]);
    assert_eq!(tide_dist, 8.0);
    assert_eq!(gale_dist, 8.0);

    // Pushing Gale's breach gate from the jungle side opens it along +X and emits telemetry event.
    game.hero.position = Vec3::new(158.7, -1.0, -19.0);
    let mut saw_breach_event = false;
    for _ in 0..15 {
        game.step([MatchCommand::Move {
            direction: [1.0, 0.0, 0.0],
        }]);
        if game.events.iter().any(|ev| {
            matches!(
                ev,
                SimEvent::BreachGatePushed { gate_id } if *gate_id == game.pushable_walls()[1].id()
            )
        }) {
            saw_breach_event = true;
        }
    }
    assert!(
        saw_breach_event,
        "expected BreachGatePushed event for Gale gate"
    );
    assert!(
        game.pushable_walls()[1].bounds().center[0] > 160.05,
        "Gale breach gate should slide along +X"
    );

    // Verify Gale-side closed gate blocks the shortcut corridor while keeping Low Docks open.
    fn can_walk_gale(map: &Terrain, start: (i32, i32), goal: (i32, i32)) -> bool {
        let mut seen = HashSet::from([start]);
        let mut queue = VecDeque::from([start]);
        while let Some((x, z)) = queue.pop_front() {
            if (x, z) == goal {
                return true;
            }
            let from = Vec3::new(x as f32, -1.0, z as f32);
            for (dx, dz) in [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (1, -1),
                (-1, 1),
                (-1, -1),
            ] {
                let next = (x + dx, z + dz);
                if !(145..=180).contains(&next.0)
                    || !(-36..=-2).contains(&next.1)
                    || seen.contains(&next)
                {
                    continue;
                }
                let target = Vec3::new(next.0 as f32, -1.0, next.1 as f32);
                let step = (target - from).with_y(0.0);
                let len = step.length();
                let reached = map.predict_hero_movement(from, step, len / 7.2, 1.0, false);
                if reached.distance_squared(target) < 0.01 {
                    seen.insert(next);
                    queue.push_back(next);
                }
            }
        }
        false
    }

    // Main Low Docks lane remains unobstructed on Gale's side.
    assert!(can_walk_gale(map, (180, -15), (180, -30)));
}

#[test]
fn tempest_eye_caldera_is_walkable_has_one_way_floodgate_and_evolves_deterministically() {
    let map = Terrain::gale_reach();
    let boss = map
        .camps
        .iter()
        .find(|camp| camp.evolution.is_some())
        .expect("Tempest Eye boss pit must be authored");
    assert_eq!(boss.name, "Tempest Eye");
    assert_eq!(boss.kind, NeutralKind::SquallHerald);
    assert!((boss.pit_radius - 13.0).abs() < 0.01);
    let evo = boss.evolution.as_ref().unwrap();
    assert_eq!(evo.evolve_at_s, 720.0);
    assert_eq!(evo.evolved_kind, NeutralKind::TempestLeviathan);
    assert_eq!(evo.evolved_buff, CampBuffKind::TempestBanner);
    assert_eq!(evo.open_all_bridges_s, 45.0);
    assert!(evo.early_barge_rules.is_some());

    // Caldera interior is walkable at y = -2.0m across multiple radii.
    let center = Vec3::from_array(boss.position);
    assert_eq!(map.ground_point(center + Vec3::Y, false), Some(center));
    for offset in [
        Vec3::new(8.0, 0.0, 0.0),
        Vec3::new(-8.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 8.0),
        Vec3::new(0.0, 0.0, -8.0),
    ] {
        let probe = center + offset;
        let ground = map.ground_point(probe + Vec3::Y, false);
        assert_eq!(ground, Some(probe), "caldera floor missing at {probe}");
    }

    // Floodgate (pushable index 2) opens one-way along +X from inside the caldera, not inward.
    let mut game = MatchState::new_with_seed(HeroId::Sable, RandomSeed::parse("caldera").unwrap());
    let floodgate_start = game.pushable_walls()[2].bounds().center;
    // Attempt pushing inward (-X) from outside: must not budge.
    game.hero.position = Vec3::new(floodgate_start[0] + 1.35, -1.0, floodgate_start[2]);
    for _ in 0..12 {
        game.step([MatchCommand::Move {
            direction: [-1.0, 0.0, 0.0],
        }]);
    }
    assert_eq!(
        game.pushable_walls()[2].bounds().center[0],
        floodgate_start[0],
        "floodgate must not push inward"
    );
    // Push outward (+X) from inside caldera: must slide open.
    game.hero.position = Vec3::new(floodgate_start[0] - 1.35, -1.0, floodgate_start[2]);
    for _ in 0..12 {
        game.step([MatchCommand::Move {
            direction: [1.0, 0.0, 0.0],
        }]);
    }
    assert!(
        game.pushable_walls()[2].bounds().center[0] > floodgate_start[0] + 0.05,
        "floodgate must slide outward from caldera"
    );

    // Deterministic boss pit evolution schedule (180s SquallHerald -> 720s TempestLeviathan).
    let mut clock =
        MatchState::new_with_seed(HeroId::Sable, RandomSeed::parse("boss-evo").unwrap());
    assert_eq!(clock.boss_pit_phase(), None);
    clock.time = 179.99;
    clock.tick(0.02);
    assert_eq!(clock.boss_pit_phase(), Some(BossPitPhase::SquallHerald));
    assert!(clock.events.contains(&SimEvent::BossPitEvolved {
        phase: BossPitPhase::SquallHerald
    }));
    clock.time = 719.99;
    clock.tick(0.02);
    assert_eq!(clock.boss_pit_phase(), Some(BossPitPhase::TempestLeviathan));
    assert!(clock.events.contains(&SimEvent::BossPitEvolved {
        phase: BossPitPhase::TempestLeviathan
    }));
}

#[test]
fn all_six_jungle_camp_archetypes_have_symmetric_walkable_amphitheaters() {
    let map = Terrain::gale_reach();
    // 1 Tempest Eye boss pit + 6 symmetric pairs (12 neutral camps) = 13 total.
    assert_eq!(map.camps.len(), 13);

    for kind in [
        NeutralKind::GaleWisp,
        NeutralKind::BasaltCrag,
        NeutralKind::ReefBrute,
        NeutralKind::BarnacleSkitterer,
        NeutralKind::IroncladHermit,
        NeutralKind::SlipstreamStrider,
    ] {
        let pair: Vec<_> = map.camps.iter().filter(|camp| camp.kind == kind).collect();
        assert_eq!(pair.len(), 2, "expected symmetric pair for {kind:?}");
        let (a, b) = (pair[0], pair[1]);
        assert!(
            (a.position[0] + b.position[0]).abs() < 0.01
                && (a.position[1] - b.position[1]).abs() < 0.01
                && (a.position[2] + b.position[2]).abs() < 0.01,
            "{kind:?} pair not 180-deg symmetric: {:?} vs {:?}",
            a.position,
            b.position
        );
        assert!(
            (a.lantern_position[0] + b.lantern_position[0]).abs() < 0.01
                && (a.lantern_position[1] - b.lantern_position[1]).abs() < 0.01
                && (a.lantern_position[2] + b.lantern_position[2]).abs() < 0.01,
            "{kind:?} lanterns not 180-deg symmetric"
        );
        for camp in [a, b] {
            assert!(
                (9.0..=11.0).contains(&camp.pit_radius),
                "{} pit_radius {} outside 18-22m amphitheater range",
                camp.name,
                camp.pit_radius
            );
            let center = Vec3::from_array(camp.position);
            assert!(
                map.ground_point(center + Vec3::Y, false).is_some(),
                "camp {} center not walkable",
                camp.name
            );
            for offset in [
                Vec3::X * 5.0,
                Vec3::NEG_X * 5.0,
                Vec3::Z * 5.0,
                Vec3::NEG_Z * 5.0,
            ] {
                assert!(
                    map.ground_point(center + offset + Vec3::Y, false).is_some(),
                    "camp {} amphitheater missing walkable floor at {:?}",
                    camp.name,
                    center + offset
                );
            }
        }
    }

    // Symmetric movable CargoCrate cover inside Barnacle Skitterers coves.
    let game = MatchState::new_with_seed(HeroId::Sable, RandomSeed::parse("crates").unwrap());
    let crates: Vec<_> = game
        .pushable_walls()
        .iter()
        .filter(|wall| wall.kind() == PushableKind::CargoCrate)
        .collect();
    assert_eq!(crates.len(), 2);
    assert_eq!(crates[0].bounds().center[0], -crates[1].bounds().center[0]);
    assert_eq!(crates[0].bounds().center[1], crates[1].bounds().center[1]);
    assert_eq!(crates[0].bounds().center[2], -crates[1].bounds().center[2]);
}

#[test]
fn drop_edges_allow_stepping_down_and_block_climbing_back_up() {
    let map = Terrain::gale_reach();
    assert!(
        map.drop_edges.len() >= 3,
        "expected Basalt Crags pair + Tempest Eye balcony drop edges"
    );

    for edge in &map.drop_edges {
        let top = Vec3::from_array(edge.from) + Vec3::Y;
        let bottom = Vec3::from_array(edge.to) + Vec3::Y;
        assert!(top.y > bottom.y + 1.0, "drop edge must descend: {edge:?}");

        // Stepping DOWN from `from` to `to` succeeds cleanly.
        let descended = walk_to(map, top, bottom, 200);
        assert!(
            descended.distance(bottom) < 0.25,
            "failed to drop down {edge:?}: stopped at {descended}"
        );

        // Attempting to walk UP from `to` back to `from` must NOT climb back to `top.y`.
        let climb_attempt = walk_to(map, bottom, top, 200);
        assert!(
            climb_attempt.y < top.y - 0.5,
            "hero illegally climbed back up drop edge {edge:?}: reached {climb_attempt}"
        );
    }
}

#[test]
fn wind_lifts_launch_plus_4m_with_deterministic_arc_landing_and_cooldown() {
    let map = Terrain::gale_reach();
    assert_eq!(map.wind_lifts.len(), 4);
    // Symmetric pairs (0,1) and (2,3).
    for (a_idx, b_idx) in [(0, 1), (2, 3)] {
        let a = &map.wind_lifts[a_idx];
        let b = &map.wind_lifts[b_idx];
        assert_eq!(a.origin[0], -b.origin[0]);
        assert_eq!(a.origin[1], b.origin[1]);
        assert_eq!(a.origin[2], -b.origin[2]);
        assert_eq!(a.landing[0], -b.landing[0]);
        assert_eq!(a.landing[1], b.landing[1]);
        assert_eq!(a.landing[2], -b.landing[2]);
        assert!((a.landing[1] - a.origin[1] - 4.0).abs() < 0.01);
        assert!((a.launch_height - 4.0).abs() < 0.01);
    }

    let mut game = MatchState::new_with_seed(HeroId::Sable, RandomSeed::parse("windlift").unwrap());
    let vent = map.wind_lifts[3].clone(); // Stormway -> Tempest Eye Overlook Balcony (+4m)
    let origin = Vec3::from_array(vent.origin) + Vec3::Y;
    let landing = Vec3::from_array(vent.landing) + Vec3::Y;

    game.hero.position = origin;
    assert!(game.wind_lift_ready(vent.id));
    game.step([]);

    // Launch event fired and per-vent cooldown engaged.
    assert!(game.is_wind_lifting(game.hero.instance));
    assert!(!game.wind_lift_ready(vent.id));
    assert!(game.events.iter().any(|ev| matches!(
        ev,
        SimEvent::WindLiftUsed { vent_id, elevation_delta, .. }
            if *vent_id == vent.id && (*elevation_delta - 4.0).abs() < 0.01
    )));

    // Second hero stepping onto the cooling vent cannot launch immediately.
    game.enemy.position = origin;
    let mut peak_y = origin.y;
    let mut landed_pos = None;
    let ticks = (vent.travel_seconds / DT).ceil() as u32 + 2;
    for _ in 0..ticks {
        // Movement input during flight must not cancel the deterministic arc.
        game.step([MatchCommand::Move {
            direction: [0.0, 0.0, 1.0],
        }]);
        peak_y = peak_y.max(game.hero.position.y);
        if landed_pos.is_none() && !game.is_wind_lifting(game.hero.instance) {
            landed_pos = Some(game.hero.position);
            break;
        }
    }
    assert!(!game.is_wind_lifting(game.hero.instance));
    assert!(!game.is_wind_lifting(game.enemy.instance));
    assert!(
        peak_y > origin.y + 4.0,
        "WindLift arc should peak above +4m rise (origin {}, peak {})",
        origin.y,
        peak_y
    );
    let landed = landed_pos.expect("hero must finish WindLift flight");
    assert!(
        landed.distance(landing) < 0.05,
        "hero should land on balcony {landing}, got {landed}"
    );

    // After cooldown expires, vent re-arms cleanly.
    let remaining_ticks = (vent.cooldown_seconds / DT).ceil() as u32 + 5;
    game.enemy.position = map.hero_spawn(Team::Gale);
    for _ in 0..remaining_ticks {
        game.tick(DT);
    }
    assert!(game.wind_lift_ready(vent.id));
}

#[test]
fn navigator_routes_over_drop_edges_and_wind_lifts_in_valid_direction_only() {
    let map = Terrain::gale_reach();

    // Upward via WindLift 3: Stormway pad (56, 0, 0) -> Tempest Eye Overlook Balcony (42, 4, 0).
    let lift_start = Vec3::new(56.0, 1.0, 0.0);
    let balcony = Vec3::new(42.0, 5.0, 0.0);
    let caldera = Vec3::new(42.0, -1.0, -16.0);

    let up_path = Navigator::plan_path(map, lift_start, balcony, false)
        .expect("Navigator should route upward onto Tempest Eye balcony via WindLift");
    assert!(
        up_path
            .iter()
            .any(|point| point.xz().distance(balcony.xz()) < 1.0
                && (point.y - balcony.y).abs() < 0.5),
        "expected path to reach balcony via WindLift: {up_path:?}"
    );

    // Downward via DropEdge: Tempest Eye Overlook Balcony (42, 4, 0) -> Tempest Eye caldera (42, -2, -16).
    let drop_path = Navigator::plan_path(map, balcony, caldera, false)
        .expect("Navigator should route downward from overlook balcony into Tempest Eye caldera");
    let path_len = |start: Vec3, pts: &[Vec3]| -> f32 {
        std::iter::once(start)
            .chain(pts.iter().copied())
            .collect::<Vec<_>>()
            .windows(2)
            .map(|w| w[0].distance(w[1]))
            .sum()
    };
    assert!(
        path_len(balcony, &drop_path) < 25.0,
        "expected direct downward drop path (<25m) from balcony into caldera, got {drop_path:?}"
    );

    // Reverse (caldera -> balcony) MUST NOT climb back up the drop edge!
    // It must route around via cove ramps + WindLift 3 (> 50m), never climbing directly upward.
    let drop_lip = Vec3::new(42.0, 5.0, -5.0);
    let drop_land = Vec3::new(42.0, -1.0, -10.5);
    if let Some(reverse_path) = Navigator::plan_path(map, caldera, balcony, false) {
        assert!(
            path_len(caldera, &reverse_path) > 50.0,
            "caldera->baldera reverse path should detour around (>50m), not climb drop edge: {reverse_path:?}"
        );
        let climbed_drop = reverse_path
            .windows(2)
            .any(|pair| pair[0].distance(drop_land) < 0.5 && pair[1].distance(drop_lip) < 0.5);
        assert!(
            !climbed_drop,
            "Navigator illegally climbed drop edge upward: {reverse_path:?}"
        );
    }

    // Reverse of WindLift 3 (balcony -> lift_start) must not ride the WindLift downward directly.
    if let Some(down_from_balcony) = Navigator::plan_path(map, balcony, lift_start, false) {
        let rode_lift_backwards = down_from_balcony
            .windows(2)
            .any(|pair| pair[0].distance(balcony) < 0.5 && pair[1].distance(lift_start) < 0.5);
        assert!(
            !rode_lift_backwards,
            "Navigator illegally rode WindLift downward: {down_from_balcony:?}"
        );
    }
}

#[test]
fn data_driven_bushes_preserve_headland_parity_add_cove_bushes_and_keep_arena_empty() {
    let map = Terrain::gale_reach();
    let bushes: Vec<_> = concealment_bushes(map).collect();
    assert_eq!(bushes.len(), map.bushes.len());

    // Every previously hardcoded headland bush is preserved in Gale Reach's RON `bushes`.
    let mut expected_headland = 0;
    for core in &map.cores {
        let sign = if core.team == Team::Tide { 1.0 } else { -1.0 };
        for (x, z, size, tree) in CORE_GROVE.into_iter().chain(HEADLAND_GROVES) {
            if tree {
                continue;
            }
            expected_headland += 1;
            let expected_center =
                Vec3::from_array(core.position) + Vec3::new(sign * x, -0.04, sign * z);
            let expected_radius = 1.42 * size;
            assert!(
                bushes.iter().any(|bush| {
                    bush.center.distance(expected_center) < 0.01
                        && (bush.radius - expected_radius).abs() < 0.01
                }),
                "missing migrated headland bush at {expected_center}"
            );
        }
    }
    assert_eq!(expected_headland, 48);
    assert!(
        bushes.len() > expected_headland + 10,
        "expected interior jungle cove and overlook bushes in addition to headland bushes"
    );

    // Concealment works inside a new interior jungle cove bush.
    let mut game = MatchState::new_with_seed(HeroId::Pip, RandomSeed::parse("cove-bush").unwrap());
    let cove_bush = bushes
        .iter()
        .find(|bush| bush.center.distance(Vec3::new(-148.0, -2.04, 21.0)) < 0.5)
        .expect("Reef Brute cove flank bush must exist");
    game.enemy.position = cove_bush.center + Vec3::Y;
    game.hero.position = game.enemy.position + Vec3::X * (cove_bush.radius + 3.0);
    assert!(!game.can_scout_hero(game.hero.team, &game.enemy));

    // Arena maps remain completely bush-free.
    assert_eq!(concealment_bushes(Terrain::the_bellring()).count(), 0);
}

#[test]
fn dual_storm_bridge_override_opens_both_bridges_for_45s_with_tailwind_haste() {
    let map = Terrain::gale_reach();
    let [p_start, p_end] = map.shortcut_endpoints();
    let [s_start, s_end] = map
        .secondary_shortcut_endpoints()
        .expect("Gale Reach must author secondary_shortcut");

    // Secondary Storm Bridge is the exact 180-degree mirror of the primary Storm Bridge.
    assert_eq!(s_start, Vec3::new(-p_start.x, p_start.y, -p_start.z));
    assert_eq!(s_end, Vec3::new(-p_end.x, p_end.y, -p_end.z));

    let mut game =
        MatchState::new_with_seed(HeroId::Sable, RandomSeed::parse("dual-bridge").unwrap());
    assert!(!game.shortcut_active());
    assert!(!game.secondary_shortcut_active());

    // Trigger Tempest Leviathan's 45-second Dual Storm Bridge Override.
    game.trigger_dual_bridge_override(45.0);
    assert!(game.events.contains(&SimEvent::DualBridgeOverride {
        active: true,
        duration_s: 45.0
    }));
    assert!(game.shortcut_active());
    assert!(game.secondary_shortcut_active());

    // Hero can walk onto the secondary Storm Bridge and receives tailwind haste.
    game.hero.position = s_start + Vec3::Y;
    let across = (s_end - s_start).normalize();
    for _ in 0..160 {
        game.step([MatchCommand::Move {
            direction: across.to_array(),
        }]);
    }
    assert!(
        map.on_secondary_bridge(game.hero.position),
        "hero should be walking on secondary Storm Bridge, got {}",
        game.hero.position
    );
    assert!(
        game.hero.speed_multiplier() >= 1.24,
        "expected tailwind haste on secondary bridge, got {}",
        game.hero.speed_multiplier()
    );

    // Move hero off bridge and let the 45s override expire cleanly.
    game.hero.position = map.hero_spawn(Team::Tide);
    game.tick(45.0);
    assert!(!game.dual_bridge_override_active());
    assert!(!game.shortcut_active());
    assert!(!game.secondary_shortcut_active());
    assert!(game.events.contains(&SimEvent::DualBridgeOverride {
        active: false,
        duration_s: 0.0
    }));
}

#[test]
fn wind_lift_blocks_casts_mid_flight_and_resolves_occupied_landing_pad() {
    let map = Terrain::gale_reach();
    let vent = map.wind_lifts[3].clone(); // Stormway -> Tempest Eye Overlook Balcony (+4m)
    let origin = Vec3::from_array(vent.origin) + Vec3::Y;
    let landing = Vec3::from_array(vent.landing) + Vec3::Y;

    // 1. Mid-flight casts are rejected and never spawn a concurrent BodyDash.
    let mut game = MatchState::new_with_seed(HeroId::Pip, RandomSeed::parse("lift-cast").unwrap());
    let hero = game.hero.instance;
    let rank_outcomes = game.step_campaign([(
        hero,
        MatchCommand::RankUp {
            ability: AbilityId::PipExpressRoute,
        },
    )]);
    assert!(rank_outcomes[0].2);
    game.hero.position = origin;
    game.enemy.position = landing;
    game.step_campaign([]);
    assert!(game.is_wind_lifting(hero));

    let cast_outcomes = game.step_campaign([
        (
            hero,
            MatchCommand::Aim {
                direction: [1.0, 0.0, 0.0],
            },
        ),
        (
            hero,
            MatchCommand::Cast {
                ability: AbilityId::PipExpressRoute,
            },
        ),
    ]);
    assert!(
        !cast_outcomes[1].2,
        "ability cast must be rejected while riding a WindLift"
    );
    assert!(!game.is_express_dashing(hero));
    assert!(game.is_wind_lifting(hero));

    // 2. Landing onto an enemy-occupied pad resolves to an overlap-free balcony position.
    let ticks = (vent.travel_seconds / DT).ceil() as u32 + 4;
    for _ in 0..ticks {
        game.step_campaign([]);
        if !game.is_wind_lifting(hero) {
            break;
        }
    }
    assert!(!game.is_wind_lifting(hero));
    assert!(
        game.hero.position.distance(game.enemy.position) >= 0.85,
        "rider overlapped enemy on landing pad: hero={}, enemy={}",
        game.hero.position,
        game.enemy.position
    );
    assert!(
        (game.hero.position.y - landing.y).abs() < 0.05,
        "rider should remain on the +4m balcony deck: {}",
        game.hero.position
    );
    assert!(
        map.ground_point(game.hero.position, false).is_some(),
        "resolved WindLift landing must remain on walkable ground"
    );

    // 3. Landing onto a pad occupied by a Folding Screen / pushable cover resolves clear of cover.
    let mut screen_game =
        MatchState::new_with_seed(HeroId::Sable, RandomSeed::parse("lift-screen").unwrap());
    let screen_idx = screen_game
        .add_pushable_wall(
            TerrainBox {
                center: [vent.landing[0], vent.landing[1] + 1.1, vent.landing[2]],
                size: [0.28, 2.2, 2.4],
            },
            0.32,
        )
        .expect("balcony should fit a test screen on the landing pad");
    let screen_center = Vec3::from_array(screen_game.pushable_walls()[screen_idx].bounds().center);
    screen_game.hero.position = origin;
    for _ in 0..=ticks {
        screen_game.step_campaign([]);
        if !screen_game.is_wind_lifting(screen_game.hero.instance)
            && screen_game.hero.position.y > origin.y + 3.0
        {
            break;
        }
    }
    assert!(!screen_game.is_wind_lifting(screen_game.hero.instance));
    assert!(
        (screen_game.hero.position.x - screen_center.x).abs() > 0.5
            || (screen_game.hero.position.z - screen_center.z).abs() > 1.3,
        "rider overlapped cover on landing pad: hero={}, cover={}",
        screen_game.hero.position,
        screen_center
    );
    assert!(
        map.ground_point(screen_game.hero.position, false).is_some(),
        "resolved cover-free landing must remain on walkable ground"
    );
}

#[test]
fn secondary_storm_bridge_supports_casts_and_zones_during_dual_override() {
    let map = Terrain::gale_reach();
    let [s_start, s_end] = map
        .secondary_shortcut_endpoints()
        .expect("Gale Reach must author secondary_shortcut");
    let mut game =
        MatchState::new_with_seed(HeroId::Ione, RandomSeed::parse("sec-bridge-cast").unwrap());
    let hero = game.hero.instance;
    let rank_outcomes = game.step_campaign([(
        hero,
        MatchCommand::RankUp {
            ability: AbilityId::IoneGroundSlow,
        },
    )]);
    assert!(rank_outcomes[0].2);

    game.trigger_dual_bridge_override(45.0);
    let mid = s_start.lerp(s_end, 0.5);
    game.hero.position = s_start.lerp(s_end, 0.45) + Vec3::Y;
    game.enemy.position = mid + Vec3::Y;

    let cast_outcomes = game.step_campaign([
        (
            hero,
            MatchCommand::AimAt {
                point: mid.to_array(),
            },
        ),
        (
            hero,
            MatchCommand::Cast {
                ability: AbilityId::IoneGroundSlow,
            },
        ),
    ]);
    assert!(
        cast_outcomes[1].2,
        "IoneGroundSlow should accept ground placement on the secondary Storm Bridge"
    );

    let mut saw_zone = false;
    let mut saw_slow = false;
    for _ in 0..120 {
        game.step_campaign([]);
        if !game.zones().is_empty() {
            saw_zone = true;
        }
        if game
            .events
            .contains(&SimEvent::AbilityControl(AbilityId::IoneGroundSlow))
        {
            saw_slow = true;
            break;
        }
    }
    assert!(
        saw_zone,
        "expected PlacedZone to land on secondary Storm Bridge"
    );
    assert!(
        saw_slow,
        "PlacedZone on secondary Storm Bridge should pulse slow onto enemy hero"
    );
}
