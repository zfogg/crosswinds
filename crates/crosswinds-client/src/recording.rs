use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    ffi::OsString,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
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

mod buffer;
mod encode;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Format {
    Gif,
    Mp4,
}

impl Format {
    fn label(self) -> &'static str {
        match self {
            Self::Gif => "gif",
            Self::Mp4 => "mp4",
        }
    }
}

fn record_outcome(format: Format, outcome: &'static str) {
    if let Some(meter) = gotel::process::meter("crosswinds") {
        meter.u64_counter("recording.clips").build().add(
            1,
            &[
                gotel::opentelemetry::KeyValue::new("format", format.label()),
                gotel::opentelemetry::KeyValue::new("outcome", outcome),
            ],
        );
    }
}

fn reject_start(operation: gotel::process::Span, format: Format, reason: &'static str) {
    let _context = operation.context().attach();
    error!(name: "recording.start_rejected", { reason }, "recording.start_rejected");
    record_outcome(format, "rejected");
    operation.finish("rejected", Some(reason));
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

    pub(crate) fn parse_script_format(value: &str, extension: &str) -> Result<Self, String> {
        let spec = Self::parse_script(value)?;
        if (extension == "gif" && spec.format != Format::Gif)
            || (extension == "mp4" && spec.format != Format::Mp4)
        {
            return Err(format!("expected a .{extension} filename"));
        }
        Ok(spec)
    }
}

