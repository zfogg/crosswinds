use std::{
    borrow::Cow,
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::Instant,
};

use bevy::{
    camera::NormalizedRenderTarget,
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
        camera::ExtractedCamera,
        render_resource::PipelineCache,
        view::{
            ViewTarget,
            screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
        },
    },
};
use clap::{Arg, ArgAction, Command, error::ErrorKind};

use crate::{Game, menu::Screen};

#[cfg(windows)]
mod windows_print_screen;

pub(crate) struct Screenshots {
    plan: CapturePlan,
    cli_requested: bool,
}

impl Screenshots {
    pub(crate) fn from_args(args: clap::ArgMatches, scripted: bool) -> Result<Self, clap::Error> {
        let (delays, directory) = capture_options(args)?;
        let cli_requested = directory.is_some() || !delays.is_empty();
        let requested = cli_requested || scripted;
        let directory = screenshot_directory(directory.as_deref())?;
        if requested {
            fs::create_dir_all(&directory).map_err(|error| {
                clap::Error::raw(
                    ErrorKind::Io,
                    format!(
                        "cannot create screenshot directory {}: {error}",
                        directory.display()
                    ),
                )
            })?;
        }
        Ok(Self {
            plan: CapturePlan {
                pending: delays.into(),
                directory,
                hotkey_requests: 0,
                script_requests: 0,
                script_submitted: 0,
                script_completed: 0,
                script_deadline: None,
            },
            cli_requested,
        })
    }

    pub(crate) fn is_requested(&self) -> bool {
        self.cli_requested
    }
}

