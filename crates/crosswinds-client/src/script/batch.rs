use std::path::Path;

use bevy::{prelude::*, window::PrimaryWindow};
use clap::error::ErrorKind;
use crosswinds_sim::{
    HeroId, HeroInstanceId, MatchOutcome, MatchState, TeamRole,
    script::{ScriptBatch, ScriptExit, Speed},
};

use crate::{
    Game, PlayerInput, PreviousPositions, ShoulderLook, menu::Screen, positions, screenshots,
};

pub(crate) type Sources = Vec<(i8, String)>;

pub(crate) fn sources(args: &clap::ArgMatches) -> Result<Sources, clap::Error> {
    let mut scripts = Vec::new();
    if !cfg!(debug_assertions) {
        return Ok(scripts);
    }
    for (flag, file) in [
        ("script-for-player", false),
        ("script-file-for-player", true),
    ] {
        if let Some(occurrences) = args.get_occurrences::<String>(flag) {
            for occurrence in occurrences {
                let parts: Vec<_> = occurrence.collect();
                let target = seat(parts[0], parts[1])
                    .map_err(|error| screenshots::cli().error(ErrorKind::InvalidValue, error))?;
                let source = if file {
                    super::read_script_file(Path::new(parts[2]))?.1
                } else {
                    parts[2].clone()
                };
                scripts.push((target, source));
            }
        }
    }
    Ok(scripts)
}

fn seat(side: &str, name: &str) -> Result<i8, &'static str> {
    let side = match side {
        "friend" => 1,
        "foe" => -1,
        _ => return Err("Use friend for your team or foe for the opposing team"),
    };
    let role = TeamRole::ALL
        .into_iter()
        .find(|role| role.label().eq_ignore_ascii_case(name))
        .or_else(|| name.parse().ok().and_then(TeamRole::from_number))
        .ok_or("Use a role name or a team seat number from 1 to 5")?;
    Ok(side * role.number() as i8)
}

pub(crate) fn validate_local(
    sources: &Sources,
    arena: bool,
    hero: HeroId,
    seed: Option<crosswinds_sim::RandomSeed>,
) -> Result<(), clap::Error> {
    let game = local_game(arena, hero, seed);
    ScriptBatch::compile(&game, game.hero.instance, sources, [1280, 720], false)
        .map(|_| ())
        .map_err(|error| screenshots::cli().error(ErrorKind::InvalidValue, error))
}

fn local_game(arena: bool, hero: HeroId, seed: Option<crosswinds_sim::RandomSeed>) -> MatchState {
    if arena {
        // Scripted batches need the same cover layout on every replay unless seeded explicitly.
        MatchState::arena_practice_with_seed(
            hero,
            seed.map_or(0, crosswinds_sim::RandomSeed::as_u64),
        )
    } else if let Some(seed) = seed {
        MatchState::squad_practice_with_seed(hero, seed)
    } else {
        MatchState::squad_practice(hero)
    }
}

pub(crate) struct LocalScriptPlugin(
    pub Sources,
    pub bool,
    pub HeroId,
    pub bool,
    pub Option<crosswinds_sim::RandomSeed>,
);

impl Plugin for LocalScriptPlugin {
    fn build(&self, app: &mut App) {
        if self.0.is_empty() {
            return;
        }
        app.insert_resource(LocalScripts {
            pending: Some(self.0.clone()),
            batch: None,
            run: None,
            speed: Speed::default(),
            failure: None,
            suspended_bots: Vec::new(),
            arena: self.1,
            hero: self.2,
            director: self.3,
            seed: self.4,
        })
        .add_systems(OnEnter(Screen::Title), start);
    }
}

#[derive(Resource)]
pub(crate) struct LocalScripts {
    pending: Option<Sources>,
    batch: Option<ScriptBatch>,
    run: Option<crate::play_telemetry::ScriptRun>,
    pub speed: Speed,
    pub failure: Option<String>,
    suspended_bots: Vec<HeroInstanceId>,
    arena: bool,
    hero: HeroId,
    director: bool,
    seed: Option<crosswinds_sim::RandomSeed>,
}

