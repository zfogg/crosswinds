use crosswinds_sim::{
    AbilityId, CORE_MAX_HEALTH, Combatant, HeroId, MATCH_TICK_HZ, MATCH_TICK_SECONDS, MatchCommand,
    MatchOutcome, MatchState, Navigator, RandomSeed, SimEvent, Team, Terrain, TowerLine,
};
use glam::{Vec3, Vec3Swizzles};

const MATCH_TICK_BUDGET: u32 = MATCH_TICK_HZ * 480;

fn assert_stormway_push_wins(seed_label: &str) -> (MatchState, Vec3) {
    let seed = RandomSeed::parse(seed_label).expect("valid stormway push seed");
    let map = Terrain::gale_reach();
    let lane = map
        .lanes
        .iter()
        .position(|lane| lane.id == "stormway")
        .unwrap();
    let shrine_path = map
        .connections
        .iter()
        .find(|path| path.last() == Some(&map.anchor().position))
        .unwrap();
    let mut waypoints: Vec<_> = map.lane_route(lane, Team::Tide).skip(1).collect();
    let shrine_entry = waypoints
        .iter()
        .position(|point| point.to_array() == shrine_path[0])
        .unwrap();
    let detour = shrine_path[1..]
        .iter()
        .chain(shrine_path[..shrine_path.len() - 1].iter().rev())
        .map(|point| Vec3::from_array(*point));
    waypoints.splice(shrine_entry + 1..shrine_entry + 1, detour);
    let shrine = shrine_entry + shrine_path.len() - 1;
    let shrine_exit = shrine_entry + 2 * (shrine_path.len() - 1);
    let base_entry = waypoints.len() - 1;
    let mut waypoint = 0;
    let mut navigator = Navigator::default();
    let mut game = MatchState::new_with_seed(HeroId::Sable, seed);
    let spawn = game.hero.position;
    let mut saw_bridge_open = false;
    let mut hit_a_moving_minion = false;
    let mut ranked = false;
    let mut ranked_volley = false;
    let defenses: Vec<_> = map
        .towers
        .iter()
        .enumerate()
        .filter(|(_, site)| site.team == Team::Gale)
        .filter(|(_, site)| {
            site.line == TowerLine::CoreGuard || site.lane.as_deref() == Some("stormway")
        })
        .map(|(index, _)| index)
        .collect();
    let core = map.core_position(Team::Gale) + Vec3::Y * crosswinds_sim::CORE_RADIUS;

    let mut commands = Vec::with_capacity(6);
    for _ in 0..MATCH_TICK_BUDGET {
        let position = game.hero.position;
        if game.hero.health <= 0.0 {
            waypoint = 0;
            // Clear the cached route while dead so respawning at base does not
            // follow a path planned from the death location.
            navigator = Navigator::default();
        } else {
            let visible = |target: Vec3| {
                position.distance_squared(target) < 16.5 * 16.5
                    && map
                        .sphere_cast_in_match(
                            position.to_array(),
                            target.to_array(),
                            0.12,
                            game.shortcut_active(),
                        )
                        .is_none()
            };
            let enemy = (game.enemy.health > 0.0
                && game.enemy.position.distance_squared(position) < 16.0 * 16.0
                && visible(game.enemy.position))
            .then_some(game.enemy.position);
            let minion = game
                .minions()
                .iter()
                .filter(|unit| unit.team == Team::Gale && unit.position.y.abs() < 1.0)
                .map(|unit| {
                    let velocity = (unit.position - unit.previous_position()) / MATCH_TICK_SECONDS;
                    let lead = game.hero.definition.attack_windup
                        + unit.position.distance(position) / 30.0;
                    unit.position + Vec3::Y * crosswinds_sim::MINION_MODEL_LIFT + velocity * lead
                })
                .filter(|point| visible(*point))
                .min_by(|a, b| {
                    a.distance_squared(position)
                        .total_cmp(&b.distance_squared(position))
                });
            let tower = defenses
                .iter()
                .map(|&index| &game.towers()[index])
                .find(|tower| tower.health > 0.0 && visible(tower.position))
                .map(|tower| tower.position);
            let exposed_core =
                (!game.core_is_protected(Team::Gale) && visible(core)).then_some(core);
            let threatening_minion =
                minion.filter(|point| position.distance_squared(*point) < 9.0_f32.powi(2));
            let core_guard = (waypoint >= base_entry)
                .then(|| {
                    defenses
                        .iter()
                        .filter_map(|&index| {
                            let tower = &game.towers()[index];
                            (tower.line == TowerLine::CoreGuard && tower.health > 0.0)
                                .then_some(tower.position)
                        })
                        .min_by(|a, b| {
                            a.distance_squared(position)
                                .total_cmp(&b.distance_squared(position))
                        })
                })
                .flatten();
            // At the base, focus the guards and approach them from the side of the pedestal.
            let guard_target = core_guard.filter(|&guard| visible(guard));
            let target = enemy
                .or(threatening_minion)
                .or(exposed_core)
                .or(guard_target)
                .or(tower)
                .or(minion);
            let dodge = game.towers().iter().find_map(|tower| {
                let (aim, _) = tower.attack_telegraph()?;
                if tower.team != Team::Gale || aim.distance_squared(position) > 1.1_f32.powi(2) {
                    return None;
                }
                let sideways = (aim - tower.muzzle()).cross(Vec3::Y).normalize_or_zero();
                [sideways, -sideways].into_iter().find(|&side| {
                    let step = position + side * 1.3;
                    visible(step)
                        && map
                            .sphere_cast(step.to_array(), (step - Vec3::Y * 1.5).to_array(), 0.03)
                            .is_some()
                })
            });
            if let Some(direction) = dodge {
                commands.push(MatchCommand::Move {
                    direction: direction.to_array(),
                });
            }
            if let Some(point) = target {
                commands.push(MatchCommand::AimAt {
                    point: point.to_array(),
                });
                if threatening_minion.is_some() {
                    commands.push(MatchCommand::Cast {
                        ability: AbilityId::SableVolley,
                    });
                }
                commands.push(MatchCommand::Cast {
                    ability: AbilityId::SablePiercingShot,
                });
                commands.push(MatchCommand::BasicAttack);
            }
            let open_base_approach = position.distance_squared(core) > 9.0_f32.powi(2)
                && defenses
                    .iter()
                    .all(|&index| game.towers()[index].health <= 0.0);
            let guard_flank = core_guard
                .filter(|_| guard_target.is_none())
                .map(|guard| guard + Vec3::new(-9.0, 0.0, (guard.z - core.z).signum() * 6.0));
            let advance = guard_flank.is_some()
                || (enemy.is_none()
                    && threatening_minion.is_none()
                    && tower.is_none()
                    && exposed_core.is_none());
            if dodge.is_none()
                && (advance || open_base_approach)
                && let Some(point) = guard_flank.or_else(|| waypoints.get(waypoint).copied())
            {
                if position.distance_squared(point + Vec3::Y) >= 0.25 {
                    let heading = navigator.walking_heading(
                        map,
                        position,
                        point.xz(),
                        game.shortcut_active(),
                    );
                    commands.push(MatchCommand::Move {
                        direction: heading.to_array(),
                    });
                } else if guard_flank.is_none() && (waypoint != shrine || saw_bridge_open) {
                    waypoint = if waypoint == shrine_entry && saw_bridge_open {
                        shrine_exit + 1
                    } else {
                        waypoint + 1
                    };
                }
            }
        }
        if !ranked {
            commands.push(MatchCommand::RankUp {
                ability: AbilityId::SablePiercingShot,
            });
        }
        if !ranked_volley {
            commands.push(MatchCommand::RankUp {
                ability: AbilityId::SableVolley,
            });
        }
        game.step(commands.drain(..));
        ranked_volley |= game
            .events
            .contains(&SimEvent::AbilityRanked(AbilityId::SableVolley));
        ranked |= game
            .events
            .contains(&SimEvent::AbilityRanked(AbilityId::SablePiercingShot));
        saw_bridge_open |= game.events.contains(&SimEvent::AnchorOpened);
        hit_a_moving_minion |= game.events.iter().any(|event| {
            let SimEvent::Damage(hit) = event else {
                return false;
            };
            let Combatant::Minion { id, .. } = hit.target else {
                return false;
            };
            matches!(
                hit.source,
                Combatant::Hero {
                    team: Team::Tide,
                    ..
                }
            ) && game.minions().iter().any(|unit| {
                unit.id() == id && unit.position.distance_squared(unit.previous_position()) > 0.0001
            })
        });
        if game.outcome != MatchOutcome::InProgress {
            break;
        }
    }

    assert_eq!(
        game.outcome,
        MatchOutcome::TideVictory,
        "seed {seed_label:?}: after {:.1}s at {}, waypoint {}, Gale core {}, defense health {:?}",
        game.time,
        game.hero.position,
        waypoint,
        game.gale_core,
        defenses
            .iter()
            .map(|&index| game.towers()[index].health)
            .collect::<Vec<_>>()
    );
    assert!(
        saw_bridge_open,
        "seed {seed_label:?}: the storm bridge never opened"
    );
    assert!(
        hit_a_moving_minion,
        "seed {seed_label:?}: no moving minion took a hero shot"
    );
    assert!(
        ranked,
        "seed {seed_label:?}: no earned skill point was spent"
    );
    assert!(
        defenses
            .iter()
            .all(|&index| game.towers()[index].health == 0.0),
        "seed {seed_label:?}: defenses remained standing"
    );
    (game, spawn)
}