pub(crate) fn arg(name: &'static str) -> Arg {
    Arg::new(name)
        .long(name)
        .action(clap::ArgAction::Append)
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

pub(crate) struct Recordings(VecDeque<Scheduled>);

impl Recordings {
    pub(crate) fn from_args(args: &ArgMatches) -> Result<Self, clap::Error> {
        let invalid =
            |message: String| crate::screenshots::cli().error(ErrorKind::InvalidValue, message);
        let mut plans = Vec::new();
        for name in ["record", "gif", "mp4"] {
            for values in args.get_occurrences::<OsString>(name).into_iter().flatten() {
                let mut values = values.cloned();
                let spec = RecordingSpec::new(PathBuf::from(values.next().unwrap()), None)
                    .map_err(invalid)?;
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
                if (name == "gif" && spec.format != Format::Gif)
                    || (name == "mp4" && spec.format != Format::Mp4)
                {
                    return Err(invalid(format!("--{name} requires a .{name} filename")));
                }
                plans.push(Scheduled { spec, start, stop });
            }
        }
        plans.sort_by_key(|plan| plan.start);
        for (index, plan) in plans.iter().enumerate() {
            if plans[..index]
                .iter()
                .any(|previous| previous.spec.path == plan.spec.path)
            {
                return Err(invalid("recording filenames must be unique".into()));
            }
            if plans
                .iter()
                .filter(|other| {
                    other.start <= plan.start && other.stop.is_none_or(|stop| stop > plan.start)
                })
                .count()
                > MAX_CLIPS
            {
                return Err(invalid(format!(
                    "at most {MAX_CLIPS} recordings can overlap"
                )));
            }
        }
        Ok(Self(plans.into()))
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
        app.add_message::<bevy::window::WindowCloseRequested>()
            .insert_resource(Recorder {
                scheduled: self.0.clone(),
                ..default()
            })
            .add_systems(PreUpdate, cancel_on_window_close);
    }
}

fn cancel_on_window_close(
    mut close: MessageReader<bevy::window::WindowCloseRequested>,
    primary: Query<Entity, With<bevy::window::PrimaryWindow>>,
    mut recorder: ResMut<Recorder>,
    mut online: Option<ResMut<Online>>,
    mut voice: Option<ResMut<crate::party_voice::Voice>>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(primary) = primary.single() else {
        return;
    };
    if close.read().any(|event| event.window == primary) {
        recorder.manual_exit = true;
        stop_connections(&mut commands, online.as_deref_mut(), voice.as_deref_mut());
        exit.write(AppExit::Success);
    }
}

pub(crate) fn accepts_game_work(recorder: Option<Res<Recorder>>) -> bool {
    !recorder.is_some_and(|recorder| recorder.manual_exit)
}

fn stop_connections(
    commands: &mut Commands,
    online: Option<&mut Online>,
    voice: Option<&mut crate::party_voice::Voice>,
) {
    if let Some(online) = online {
        online.shutdown_for_exit(commands);
    }
    if let Some(voice) = voice {
        voice.stop();
    }
}

const MAX_CLIPS: usize = 4;
const MAX_READBACKS: usize = 12;

struct Readback {
    index: u64,
    deadline: Instant,
    reservation: buffer::Reservation,
}

struct Worker {
    sender: Option<Sender<encode::Input>>,
    thread: JoinHandle<Result<(), String>>,
    cancelled: Arc<AtomicBool>,
    temporary: Arc<Mutex<Option<PathBuf>>>,
}

impl Worker {
    fn spawn(spec: RecordingSpec) -> Result<Self, String> {
        let (sender, input) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel = cancelled.clone();
        let temporary = Arc::new(Mutex::new(None));
        let worker_temporary = temporary.clone();
        let thread = thread::Builder::new()
            .name("crosswinds-recording".into())
            .spawn(move || {
                encode::write_recording(&spec, input, &cancel, &worker_temporary)
                    .map_err(|error| format!("{}: {error}", spec.path.display()))
            })
            .map_err(|error| format!("could not start recording worker: {error}"))?;
        Ok(Self {
            sender: Some(sender),
            thread,
            cancelled,
            temporary,
        })
    }

    fn finish(&mut self) {
        if let Some(sender) = self.sender.take() {
            let _ = sender.send(encode::Input::Finish);
        }
    }

    fn cancel(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        self.sender.take();
        if let Ok(mut temporary) = self.temporary.lock()
            && let Some(path) = temporary.take()
            && let Err(error) = std::fs::remove_file(path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            warn!(name: "recording.cancel_cleanup_failed", "Could not remove a cancelled recording's temporary file");
        }
    }

    fn result(self) -> Result<(), String> {
        let result = self
            .thread
            .join()
            .map_err(|_| "recording worker panicked")?;
        if self.cancelled.load(Ordering::Relaxed) {
            return Ok(());
        }
        result
    }
}

struct Clip {
    operation: Option<gotel::process::Span>,
    id: u64,
    spec: RecordingSpec,
    stop: Option<u64>,
    next_frame: u64,
    frame_ticks: u64,
    due: bool,
    submitted: u64,
    handed_off: u64,
    pending: HashMap<Entity, Readback>,
    completed: BTreeMap<u64, encode::Input>,
    worker: Option<Worker>,
    cancelled: bool,
}

impl Clip {
    fn receive(&mut self, entity: Entity, image: Image) -> Result<(), String> {
        let Some(readback) = self.pending.remove(&entity) else {
            return Ok(());
        };
        if image
            .data
            .as_ref()
            .is_none_or(|data| data.capacity() as u64 > readback.reservation.bytes)
        {
            return Err("recording frame exceeded its reserved size".into());
        }
        self.completed.insert(
            readback.index,
            encode::Input::Image(Box::new(image), readback.reservation),
        );
        while let Some(frame) = self.completed.remove(&self.handed_off) {
            if self.worker.is_none() {
                self.worker = Some(Worker::spawn(self.spec.clone())?);
            }
            if let Some(sender) = self
                .worker
                .as_ref()
                .and_then(|worker| worker.sender.as_ref())
            {
                // A worker that has exited reports its original error during polling.
                let _ = sender.send(frame);
            }
            self.handed_off += 1;
        }
        Ok(())
    }

    fn cancel(&mut self, commands: &mut Commands) {
        if let Some(operation) = self.operation.take() {
            let _context = operation.context().attach();
            info!(name: "recording.cancelled", "Recording clip cancelled");
            record_outcome(self.spec.format, "cancelled");
            operation.finish("cancelled", None);
        }
        self.cancelled = true;
        for entity in self.pending.drain().map(|(entity, _)| entity) {
            commands.entity(entity).try_despawn();
        }
        self.completed.clear();
        if let Some(worker) = &mut self.worker {
            worker.cancel();
        }
    }

    fn poll(&mut self, stopped: bool) -> Option<Result<(), String>> {
        let result = self.poll_worker(stopped)?;
        if let Some(operation) = self.operation.take() {
            if result.is_ok() {
                let _context = operation.context().attach();
                info!(name: "recording.saved", "Recording clip saved");
                record_outcome(self.spec.format, "saved");
                operation.finish("saved", None);
            } else {
                let _context = operation.context().attach();
                warn!(name: "recording.failed", "Recording clip could not be completed");
                record_outcome(self.spec.format, "failed");
                operation.finish("failed", None);
            }
        }
        Some(result)
    }

    fn poll_worker(&mut self, stopped: bool) -> Option<Result<(), String>> {
        let now = Instant::now();
        if self.pending.values().any(|frame| now >= frame.deadline) {
            return Some(Err(format!(
                "{}: timed out waiting for a recording frame",
                self.spec.path.display(),
            )));
        }
        if self.cancelled && self.worker.is_none() {
            return Some(Ok(()));
        }
        if stopped && !self.cancelled && self.pending.is_empty() {
            if let Some(worker) = &mut self.worker {
                worker.finish();
            } else {
                return Some(Err(format!(
                    "{}: recording ended before the first frame",
                    self.spec.path.display(),
                )));
            }
        }
        if self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.thread.is_finished())
        {
            let worker = self.worker.take().unwrap();
            let cancelled = worker.cancelled.load(Ordering::Relaxed);
            let result = worker.result();
            if !cancelled && result.is_ok() {
                info!("Recording saved to {}", self.spec.path.display());
            }
            return Some(result);
        }
        None
    }
}

