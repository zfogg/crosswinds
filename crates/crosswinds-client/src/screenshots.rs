use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::{Instant, SystemTime, UNIX_EPOCH},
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

pub(crate) struct Screenshots(Option<CapturePlan>);

impl Screenshots {
    pub(crate) fn from_args(args: clap::ArgMatches, scripted: bool) -> Result<Self, clap::Error> {
        let (delays, directory) = capture_options(args)?;
        if delays.is_empty() && !scripted {
            return Ok(Self(None));
        }
        let directory = screenshot_directory(directory.as_deref())?;
        fs::create_dir_all(&directory).map_err(|err| {
            clap::Error::raw(
                ErrorKind::Io,
                format!(
                    "cannot create screenshot directory {}: {err}",
                    directory.display()
                ),
            )
        })?;
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let prefix = format!("crosswinds-{}-{}", timestamp.as_nanos(), std::process::id());
        let pending = delays
            .into_iter()
            .map(|delay| (delay, directory.join(format!("{prefix}-{delay:?}s.png"))))
            .collect();
        Ok(Self(Some(CapturePlan {
            pending,
            directory,
            prefix,
            script_requests: 0,
            script_submitted: 0,
            script_completed: 0,
        })))
    }
}

pub(crate) fn cli() -> Command {
    Command::new("crosswinds-client")
        .about("Play Crosswinds offline")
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
                .conflicts_with("script-file")
                .help("Run game input commands separated by |."),
        )
        .arg(
            Arg::new("script-file")
                .long("script-file")
                .value_name("FILE")
                .value_parser(clap::value_parser!(PathBuf))
                .help("Run game input commands from a UTF-8 file. Conflicts with --script."),
        )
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
    pending: VecDeque<(f64, PathBuf)>,
    directory: PathBuf,
    prefix: String,
    script_requests: usize,
    script_submitted: usize,
    script_completed: usize,
}

impl CapturePlan {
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
        let Some(plan) = &self.0 else { return };
        let start = FirstMatchFrame::default();
        app.insert_resource(plan.clone())
            .insert_resource(start.clone())
            .add_systems(Last, request_screenshot);
        app.sub_app_mut(RenderApp)
            .insert_resource(start)
            .add_systems(ExtractSchedule, extract_match_tick)
            .add_systems(Render, confirm_match_frame.after(RenderSystems::Render));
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
            *screen.get() == Screen::Playing && game.0.time > 0.0,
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
) {
    if plan.script_submitted < plan.script_requests {
        plan.script_submitted += 1;
        let path = plan.directory.join(format!(
            "{}-script-{:03}.png",
            plan.prefix, plan.script_submitted
        ));
        let mut save = save_to_disk(path);
        commands.spawn(Screenshot::primary_window()).observe(
            move |image: On<ScreenshotCaptured>, mut plan: ResMut<CapturePlan>| {
                save(image);
                plan.script_completed += 1;
            },
        );
        return;
    }
    let Some(start) = start.0.get() else { return };
    let elapsed = start.elapsed().as_secs_f64();
    // Bevy accepts one screenshot per render target per frame.
    if let Some((_, path)) = plan.pending.pop_front_if(|(delay, _)| elapsed >= *delay) {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path));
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
