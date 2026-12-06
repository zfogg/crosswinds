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

use super::{Script, ScriptInput, can_tick};

const MAX_TICKS: usize = MATCH_TICK_HZ as usize * 900;

pub(crate) fn run(script: Script) -> Result<MatchState, String> {
    if script.0.is_empty() && script.1.is_none() {
        return Err("headless mode needs --script, --script-file, or --script-builtin".into());
    }
    let mut app = make_app(script);
    for _ in 0..MAX_TICKS {
        app.update();
        let world = app.world();
        let input = world.resource::<ScriptInput>();
        if let Some(error) = &input.failure {
            return Err(error.clone());
        }
        if !input.active && !world.resource::<History>().playing_tape() {
            return Ok(app
                .world_mut()
                .remove_resource::<Game>()
                .expect("headless game")
                .0);
        }
    }
    let input = app.world().resource::<ScriptInput>();
    Err(format!(
        "Script line {} exceeded the headless simulation limit",
        input.current.line
    ))
}

fn make_app(script: Script) -> App {
    let mut app = App::new();
    let game = MatchState::new(HeroId::Sable);
    let cadence = Time::<Fixed>::from_hz(f64::from(MATCH_TICK_HZ));
    app.add_plugins((MinimalPlugins, StatesPlugin, InputPlugin, MatchMenu))
        .insert_state(Screen::Title)
        .add_message::<CursorMoved>()
        .add_message::<WindowEvent>()
        .insert_resource(TimeUpdateStrategy::ManualDuration(cadence.timestep()))
        .insert_resource(cadence)
        .init_resource::<PlayerInput>()
        .init_resource::<ClientSettings>()
        .insert_resource(positions(&game))
        .insert_resource(ShoulderLook::for_spawn(game.hero.facing.to_array()))
        .insert_resource(Game(game))
        .add_plugins((script, ActionRecording))
        .add_systems(OnEnter(Screen::Playing), shoulder::capture_cursor)
        .add_systems(
            PreUpdate,
            (shoulder::update_look, sample_input)
                .chain()
                .after(InputSystems)
                .run_if(in_state(Screen::Playing))
                .run_if(accepting_live_input)
                .run_if(can_tick),
        )
        .add_systems(
            FixedUpdate,
            tick.run_if(in_state(LiveMatch)).run_if(can_tick),
        );
    app.world_mut()
        .spawn((Window::default(), CursorOptions::default(), PrimaryWindow));
    app.finish();
    app.cleanup();
    app
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::builtins;

    fn play(source: &str) -> Result<MatchState, String> {
        run(Script::parse(source, false).unwrap())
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
        assert!(parse("scout-high-road.script").is_err());
        assert!(parse("unknown-scenario").is_err());
    }

    #[test]
    fn inline_or_is_not_a_command_delimiter() {
        let source =
            "new game: bot-match|assert: player=self: mana: < 1 || >= 340|quit: crosswinds";
        run(Script::parse(source, true).unwrap()).unwrap();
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
        let mut app = make_app(script);
        for _ in 0..10 {
            app.update();
        }
        app.world_mut()
            .resource_mut::<NextState<Screen>>()
            .set(Screen::Title);
        for _ in 0..35 {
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
    fn pause_and_step_gate_the_production_match_tick() {
        let script = Script::parse("new game: bot-match\nsleep: 5", false).unwrap();
        let mut app = make_app(script);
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
}