#[derive(Resource, Default)]
pub(crate) struct Recorder {
    tick: u64,
    match_started: bool,
    scheduled: VecDeque<Scheduled>,
    scripted_match: bool,
    active: Vec<Clip>,
    script_clip: Option<u64>,
    draining: Vec<Clip>,
    next_clip: u64,
    budget: buffer::Budget,
    failure: Option<String>,
    exit_requested: Option<AppExit>,
    preserve_on_exit: bool,
    manual_exit: bool,
}

impl Recorder {
    pub(crate) fn is_manual_exit(&self) -> bool {
        self.manual_exit
    }

    pub(crate) fn preserve_scripted_exit(&mut self) {
        self.preserve_on_exit = true;
    }

    // The fixed loop only yields until the current sample is submitted to Bevy.
    // GPU readbacks and the encoder can remain in flight across subsequent updates.
    pub(crate) fn frame_due(&self) -> bool {
        self.active.iter().any(|clip| clip.due)
    }

    pub(crate) fn start_script(
        &mut self,
        mut spec: RecordingSpec,
        directory: &Path,
    ) -> Result<(), String> {
        spec.path = directory.join(spec.path);
        if self.script_clip.is_some() {
            return Err("a scripted recording is already running".into());
        }
        self.script_clip = Some(self.start(spec, None)?);
        self.scripted_match = true;
        Ok(())
    }

