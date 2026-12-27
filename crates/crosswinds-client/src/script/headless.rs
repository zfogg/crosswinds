use bevy::{
    input::{InputPlugin, InputSystems},
    prelude::*,
    state::app::StatesPlugin,
    time::TimeUpdateStrategy,
    window::{CursorMoved, CursorOptions, PrimaryWindow, WindowEvent},
};
use crosswinds_sim::{HeroId, MATCH_TICK_HZ, MatchState};

use crate::{
    Game, PlayerInput, ShoulderLook,
    action_recording::{ActionRecording, History, accepting_live_input},
    menu::{LiveMatch, MatchMenu, Screen},
    positions, sample_input,
    settings::ClientSettings,
    shoulder, tick,
};

use super::{Script, ScriptInput, can_tick, frame_controls};

#[cfg(test)]
pub(super) fn console_app(script: Script) -> App {
    make_app_with_console(script, Vec::new(), true, crate::RandomSeedConfig::default())
}

const MAX_TICKS: usize = MATCH_TICK_HZ as usize * 900;

pub(crate) fn run(
    script: Script,
    random_seed: crate::RandomSeedConfig,
) -> Result<MatchState, String> {
    if script.0.is_empty() && script.1.is_none() {
        return Err("headless mode needs --script, --script-file, or --script-builtin".into());
    }
    run_app(make_app(script, random_seed))
}

pub(crate) fn run_batch(
    sources: super::batch::Sources,
    random_seed: crate::RandomSeedConfig,
) -> Result<MatchState, String> {
    run_app(make_app_with_batch(Script::empty(), sources, random_seed))
}

fn run_app(mut app: App) -> Result<MatchState, String> {
    for _ in 0..MAX_TICKS {
        app.update();
        let world = app.world();
        let input = world.resource::<ScriptInput>();
        if let Some(error) = &input.failure {
            return Err(error.clone());
        }
        let batch = world.get_resource::<super::batch::LocalScripts>();
        if let Some(error) = batch
            .filter(|batch| !batch.pending())
            .and_then(|batch| batch.failure.as_ref())
        {
            return Err(error.clone());
        }
        if !batch.is_some_and(|batch| batch.pending())
            && !input.active
            && !world.resource::<History>().playing_tape()
        {
            return Ok(app
                .world_mut()
                .remove_resource::<Game>()
                .expect("headless game")
                .0);
        }
    }
    if let Some(mut batch) = app
        .world_mut()
        .get_resource_mut::<super::batch::LocalScripts>()
    {
        batch.fail_telemetry("script.headless_timeout");
    }
    let mut input = app.world_mut().resource_mut::<ScriptInput>();
    if let Some(run) = input.run.take() {
        run.fail("script.headless_timeout");
    }
    Err(format!(
        "Script line {} exceeded the headless simulation limit",
        input.current.line
    ))
}

fn make_app(script: Script, random_seed: crate::RandomSeedConfig) -> App {
    make_app_with_batch(script, Vec::new(), random_seed)
}

