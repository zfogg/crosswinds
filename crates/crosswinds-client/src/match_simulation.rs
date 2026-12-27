use crate::*;

#[derive(Resource)]
pub(crate) struct PreviousPositions {
    pub(crate) hero: Vec3,
    pub(crate) enemy: Vec3,
}

#[derive(Resource)]
pub(crate) struct Game(pub(crate) MatchState);

#[derive(Clone, Copy, Debug, Default, Resource)]
pub(crate) struct RandomSeedConfig {
    seed: Option<(crosswinds_sim::RandomSeed, crosswinds_sim::RandomSeedSource)>,
}

impl RandomSeedConfig {
    pub(crate) fn from_args(args: &clap::ArgMatches) -> Self {
        let Some(&seed) = args.get_one::<crosswinds_sim::RandomSeed>("random-seed") else {
            return Self::default();
        };
        let source = match args.value_source("random-seed") {
            Some(clap::parser::ValueSource::EnvVariable) => {
                crosswinds_sim::RandomSeedSource::Environment
            }
            _ => crosswinds_sim::RandomSeedSource::Explicit,
        };
        Self {
            seed: Some((seed, source)),
        }
    }

    #[cfg(test)]
    pub(crate) fn from_seed(
        seed: crosswinds_sim::RandomSeed,
        source: crosswinds_sim::RandomSeedSource,
    ) -> Self {
        Self {
            seed: Some((seed, source)),
        }
    }

    pub(crate) fn configured(self) -> Option<crosswinds_sim::RandomSeed> {
        self.seed.map(|(seed, _)| seed)
    }

    pub(crate) fn resolve(self) -> (crosswinds_sim::RandomSeed, crosswinds_sim::RandomSeedSource) {
        self.seed.unwrap_or_else(|| {
            (
                crosswinds_sim::RandomSeed::from_system_time(),
                crosswinds_sim::RandomSeedSource::SystemTime,
            )
        })
    }

    pub(crate) fn seed_for_match(self) -> crosswinds_sim::RandomSeed {
        self.resolve().0
    }
}

pub(crate) fn positions(game: &MatchState) -> PreviousPositions {
    PreviousPositions {
        hero: Vec3::from_array(game.hero.position.to_array()),
        enemy: Vec3::from_array(game.enemy.position.to_array()),
    }
}

pub(crate) fn tick_event_time(match_time: f32, timestep: f32, tick_fraction: f32) -> f32 {
    match_time - timestep * (1.0 - tick_fraction)
}

pub(crate) fn presentation_time(match_time: f32, fixed: &Time<Fixed>) -> f32 {
    match_time
        - fixed
            .timestep()
            .saturating_sub(fixed.overstep())
            .as_secs_f32()
}

type TickReplay<'w> = (
    Option<ResMut<'w, action_recording::History>>,
    Option<ResMut<'w, ShoulderLook>>,
    Option<ResMut<'w, script::ScriptInput>>,
);

type TickAutomation<'w> = (
    Option<ResMut<'w, script::batch::LocalScripts>>,
    Option<ResMut<'w, screenshots::CapturePlan>>,
    Option<ResMut<'w, recording::Recorder>>,
    Option<ResMut<'w, Time<Fixed>>>,
    MessageWriter<'w, AppExit>,
);