    fn start(&mut self, spec: RecordingSpec, stop: Option<u64>) -> Result<u64, String> {
        let operation = gotel::process::Span::start("recording.clip");
        operation.attribute("recording.format", spec.format.label());
        operation.attribute("recording.fps", i64::from(spec.fps));
        if self.active.len() + self.draining.len() >= MAX_CLIPS {
            reject_start(operation, spec.format, "capacity");
            return Err("too many recordings are still encoding".into());
        }
        let path = &spec.path;
        let in_use = self
            .active
            .iter()
            .chain(&self.draining)
            .any(|clip| clip.spec.path == *path);
        let exists = match path.try_exists() {
            Ok(exists) => exists,
            Err(error) => {
                reject_start(operation, spec.format, "output_unavailable");
                return Err(format!("{}: {error}", path.display()));
            }
        };
        if in_use || exists {
            reject_start(operation, spec.format, "output_exists");
            return Err(format!(
                "recording output already exists or is being written: {}",
                path.display()
            ));
        }
        let frame_ticks = u64::from(MATCH_TICK_HZ / spec.fps);
        {
            let _context = operation.context().attach();
            info!(name: "recording.started", { fps = spec.fps }, "Recording clip started");
        }
        let id = self.next_clip;
        self.active.push(Clip {
            operation: Some(operation),
            id: self.next_clip,
            spec,
            stop,
            next_frame: self.tick.saturating_add(frame_ticks),
            frame_ticks,
            due: true,
            submitted: 0,
            handed_off: 0,
            pending: HashMap::new(),
            completed: BTreeMap::new(),
            worker: None,
            cancelled: false,
        });
        self.next_clip += 1;
        Ok(id)
    }

    fn stop_at(&mut self, index: usize) {
        let clip = self.active.remove(index);
        if self.script_clip == Some(clip.id) {
            self.script_clip = None;
        }
        let _context = clip
            .operation
            .as_ref()
            .map(|operation| operation.context().attach());
        info!(name: "recording.draining", "Recording stopped capturing and is draining");
        self.draining.push(clip);
    }

    pub(crate) fn stop_script(&mut self) {
        if let Some(index) = self
            .script_clip
            .and_then(|id| self.active.iter().position(|clip| clip.id == id))
        {
            self.stop_at(index);
        }
    }

    fn stop_all(&mut self) {
        while !self.active.is_empty() {
            self.stop_at(self.active.len() - 1);
        }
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
        for index in (0..self.active.len()).rev() {
            if self.active[index].stop == Some(self.tick) {
                self.stop_at(index);
            }
        }
        while self
            .scheduled
            .front()
            .is_some_and(|plan| self.tick == plan.start)
        {
            let plan = self.scheduled.pop_front().unwrap();
            if let Err(error) = self.start(plan.spec, plan.stop) {
                self.failure = Some(error);
                return true;
            }
        }
        for clip in &mut self.active {
            if self.tick == clip.next_frame {
                clip.due = true;
                clip.next_frame = self.tick.saturating_add(clip.frame_ticks);
            }
        }
        self.frame_due()
    }

    pub(crate) fn submit(&mut self, commands: &mut Commands, window: Option<&Window>) -> bool {
        let mut frames = Vec::new();
        for index in (0..self.active.len()).rev() {
            if let Some(frame) = self.prepare_frame(index, window, frames.len()) {
                frames.push(frame);
            }
            if self.failure.is_some() {
                break;
            }
        }
        if frames.is_empty() {
            return false;
        }
        // Bevy accepts one capture per render target per frame. Fan that image
        // out to every clip due on this tick, preserving each clip's frame index.
        let ids: Vec<_> = frames.iter().map(|(id, _)| *id).collect();
        let entity = commands
            .spawn(Screenshot::primary_window())
            .observe(
                move |mut image: On<ScreenshotCaptured>, mut recorder: ResMut<Recorder>| {
                    let entity = image.entity;
                    let image = std::mem::take(&mut image.event_mut().image);
                    for id in &ids {
                        recorder.receive_frame(*id, entity, image.clone());
                    }
                },
            )
            .id();
        for (id, reservation) in frames {
            if let Some(clip) = self.active.iter_mut().find(|clip| clip.id == id) {
                clip.pending.insert(
                    entity,
                    Readback {
                        index: clip.submitted,
                        deadline: Instant::now() + Duration::from_secs(5),
                        reservation,
                    },
                );
                clip.submitted += 1;
            }
        }
        true
    }