fn make_app_with_batch(
    script: Script,
    sources: super::batch::Sources,
    random_seed: crate::RandomSeedConfig,
) -> App {
    make_app_with_console(script, sources, false, random_seed)
}
fn make_app_with_console(
    script: Script,
    sources: super::batch::Sources,
    console: bool,
    random_seed: crate::RandomSeedConfig,
) -> App {
    let mut app = App::new();
    let game = MatchState::new_with_seed(HeroId::Sable, random_seed.seed_for_match());
    let cadence = Time::<Fixed>::from_hz(f64::from(MATCH_TICK_HZ));
    app.add_plugins((MinimalPlugins, StatesPlugin, InputPlugin, MatchMenu))
        .insert_state(Screen::Title)
        .add_message::<CursorMoved>()
        .add_message::<WindowEvent>()
        .insert_resource(TimeUpdateStrategy::ManualDuration(cadence.timestep()))
        .insert_resource(cadence)
        .insert_resource(random_seed)
        .init_resource::<PlayerInput>()
        .init_resource::<ClientSettings>()
        .insert_resource(positions(&game))
        .insert_resource(ShoulderLook::for_spawn(game.hero.facing.to_array()))
        .insert_resource(Game(game))
        .add_plugins((
            script,
            ActionRecording,
            super::batch::LocalScriptPlugin(
                sources,
                false,
                crosswinds_sim::HeroId::Sable,
                false,
                random_seed.configured(),
            ),
        ))
        .add_systems(OnEnter(Screen::Playing), shoulder::capture_cursor)
        .add_systems(
            PreUpdate,
            (shoulder::update_look, sample_input)
                .chain()
                .after(InputSystems)
                .run_if(in_state(Screen::Playing))
                .run_if(accepting_live_input)
                .run_if(frame_controls)
                .run_if(can_tick),
        )
        .add_systems(
            FixedUpdate,
            tick.run_if(in_state(LiveMatch)).run_if(can_tick),
        );
    app.world_mut()
        .spawn((Window::default(), CursorOptions::default(), PrimaryWindow));
    if console {
        app.add_plugins(super::console::ScriptConsole);
    }
    app.finish();
    app.cleanup();
    app
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::builtins;

    fn play(source: &str) -> Result<MatchState, String> {
        run(
            Script::parse(source, false).unwrap(),
            crate::RandomSeedConfig::default(),
        )
    }

    #[test]
    fn held_scripted_ability_exposes_its_preview() {
        let script = Script::parse(
            "new game: bot-match|sleep: 1|key: 1 down|sleep: 2|key: 1 up",
            true,
        )
        .unwrap();
        let mut app = make_app(script, crate::RandomSeedConfig::default());
        let mut visible = false;
        let mut lost = false;
        for _ in 0..300 {
            app.update();
            if app
                .world()
                .resource::<super::super::ScriptDevice>()
                .keys
                .pressed(KeyCode::Digit1)
                && app.world().resource::<PlayerInput>().placement.is_none()
            {
                lost = true;
            }
            if app.world().resource::<PlayerInput>().placement.is_some() {
                let game = &app.world().resource::<Game>().0;
                let look = app.world().resource::<ShoulderLook>();
                let contact = crate::aim_at_position(game, game.hero.position, look);
                assert!(
                    Vec3::from_array(contact.point.to_array()).distance(game.hero.position) > 0.01,
                    "cast aim collapsed onto the player's position"
                );
                visible = true;
            }
        }
        assert!(visible, "holding an ability never produced a cast preview");
        assert!(
            !lost,
            "cast preview disappeared while the ability key was held"
        );
    }

    #[test]
    fn arena_scripts_use_the_circular_map_in_both_source_formats() {
        for (separator, inline) in [("\n", false), ("|", true)] {
            let source = format!("new game: arena{separator}navigate: x=-12 y=35");
            let game = run(
                Script::parse(&source, inline).unwrap(),
                crate::RandomSeedConfig::default(),
            )
            .unwrap();
            assert_eq!(game.heroes().count(), 10);
            assert_eq!(game.terrain().arena_site().unwrap().floor_radius, 57.0);
            assert!(game.arena_barge().is_some());
            assert!(!game.shortcut_active());
            assert!(game.hero.position.distance(Vec3::new(-12.0, 1.0, 35.0)) < 0.5);
        }
    }

    #[test]
    fn offline_arena_reaches_results_at_zero_tickets() {
        use bevy::input::{
            ButtonState,
            keyboard::{Key, KeyboardInput},
        };

        let mut app = make_app(Script::empty(), crate::RandomSeedConfig::default());
        let window = {
            let world = app.world_mut();
            world
                .query_filtered::<Entity, With<PrimaryWindow>>()
                .single(world)
                .unwrap()
        };
        for (key_code, label, expected) in [
            (KeyCode::KeyB, "b", Screen::Title),
            (KeyCode::Digit1, "1", Screen::Heroes),
            (KeyCode::Digit2, "2", Screen::Playing),
        ] {
            for _ in 0..45 {
                app.update();
            }
            app.world_mut().write_message(KeyboardInput {
                key_code,
                logical_key: Key::Character(label.into()),
                state: ButtonState::Pressed,
                text: Some(label.into()),
                repeat: false,
                window,
            });
            for _ in 0..45 {
                app.update();
            }
            assert_eq!(*app.world().resource::<State<Screen>>().get(), expected);
        }
        use crosswinds_sim::{Team, modes::arena::BargeStatus};

        {
            let mut game = app.world_mut().resource_mut::<Game>();
            let map = crosswinds_sim::Terrain::the_bellring();
            let site = game
                .0
                .terrain()
                .arena_site()
                .expect("Arena picker loads The Bellring");
            assert!(game.0.arena_barge().is_some());
            let mut tuning = site.tickets;
            tuning.starting_tickets = std::num::NonZeroU16::new(tuning.barge_cost).unwrap();
            let tow_point = site.tow_point;
            game.0 = MatchState::arena_on_map_with_seed(
                [HeroId::Sable; 5],
                [HeroId::Sable; 5],
                map,
                tuning,
                1,
            );
            game.0.hero.position = Vec3::from_array(tow_point) + Vec3::Y;
        }
        // The actual barge rules score one completed escort against the short ticket pool.
        for _ in 0..MATCH_TICK_HZ * 180 {
            {
                let mut game = app.world_mut().resource_mut::<Game>();
                game.0.hero.position = match game.0.arena_barge() {
                    Some(BargeStatus::UnderTow {
                        position,
                        team: Team::Tide,
                        ..
                    }) => Vec3::from_array(position) + Vec3::Z,
                    _ => {
                        Vec3::from_array(game.0.terrain().arena_site().unwrap().tow_point) + Vec3::Y
                    }
                };
            }
            app.update();
            let world = app.world();
            let input = world.resource::<ScriptInput>();
            assert!(input.failure.is_none(), "{:?}", input.failure);
            if *world.resource::<State<Screen>>().get() != Screen::Results {
                continue;
            }
            let game = &world.resource::<Game>().0;
            let tickets = game.arena_tickets().expect("Arena scoreboard");
            assert_eq!(game.heroes().count(), 10);
            assert_eq!(tickets.tide.min(tickets.gale), 0);
            assert_ne!(game.outcome, crosswinds_sim::MatchOutcome::InProgress);
            return;
        }
        let game = &app.world().resource::<Game>().0;
        panic!(
            "offline Arena did not reach Results at {:.1}s with {:?}; barge {:?}, hero {:?}",
            game.time,
            game.arena_tickets(),
            game.arena_barge(),
            game.hero.position
        );
    }

    #[test]
    fn scripted_wheel_zoom_keeps_moving_shots_on_the_reticle() {
        use crosswinds_sim::{CombatBody, PROJECTILE_RADIUS, SimEvent};

        let mut distances = Vec::new();
        for steps in [0, 3, 99] {
            let source = format!(
                "new game: bot-match|scroll: x=0 y={steps}|mouse delta: x=0 y=38|sleep: 0.3|\
                 mouse click: left|key: d down|sleep: 0.2|key: d up|sleep: 1"
            );
            let mut app = make_app(
                Script::parse(&source, true).unwrap(),
                crate::RandomSeedConfig::default(),
            );
            let mut aim = None;
            let mut expected_impact = None;
            let mut impacted = false;
            for _ in 0..180 {
                app.update();
                let world = app.world();
                let game = &world.resource::<Game>().0;
                let look = world.resource::<ShoulderLook>();
                for event in &game.events {
                    match *event {
                        SimEvent::AttackStarted { source, .. }
                            if source == game.hero.combatant() =>
                        {
                            let origin = game.hero.position;
                            let camera =
                                look.camera(game.terrain(), origin, game.shortcut_active());
                            let focus = origin + Vec3::Y * shoulder::CAMERA_FOCUS_HEIGHT;
                            distances.push(camera.forward().dot(focus - camera.translation));
                            let contact = crate::aim_at_position(game, origin, look);
                            assert!(contact.target.is_none());
                            assert!(
                                contact.point.distance(origin) < game.hero.definition.attack_range
                            );
                            assert!(
                                (contact.point - camera.translation)
                                    .cross(*camera.forward())
                                    .length()
                                    < 0.001
                            );
                            aim = Some((origin, contact.point));
                        }
                        SimEvent::AttackReleased { source, position }
                            if source == game.hero.combatant() =>
                        {
                            let (origin, _) = aim.unwrap();
                            let point = crate::aim_at_position(game, position, look).point;
                            assert!(origin.distance(position) > 0.2);
                            let bolt = game
                                .projectile_frames()
                                .find(|bolt| bolt.team == game.hero.team)
                                .unwrap();
                            let direction = Vec3::from_array(bolt.direction);
                            assert!((point - position).cross(direction).length() < 0.25);
                            assert!((point - position).dot(direction) > 0.0);
                            let ray_end = position + direction * game.hero.definition.attack_range;
                            let fraction = game
                                .terrain()
                                .sphere_cast_in_match(
                                    position.to_array(),
                                    ray_end.to_array(),
                                    PROJECTILE_RADIUS,
                                    game.shortcut_active(),
                                )
                                .expect("a bolt aimed at the deck should hit the deck");
                            expected_impact = Some(position.lerp(ray_end, fraction));
                        }
                        SimEvent::ProjectileImpact(impact)
                            if impact.source == game.hero.combatant() =>
                        {
                            let expected = expected_impact.unwrap();
                            assert!(
                                impact.center.distance(expected) < 0.02,
                                "{impact:?}, expected={expected}"
                            );
                            impacted = true;
                        }
                        _ => {}
                    }
                }
                let script = world.resource::<ScriptInput>();
                assert!(script.failure.is_none(), "{:?}", script.failure);
                if !script.active {
                    break;
                }
            }
            assert!(impacted, "scroll lines: {steps}");
        }
        let [wide, middle, close] = distances.as_slice() else {
            panic!("expected one shot at each zoom, got {distances:?}");
        };
        assert!(wide > middle && middle > close);
        assert!((wide / close - 2.5).abs() < 0.001);
    }

    #[test]
    fn bundled_scenarios_use_the_production_script_runtime() {
        for (name, source) in builtins::ALL {
            play(source).unwrap_or_else(|error| panic!("{name}: {error}"));
        }
    }

    #[test]
    fn builtin_lookup_accepts_the_exact_suffix_free_name() {
        let parse = |name| {
            let args = crate::screenshots::cli()
                .try_get_matches_from(["crosswinds", "--script-builtin", name])
                .unwrap();
            Script::from_args(&args)
        };
        assert!(parse("scout-high-road").is_ok());
        assert!(parse("scout-high-road.crosswinds-script").is_err());
        assert!(parse("unknown-scenario").is_err());
    }

    #[test]
    fn inline_or_is_not_a_command_delimiter() {
        let source =
            "new game: bot-match|assert: player=self: mana: < 1 || >= 340|quit: crosswinds";
        run(
            Script::parse(source, true).unwrap(),
            crate::RandomSeedConfig::default(),
        )
        .unwrap();
    }

    #[test]
    fn assertion_errors_report_line_tick_and_actual_value() {
        let error = play("new game: bot-match\n# comment\nassert: player=self: mana: < 1")
            .err()
            .unwrap();
        assert!(error.contains("line 3, tick "), "{error}");
        assert!(error.contains("mana=340.000"), "{error}");
    }

    #[test]
    fn a_check_cannot_read_a_previous_match_from_the_title_screen() {
        let script = Script::parse(
            "new game: bot-match\nsleep: 0.5\nassert: player=self: alive",
            false,
        )
        .unwrap();
        let mut app = make_app(script, crate::RandomSeedConfig::default());
        for _ in 0..10 {
            app.update();
        }
        app.world_mut()
            .resource_mut::<NextState<Screen>>()
            .set(Screen::Title);
        for _ in 0..40 {
            app.update();
        }
        let failure = app
            .world()
            .resource::<ScriptInput>()
            .failure
            .as_deref()
            .unwrap();
        assert!(failure.contains("line 3") && failure.contains("requires a match"));
    }

    #[test]
    fn every_gameplay_tick_matches_in_timed_fast_and_uncapped_playback() {
        #[derive(Debug, PartialEq)]
        struct Tick {
            time: f32,
            position: Vec3,
            facing: Vec3,
            mana: f32,
            health: f32,
            enemy: Vec3,
            enemy_health: f32,
            look: ShoulderLook,
            events: Vec<crosswinds_sim::SimEvent>,
        }

        #[derive(Default, Resource)]
        struct Trace(Vec<Tick>);

        fn capture(game: Res<Game>, look: Res<ShoulderLook>, mut trace: ResMut<Trace>) {
            let game = &game.0;
            if trace.0.last().is_some_and(|tick| tick.time == game.time) {
                return;
            }
            trace.0.push(Tick {
                time: game.time,
                position: game.hero.position,
                facing: game.hero.facing,
                mana: game.hero.mana,
                health: game.hero.health,
                enemy: game.enemy.position,
                enemy_health: game.enemy.health,
                look: look.clone(),
                events: game.events.clone(),
            });
        }

        fn trace(rate: &str) -> (usize, Vec<Tick>) {
            let source = format!(
                "new game: bot-match|speed: {rate}|skill level: 2 up|2|wait: player=self: mana: < 335 timeout=2|\
                 key: w down|mouse delta: x=7 y=3|scroll: x=0 y=3|sleep: 0.13|key: w up|\
                 mouse click: left|navigate: x=-213.087 y=-90.515 async|\
                 sleep: 0.5|navigate: wait|assert: player=self: position: x=-213.087 y=-90.515|\
                 screenshot|quit: crosswinds"
            );
            let seed = crate::RandomSeedConfig::from_seed(
                crosswinds_sim::RandomSeed::parse("speed-trace").unwrap(),
                crosswinds_sim::RandomSeedSource::Explicit,
            );
            let mut app = make_app(Script::parse(&source, true).unwrap(), seed);
            app.init_resource::<Trace>()
                .add_systems(FixedUpdate, capture.after(tick).run_if(in_state(LiveMatch)));
            for frames in 1..2000 {
                app.update();
                let input = app.world().resource::<ScriptInput>();
                assert!(input.failure.is_none(), "{:?}", input.failure);
                if !input.active {
                    return (
                        frames,
                        app.world_mut().remove_resource::<Trace>().unwrap().0,
                    );
                }
            }
            panic!("script did not finish");
        }

        let (normal_frames, normal) = trace("1");
        let (fast_frames, fast) = trace("8x");
        let (uncapped_frames, uncapped) = trace("uncapped");
        assert_eq!(fast, normal);
        assert_eq!(uncapped, normal);
        assert!(fast_frames * 3 < normal_frames);
        assert!(uncapped_frames < fast_frames);
        assert!(normal.iter().any(|step| step.mana < 335.0));
        assert!(normal.iter().any(|step| !step.events.is_empty()));
    }

    #[test]
    fn pause_and_step_gate_the_production_match_tick() {
        let script = Script::parse("new game: bot-match\nsleep: 5", false).unwrap();
        let mut app = make_app(script, crate::RandomSeedConfig::default());
        for _ in 0..20 {
            app.update();
        }
        let initial = app.world().resource::<Game>().0.time;
        assert!(initial > 0.0);
        app.world_mut().resource_mut::<ScriptInput>().paused = true;
        for _ in 0..5 {
            app.update();
        }
        assert_eq!(app.world().resource::<Game>().0.time, initial);
        app.world_mut().resource_mut::<ScriptInput>().request_step();
        app.update();
        let stepped = app.world().resource::<Game>().0.time;
        assert!((stepped - initial - crosswinds_sim::MATCH_TICK_SECONDS).abs() < 1e-5);
        app.update();
        assert_eq!(app.world().resource::<Game>().0.time, stepped);
    }

    #[test]
    fn a_wait_times_out_in_simulation_time_and_stops_the_script() {
        let error =
            play("new game: bot-match\nwait: player death timeout=0.5\nassert: player=self: dead")
                .err()
                .unwrap();
        assert!(error.contains("line 2, tick "), "{error}");
        assert!(
            error.contains("observed Player id=") && error.contains("alive"),
            "{error}"
        );
    }

    #[test]
    fn configured_random_seed_reproduces_headless_arena_matches() {
        let seed = crate::RandomSeedConfig::from_seed(
            crosswinds_sim::RandomSeed::parse("🌪 crosswinds-arena-seed").unwrap(),
            crosswinds_sim::RandomSeedSource::Explicit,
        );
        let first = run(
            Script::parse("new game: arena|sleep: 0.2", true).unwrap(),
            seed,
        )
        .unwrap();
        let second = run(
            Script::parse("new game: arena|sleep: 0.2", true).unwrap(),
            seed,
        )
        .unwrap();
        assert_eq!(first.random_seed(), second.random_seed());
        assert_eq!(first.arena_cover_seed(), Some(first.random_seed().as_u64()));
        assert_eq!(
            first.terrain().cover_heights(),
            second.terrain().cover_heights()
        );
    }
}