pub(crate) fn tick(
    (mut game, mut input, mut previous): (
        ResMut<Game>,
        ResMut<PlayerInput>,
        ResMut<PreviousPositions>,
    ),
    (screen, mut next): (Res<State<Screen>>, ResMut<NextState<Screen>>),
    online: Option<Res<net::Online>>,
    seats: Option<Res<script::ScriptSeats>>,
    (mut history, mut look, mut script): TickReplay,
    (mut batch, mut captures, mut recorder, mut fixed, mut exit): TickAutomation,
    mut transcript: Option<ResMut<script::console::Transcript>>,
) {
    if recorder
        .as_ref()
        .is_some_and(|recorder| recorder.is_manual_exit())
    {
        return;
    }
    if online.is_some_and(|session| session.round.is_some()) {
        return;
    }
    if let Some(script) = &mut script {
        script.consume_step();
    }
    let time_before = game.0.time;
    *previous = positions(&game.0);
    let replay = history
        .as_mut()
        .and_then(|history| history.next_frame(transcript.as_deref_mut()));
    let replaying = history.as_ref().is_some_and(|history| history.replaying);
    let mut leaving_match = false;
    let previous_outcome = game.0.outcome;
    if let Some(batch) = batch.as_deref_mut().filter(|batch| batch.active()) {
        let before = batch.speed;
        let disposition = batch.step(
            &mut game.0,
            &mut input,
            *screen.get() == Screen::Playing,
            look.as_deref_mut(),
            captures.as_deref_mut(),
            transcript.as_deref_mut(),
        );
        if (before != batch.speed
            || disposition.is_some()
            || captures
                .as_deref()
                .is_some_and(screenshots::CapturePlan::script_captures_pending))
            && let Some(fixed) = &mut fixed
        {
            let overstep = fixed.overstep();
            fixed.discard_overstep(overstep);
        }
        match disposition {
            Some(crosswinds_sim::script::ScriptExit::Match) => {
                leaving_match = true;
                next.set(Screen::Title);
            }
            Some(crosswinds_sim::script::ScriptExit::Crosswinds) => {
                if batch.failure.is_some() {
                    exit.write(AppExit::error());
                } else {
                    if let Some(recorder) = recorder.as_mut() {
                        recorder.preserve_scripted_exit();
                    }
                    next.set_if_different(Screen::Exiting);
                }
                leaving_match = true;
            }
            _ => {}
        }
    } else if let Some(frame) = replay {
        if let Some(look) = &mut look {
            **look = frame.look;
        }
        input.pending.clear();
        game.0.step(frame.commands);
    } else if replaying {
        return;
    } else if *screen.get() == Screen::Playing {
        let movement = MatchCommand::Move {
            direction: input.movement.to_array(),
        };
        let facing = MatchCommand::Face {
            direction: input.facing.to_array(),
        };
        let primary = game.0.hero.instance;
        let actor = seats
            .as_ref()
            .map_or(primary, |seats| seats.controlled(&game.0).instance);
        let commands: Vec<_> = [movement, facing]
            .into_iter()
            .chain(input.pending.drain(..))
            .collect();
        if let (Some(history), Some(look)) = (&mut history, &look) {
            history.capture(
                &game.0,
                look,
                &commands,
                script.as_ref().is_some_and(|script| script.active),
            );
        }
        let background = seats.as_ref().and_then(|seats| seats.background.as_ref());
        if actor == primary && background.is_none() {
            game.0.step(commands);
        } else {
            let background = background.into_iter().flat_map(|(id, input)| {
                [
                    (
                        *id,
                        MatchCommand::Move {
                            direction: input.movement.to_array(),
                        },
                    ),
                    (
                        *id,
                        MatchCommand::Face {
                            direction: input.facing.to_array(),
                        },
                    ),
                ]
            });
            game.0.step_campaign(
                commands
                    .into_iter()
                    .map(|command| (actor, command))
                    .chain(background),
            );
        }
    } else {
        input.pending.clear();
        if let (Some(history), Some(look)) = (&mut history, &look) {
            history.capture(
                &game.0,
                look,
                &[],
                script.as_ref().is_some_and(|script| script.active),
            );
        }
        game.0.step([]);
    }
    if game.0.time > time_before
        && let Some(recorder) = &mut recorder
        && recorder.after_tick(
            time_before == 0.0,
            replaying
                || script.as_ref().is_some_and(|script| script.active)
                || batch.as_ref().is_some_and(|batch| batch.pending()),
        )
        && let Some(fixed) = &mut fixed
    {
        let overstep = fixed.overstep();
        // Preserve the fractional tick so capture doesn't lose clock time when
        // rendering keeps up. Whole catch-up ticks need their own render pass.
        let remainder = overstep.as_nanos() % fixed.timestep().as_nanos();
        fixed.discard_overstep(overstep - std::time::Duration::from_nanos(remainder as u64));
    }
    if !replaying && let Some(history) = &mut history {
        history.observe(&game.0);
    }
    let observe_game = !replaying && gotel::process::application().is_some();
    for event in &game.0.events {
        if observe_game {
            play_telemetry::match_event(event, game.0.time, gotel::opentelemetry::Context::current);
        }
        if let SimEvent::HeroRespawned(team) = event {
            if *team == game.0.hero.team {
                previous.hero = Vec3::from_array(game.0.hero.position.to_array());
            } else {
                previous.enemy = Vec3::from_array(game.0.enemy.position.to_array());
            }
        }
    }
    if observe_game && previous_outcome != game.0.outcome {
        play_telemetry::result(
            game.0.outcome,
            game.0.time,
            &gotel::opentelemetry::Context::current(),
        );
    }
    if !leaving_match && game.0.outcome != MatchOutcome::InProgress {
        next.set(Screen::Results);
    }
}
