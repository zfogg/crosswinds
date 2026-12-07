use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::mpsc::{self, SyncSender, TrySendError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
};
use clap::{Arg, ArgMatches, error::ErrorKind};
use crosswinds_sim::MATCH_TICK_HZ;

use crate::{menu::Screen, net::Online, script};

mod encode;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Format {
    Gif,
    Mp4,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RecordingSpec {
    path: PathBuf,
    format: Format,
    fps: u32,
}

impl RecordingSpec {
    fn new(path: PathBuf, fps: Option<u32>) -> Result<Self, String> {
        let format = match path.extension().and_then(|ext| ext.to_str()) {
            Some(ext) if ext.eq_ignore_ascii_case("gif") => Format::Gif,
            Some(ext) if ext.eq_ignore_ascii_case("mp4") => Format::Mp4,
            _ => return Err("recording filename must end in .gif or .mp4".into()),
        };
        let fps = fps.unwrap_or(match format {
            Format::Gif => 20,
            Format::Mp4 => 30,
        });
        let max = if format == Format::Gif {
            30
        } else {
            MATCH_TICK_HZ
        };
        if fps == 0 || fps > max || !MATCH_TICK_HZ.is_multiple_of(fps) {
            return Err(format!(
                "fps must divide {MATCH_TICK_HZ} and be between 1 and {max}"
            ));
        }
        Ok(Self { path, format, fps })
    }

    pub(crate) fn parse_script(value: &str) -> Result<Self, String> {
        let value = value.trim();
        let (path, options) = if let Some(quoted) = value.strip_prefix('"') {
            quoted
                .split_once('"')
                .ok_or("unclosed recording filename quote")?
        } else {
            value.split_once(char::is_whitespace).unwrap_or((value, ""))
        };
        let fps = match options.trim() {
            "" => None,
            option => Some(
                option
                    .strip_prefix("fps=")
                    .ok_or("expected fps=NUMBER")?
                    .parse()
                    .map_err(|_| "expected fps=NUMBER")?,
            ),
        };
        Self::new(PathBuf::from(path), fps)
    }
}

pub(crate) fn arg() -> Arg {
    Arg::new("record")
        .long("record")
        .value_names(["FILE", "START", "STOP"])
        .num_args(1..=3)
        .allow_negative_numbers(true)
        .value_parser(clap::builder::OsStringValueParser::new())
        .conflicts_with_all(["headless", "invite", "script-list-builtins"])
        .help("Record a local match to a GIF or MP4. Times are seconds from the first match frame.")
}

#[derive(Clone)]
struct Scheduled {
    spec: RecordingSpec,
    start: u64,
    stop: Option<u64>,
}

pub(crate) struct Recordings(Option<Scheduled>);

impl Recordings {
    pub(crate) fn from_args(args: &ArgMatches) -> Result<Self, clap::Error> {
        let Some(values) = args.get_many::<OsString>("record") else {
            return Ok(Self(None));
        };
        let mut values = values.cloned();
        let invalid =
            |message: String| crate::screenshots::cli().error(ErrorKind::InvalidValue, message);
        let spec =
            RecordingSpec::new(PathBuf::from(values.next().unwrap()), None).map_err(invalid)?;
        let start = values
            .next()
            .map(seconds_to_tick)
            .transpose()
            .map_err(invalid)?
            .unwrap_or(0);
        let stop = values
            .next()
            .map(seconds_to_tick)
            .transpose()
            .map_err(invalid)?;
        if stop.is_some_and(|stop| stop <= start) {
            return Err(invalid(
                "--record STOP must be at least one tick after START".into(),
            ));
        }
        Ok(Self(Some(Scheduled { spec, start, stop })))
    }
}

fn seconds_to_tick(value: OsString) -> Result<u64, String> {
    let time = value
        .to_str()
        .and_then(|value| value.parse::<f64>().ok())
        .and_then(|value| Duration::try_from_secs_f64(value).ok())
        .ok_or("--record times must be finite, non-negative seconds")?;
    let ticks = (time.as_nanos() * u128::from(MATCH_TICK_HZ)).div_ceil(1_000_000_000);
    u64::try_from(ticks).map_err(|_| "--record time is too large".into())
}

impl Plugin for Recordings {
    fn build(&self, app: &mut App) {
        app.insert_resource(Recorder {
            scheduled: self.0.clone(),
            ..default()
        });
    }
}

enum Pending {
    Due,
    Reading { entity: Entity, deadline: Instant },
    Ready(encode::Frame),
}

struct Clip {
    path: PathBuf,
    stop: Option<u64>,
    next_frame: u64,
    frame_ticks: u64,
    input: SyncSender<encode::Input>,
    worker: JoinHandle<Result<(), String>>,
    pending: Option<Pending>,
}

impl Clip {
    fn cancel(self) {
        drop(self.input);
        let _ = self.worker.join();
    }