pub(crate) fn cli() -> Command {
    let command = Command::new("crosswinds-client")
        .about("Play Crosswinds")
        .args([crate::recording::arg("record"), crate::recording::arg("gif"), crate::recording::arg("mp4")])
        .arg(
            Arg::new("invite")
                .long("invite")
                .value_name("FILE")
                .conflicts_with_all(["script-builtin", "headless"])
                .help("Join an online Campaign room using its seat invitation file.")
                .value_parser(clap::value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("screenshot")
                .long("screenshot")
                .value_name("SECONDS")
                .help("Save a PNG this many wall-clock seconds after the first rendered match tick. Omit SECONDS for 0. May be repeated with unique delays.")
                .num_args(0..=1)
                .default_missing_value("0")
                .allow_negative_numbers(true)
                .value_parser(clap::value_parser!(f64))
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("screenshot-dir")
                .long("screenshot-dir")
                .value_name("DIRECTORY")
                .help("Save screenshots here. Defaults to the system Pictures folder under crosswinds.")
                .value_parser(clap::value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("script")
                .long("script")
                .value_name("COMMANDS")
                .conflicts_with_all(["script-file", "script-builtin"])
                .help("Run game input commands separated by |."),
        )
        .arg(
            Arg::new("script-file")
                .long("script-file")
                .value_name("FILE")
                .value_parser(clap::value_parser!(PathBuf))
                .help("Run game input commands from a UTF-8 file. Conflicts with --script."),
        )
        .arg(Arg::new("script-builtin").long("script-builtin").value_name("NAME")
            .conflicts_with("script-file").help("Run a bundled script by name, without a suffix."))
        .arg(Arg::new("script-list-builtins").long("script-list-builtins")
            .action(ArgAction::SetTrue)
            .conflicts_with_all(["script", "script-file", "script-builtin", "headless", "invite", "screenshot", "screenshot-dir"])
            .help("List bundled script names and exit."))
        .arg(Arg::new("headless").long("headless").action(ArgAction::SetTrue)
            .conflicts_with_all(["screenshot", "screenshot-dir"])
            .help("Run a script without a window or renderer."))
        .arg(
            Arg::new("random-seed")
                .long("random-seed")
                .env(crosswinds_sim::RANDOM_SEED_ENV)
                .value_name("SEED")
                .value_parser(parse_random_seed)
                .help("Seed simulation randomness from a UTF-8 string (up to 128 glyphs). Defaults to current nanosecond time."),
        )
        .arg(
            Arg::new("monitor")
                .long("monitor")
                .value_name("INDEX_OR_NAME")
                .help("Open on the matching monitor by 0-based index or case-insensitive name/substring."),
        )
        .arg(
            Arg::new("list-monitors")
                .long("list-monitors")
                .action(ArgAction::SetTrue)
                .help("List available monitors and exit."),
        )
        .arg(
            Arg::new("speakers")
                .long("speakers")
                .value_name("INDEX_OR_NAME")
                .help("Play audio on the matching speaker output by 0-based index or case-insensitive name/substring."),
        )
        .arg(
            Arg::new("list-speakers")
                .long("list-speakers")
                .action(ArgAction::SetTrue)
                .help("List available speaker output devices and exit."),
        )
        .arg(
            Arg::new("microphone")
                .long("microphone")
                .value_name("INDEX_OR_NAME")
                .help("Capture voice chat from the matching microphone by 0-based index or case-insensitive name/substring."),
        )
        .arg(
            Arg::new("list-microphones")
                .long("list-microphones")
                .action(ArgAction::SetTrue)
                .help("List available microphone input devices and exit."),
        );
    if cfg!(debug_assertions) {
        command
            .arg(
                Arg::new("batch-arena")
                    .long("batch-arena")
                    .action(ArgAction::SetTrue)
                    .conflicts_with_all(["headless", "invite", "script-list-builtins"])
                    .help("Run scripted local player batches on the Arena map."),
            )
            .arg(
                Arg::new("batch-hero")
                    .long("batch-hero")
                    .value_name("HERO")
                    .value_parser(["brann", "sable", "ione", "pip", "kestral"])
                    .conflicts_with_all(["headless", "invite", "script-list-builtins"])
                    .help("Choose the local hero for a debug scripted player batch."),
            )
            .arg(
                Arg::new("director-script")
                    .long("director-script")
                    .value_name("COMMANDS")
                    .conflicts_with_all([
                        "script-builtin",
                        "script-list-builtins",
                        "headless",
                        "invite",
                    ])
                    .help("Run a local camera and capture script alongside scripted players."),
            )
            .arg(
                Arg::new("script-for-player")
                    .long("script-for-player")
                    .value_names(["SIDE", "ROLE", "SCRIPT"])
                    .num_args(3)
                    .action(ArgAction::Append)
                    .conflicts_with_all(["script-list-builtins", "script-builtin"])
                    .help(
                        "Run an inline script for a teammate or opponent. SIDE is friend or foe.",
                    ),
            )
            .arg(
                Arg::new("script-file-for-player")
                    .long("script-file-for-player")
                    .value_names(["SIDE", "ROLE", "FILE"])
                    .num_args(3)
                    .action(ArgAction::Append)
                    .conflicts_with_all(["script-list-builtins", "script-builtin"])
                    .help("Run a script file for a teammate or opponent. SIDE is friend or foe."),
            )
            .arg(
                Arg::new("spectate")
                    .long("spectate")
                    .action(ArgAction::SetTrue)
                    .help("Launch directly into spectator mode for a local match preview."),
            )
            .arg(
                Arg::new("spectate-delay")
                    .long("spectate-delay")
                    .value_name("SECONDS")
                    .value_parser(clap::value_parser!(u32))
                    .default_value("0")
                    .help("Simulated spectator delay in seconds (e.g. 120 for DELAY 2:00)."),
            )
            .arg(
                Arg::new("demo-friends")
                    .long("demo-friends")
                    .action(ArgAction::SetTrue)
                    .help("Populate sample in-match and online friends on the home screen for UI review."),
            )
    } else {
        command
    }
}

fn parse_random_seed(value: &str) -> Result<crosswinds_sim::RandomSeed, String> {
    crosswinds_sim::RandomSeed::parse(value).map_err(|error| error.to_string())
}

fn capture_options(matches: clap::ArgMatches) -> Result<(Vec<f64>, Option<PathBuf>), clap::Error> {
    let mut delays = Vec::new();
    for &delay in matches.get_many::<f64>("screenshot").into_iter().flatten() {
        if !delay.is_finite() || delay < 0.0 {
            return Err(cli().error(
                ErrorKind::InvalidValue,
                "--screenshot needs finite, non-negative seconds",
            ));
        }
        // Bare flags, 0 and -0 all specify the same delay.
        delays.push(if delay == 0.0 { 0.0 } else { delay });
    }
    delays.sort_unstable_by(f64::total_cmp);
    if let Some(pair) = delays.windows(2).find(|pair| pair[0] == pair[1]) {
        return Err(cli().error(
            ErrorKind::InvalidValue,
            format!("duplicate --screenshot delay: {} seconds", pair[0]),
        ));
    }
    Ok((
        delays,
        matches.get_one::<PathBuf>("screenshot-dir").cloned(),
    ))
}

fn screenshot_directory(directory: Option<&Path>) -> Result<PathBuf, clap::Error> {
    let path = match directory {
        Some(path) if path.as_os_str().is_empty() => {
            return Err(cli().error(ErrorKind::InvalidValue, "--screenshot-dir cannot be empty"));
        }
        Some(path) => expand_home(path, dirs::home_dir().as_deref())?,
        None => dirs::picture_dir()
            .or_else(|| dirs::home_dir().map(|home| home.join("Pictures")))
            .unwrap_or_else(|| PathBuf::from("."))
            .join("crosswinds"),
    };
    std::path::absolute(path).map_err(|err| clap::Error::raw(ErrorKind::Io, err.to_string()))
}

fn expand_home(path: &Path, home: Option<&Path>) -> Result<PathBuf, clap::Error> {
    for token in [r"~~\~", "~", "$HOME"] {
        let suffix = if let Ok(suffix) = path.strip_prefix(token) {
            suffix
        } else if let Some(tail) = path.to_str().and_then(|value| value.strip_prefix(token))
            && tail.starts_with(['/', '\\'])
        {
            Path::new(tail.trim_start_matches(['/', '\\']))
        } else {
            continue;
        };
        let home = home.ok_or_else(|| {
            cli().error(
                ErrorKind::InvalidValue,
                "cannot expand --screenshot-dir without a home directory",
            )
        })?;
        return Ok(home.join(suffix));
    }
    Ok(path.to_path_buf())
}

#[derive(Resource, Clone)]
pub(crate) struct CapturePlan {
    pending: VecDeque<f64>,
    directory: PathBuf,
    hotkey_requests: usize,
    script_requests: usize,
    script_submitted: usize,
    script_completed: usize,
    script_deadline: Option<(Instant, Entity)>,
}

impl CapturePlan {
    pub(crate) fn directory(&self) -> &Path {
        &self.directory
    }

    fn path_for(&self, label: &str) -> PathBuf {
        self.directory.join(crate::capture_file::name(label, "png"))
    }

    pub(crate) fn request_from_script(&mut self) {
        self.script_requests += 1;
    }

    pub(crate) fn script_captures_pending(&self) -> bool {
        self.script_completed < self.script_requests
    }
}

#[derive(Resource, Clone, Default)]
struct FirstMatchFrame(Arc<OnceLock<Instant>>);

impl Plugin for Screenshots {
    fn build(&self, app: &mut App) {
        let start = FirstMatchFrame::default();
        #[cfg(windows)]
        windows_print_screen::install(app);
        app.insert_resource(self.plan.clone())
            .insert_resource(start.clone())
            .init_resource::<ScreenshotClipboard>()
            .add_systems(Update, (poll_print_screen, expire_toast))
            .add_systems(
                Last,
                (
                    request_screenshot.run_if(crate::recording::accepts_game_work),
                    crate::recording::finish.run_if(resource_exists::<crate::recording::Recorder>),
                )
                    .chain(),
            );
        if !self.plan.pending.is_empty() {
            app.sub_app_mut(RenderApp)
                .insert_resource(start)
                .add_systems(ExtractSchedule, extract_match_tick)
                .add_systems(Render, confirm_match_frame.after(RenderSystems::Render));
        }
    }
}

fn poll_print_screen(keys: Res<ButtonInput<KeyCode>>, mut plan: ResMut<CapturePlan>) {
    #[cfg(windows)]
    {
        plan.hotkey_requests += windows_print_screen::take_requests();
    }
    if keys.just_pressed(KeyCode::PrintScreen) {
        plan.hotkey_requests += 1;
    }
}

#[derive(Resource, Default)]
struct ScreenshotClipboard(Option<arboard::Clipboard>);

#[derive(Component)]
struct ScreenshotToast(Timer);

fn expire_toast(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut toasts: Query<(Entity, &mut ScreenshotToast)>,
) {
    for (entity, mut toast) in &mut toasts {
        if toast.0.tick(time.delta()).is_finished() {
            commands.entity(entity).despawn();
        }
    }
}

fn show_toast(
    commands: &mut Commands,
    previous: &Query<Entity, With<ScreenshotToast>>,
    message: String,
) {
    for entity in previous {
        commands.entity(entity).despawn();
    }
    commands.spawn((
        ScreenshotToast(Timer::from_seconds(4.0, TimerMode::Once)),
        GlobalZIndex(40),
        Pickable::IGNORE,
        BackgroundColor(Color::srgba(0.03, 0.08, 0.11, 0.94)),
        Text::new(message),
        TextFont {
            font_size: bevy::text::FontSize::Px(14.0),
            ..default()
        },
        TextColor(Color::srgb(0.88, 0.96, 0.97)),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(16.0),
            right: Val::Px(16.0),
            max_width: Val::Percent(82.0),
            padding: UiRect::axes(Val::Px(16.0), Val::Px(12.0)),
            ..default()
        },
    ));
}

fn capture_path(plan: &CapturePlan, label: &str) -> std::io::Result<PathBuf> {
    fs::create_dir_all(&plan.directory)?;
    std::path::absolute(plan.path_for(label))
}

fn save_and_copy(path: &Path, capture: &Image, clipboard: &mut ScreenshotClipboard) -> String {
    let directory = path.parent().unwrap_or(path).display();
    let save = gotel::process::Span::start("screenshot.save");
    let started = Instant::now();
    let result = (|| -> Result<_, Box<dyn std::error::Error>> {
        let pixels = capture.clone().try_into_dynamic()?.into_rgb8();
        pixels.save(path)?;
        info!("Screenshot saved to {}", path.display());
        Ok(pixels)
    })();
    if let Some(meter) = gotel::process::meter("crosswinds") {
        meter
            .f64_histogram("screenshot.save.duration")
            .with_unit("ms")
            .build()
            .record(
                started.elapsed().as_secs_f64() * 1000.0,
                &[gotel::opentelemetry::KeyValue::new(
                    "outcome",
                    if result.is_ok() { "saved" } else { "failed" },
                )],
            );
    }
    let pixels = match result {
        Ok(pixels) => {
            let _context = save.context().attach();
            info!(name: "screenshot.saved", "Screenshot saved");
            save.finish("saved", None);
            pixels
        }
        Err(error) => {
            let _context = save.context().attach();
            warn!(name: "screenshot.save_failed", "Screenshot could not be saved");
            save.finish("failed", None);
            warn!("Could not save screenshot at {}: {error}", path.display());
            return format!("Could not save screenshot\n{directory}");
        }
    };
    let copy = gotel::process::Span::start("screenshot.clipboard");
    let result = (|| {
        if clipboard.0.is_none() {
            clipboard.0 = Some(arboard::Clipboard::new()?);
        }
        let width = pixels.width() as usize;
        let height = pixels.height() as usize;
        let bytes = pixels
            .as_raw()
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2], 255])
            .collect::<Vec<_>>();
        clipboard.0.as_mut().unwrap().set_image(arboard::ImageData {
            width,
            height,
            bytes: Cow::Owned(bytes),
        })
    })();
    match result {
        Ok(()) => {
            copy.finish("copied", None);
            format!("Screenshot saved and copied\n{directory}")
        }
        Err(error) => {
            let _context = copy.context().attach();
            warn!(name: "screenshot.clipboard_failed", "Screenshot could not be copied to the clipboard");
            copy.finish("failed", None);
            warn!("Could not copy screenshot to the clipboard: {error}");
            format!("Screenshot saved Â· Clipboard unavailable\n{directory}")
        }
    }
}