#[test]
fn command_driven_stormway_push_wins_and_rematches_on_gale_reach() {
    let (mut game, spawn) = assert_stormway_push_wins("gale-reach-stormway-push");
    game.step([MatchCommand::Rematch]);
    assert_eq!(game.outcome, MatchOutcome::InProgress);
    assert_eq!(game.hero.position, spawn);
    assert!(game.core_is_protected(Team::Gale));
    assert!(game.minions().is_empty());
}

#[test]
fn command_driven_stormway_push_wins_across_explicit_seeds() {
    // Cover both fast single-death pushes and two-death pushes that previously
    // stalled at spawn when Navigator kept a pre-death route.
    const SEEDS: [&str; 4] = [
        "stormway-probe-0",
        "stormway-probe-1",
        "stormway-probe-9",
        "stormway-probe-11",
    ];
    std::thread::scope(|scope| {
        let handles: Vec<_> = SEEDS
            .into_iter()
            .map(|label| (label, scope.spawn(move || assert_stormway_push_wins(label))))
            .collect();
        for (label, handle) in handles {
            if let Err(payload) = handle.join() {
                eprintln!("explicit seed {label:?} failed");
                std::panic::resume_unwind(payload);
            }
        }
    });
}

#[test]
fn the_bot_can_win_an_unanswered_gale_reach_push() {
    let seed = RandomSeed::parse("gale-reach-bot-push").expect("valid bot push seed");
    let mut game = MatchState::new_with_seed(HeroId::Sable, seed);
    let mut opened_bridge = false;
    let mut damaged_tower = false;
    for _ in 0..MATCH_TICK_BUDGET {
        game.step([]);
        opened_bridge |= game.events.contains(&SimEvent::AnchorCaptured(Team::Gale));
        damaged_tower |= game.events.iter().any(|event| {
            matches!(event, SimEvent::Damage(hit)
                if matches!(hit.source, Combatant::Hero { team: Team::Gale, .. })
                    && matches!(hit.target, Combatant::Tower { team: Team::Tide, .. }))
        });
        if game.tide_core < CORE_MAX_HEALTH {
            assert!(!game.core_is_protected(Team::Tide));
        }
        if game.outcome != MatchOutcome::InProgress {
            break;
        }
    }
    assert!(opened_bridge);
    assert!(damaged_tower);
    assert_eq!(
        game.outcome,
        MatchOutcome::GaleVictory,
        "after {:.1}s at {}, Tide core {}, defenses {:?}",
        game.time,
        game.enemy.position,
        game.tide_core,
        game.towers()
            .iter()
            .filter(|tower| tower.team == Team::Tide)
            .map(|tower| (tower.position, tower.health))
            .collect::<Vec<_>>(),
    );
    let map = Terrain::gale_reach();
    assert!(map.towers.iter().zip(game.towers()).all(|(site, tower)| {
        site.team != Team::Tide
            || (site.line != TowerLine::CoreGuard && site.lane.as_deref() != Some("stormway"))
            || tower.health == 0.0
    }));
    game.step([MatchCommand::Rematch]);
    assert_eq!(game.tide_core, CORE_MAX_HEALTH);
    assert!(game.core_is_protected(Team::Tide));
    assert_eq!(game.outcome, MatchOutcome::InProgress);
}