fn start(
    mut scripts: ResMut<LocalScripts>,
    mut game: ResMut<Game>,
    mut previous: ResMut<PreviousPositions>,
    mut look: ResMut<ShoulderLook>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut screen: ResMut<NextState<Screen>>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(sources) = scripts.pending.take() else {
        scripts.batch = None;
        if let Some(run) = scripts.run.take() {
            run.stop("cancelled", "returned_to_title");
        }
        scripts.suspended_bots.clear();
        scripts.speed = Speed::default();
        return;
    };
    let run = crate::play_telemetry::ScriptRun::new(
        "client_batch",
        &gotel::opentelemetry::Context::current(),
    );
    let new_game = local_game(scripts.arena, scripts.hero, scripts.seed);
    let viewport = crate::net::script_viewport(window.single().ok());
    match ScriptBatch::compile(&new_game, new_game.hero.instance, &sources, viewport, false) {
        Ok(batch) => {
            run.started();
            scripts.run = Some(run);
            scripts.batch = Some(batch);
            *previous = positions(&new_game);
            *look = ShoulderLook::for_spawn(new_game.hero.facing.to_array());
            game.0 = new_game;
            screen.set(Screen::Playing);
        }
        Err(error) => {
            run.fail("script.compile");
            error!("{error}");
            scripts.failure = Some(error);
            exit.write(AppExit::error());
        }
    }
}

impl LocalScripts {
    pub(super) fn fail_telemetry(&mut self, reason: &'static str) {
        if let Some(run) = self.run.take() {
            run.fail(reason);
        }
    }

    pub(crate) fn pending(&self) -> bool {
        self.pending.is_some() || self.batch.is_some()
    }

    pub(crate) fn active(&self) -> bool {
        self.batch.is_some()
    }

    pub(crate) fn paused(&self) -> bool {
        self.batch.as_ref().is_some_and(ScriptBatch::paused)
    }

    pub(crate) fn set_paused(&mut self, paused: bool, now: f32) {
        if let Some(batch) = &mut self.batch {
            batch.set_paused(paused, now);
        }
    }

    pub(crate) fn cancel(&mut self, game: &mut MatchState) {
        self.batch = None;
        self.pending = None;
        self.speed = Speed::default();
        for actor in self.suspended_bots.drain(..) {
            game.give_control_to_bot(actor);
        }
    }