    fn prepare_frame(
        &mut self,
        index: usize,
        window: Option<&Window>,
        prepared: usize,
    ) -> Option<(u64, buffer::Reservation)> {
        let in_flight = prepared
            + self
                .active
                .iter()
                .chain(&self.draining)
                .map(|clip| clip.pending.len())
                .sum::<usize>();
        let clip = &mut self.active[index];
        if !std::mem::take(&mut clip.due) {
            return None;
        }
        if in_flight >= MAX_READBACKS {
            let _context = clip
                .operation
                .as_ref()
                .map(|operation| operation.context().attach());
            warn!(name: "recording.readback_saturated", "Recording exceeded the pending GPU readback limit");
            self.failure = Some("the GPU could not keep up with recording readbacks".into());
            return None;
        }
        let Some(window) = window else {
            self.failure = Some("recording requires a primary window".into());
            return None;
        };

        // Bevy reads back an 8-bit, four-channel image. Include the GPU row padding.
        let row_bytes = (u64::from(window.physical_width()) * 4).next_multiple_of(256);
        let bytes = row_bytes * u64::from(window.physical_height());
        if bytes == 0 {
            self.failure = Some("recording window has zero dimensions".into());
            return None;
        }
        let reservation = match self.budget.reserve(bytes) {
            Ok(reservation) => reservation,
            Err(error) => {
                let partial = clip.submitted > 0;
                let path = clip.spec.path.display().to_string();
                {
                    let _context = clip
                        .operation
                        .as_ref()
                        .map(|operation| operation.context().attach());
                    warn!(name: "recording.buffer_limited", { partial }, "Recording reached its buffer limit");
                }
                if !partial {
                    self.failure = Some(format!("{path}: {error}"));
                } else {
                    warn!("{path}: {error}; saving the captured portion");
                    self.stop_at(index);
                }
                return None;
            }
        };
        Some((clip.id, reservation))
    }

    fn receive_frame(&mut self, id: u64, entity: Entity, image: Image) {
        let clip = self
            .active
            .iter_mut()
            .find(|clip| clip.id == id)
            .or_else(|| self.draining.iter_mut().find(|clip| clip.id == id));
        if let Some(clip) = clip
            && let Err(error) = clip.receive(entity, image)
        {
            self.failure = Some(error);
        }
    }

    fn update_workers(&mut self, commands: &mut Commands) {
        for clip in &mut self.active {
            if let Some(Err(error)) = clip.poll(false) {
                self.failure = Some(error);
            }
        }
        self.draining.retain_mut(|clip| match clip.poll(true) {
            None => true,
            Some(Ok(())) => false,
            Some(Err(error)) => {
                self.failure = Some(error);
                clip.cancel(commands);
                clip.worker.is_some()
            }
        });
    }
}