    fn finish(self) -> Result<(), String> {
        if let Some(Pending::Ready(frame)) = self.pending {
            let _ = self.input.send(encode::Input::Frame(frame));
        }
        let _ = self.input.send(encode::Input::Finish);
        self.worker
            .join()
            .map_err(|_| "recording worker panicked")??;
        info!("Recording saved to {}", self.path.display());
        Ok(())
    }
}

#[derive(Resource, Default)]
pub(crate) struct Recorder {
    tick: u64,
    match_started: bool,
    scheduled: Option<Scheduled>,
    scripted_match: bool,
    active: Option<Clip>,
    failure: Option<String>,
}

impl Recorder {
    pub(crate) fn waiting_for_frame(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|clip| clip.pending.is_some())
    }

    pub(crate) fn start_script(
        &mut self,
        mut spec: RecordingSpec,
        directory: &Path,
    ) -> Result<(), String> {
        spec.path = directory.join(spec.path);
        self.start(spec, None)?;
        self.scripted_match = true;
        Ok(())
    }

    fn start(&mut self, spec: RecordingSpec, stop: Option<u64>) -> Result<(), String> {
        if self.active.is_some() {
            return Err("a recording is already running".into());
        }
        let path = spec.path.clone();
        if path
            .try_exists()
            .map_err(|error| format!("{}: {error}", path.display()))?
        {
            return Err(format!(
                "recording output already exists: {}",
                path.display()
            ));
        }
        let frame_ticks = u64::from(MATCH_TICK_HZ / spec.fps);
        let (input, frames) = mpsc::sync_channel(2);
        let worker = thread::Builder::new()
            .name("crosswinds-recording".into())
            .spawn(move || {
                encode::write_recording(&spec, frames)
                    .map_err(|error| format!("{}: {error}", spec.path.display()))
            })
            .map_err(|error| format!("could not start recording worker: {error}"))?;
        self.active = Some(Clip {
            path,
            stop,
            next_frame: self.tick.saturating_add(frame_ticks),
            frame_ticks,
            input,
            worker,
            pending: Some(Pending::Due),
        });
        Ok(())
    }

    pub(crate) fn stop(&mut self) -> Result<(), String> {
        if let Some(clip) = self.active.take() {
            clip.finish()?;
        }
        Ok(())
    }

    // Called only after the local simulation actually advanced.
    pub(crate) fn after_tick(&mut self, first: bool, scripted: bool) -> bool {
        if first {
            self.tick = 0;
            self.match_started = true;
            self.scripted_match = scripted;
        } else {
            self.tick += 1;
        }
        if self
            .scheduled
            .as_ref()
            .is_some_and(|plan| self.tick == plan.start)
            && let Some(plan) = self.scheduled.take()
            && let Err(error) = self.start(plan.spec, plan.stop)
        {
            self.failure = Some(error);
            return true;
        }
        if let Some(clip) = &mut self.active {
            if clip.stop == Some(self.tick) {
                if let Err(error) = self.stop() {
                    self.failure = Some(error);
                }
                return true;
            }
            if self.tick == clip.next_frame {
                clip.pending = Some(Pending::Due);
                clip.next_frame = self.tick.saturating_add(clip.frame_ticks);
            }
        }
        self.waiting_for_frame()
    }

    pub(crate) fn submit(&mut self, commands: &mut Commands) -> bool {
        let Some(clip) = &mut self.active else {
            return false;
        };
        if clip.worker.is_finished() {
            self.failure = self.stop().err();
            return false;
        }
        match clip.pending.take() {
            Some(Pending::Due) => {
                let entity = commands
                    .spawn(Screenshot::primary_window())
                    .observe(receive_frame)
                    .id();
                clip.pending = Some(Pending::Reading {
                    entity,
                    deadline: Instant::now() + Duration::from_secs(5),
                });
                return true;
            }
            Some(Pending::Reading { entity, deadline }) if Instant::now() >= deadline => {
                commands.entity(entity).try_despawn();
                self.failure = Some("timed out waiting for a rendered recording frame".into());
            }
            Some(Pending::Ready(frame)) => {
                if let Err(TrySendError::Full(encode::Input::Frame(frame))) =
                    clip.input.try_send(encode::Input::Frame(frame))
                {
                    clip.pending = Some(Pending::Ready(frame));
                }
            }
            pending => clip.pending = pending,
        }
        false
    }
}