#[derive(Resource)]
struct RenderedMatchTick(bool);

fn extract_match_tick(
    mut commands: Commands,
    screen: Extract<Res<State<Screen>>>,
    game: Extract<Res<Game>>,
    start: Res<FirstMatchFrame>,
) {
    if start.0.get().is_none() {
        commands.insert_resource(RenderedMatchTick(
            screen.get().match_is_live() && game.0.time > 0.0,
        ));
    }
}

fn confirm_match_frame(
    tick: Res<RenderedMatchTick>,
    start: Res<FirstMatchFrame>,
    pipelines: Res<PipelineCache>,
    views: Query<(&ExtractedCamera, &ViewTarget)>,
) {
    if start.0.get().is_none()
        && tick.0
        && pipelines.waiting_pipelines().next().is_none()
        && views.iter().any(|(camera, view)| {
            matches!(camera.target, Some(NormalizedRenderTarget::Window(_))) && view.needs_present()
        })
    {
        let _ = start.0.set(Instant::now());
    }
}

fn request_screenshot(
    mut commands: Commands,
    start: Res<FirstMatchFrame>,
    mut plan: ResMut<CapturePlan>,
    mut recorder: Option<ResMut<crate::recording::Recorder>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    toasts: Query<Entity, With<ScreenshotToast>>,
) {
    if let Some((deadline, entity)) = plan.script_deadline
        && Instant::now() >= deadline
    {
        warn!(name: "screenshot.timeout", "Timed out waiting for a scripted screenshot");
        commands.entity(entity).try_despawn();
        plan.script_completed = plan.script_submitted;
        plan.script_deadline = None;
        show_toast(&mut commands, &toasts, "Screenshot timed out".into());
    }
    if recorder
        .as_mut()
        .is_some_and(|recorder| recorder.submit(&mut commands, window.single().ok()))
    {
        return;
    }
    if plan.hotkey_requests > 0 {
        plan.hotkey_requests -= 1;
        match capture_path(&plan, "printscreen") {
            Ok(path) => {
                commands.spawn(Screenshot::primary_window()).observe(
                    move |image: On<ScreenshotCaptured>,
                          mut commands: Commands,
                          mut clipboard: ResMut<ScreenshotClipboard>,
                          toasts: Query<Entity, With<ScreenshotToast>>| {
                        let message = save_and_copy(&path, &image.image, &mut clipboard);
                        show_toast(&mut commands, &toasts, message);
                    },
                );
            }
            Err(error) => {
                warn!(name: "screenshot.prepare_failed", { source = "hotkey" }, "Screenshot destination could not be prepared");
                warn!("Could not create screenshot directory: {error}");
                show_toast(
                    &mut commands,
                    &toasts,
                    format!("Could not save screenshot\n{}", plan.directory.display()),
                );
            }
        }
        return;
    }
    if plan.script_submitted < plan.script_requests && plan.script_deadline.is_none() {
        plan.script_submitted += 1;
        let path = match capture_path(&plan, &format!("script-{:03}", plan.script_submitted)) {
            Ok(path) => path,
            Err(error) => {
                warn!(name: "screenshot.prepare_failed", { source = "script" }, "Screenshot destination could not be prepared");
                error!("Could not prepare scripted screenshot: {error}");
                plan.script_completed += 1;
                return;
            }
        };
        let mut save = save_to_disk(path);
        let submitted = plan.script_submitted;
        let entity = commands
            .spawn(Screenshot::primary_window())
            .observe(
                move |image: On<ScreenshotCaptured>, mut plan: ResMut<CapturePlan>| {
                    if plan.script_submitted == submitted && plan.script_completed < submitted {
                        save(image);
                        plan.script_completed = submitted;
                        plan.script_deadline = None;
                    }
                },
            )
            .id();
        plan.script_deadline = Some((Instant::now() + std::time::Duration::from_secs(5), entity));
        return;
    }
    let Some(start) = start.0.get() else { return };
    let elapsed = start.elapsed().as_secs_f64();
    // Bevy accepts one screenshot per render target per frame.
    if let Some(delay) = plan.pending.pop_front_if(|delay| elapsed >= *delay) {
        match capture_path(&plan, &format!("{delay:?}s")) {
            Ok(path) => {
                commands
                    .spawn(Screenshot::primary_window())
                    .observe(save_to_disk(path));
            }
            Err(error) => {
                warn!(name: "screenshot.prepare_failed", { source = "scheduled" }, "Screenshot destination could not be prepared");
                error!("Could not prepare scheduled screenshot: {error}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<(Vec<f64>, Option<PathBuf>), clap::Error> {
        capture_options(cli().try_get_matches_from(
            std::iter::once("crosswinds-client").chain(args.iter().copied()),
        )?)
    }

    #[test]
    fn dropped_script_capture_releases_the_tick_gate() {
        let mut app = App::new();
        let entity = app.world_mut().spawn_empty().id();
        app.insert_resource(CapturePlan {
            pending: VecDeque::new(),
            directory: PathBuf::new(),
            hotkey_requests: 0,
            script_requests: 1,
            script_submitted: 1,
            script_completed: 0,
            script_deadline: Some((Instant::now(), entity)),
        })
        .init_resource::<FirstMatchFrame>()
        .add_systems(Last, request_screenshot);
        app.update();
        assert!(
            !app.world()
                .resource::<CapturePlan>()
                .script_captures_pending()
        );
        assert!(app.world().get_entity(entity).is_err());
    }

    #[test]
    fn screenshot_delays_are_optional_and_sorted() {
        assert!(parse(&[]).unwrap().0.is_empty());
        assert_eq!(parse(&["--screenshot", "0"]).unwrap().0, [0.0]);
        let (delays, dir) = parse(&[
            "--screenshot",
            "1.25",
            "--screenshot",
            "--screenshot-dir",
            "../captures",
            "--screenshot=0.5",
        ])
        .unwrap();
        assert_eq!(delays, [0.0, 0.5, 1.25]);
        assert_eq!(dir, Some(PathBuf::from("../captures")));
    }

    #[test]
    fn screenshot_delays_reject_duplicates_and_invalid_numbers() {
        for args in [
            &["--screenshot", "--screenshot"][..],
            &["--screenshot", "--screenshot=0"][..],
            &["--screenshot=0", "--screenshot", "-0"][..],
            &["--screenshot=1.5", "--screenshot", "1.50"][..],
            &["--screenshot=-1"][..],
            &["--screenshot=NaN"][..],
            &["--screenshot=inf"][..],
        ] {
            assert!(parse(args).is_err(), "accepted {args:?}");
        }
    }

    #[test]
    fn screenshot_directory_expands_home_and_accepts_relative_paths() {
        let home = Path::new("test-home");
        for path in [
            "~/src/crosswinds",
            r"~\src/crosswinds",
            r"~~\~/src/crosswinds",
            "$HOME/src/crosswinds",
            r"$HOME\src/crosswinds",
        ] {
            assert_eq!(
                expand_home(Path::new(path), Some(home)).unwrap(),
                home.join("src/crosswinds")
            );
        }
        for path in [".", "..", "../captures"] {
            assert_eq!(
                expand_home(Path::new(path), Some(home)).unwrap(),
                Path::new(path)
            );
            assert!(
                screenshot_directory(Some(Path::new(path)))
                    .unwrap()
                    .is_absolute()
            );
        }
        let default = screenshot_directory(None).unwrap();
        assert_eq!(default.file_name().unwrap(), "crosswinds");
        if let Some(pictures) = dirs::picture_dir() {
            assert_eq!(default, pictures.join("crosswinds"));
        }
    }
}

#[cfg(test)]
mod script_cli_tests {
    use super::*;

    #[test]
    fn builtin_list_is_standalone_and_builtin_runs_can_request_screenshots() {
        assert!(
            cli()
                .try_get_matches_from(["crosswinds", "--script-list-builtins"])
                .is_ok()
        );
        for flags in [
            vec!["--script", "new game: bot-match"],
            vec!["--script-file", "walk.crosswinds-script"],
            vec!["--script-builtin", "scout-high-road"],
            vec!["--headless"],
            vec!["--screenshot"],
        ] {
            assert!(
                cli()
                    .try_get_matches_from(
                        ["crosswinds", "--script-list-builtins"]
                            .into_iter()
                            .chain(flags)
                    )
                    .is_err()
            );
        }
        assert!(
            cli()
                .try_get_matches_from([
                    "crosswinds",
                    "--script-builtin",
                    "scout-high-road",
                    "--screenshot-dir",
                    "."
                ])
                .is_ok()
        );
    }

    #[test]
    fn builtin_source_conflicts_with_inline_and_file_sources() {
        for flags in [
            ["--script", "Enter"],
            ["--script-file", "walk.crosswinds-script"],
        ] {
            assert!(
                cli()
                    .try_get_matches_from(
                        ["crosswinds", "--script-builtin", "scout-high-road"]
                            .into_iter()
                            .chain(flags)
                    )
                    .is_err()
            );
        }
    }

    #[test]
    fn random_seed_flag_validates_utf8_glyph_limit_and_resolves_config() {
        let valid = "🎲".repeat(crosswinds_sim::MAX_RANDOM_SEED_GLYPHS);
        let matches = cli()
            .try_get_matches_from(["crosswinds", "--random-seed", &valid])
            .unwrap();
        let config = crate::RandomSeedConfig::from_args(&matches);
        assert_eq!(
            config.configured(),
            Some(crosswinds_sim::RandomSeed::parse(&valid).unwrap())
        );

        let too_long = "🎲".repeat(crosswinds_sim::MAX_RANDOM_SEED_GLYPHS + 1);
        assert!(
            cli()
                .try_get_matches_from(["crosswinds", "--random-seed", &too_long])
                .is_err()
        );
    }

    #[test]
    fn device_selection_and_list_flags_parse_cleanly() {
        let matches = cli()
            .try_get_matches_from([
                "crosswinds",
                "--monitor",
                "LG ULTRAGEAR",
                "--speakers",
                "1",
                "--microphone",
                "Blue Yeti",
            ])
            .unwrap();
        assert_eq!(
            matches.get_one::<String>("monitor").map(String::as_str),
            Some("LG ULTRAGEAR")
        );
        assert_eq!(
            matches.get_one::<String>("speakers").map(String::as_str),
            Some("1")
        );
        assert_eq!(
            matches.get_one::<String>("microphone").map(String::as_str),
            Some("Blue Yeti")
        );

        for list_flag in ["--list-monitors", "--list-speakers", "--list-microphones"] {
            let parsed = cli()
                .try_get_matches_from(["crosswinds", list_flag])
                .unwrap();
            assert!(parsed.get_flag(list_flag.trim_start_matches("--")));
        }
    }
}