pub(crate) fn finish(
    mut commands: Commands,
    mut recorder: ResMut<Recorder>,
    (screen, mut online, mut voice): (
        Res<State<Screen>>,
        Option<ResMut<Online>>,
        Option<ResMut<crate::party_voice::Voice>>,
    ),
    (script, batch, history, shutdown, preview): (
        Option<Res<script::ScriptInput>>,
        Option<Res<script::batch::LocalScripts>>,
        Option<Res<crate::action_recording::History>>,
        Option<Res<crate::shutdown::ShutdownHandle>>,
        Option<Res<crate::loading::LoadingPreview>>,
    ),
    mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>,
    mut exits: ResMut<Messages<AppExit>>,
) {
    for exit in exits.drain() {
        if recorder
            .exit_requested
            .as_ref()
            .is_none_or(AppExit::is_success)
        {
            recorder.exit_requested = Some(exit);
        }
    }
    if recorder.exit_requested.is_some()
        && (recorder.manual_exit
            || !recorder.preserve_on_exit
            || recorder
                .exit_requested
                .as_ref()
                .is_some_and(AppExit::is_error))
    {
        let span = gotel::process::Span::start("client.exit");
        let recordings = recorder.active.len() + recorder.draining.len();
        span.attribute("recording.active", recordings as i64);
        for clip in &mut recorder.active {
            clip.cancel(&mut commands);
        }
        for clip in &mut recorder.draining {
            clip.cancel(&mut commands);
        }
        recorder.active.clear();
        recorder.draining.clear();
        recorder.scheduled.clear();
        let exit = recorder.exit_requested.take().unwrap();
        stop_connections(&mut commands, online.as_deref_mut(), voice.as_deref_mut());
        span.finish(
            if exit.is_error() {
                "failed"
            } else if recordings == 0 {
                "complete"
            } else {
                "cancelled"
            },
            None,
        );
        if let Some(shutdown) = &shutdown {
            shutdown.begin();
        }
        exits.write(exit);
        return;
    }
    let in_online_match = online.as_ref().is_some_and(|online| online.round.is_some());
    if in_online_match && (!recorder.scheduled.is_empty() || !recorder.active.is_empty()) {
        recorder.scheduled.clear();
        recorder.failure = Some("recording requires a local match".into());
    }
    let scripted = script.is_some_and(|script| script.active)
        || batch.is_some_and(|batch| batch.pending())
        || history.is_some_and(|history| history.playing_tape());
    let preview_active = preview.is_some_and(|preview| preview.active_on(*screen.get()));
    let ended = recorder.match_started
        && ((!screen.get().match_is_live() && !preview_active)
            || (recorder.scripted_match && !scripted));

    recorder.update_workers(&mut commands);
    if ended && !recorder.scheduled.is_empty() {
        recorder.scheduled.clear();
        recorder.failure =
            Some("the match or script ended before the scheduled recording start".into());
    }
    if let Some(error) = recorder.failure.take() {
        error!(name: "recording.capture_failed", "recording.capture_failed");
        error!("Recording failed: {error}");
        recorder.exit_requested = Some(AppExit::error());
    }
    if recorder
        .exit_requested
        .as_ref()
        .is_some_and(AppExit::is_error)
    {
        for clip in &mut recorder.active {
            clip.cancel(&mut commands);
        }
        for clip in &mut recorder.draining {
            clip.cancel(&mut commands);
        }
        recorder.active.clear();
        recorder.draining.clear();
        stop_connections(&mut commands, online.as_deref_mut(), voice.as_deref_mut());
        if let Some(shutdown) = &shutdown {
            shutdown.begin();
        }
        exits.write(recorder.exit_requested.take().unwrap());
        return;
    }
    if ended || recorder.exit_requested.is_some() {
        recorder.stop_all();
        recorder.match_started = screen.get().match_is_live();
        recorder.scripted_match = false;
    }
    if recorder.preserve_on_exit
        && recorder.exit_requested.is_some()
        && !recorder.draining.is_empty()
        && recorder.draining.iter().all(|clip| clip.pending.is_empty())
    {
        for mut window in &mut windows {
            if window.visible {
                window.visible = false;
                info!(name: "recording.background_drain", "Recording continues after the window closes");
            }
        }
    }
    if recorder.draining.is_empty()
        && let Some(exit) = recorder.exit_requested.take()
    {
        stop_connections(&mut commands, online.as_deref_mut(), voice.as_deref_mut());
        if let Some(shutdown) = &shutdown {
            shutdown.begin();
        }
        exits.write(exit);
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
        Recordings::from_args(&args).map(|mut recordings| recordings.0.pop_front())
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
    fn repeated_record_flags_schedule_in_tick_order() {
        let args = crate::screenshots::cli()
            .try_get_matches_from([
                "crosswinds",
                "--record",
                "second.mp4",
                "3",
                "5",
                "--record",
                "first.gif",
                "0",
                "3",
            ])
            .unwrap();
        let plans = Recordings::from_args(&args).unwrap().0;
        assert_eq!(plans.len(), 2);
        assert_eq!(plans[0].spec.path, PathBuf::from("first.gif"));
        assert_eq!(plans[1].spec.path, PathBuf::from("second.mp4"));
        assert_eq!(plans[0].stop, Some(plans[1].start));
        let overlap = crate::screenshots::cli()
            .try_get_matches_from([
                "crosswinds",
                "--record",
                "a.gif",
                "0",
                "4",
                "--record",
                "b.mp4",
                "3",
                "5",
            ])
            .unwrap();
        assert_eq!(Recordings::from_args(&overlap).unwrap().0.len(), 2);
        let mixed = crate::screenshots::cli()
            .try_get_matches_from([
                "crosswinds",
                "--gif",
                "a.gif",
                "0",
                "1",
                "--mp4",
                "b.mp4",
                "1",
                "2",
            ])
            .unwrap();
        assert_eq!(Recordings::from_args(&mixed).unwrap().0.len(), 2);
        let wrong = crate::screenshots::cli()
            .try_get_matches_from(["crosswinds", "--gif", "wrong.mp4"])
            .unwrap();
        assert!(Recordings::from_args(&wrong).is_err());
        let too_many = crate::screenshots::cli()
            .try_get_matches_from([
                "crosswinds",
                "--gif",
                "a.gif",
                "--gif",
                "b.gif",
                "--gif",
                "c.gif",
                "--gif",
                "d.gif",
                "--gif",
                "e.gif",
            ])
            .unwrap();
        assert!(Recordings::from_args(&too_many).is_err());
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
        assert!(parse("new game: bot-match|gif start: a.gif|sleep: 1|gif stop|mp4 start: b.mp4|sleep: 1|mp4 stop").is_ok());
        assert!(parse("new game: bot-match|gif start: wrong.mp4").is_err());
    }

    #[test]
    fn overlapping_schedules_and_script_stop_are_independent() {
        let directory = tempfile::tempdir().unwrap();
        let spec = |name| RecordingSpec::new(directory.path().join(name), None).unwrap();
        let mut recorder = Recorder {
            scheduled: VecDeque::from([
                Scheduled {
                    spec: spec("first.gif"),
                    start: 0,
                    stop: Some(2),
                },
                Scheduled {
                    spec: spec("second.mp4"),
                    start: 0,
                    stop: Some(4),
                },
            ]),
            ..default()
        };
        assert!(recorder.after_tick(true, true));
        assert_eq!(recorder.active.len(), 2);
        recorder
            .start_script(spec("script.gif"), directory.path())
            .unwrap();
        assert_eq!(recorder.active.len(), 3);
        recorder.stop_script();
        assert_eq!(recorder.active.len(), 2);
        recorder.after_tick(false, true);
        recorder.after_tick(false, true);
        assert_eq!(recorder.active.len(), 1);
        assert_eq!(
            recorder.active[0].spec.path,
            directory.path().join("second.mp4")
        );
        recorder.after_tick(false, true);
        recorder.after_tick(false, true);
        assert!(recorder.active.is_empty());
        assert_eq!(recorder.draining.len(), 3);
    }

    #[test]
    fn simultaneous_clips_share_one_window_readback() {
        let directory = tempfile::tempdir().unwrap();
        let mut recorder = Recorder::default();
        for name in ["a.gif", "b.mp4"] {
            recorder
                .start(
                    RecordingSpec::new(directory.path().join(name), None).unwrap(),
                    Some(60),
                )
                .unwrap();
        }
        let mut app = App::new();
        app.insert_resource(recorder).add_systems(
            Update,
            |mut commands: Commands, mut recorder: ResMut<Recorder>| {
                assert!(recorder.submit(&mut commands, Some(&Window::default())));
            },
        );
        app.update();
        let recorder = app.world().resource::<Recorder>();
        let first = recorder.active[0].pending.keys().next().unwrap();
        let second = recorder.active[1].pending.keys().next().unwrap();
        assert_eq!(
            first, second,
            "both encoders must receive the same rendered frame"
        );
        let mut screenshots = app.world_mut().query::<&Screenshot>();
        assert_eq!(screenshots.iter(app.world()).count(), 1);
    }

    #[test]
    fn closing_the_primary_window_requests_manual_exit() {
        use bevy::window::{PrimaryWindow, WindowCloseRequested};
        let mut app = App::new();
        app.insert_resource(Recorder::default())
            .add_message::<WindowCloseRequested>()
            .add_systems(PreUpdate, cancel_on_window_close);
        let primary = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        let other = app.world_mut().spawn(Window::default()).id();
        app.world_mut()
            .resource_mut::<Messages<WindowCloseRequested>>()
            .write(WindowCloseRequested { window: other });
        app.update();
        assert!(!app.world().resource::<Recorder>().manual_exit);
        app.world_mut()
            .resource_mut::<Messages<WindowCloseRequested>>()
            .write(WindowCloseRequested { window: primary });
        app.update();
        assert!(app.world().resource::<Recorder>().manual_exit);
        assert!(app.should_exit().is_some_and(|exit| exit.is_success()));
    }

    #[test]
    fn manual_exit_cancels_an_encoding_worker_without_waiting() {
        let directory = tempfile::tempdir().unwrap();
        let mut recorder = Recorder::default();
        recorder
            .start(
                RecordingSpec::new(directory.path().join("slow.gif"), None).unwrap(),
                None,
            )
            .unwrap();
        let (sender, _input) = mpsc::channel();
        let (release, gate) = mpsc::channel::<()>();
        let cancelled = Arc::new(AtomicBool::new(false));
        recorder.active[0].worker = Some(Worker {
            sender: Some(sender),
            cancelled: cancelled.clone(),
            temporary: Arc::new(Mutex::new(None)),
            thread: thread::spawn(move || {
                let _ = gate.recv_timeout(Duration::from_secs(3));
                Ok(())
            }),
        });
        recorder.preserve_scripted_exit();
        recorder.manual_exit = true;
        let mut app = App::new();
        app.insert_resource(recorder)
            .insert_resource(State::new(Screen::Title))
            .add_systems(Last, finish);
        app.world_mut()
            .resource_mut::<Messages<AppExit>>()
            .write(AppExit::Success);
        app.update();
        assert!(app.should_exit().is_some_and(|exit| exit.is_success()));
        assert!(cancelled.load(Ordering::Relaxed));
        assert!(app.world().resource::<Recorder>().active.is_empty());
        release.send(()).unwrap();
    }

    #[test]
    fn encoding_drains_without_blocking_stop_or_the_app_loop() {
        let directory = tempfile::tempdir().unwrap();
        let mut recorder = Recorder::default();
        let spec = RecordingSpec::new(directory.path().join("slow.gif"), None).unwrap();
        recorder.start(spec, None).unwrap();
        let clip = recorder.active.first_mut().unwrap();
        assert!(
            clip.worker.is_none(),
            "worker should start on the first frame"
        );
        let (sender, input) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        clip.worker = Some(Worker {
            sender: Some(sender),
            cancelled: Arc::new(AtomicBool::new(false)),
            temporary: Arc::new(Mutex::new(None)),
            thread: thread::spawn(move || {
                gate.recv_timeout(Duration::from_secs(3))
                    .map_err(|error| error.to_string())?;
                assert!(matches!(input.recv().unwrap(), encode::Input::Finish));
                Ok(())
            }),
        });
        recorder.stop_all();
        recorder.preserve_scripted_exit();
        assert!(recorder.active.is_empty());
        assert_eq!(recorder.draining.len(), 1);

        let mut app = App::new();
        app.insert_resource(recorder)
            .insert_resource(State::new(Screen::Title))
            .add_systems(Last, finish);
        let window = app
            .world_mut()
            .spawn((Window::default(), bevy::window::PrimaryWindow))
            .id();
        app.world_mut()
            .resource_mut::<Messages<AppExit>>()
            .write(AppExit::Success);
        app.update();
        assert!(
            app.should_exit().is_none(),
            "keep pumping frames while the worker drains"
        );
        assert!(
            !app.world().get::<Window>(window).unwrap().visible,
            "hide the window while encoding finishes"
        );
        release.send(()).unwrap();

        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            app.update();
            if let Some(exit) = app.should_exit() {
                assert!(exit.is_success());
                break;
            }
            assert!(
                Instant::now() < deadline,
                "finished worker should release the pending exit"
            );
            thread::yield_now();
        }
    }
}