    pub(crate) fn step(
        &mut self,
        game: &mut MatchState,
        input: &mut PlayerInput,
        playing: bool,
        look: Option<&mut ShoulderLook>,
        captures: Option<&mut screenshots::CapturePlan>,
        transcript: Option<&mut super::console::Transcript>,
    ) -> Option<ScriptExit> {
        let batch = self.batch.as_mut()?;
        let primary = game.hero.instance;
        let controlled = !batch.paused() && batch.controls(primary);
        let mut step = batch.step(game);
        if !self.director
            && let (Some(look), Some((view, zoom))) = (look, batch.view_for(primary))
        {
            look.set_script_view(view, zoom);
        }
        if let Some(speed) = step.speed {
            self.speed = speed;
        }
        for (actor, _) in &step.commands {
            if game.take_control_from_bot(*actor) {
                self.suspended_bots.push(*actor);
            }
        }
        self.suspended_bots.retain(|actor| {
            if batch.controls(*actor) {
                return true;
            }
            game.give_control_to_bot(*actor);
            false
        });
        if playing && !controlled && !step.commands.iter().any(|(actor, _)| *actor == primary) {
            step.commands.extend(
                [
                    crate::MatchCommand::Move {
                        direction: input.movement.to_array(),
                    },
                    crate::MatchCommand::Face {
                        direction: input.facing.to_array(),
                    },
                ]
                .into_iter()
                .chain(input.pending.drain(..))
                .map(|command| (primary, command)),
            );
        }
        if playing && controlled {
            step.commands
                .extend(input.pending.drain(..).map(|command| (primary, command)));
        }
        input.pending.clear();
        if let Some(transcript) = transcript {
            for line in step
                .dispatched
                .into_iter()
                .chain(step.errors.iter().cloned())
            {
                transcript.push(line);
            }
            if step.finished {
                transcript.push("Multi-seat playback finished.".into());
            }
        }
        if !step.errors.is_empty() {
            if let Some(run) = &mut self.run {
                run.report_failure("script.execution");
            }
            for error in &step.errors {
                error!("{error}");
            }
            self.failure = Some(step.errors.join("\n"));
        }
        if step.screenshot
            && let Some(captures) = captures
        {
            captures.request_from_script();
        }
        if step.finished {
            if let Some(run) = self.run.take() {
                run.complete();
            }
            self.batch = None;
            self.speed = Speed::default();
            return Some(step.exit);
        }
        game.step_campaign(step.commands);
        if game.outcome != MatchOutcome::InProgress {
            let disposition = batch.requested_exit();
            if let Some(run) = self.run.take() {
                run.stop("cancelled", "match_finished");
            }
            for actor in self.suspended_bots.drain(..) {
                game.give_control_to_bot(actor);
            }
            self.batch = None;
            self.speed = Speed::default();
            return Some(disposition);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_cli_resolves_named_and_numbered_seats_from_repeated_flags() {
        if !cfg!(debug_assertions) {
            return;
        }
        let defaults = screenshots::cli()
            .try_get_matches_from(["crosswinds"])
            .unwrap();
        assert!(!defaults.contains_id("batch-hero"));
        let matches = screenshots::cli()
            .try_get_matches_from([
                "crosswinds",
                "--batch-hero",
                "pip",
                "--script",
                "sleep: 1",
                "--director-script",
                "sleep: 1|screenshot",
                "--script-for-player",
                "friend",
                "mid",
                "sleep: 1",
                "--script-for-player",
                "foe",
                "5",
                "sleep: 2",
            ])
            .unwrap();
        let parsed = sources(&matches).unwrap();
        assert_eq!(
            crate::script::primary_source(&matches).unwrap().as_deref(),
            Some("sleep: 1")
        );
        assert!(
            crate::script::Script::director(matches.get_one::<String>("director-script").unwrap())
                .is_ok()
        );
        assert_eq!(
            matches.get_one::<String>("batch-hero").map(String::as_str),
            Some("pip")
        );
        assert_eq!(
            parsed.iter().map(|(target, _)| *target).collect::<Vec<_>>(),
            [3, -5]
        );
        assert!(validate_local(&parsed, false, HeroId::Pip, None).is_ok());
        assert!(validate_local(&parsed, true, HeroId::Pip, None).is_ok());
        assert_eq!(
            local_game(false, HeroId::Pip, None).hero.definition.id,
            HeroId::Pip
        );
        assert_eq!(
            local_game(true, HeroId::Pip, None).hero.definition.id,
            HeroId::Pip
        );
        assert!(
            validate_local(&vec![(1, "sleep: 1".into())], false, HeroId::Pip, None)
                .unwrap_err()
                .to_string()
                .contains("--script")
        );
    }

    #[test]
    fn director_keeps_its_orbit_while_the_primary_player_is_scripted() {
        let mut game = local_game(true, HeroId::Pip, None);
        let sources = vec![(0, "sleep: 1".to_owned()), (3, "sleep: 1".to_owned())];
        let batch =
            ScriptBatch::compile(&game, game.hero.instance, &sources, [960, 600], false).unwrap();
        let mut scripts = LocalScripts {
            pending: None,
            batch: Some(batch),
            run: None,
            speed: Speed::default(),
            failure: None,
            suspended_bots: Vec::new(),
            arena: true,
            hero: HeroId::Pip,
            director: true,
            seed: None,
        };
        let mut look = ShoulderLook::for_spawn(game.hero.facing.to_array());
        look.set_test_orbit(true);
        let mut input = PlayerInput::default();
        scripts.step(&mut game, &mut input, true, Some(&mut look), None, None);
        assert!(
            look.orbiting(),
            "the player's script must not reset the director camera"
        );
        scripts.director = false;
        scripts.step(&mut game, &mut input, true, Some(&mut look), None, None);
        assert!(
            !look.orbiting(),
            "without a director, the player script owns its view"
        );
    }

    #[test]
    fn arena_batch_can_rank_and_cast_a_teammate_ultimate() {
        use crosswinds_sim::{AbilityId, MatchCommand, SimEvent, Team};
        let mut game = local_game(true, HeroId::Sable, None);
        assert_eq!(game.arena_cover_seed(), Some(0));
        let actor = TeamRole::Support.hero(Team::Tide);
        assert_eq!(
            game.hero_instance(actor).unwrap().definition.id,
            HeroId::Brann
        );
        let sources = vec![(4, "sleep: 64|f4|sleep: 0.1|4|sleep: 1".to_owned())];
        let mut batch =
            ScriptBatch::compile(&game, game.hero.instance, &sources, [1280, 720], false).unwrap();
        let mut cast = false;
        for _ in 0..(crosswinds_sim::MATCH_TICK_HZ * 68) {
            let step = batch.step(&game);
            assert!(step.errors.is_empty(), "{:?}", step.errors);
            assert!(
                !step.commands.iter().any(|(_, command)| matches!(
                    command,
                    MatchCommand::Cast {
                        ability: AbilityId::BrannShockwave
                    }
                )) || game.hero_instance(actor).unwrap().level >= 6
            );
            game.step_campaign(step.commands);
            cast |= game.events.iter().any(|event| matches!(event, SimEvent::CastStarted { caster, ability: AbilityId::BrannShockwave } if *caster == actor));
            if step.finished {
                break;
            }
        }
        assert!(
            cast,
            "the scripted Brann ultimate should begin after leveling"
        );
    }
}