fn receive_frame(image: On<ScreenshotCaptured>, mut recorder: ResMut<Recorder>) {
    let Some(clip) = &mut recorder.active else {
        return;
    };
    if !matches!(clip.pending, Some(Pending::Reading { entity, .. }) if image.entity == entity) {
        return;
    }
    let frame = (|| -> Result<_, encode::EncodeError> {
        let rgb = image.image.clone().try_into_dynamic()?.into_rgb8();
        Ok(encode::Frame {
            width: u16::try_from(rgb.width())?,
            height: u16::try_from(rgb.height())?,
            rgb: rgb.into_raw(),
        })
    })();
    match frame {
        Ok(frame) => clip.pending = Some(Pending::Ready(frame)),
        Err(error) => recorder.failure = Some(error.to_string()),
    }
}

pub(crate) fn finish(
    mut recorder: ResMut<Recorder>,
    screen: Res<State<Screen>>,
    online: Option<Res<Online>>,
    script: Option<Res<script::ScriptInput>>,
    batch: Option<Res<script::batch::LocalScripts>>,
    history: Option<Res<crate::action_recording::History>>,
    mut exits: ParamSet<(MessageReader<AppExit>, MessageWriter<AppExit>)>,
) {
    let exiting = exits.p0().read().map(AppExit::is_error).max();
    if exiting == Some(true) {
        if let Some(clip) = recorder.active.take() {
            clip.cancel();
        }
        return;
    }
    let online = online.is_some_and(|online| online.round.is_some());
    if online && (recorder.scheduled.is_some() || recorder.active.is_some()) {
        recorder.scheduled.take();
        recorder.failure = Some("recording requires a local match".into());
    }
    let scripted = script.is_some_and(|script| script.active)
        || batch.is_some_and(|batch| batch.pending())
        || history.is_some_and(|history| history.playing_tape());
    let ended = recorder.match_started
        && (!screen.get().match_is_live() || (recorder.scripted_match && !scripted));
    if exiting.is_some() || (ended && !recorder.waiting_for_frame()) {
        if ended && recorder.scheduled.take().is_some() {
            recorder.failure =
                Some("the match or script ended before the scheduled recording start".into());
        }
        if recorder.failure.is_none() {
            recorder.failure = recorder.stop().err();
        }
        recorder.match_started = screen.get().match_is_live();
        recorder.scripted_match = false;
    }
    if let Some(error) = recorder.failure.take() {
        if let Some(clip) = recorder.active.take() {
            clip.cancel();
        }
        error!("Recording failed: {error}");
        exits.p1().write(AppExit::error());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(values: &[&str]) -> Result<Option<Scheduled>, clap::Error> {
        let args = crate::screenshots::cli().try_get_matches_from(
            ["crosswinds", "--record"]
                .into_iter()
                .chain(values.iter().copied()),
        )?;
        Recordings::from_args(&args).map(|recordings| recordings.0)
    }

    #[test]
    fn record_cli_defaults_and_tick_boundaries() {
        let plan = parse(&["match.MP4"]).unwrap().unwrap();
        assert_eq!(plan.spec.fps, 30);
        assert_eq!((plan.start, plan.stop), (0, None));

        let plan = parse(&["opening.gif", "8.05", "13.05", "--screenshot"])
            .unwrap()
            .unwrap();
        assert_eq!(plan.spec.fps, 20);
        assert_eq!((plan.start, plan.stop), (483, Some(783)));

        let plan = parse(&["opening.gif", "0.001"]).unwrap().unwrap();
        assert_eq!(plan.start, 1);
        for arguments in [
            &[][..],
            &["opening.png"],
            &["opening.gif", "-1"],
            &["opening.gif", "1", "NaN"],
            &["opening.gif", "1", "1"],
            &["opening.gif", "0.001", "0.002"],
            &["opening.gif", "--headless"],
        ] {
            assert!(parse(arguments).is_err(), "{arguments:?}");
        }
    }

    #[test]
    fn record_script_options_and_command_order() {
        let spec = RecordingSpec::parse_script(r#""fight clip.gif" fps=15"#).unwrap();
        assert_eq!(spec.path, PathBuf::from("fight clip.gif"));
        assert_eq!(spec.fps, 15);
        for value in [
            "fight.gif fps=60",
            "fight.mp4 fps=24",
            "fight.gif fps=0",
            "fight.gif fps=invalid",
        ] {
            assert!(RecordingSpec::parse_script(value).is_err(), "{value}");
        }
        let parse = |body| script::Script::parse_at(body, true, Screen::Title);
        assert!(parse("new game: bot-match|record start: duel.mp4|sleep: 1|record stop").is_ok());
        assert!(parse("new game: bot-match|record stop").is_err());
        assert!(parse("new game: bot-match|record start: a.gif|record start: b.mp4").is_err());
    }
}
