use std::{
    collections::VecDeque,
    fs, io,
    path::{Path, PathBuf},
};

use bevy::{
    ecs::system::SystemParam,
    input::{
        ButtonState, InputSystems,
        keyboard::{Key, KeyboardInput, NativeKey},
        mouse::{MouseButtonInput, MouseMotion, MouseScrollUnit, MouseWheel},
        touch::TouchPhase,
    },
    prelude::*,
    reflect::{
        Typed,
        enums::{DynamicEnum, DynamicVariant},
    },
    window::{CursorMoved, PrimaryWindow, WindowEvent},
};
use clap::error::ErrorKind;
use crosswinds_sim::{MatchState, TeamRole};

use crate::{
    Game, PlayerInput, PreviousPositions,
    menu::{Screen, reset_arena_match, reset_bot_match},
    screenshots,
    shoulder::ShoulderLook,
};

use crosswinds_sim::script::{
    TickSleep, checks, inline_segments, parse_point, parse_sleep_seconds,
};
pub(crate) const FILE_EXTENSION: &str = "crosswinds-script";

pub(crate) mod batch;
#[path = "ui/script_console.rs"]
pub(crate) mod console;
#[cfg(debug_assertions)]
#[path = "ui/script_dashboard.rs"]
pub(crate) mod dashboard;
mod scenario;
mod seats;
mod session;
mod speed;
use scenario::{Goal, Objective, Target};
pub(crate) use seats::ScriptSeats;
use session::MatchMode;

#[derive(Clone, Debug, PartialEq)]
enum Instruction {
    Button(Button, Gesture),
    MouseMove(Vec2),
    MouseDelta(Vec2),
    Scroll(Vec2),
    Sleep(f64),
    Speed(speed::Speed),
    Screenshot,
    RecordStart(crate::recording::RecordingSpec),
    RecordStop,
    Assert(checks::Condition),
    Wait(checks::Condition, f32),
    Navigate { point: Vec2, wait: bool },
    JoinNavigation,
    Objective(Goal),
    SelectCamera(TeamRole),
    SelectPlayer(TeamRole),
    Level { up: bool },
    SkillLevel { slot: Option<usize>, up: bool },
    ResetCameraPlayer,
    ResetCameraView,
    NewGame(MatchMode),
    QuitGame,
    QuitCrosswinds,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button {
    Key(KeyCode),
    Mouse(MouseButton),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gesture {
    Tap,
    Down,
    Up,
}

#[derive(Clone, Default)]
struct Source {
    line: usize,
    text: String,
}

pub(crate) struct Script(
    Vec<Instruction>,
    Option<crate::action_recording::Tape>,
    Vec<Source>,
);

/// Marks a local observer script whose input drives the selected camera only.
#[derive(Resource)]
pub(crate) struct DirectorMode;

mod builtins;
mod headless;
pub(crate) use headless::{run as run_headless, run_batch as run_headless_batch};

pub(crate) fn print_builtins() {
    for (name, _) in builtins::ALL {
        println!("{name}");
    }
}

fn read_script_file(path: &Path) -> Result<(PathBuf, String), clap::Error> {
    let read_error = |path: &Path, error: io::Error| {
        screenshots::cli().error(
            ErrorKind::Io,
            format!("cannot read {}: {error}", path.display()),
        )
    };
    let suffix = format!(".{FILE_EXTENSION}");
    let encoded = path.as_os_str().as_encoded_bytes();
    let has_suffix = encoded
        .len()
        .checked_sub(suffix.len())
        .is_some_and(|start| encoded[start..].eq_ignore_ascii_case(suffix.as_bytes()));
    match fs::read_to_string(path) {
        Ok(source) => Ok((path.to_owned(), source)),
        Err(error) if error.kind() == io::ErrorKind::NotFound && !has_suffix => {
            let mut candidate = path.as_os_str().to_os_string();
            candidate.push(suffix);
            let candidate = PathBuf::from(candidate);
            let source =
                fs::read_to_string(&candidate).map_err(|error| read_error(&candidate, error))?;
            Ok((candidate, source))
        }
        Err(error) => Err(read_error(path, error)),
    }
}

pub(crate) fn primary_source(args: &clap::ArgMatches) -> Result<Option<String>, clap::Error> {
    let source = if let Some(path) = args.get_one::<PathBuf>("script-file") {
        Some(read_script_file(path)?.1)
    } else {
        args.get_one::<String>("script").cloned()
    };
    Ok(source)
}

impl Script {
    pub(crate) fn empty() -> Self {
        Self(Vec::new(), None, Vec::new())
    }

    pub(crate) fn is_automated(&self) -> bool {
        !self.0.is_empty() || self.1.is_some()
    }

    /// A local-only observer may control the camera and capture media while the
    /// authoritative batch drives the match. It cannot issue gameplay inputs.
    pub(crate) fn director(source: &str) -> Result<Self, String> {
        let script = Self::parse_at(source, true, Screen::Playing)?;
        let (mut control, mut shift) = (false, false);
        for command in &script.0 {
            if let Instruction::Button(Button::Key(key), gesture) = command {
                let held = match key {
                    KeyCode::ControlLeft => Some(&mut control),
                    KeyCode::ShiftLeft => Some(&mut shift),
                    _ => None,
                };
                if let Some(held) = held {
                    match gesture {
                        Gesture::Down => *held = true,
                        Gesture::Up => *held = false,
                        Gesture::Tap => return Err("director modifiers must use down or up".into()),
                    }
                }
            }
            if matches!(
                command,
                Instruction::MouseMove(_) | Instruction::MouseDelta(_)
            ) && !(control && shift)
            {
                return Err(
                    "director mouse movement requires Left Ctrl and Left Shift held for orbit"
                        .into(),
                );
            }
            let allowed = matches!(
                command,
                Instruction::Button(Button::Key(KeyCode::ControlLeft | KeyCode::ShiftLeft), _)
                    | Instruction::MouseMove(_)
                    | Instruction::MouseDelta(_)
                    | Instruction::Scroll(_)
                    | Instruction::Sleep(_)
                    | Instruction::Screenshot
                    | Instruction::RecordStart(_)
                    | Instruction::RecordStop
                    | Instruction::SelectCamera(_)
                    | Instruction::ResetCameraPlayer
                    | Instruction::ResetCameraView
            );
            if !allowed {
                return Err("director scripts only support camera and capture commands".into());
            }
        }
        Ok(script)
    }

    pub(crate) fn from_args(args: &clap::ArgMatches) -> Result<Self, clap::Error> {
        if let Some(path) = args.get_one::<PathBuf>("script-file") {
            let (path, body) = read_script_file(path)?;
            Self::parse(&body, false).map_err(|err| {
                screenshots::cli()
                    .error(ErrorKind::InvalidValue, format!("{}:{err}", path.display()))
            })
        } else if let Some(name) = args.get_one::<String>("script-builtin") {
            let source = builtins::ALL
                .iter()
                .find(|(candidate, _)| candidate == name)
                .map(|(_, source)| *source)
                .ok_or_else(|| {
                    screenshots::cli().error(
                        ErrorKind::InvalidValue,
                        format!("unknown built-in script {name:?}. Use --script-list-builtins."),
                    )
                })?;
            Self::parse(source, false).map_err(|error| {
                screenshots::cli().error(ErrorKind::InvalidValue, format!("{name}:{error}"))
            })
        } else if let Some(body) = args.get_one::<String>("script") {
            Self::parse(body, true).map_err(|err| {
                screenshots::cli().error(ErrorKind::InvalidValue, format!("--script:{err}"))
            })
        } else {
            Ok(Self::empty())
        }
    }

    fn parse(body: &str, inline: bool) -> Result<Self, String> {
        Self::parse_at(body, inline, Screen::Title)
    }

    pub(crate) fn parse_at(body: &str, inline: bool, initial: Screen) -> Result<Self, String> {
        Self::parse_source(body, inline, initial, true)
    }

    fn parse_source(
        body: &str,
        inline: bool,
        initial: Screen,
        require_new_game: bool,
    ) -> Result<Self, String> {
        let body = body.trim_start_matches('\u{feff}');
        let segments = if inline {
            inline_segments(body)
        } else {
            body.lines().collect()
        };
        let first = segments
            .iter()
            .copied()
            .map(str::trim)
            .find(|line| !line.is_empty() && !line.starts_with('#'));
        if first.is_some_and(|line| line.starts_with("record:")) {
            return crate::action_recording::Tape::parse(&segments.join("\n"))
                .map(|tape| Self(Vec::new(), Some(tape), Vec::new()));
        }
        let mut commands = Vec::new();
        let mut source = Vec::new();
        for (index, raw) in segments.into_iter().enumerate() {
            let line = raw.split_once('#').map_or(raw, |(code, _)| code).trim();
            if line.is_empty() {
                continue;
            }
            let number = index + 1;
            let instruction =
                parse_instruction(line).map_err(|error| format!("{number}: {error}"))?;
            commands.push((number, instruction));
            source.push(Source {
                line: number,
                text: line.into(),
            });
        }
        if commands.is_empty() {
            return Err("1: no script commands".into());
        }
        session::validate(&commands, initial, require_new_game)?;
        Ok(Self(
            commands.into_iter().map(|(_, command)| command).collect(),
            None,
            source,
        ))
    }

    pub(crate) fn has_recording(&self) -> bool {
        self.0
            .iter()
            .any(|command| matches!(command, Instruction::RecordStart(_)))
    }

    pub(crate) fn has_screenshots(&self) -> bool {
        self.0.contains(&Instruction::Screenshot)
    }
}

fn parse_instruction(line: &str) -> Result<Instruction, String> {
    if console::is_directive(line) {
        return Err(
            "help, start, pause, resume, and takeover are scripting console commands".into(),
        );
    }
    let Some((command, value)) = line.split_once(':') else {
        if let Some((command, value)) = line.split_once(char::is_whitespace)
            && command.eq_ignore_ascii_case("sleep")
        {
            return parse_sleep(value);
        }
        if ["record stop", "gif stop", "mp4 stop"]
            .iter()
            .any(|command| line.eq_ignore_ascii_case(command))
        {
            return Ok(Instruction::RecordStop);
        }
        return if line.eq_ignore_ascii_case("screenshot")
            || line.eq_ignore_ascii_case("PrintScreen")
        {
            Ok(Instruction::Screenshot)
        } else {
            parse_button(line, key_code)
        };
    };
    match command.trim().to_ascii_lowercase().as_str() {
        "key" => parse_button(value, key_code),
        "key down" | "key up" => {
            let button = key_code(value.trim()).ok_or("expected one key name")?;
            let gesture = if command.trim().eq_ignore_ascii_case("key down") {
                Gesture::Down
            } else {
                Gesture::Up
            };
            Ok(Instruction::Button(button, gesture))
        }
        "mouse click" => parse_button(value, mouse_button),
        "mouse move" => parse_point(value, ["x", "y"]).map(Instruction::MouseMove),
        "mouse delta" => parse_point(value, ["x", "y"]).map(Instruction::MouseDelta),
        "scroll" => parse_point(value, ["x", "y"]).map(Instruction::Scroll),
        "record start" => {
            crate::recording::RecordingSpec::parse_script(value).map(Instruction::RecordStart)
        }
        kind @ ("gif start" | "mp4 start") => {
            crate::recording::RecordingSpec::parse_script_format(value, &kind[..3])
                .map(Instruction::RecordStart)
        }
        "new game" => MatchMode::parse(value).map(Instruction::NewGame),
        "quit" => match value.trim().to_ascii_lowercase().as_str() {
            "game" => Ok(Instruction::QuitGame),
            "crosswinds" => Ok(Instruction::QuitCrosswinds),
            _ => Err("quit expects game or crosswinds".into()),
        },
        "navigate" => parse_navigation(value),
        "camera select" => parse_role(value).map(Instruction::SelectCamera),
        "level" => match value.trim().to_ascii_lowercase().as_str() {
            "up" => Ok(Instruction::Level { up: true }),
            "down" => Ok(Instruction::Level { up: false }),
            _ => Err("expected level: up or level: down".into()),
        },
        "skill level" => parse_skill_level(value),
        "player select" => parse_role(value).map(Instruction::SelectPlayer),
        "camera reset" => match value.trim().to_ascii_lowercase().as_str() {
            "player" => Ok(Instruction::ResetCameraPlayer),
            "view" => Ok(Instruction::ResetCameraView),
            _ => Err("camera reset expects player or view".into()),
        },
        "engage" => {
            let target = match value.trim().to_ascii_lowercase().as_str() {
                "bot" => Target::Bot,
                "minion" => Target::Minion,
                "tower" => Target::Tower,
                _ => return Err("expected bot, minion, or tower".into()),
            };
            Ok(Instruction::Objective(Goal::Engage(target)))
        }
        "wait for" => match value.trim().to_ascii_lowercase().as_str() {
            "death" => Ok(Instruction::Objective(Goal::Death)),
            "respawn" => Ok(Instruction::Objective(Goal::Respawn)),
            _ => Err("expected death or respawn".into()),
        },
        "sleep" => parse_sleep(value),
        "speed" => speed::Speed::parse(value).map(Instruction::Speed),
        "assert" => checks::Condition::parse(value).map(Instruction::Assert),
        "wait" => checks::Condition::parse_wait(value)
            .map(|(condition, timeout)| Instruction::Wait(condition, timeout)),
        _ => Err(format!("unknown command {command:?}")),
    }
}

fn parse_skill_level(value: &str) -> Result<Instruction, String> {
    let tokens: Vec<String> = value
        .split_whitespace()
        .map(|part| part.to_ascii_lowercase())
        .collect();
    let parse_dir = |word: &str| match word {
        "up" => Some(true),
        "down" => Some(false),
        _ => None,
    };
    let parse_slot = |word: &str| {
        word.strip_prefix("slot=")
            .unwrap_or(word)
            .parse::<usize>()
            .ok()
            .filter(|slot| (1..=4).contains(slot))
            .map(|slot| slot - 1)
    };
    match tokens.as_slice() {
        [dir] => parse_dir(dir)
            .map(|up| Instruction::SkillLevel { slot: None, up })
            .ok_or_else(|| "expected skill level: [1-4] up or skill level: [1-4] down".into()),
        [first, second] => {
            if let (Some(slot), Some(up)) = (parse_slot(first), parse_dir(second)) {
                Ok(Instruction::SkillLevel {
                    slot: Some(slot),
                    up,
                })
            } else if let (Some(up), Some(slot)) = (parse_dir(first), parse_slot(second)) {
                Ok(Instruction::SkillLevel {
                    slot: Some(slot),
                    up,
                })
            } else {
                Err("expected skill level: [1-4] up or skill level: [1-4] down".into())
            }
        }
        _ => Err("expected skill level: [1-4] up or skill level: [1-4] down".into()),
    }
}

fn parse_role(value: &str) -> Result<TeamRole, String> {
    value
        .trim()
        .parse()
        .ok()
        .and_then(TeamRole::from_number)
        .ok_or_else(|| "expected a team role number from 1 to 5".into())
}

fn parse_sleep(value: &str) -> Result<Instruction, String> {
    parse_sleep_seconds(value).map(Instruction::Sleep)
}

fn parse_navigation(value: &str) -> Result<Instruction, String> {
    let value = value.trim();
    if value.eq_ignore_ascii_case("wait") {
        return Ok(Instruction::JoinNavigation);
    }
    let (coordinates, wait) = match value.rsplit_once(char::is_whitespace) {
        Some((coordinates, modifier)) if modifier.eq_ignore_ascii_case("async") => {
            (coordinates, false)
        }
        _ => (value, true),
    };
    parse_point(coordinates, ["x", "y"]).map(|point| Instruction::Navigate { point, wait })
}

fn parse_button(text: &str, resolve: fn(&str) -> Option<Button>) -> Result<Instruction, String> {
    let mut words = text.split_whitespace();
    let name = words.next().ok_or("expected a key or mouse button")?;
    let button = resolve(name).ok_or_else(|| format!("unknown button {name:?}"))?;
    let action = words.next().map(str::to_ascii_lowercase);
    let gesture = match (action.as_deref(), words.next()) {
        (None, None) => Gesture::Tap,
        (Some("down"), None) => Gesture::Down,
        (Some("up"), None) => Gesture::Up,
        _ => return Err("expected 'down', 'up', or a bare button".into()),
    };
    if button == Button::Key(KeyCode::PrintScreen) && gesture == Gesture::Tap {
        Ok(Instruction::Screenshot)
    } else {
        Ok(Instruction::Button(button, gesture))
    }
}

fn key_code(name: &str) -> Option<Button> {
    let name = match name.as_bytes() {
        [letter] if letter.is_ascii_alphabetic() => format!("Key{}", name.to_ascii_uppercase()),
        [digit] if digit.is_ascii_digit() => format!("Digit{name}"),
        _ if name.eq_ignore_ascii_case("Spacebar") => "Space".into(),
        _ if name.eq_ignore_ascii_case("Esc") => "Escape".into(),
        _ if name.eq_ignore_ascii_case("Return") => "Enter".into(),
        _ if name.eq_ignore_ascii_case("LeftAlt") => "AltLeft".into(),
        _ if name.eq_ignore_ascii_case("RightAlt") => "AltRight".into(),
        _ if name.eq_ignore_ascii_case("LeftShift") => "ShiftLeft".into(),
        _ if name.eq_ignore_ascii_case("RightShift") => "ShiftRight".into(),
        _ => name.into(),
    };
    let variants = KeyCode::type_info().as_enum().ok()?.variant_names();
    let variant = variants
        .iter()
        .find(|variant| variant.eq_ignore_ascii_case(&name))?;
    KeyCode::from_reflect(&DynamicEnum::new(*variant, DynamicVariant::Unit)).map(Button::Key)
}

fn mouse_button(name: &str) -> Option<Button> {
    match name.to_ascii_lowercase().as_str() {
        "left" => Some(Button::Mouse(MouseButton::Left)),
        "right" => Some(Button::Mouse(MouseButton::Right)),
        "middle" => Some(Button::Mouse(MouseButton::Middle)),
        "back" => Some(Button::Mouse(MouseButton::Back)),
        "forward" => Some(Button::Mouse(MouseButton::Forward)),
        _ => None,
    }
}

#[derive(Default, Resource)]
pub(crate) struct ScriptInput {
    commands: VecDeque<Instruction>,
    source: VecDeque<Source>,
    current: Source,
    name: Option<String>,
    elapsed: f64,
    command_started: f64,
    waiting: Option<WaitState>,
    checks: checks::CheckState,
    failure: Option<String>,
    run: Option<crate::play_telemetry::ScriptRun>,
    pub(crate) paused: bool,
    suspended_at: Option<f32>,
    restore_held: bool,
    step_tick: bool,
    step_dispatched: bool,
    pub(crate) stop_requested: bool,
    exit_on_failure: bool,
    held: Vec<Button>,
    release: Option<Button>,
    wake: f64,
    sleep_ticks: TickSleep,
    speed: speed::Speed,
    speed_override: bool,
    skip_tick: bool,
    pointer: Option<Vec2>,
    objective: Option<Objective>,
    navigation: Option<Objective>,
    wait_for_navigation: bool,
    waiting_for_screen: Option<Screen>,
    exit_capture_deadline: Option<f64>,
    pub(crate) active: bool,
}

struct WaitState {
    condition: checks::Condition,
    deadline: f32,
    locked: Option<checks::Identity>,
}

impl Plugin for Script {
    fn build(&self, app: &mut App) {
        let mut input = ScriptInput {
            exit_on_failure: true,
            ..ScriptInput::with_commands(self.0.clone(), self.2.clone())
        };
        if app.world().contains_resource::<DirectorMode>() && input.active {
            input.waiting_for_screen = Some(Screen::Playing);
        }
        app.insert_resource(input)
            .init_resource::<ScriptSeats>()
            .init_resource::<ScriptDevice>()
            .add_systems(
                First,
                (
                    speed::configure
                        .after(console::RouteInput)
                        .before(bevy::time::TimeSystems),
                    flush_picking_input
                        .after(console::RouteInput)
                        .before(bevy::picking::PickingSystems::Input),
                ),
            )
            .add_systems(
                RunFixedMainLoop,
                speed::supply_batch.in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop),
            )
            .add_systems(
                PreUpdate,
                (
                    reset_device_mode,
                    flush_fixed_input,
                    play_script::<false>.run_if(frame_commands),
                    play_script::<true>.run_if(console::frame_commands),
                )
                    .chain()
                    .in_set(console::FramePlayback)
                    .before(InputSystems),
            )
            .add_systems(
                FixedPreUpdate,
                (
                    begin_script_tick,
                    play_script::<false>.run_if(tick_commands),
                    play_script::<true>.run_if(console::tick_commands),
                    (crate::shoulder::update_look, crate::sample_input)
                        .chain()
                        .run_if(device_on_tick)
                        .run_if(can_tick)
                        .run_if(crate::view_transition::accepts_input),
                )
                    .chain()
                    .run_if(crate::loading::match_frame_ready),
            )
            .add_systems(
                FixedUpdate,
                scenario::drive_objective
                    .before(crate::tick)
                    .run_if(can_tick)
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(FixedPostUpdate, speed::finish_batch_at_results)
            .add_systems(
                FixedUpdate,
                (remember_checks::<false>, remember_checks::<true>)
                    .chain()
                    .after(crate::tick),
            );
        if let Some(tape) = self.1.clone() {
            app.init_resource::<crate::action_recording::History>();
            app.world_mut()
                .resource_mut::<crate::action_recording::History>()
                .stage(tape);
        }
    }
}

impl Script {
    pub(crate) fn launch(
        self,
        input: &mut ScriptInput,
        history: &mut crate::action_recording::History,
        initial: Screen,
    ) {
        history.replaying = false;
        *input = ScriptInput::with_commands(self.0, self.2);
        if input.active {
            input.waiting_for_screen = Some(initial);
        }
        if let Some(tape) = self.1 {
            history.stage(tape);
        }
    }
}

impl ScriptInput {
    pub(crate) fn is_dispatching(&self) -> bool {
        self.active && self.suspended_at.is_none()
    }

    pub(crate) fn pointer(&self) -> Option<Vec2> {
        self.pointer
    }

    fn with_commands(commands: Vec<Instruction>, source: Vec<Source>) -> Self {
        Self {
            active: !commands.is_empty(),
            commands: commands.into(),
            source: source.into(),
            ..default()
        }
    }
}

#[derive(Resource, Default)]
pub(crate) struct ScriptDevice {
    pub(crate) fixed: bool,
    pub(crate) keys: ButtonInput<KeyCode>,
    pub(crate) mouse: ButtonInput<MouseButton>,
    pub(crate) motion: Vec2,
    pub(crate) scroll: f32,
    frame_keys: Vec<KeyboardInput>,
    frame_buttons: Vec<MouseButtonInput>,
    frame_cursor: Vec<CursorMoved>,
    picking_events: Vec<WindowEvent>,
}

// Bevy's pointer backend reads WindowEvent in First. Physical input is routed before
// these scripted events are delivered, including events produced during a fixed tick.
fn flush_picking_input(
    mut device: ResMut<ScriptDevice>,
    raw: Option<ResMut<Messages<WindowEvent>>>,
) {
    if let Some(mut raw) = raw {
        raw.write_batch(device.picking_events.drain(..));
    } else {
        device.picking_events.clear();
    }
}

fn flush_fixed_input(mut input: VirtualInput) {
    let input = &mut input;
    input.keys.write_batch(input.device.frame_keys.drain(..));
    input
        .buttons
        .write_batch(input.device.frame_buttons.drain(..));
    input
        .cursor
        .write_batch(input.device.frame_cursor.drain(..));
}

fn reset_device_mode(mut device: ResMut<ScriptDevice>) {
    device.fixed = false;
}

fn begin_script_tick(
    mut script: ResMut<ScriptInput>,
    mut console: Option<ResMut<console::Interactive>>,
    screen: Res<State<Screen>>,
    online: Option<Res<crate::net::Online>>,
    mut device: ResMut<ScriptDevice>,
) {
    script.skip_tick = false;
    if let Some(console) = &mut console {
        console.runner.skip_tick = false;
    }
    device.fixed = *screen.get() == Screen::Playing
        && !online.is_some_and(|online| online.round.is_some())
        && ((script.active && script.suspended_at.is_none())
            || console.is_some_and(|console| console.needs_device()));
    device.keys.clear();
    device.mouse.clear();
    device.motion = Vec2::ZERO;
    device.scroll = 0.0;
}

pub(crate) fn tick_commands(
    script: Res<ScriptInput>,
    screen: Res<State<Screen>>,
    online: Option<Res<crate::net::Online>>,
) -> bool {
    script.active
        && *screen.get() == Screen::Playing
        && !online.is_some_and(|online| online.round.is_some())
}

fn frame_commands(
    script: Res<ScriptInput>,
    screen: Res<State<Screen>>,
    online: Option<Res<crate::net::Online>>,
    captures: Option<Res<screenshots::CapturePlan>>,
) -> bool {
    script.stop_requested
        || script.failure.is_some()
        || captures.is_some_and(|plan| plan.script_captures_pending())
        || !tick_commands(script, screen, online)
}

fn device_on_tick(device: Res<ScriptDevice>) -> bool {
    device.fixed
}

pub(crate) fn frame_controls(
    console: Option<Res<console::Interactive>>,
    script: Option<Res<ScriptInput>>,
    online: Option<Res<crate::net::Online>>,
) -> bool {
    (!script.is_some_and(|script| script.active && script.suspended_at.is_none())
        && !console.is_some_and(|console| console.needs_device()))
        || online.is_some_and(|online| online.round.is_some())
}

#[derive(SystemParam)]
struct VirtualInput<'w, 's> {
    device: ResMut<'w, ScriptDevice>,
    keys: MessageWriter<'w, KeyboardInput>,
    buttons: MessageWriter<'w, MouseButtonInput>,
    motion: MessageWriter<'w, MouseMotion>,
    cursor: MessageWriter<'w, CursorMoved>,
    scroll: MessageWriter<'w, MouseWheel>,
    protected: Local<'s, Vec<Button>>,
}

impl VirtualInput<'_, '_> {
    fn button(&mut self, window: Entity, button: Button, state: ButtonState) {
        if state == ButtonState::Released && self.protected.contains(&button) {
            return;
        }
        match button {
            Button::Key(key_code) => {
                match state {
                    ButtonState::Pressed => self.device.keys.press(key_code),
                    ButtonState::Released => self.device.keys.release(key_code),
                }
                let event = KeyboardInput {
                    key_code,
                    logical_key: Key::Unidentified(NativeKey::Unidentified),
                    state,
                    text: None,
                    repeat: false,
                    window,
                };
                if self.device.fixed {
                    self.device.frame_keys.push(event);
                } else {
                    self.keys.write(event);
                }
            }
            Button::Mouse(button) => {
                match state {
                    ButtonState::Pressed => self.device.mouse.press(button),
                    ButtonState::Released => self.device.mouse.release(button),
                }
                let event = MouseButtonInput {
                    button,
                    state,
                    window,
                };
                self.device
                    .picking_events
                    .push(WindowEvent::MouseButtonInput(event));
                if self.device.fixed {
                    self.device.frame_buttons.push(event);
                } else {
                    self.buttons.write(event);
                }
            }
        }
    }
    fn move_cursor(&mut self, event: CursorMoved) {
        self.device
            .picking_events
            .push(WindowEvent::CursorMoved(event.clone()));
        if self.device.fixed {
            self.device.frame_cursor.push(event);
        } else {
            self.cursor.write(event);
        }
    }

    fn motion(&mut self, delta: Vec2) {
        if self.device.fixed {
            self.device.motion += delta;
        } else {
            self.motion.write(MouseMotion { delta });
        }
    }
}

#[derive(SystemParam)]
struct GameSession<'w> {
    game: ResMut<'w, Game>,
    look: ResMut<'w, ShoulderLook>,
    previous: ResMut<'w, PreviousPositions>,
    next: ResMut<'w, NextState<Screen>>,
    exit: MessageWriter<'w, AppExit>,
    seats: ResMut<'w, ScriptSeats>,
    player_input: ResMut<'w, PlayerInput>,
    shake: Option<ResMut<'w, crate::shoulder::CameraShake>>,
    online: Option<ResMut<'w, crate::net::Online>>,
    practice: Option<Res<'w, crate::practice::PracticeSession>>,
    spectator: Option<Res<'w, crate::spectator::SpectatorState>>,
    history: Option<ResMut<'w, crate::action_recording::History>>,
    batch: Option<ResMut<'w, batch::LocalScripts>>,
    captures: Option<ResMut<'w, screenshots::CapturePlan>>,
    recorder: Option<ResMut<'w, crate::recording::Recorder>>,
    random_seed: Option<Res<'w, crate::RandomSeedConfig>>,
}

impl GameSession<'_> {
    fn in_bot_match(&self, screen: Screen) -> bool {
        screen == Screen::Playing
            && self
                .online
                .as_ref()
                .is_none_or(|online| online.round.is_none())
            && self
                .practice
                .as_ref()
                .is_none_or(|practice| !practice.is_active())
            && self
                .spectator
                .as_ref()
                .is_none_or(|spectator| !spectator.active)
    }
}

fn play_script<const INTERACTIVE: bool>(
    (mut file, mut console, mut transcript): (
        ResMut<ScriptInput>,
        Option<ResMut<console::Interactive>>,
        Option<ResMut<console::Transcript>>,
    ),
    (clock, screen): (Res<Time<Real>>, Res<State<Screen>>),
    mut session: GameSession,
    window: Query<(Entity, &Window), With<PrimaryWindow>>,
    mut input: VirtualInput,
    mut fixed: ResMut<Time<Fixed>>,
    transition: Option<Res<crate::view_transition::ViewTransition>>,
) {
    if session
        .recorder
        .as_ref()
        .is_some_and(|recorder| recorder.is_manual_exit())
    {
        return;
    }
    let (script, other) = if INTERACTIVE {
        let Some(console) = console.as_mut() else {
            return;
        };
        input.protected.clone_from(&file.held);
        if file.suspended_at.is_some() {
            input.protected.clear();
        }
        (&mut console.runner, Some(&mut *file))
    } else {
        input.protected.clear();
        if let Some(console) = console.as_ref() {
            input.protected.clone_from(&console.runner.held);
        }
        (
            &mut *file,
            console.as_mut().map(|console| &mut console.runner),
        )
    };
    if !script.active
        || *screen.get() == Screen::Loading
        || (!INTERACTIVE
            && session.batch.as_ref().is_some_and(|batch| batch.pending())
            && !screen.get().match_is_live())
    {
        return;
    }
    let Ok((entity, window)) = window.single() else {
        return;
    };
    if script.run.is_none() && script.failure.is_none() && !script.stop_requested {
        let run = crate::play_telemetry::ScriptRun::new(
            if INTERACTIVE { "console" } else { "client" },
            &gotel::opentelemetry::Context::current(),
        );
        run.started();
        script.run = Some(run);
    }
    if !INTERACTIVE
        && session
            .online
            .as_ref()
            .is_some_and(|online| online.round.is_some())
    {
        script.fail(
            session.game.0.time,
            "Submit the whole gameplay script to the debug server",
        );
    }
    let on_tick = input.device.fixed;
    if script.stop_requested {
        if let Some(run) = script.run.take() {
            run.stop("cancelled", "stopped");
        }
        if !INTERACTIVE && let Some(transcript) = transcript.as_mut() {
            transcript.push("Script stopped.".into());
        }
        if !INTERACTIVE {
            session
                .seats
                .default_player(&session.game.0, &mut session.look);
        }
        finish_script(script, &mut input, entity);
        *session.player_input = PlayerInput::default();
        script.end_batch(&mut fixed, on_tick);
        return;
    }
    if let Some(failure) = script.failure.as_ref() {
        error!(interactive = INTERACTIVE, "Script execution failed");
        if let Some(transcript) = transcript.as_mut() {
            transcript.push(failure.clone());
        }
        if !INTERACTIVE {
            session
                .seats
                .default_player(&session.game.0, &mut session.look);
        }
        if script.exit_on_failure {
            eprintln!("{failure}");
            session.exit.write(AppExit::error());
        }
        finish_script(script, &mut input, entity);
        *session.player_input = PlayerInput::default();
        script.end_batch(&mut fixed, on_tick);
        if INTERACTIVE {
            let skip_tick = script.skip_tick;
            *script = ScriptInput {
                skip_tick,
                ..default()
            };
        }
        return;
    }
    if script.suspended_at.is_some() {
        return;
    }
    if script.restore_held {
        script.restore_held = false;
        for &button in &script.held {
            input.button(entity, button, ButtonState::Pressed);
            if on_tick {
                match button {
                    Button::Key(key) => input.device.keys.clear_just_pressed(key),
                    Button::Mouse(button) => input.device.mouse.clear_just_pressed(button),
                };
            }
        }
    }
    if session
        .captures
        .as_deref()
        .is_some_and(screenshots::CapturePlan::script_captures_pending)
    {
        let now = clock.elapsed_secs_f64();
        let deadline = *script.exit_capture_deadline.get_or_insert(now + 5.0);
        if now >= deadline {
            script.fail_as(
                session.game.0.time,
                "script.capture_timeout",
                "timed out waiting for a screenshot",
            );
        }
        return;
    }
    script.exit_capture_deadline = None;
    if session
        .recorder
        .as_ref()
        .is_some_and(|recorder| recorder.frame_due())
    {
        return;
    }
    if transition
        .as_ref()
        .is_some_and(|transition| transition.blocks_input())
    {
        if let Some(button) = script.release.take() {
            script.held.retain(|&held| held != button);
            input.button(entity, button, ButtonState::Released);
        }
        return;
    }
    if let Some(expected) = script.waiting_for_screen {
        if expected != *screen.get() {
            return;
        }
        script.waiting_for_screen = None;
    }
    if script.paused {
        if !script.step_tick || script.step_dispatched {
            return;
        }
        script.step_dispatched = true;
        script.elapsed += f64::from(crosswinds_sim::MATCH_TICK_SECONDS);
    } else if on_tick {
        script.elapsed += fixed.timestep().as_secs_f64();
    } else {
        script.elapsed += clock.delta_secs_f64();
    }
    if let Some(button) = script.release.take() {
        script.held.retain(|&held| held != button);
        input.button(entity, button, ButtonState::Released);
        return;
    }
    if !INTERACTIVE && *screen.get() == Screen::LoadFailed {
        script.fail_as(
            session.game.0.time,
            "script.map_load",
            "A game map could not load",
        );
        return;
    }
    if (script.objective.is_some() || script.navigation.is_some())
        && *screen.get() != Screen::Playing
    {
        script.fail(session.game.0.time, "gameplay controls are unavailable");
        return;
    }
    if on_tick {
        script.sleep_ticks.advance();
    } else if script.sleep_ticks.pending() {
        script.wake = script.elapsed + std::mem::take(&mut script.sleep_ticks).seconds_left();
    }
    if (*screen.get() == Screen::Playing && session.game.0.time == 0.0)
        || script.sleep_ticks.pending()
        || script.elapsed < script.wake
        || script.objective.is_some()
        || (script.wait_for_navigation && script.navigation.is_some())
    {
        return;
    }
    if script.waiting.is_some() {
        return;
    }
    let command = script.commands.pop_front();
    if command.is_some() {
        script.current = script.source.pop_front().unwrap_or_default();
        script.command_started = script.elapsed;
        if !INTERACTIVE && let Some(transcript) = transcript.as_mut() {
            transcript.push(format!(
                "{}:{}  {}",
                script.name.as_deref().unwrap_or("Script"),
                script.current.line,
                script.current.text
            ));
        }
    }
    match command {
        Some(Instruction::Button(button, Gesture::Up)) => {
            script.held.retain(|&held| held != button);
            input.button(entity, button, ButtonState::Released);
        }
        Some(Instruction::Button(button, gesture)) => {
            let already_held = script.held.contains(&button);
            if !already_held {
                script.held.push(button);
            }
            input.button(entity, button, ButtonState::Pressed);
            if gesture == Gesture::Tap && (!INTERACTIVE || !already_held) {
                script.release = Some(button);
            }
            if on_tick && let Button::Key(key) = button {
                let destination = crate::menu::keyboard_destination(*screen.get(), key);
                if destination != *screen.get() {
                    script.waiting_for_screen = Some(destination);
                    script.end_batch(&mut fixed, true);
                }
            }
        }
        Some(Instruction::MouseMove(point)) => {
            if *screen.get() == Screen::Playing
                && ![KeyCode::AltLeft, KeyCode::Tab].into_iter().any(|key| {
                    let button = Button::Key(key);
                    script.held.contains(&button) || input.protected.contains(&button)
                })
            {
                let center = window.resolution.size() * 0.5;
                input.motion(point - center);
            } else {
                let delta = script.pointer.replace(point).map(|old| point - old);
                input.move_cursor(CursorMoved {
                    window: entity,
                    position: point,
                    delta,
                });
            }
        }
        Some(Instruction::MouseDelta(delta)) => {
            input.motion(delta);
        }
        Some(Instruction::Scroll(delta)) if on_tick => input.device.scroll = delta.y,
        Some(Instruction::Scroll(delta)) => {
            input.scroll.write(MouseWheel {
                unit: MouseScrollUnit::Line,
                x: delta.x,
                y: delta.y,
                window: entity,
                phase: TouchPhase::Moved,
            });
        }
        Some(Instruction::Sleep(seconds)) if on_tick => {
            script.sleep_ticks = TickSleep::new(seconds);
        }
        Some(Instruction::Sleep(seconds)) => script.wake = script.elapsed + seconds,
        Some(Instruction::Speed(speed)) => {
            if !on_tick {
                script.fail(
                    session.game.0.time,
                    "speed requires an offline match during gameplay",
                );
                return;
            }
            script.speed = speed;
            script.speed_override = INTERACTIVE;
            // Apply the new rate when the next frame budgets its ticks.
            speed::discard_batch(&mut fixed);
        }
        Some(Instruction::Assert(_) | Instruction::Wait(_, _))
            if !screen.get().match_is_live() && *screen.get() != Screen::Results =>
        {
            script.fail(session.game.0.time, "a combat-body check requires a match");
        }
        Some(Instruction::Assert(condition)) => {
            let game = &session.game.0;
            let actor = session.seats.controlled(game);
            let body = condition.observe(game, actor, &script.checks, None);
            if !body.is_some_and(|body| condition.matches(body)) {
                script.fail_as(
                    game.time,
                    "script.assertion",
                    format!("assertion failed (observed {})", condition.actual(body)),
                );
            }
        }
        Some(Instruction::Wait(condition, timeout)) => {
            let game = &session.game.0;
            let actor = session.seats.controlled(game);
            let body = condition.observe(game, actor, &script.checks, None);
            if !body.is_some_and(|body| condition.matches(body)) {
                if game.outcome != crosswinds_sim::MatchOutcome::InProgress {
                    script.fail(
                        game.time,
                        format!("match already ended (observed {})", condition.actual(body)),
                    );
                    return;
                }
                script.waiting = Some(WaitState {
                    condition,
                    deadline: game.time + timeout,
                    locked: body.map(checks::Observed::identity),
                });
            }
        }
        Some(Instruction::Screenshot) => {
            if let Some(captures) = session.captures.as_deref_mut() {
                captures.request_from_script();
            }
            script.end_batch(&mut fixed, on_tick);
        }
        Some(Instruction::RecordStart(spec)) => {
            let result = match (session.recorder.as_deref_mut(), session.captures.as_deref()) {
                (Some(recorder), Some(captures)) if screen.get().match_is_live() => {
                    recorder.start_script(spec, captures.directory())
                }
                _ => Err("recording requires a rendered local match".into()),
            };
            if let Err(error) = result {
                script.fail(session.game.0.time, error);
            }
            script.end_batch(&mut fixed, on_tick);
        }
        Some(Instruction::RecordStop) => {
            if let Some(recorder) = &mut session.recorder {
                recorder.stop_script();
            }
            script.end_batch(&mut fixed, on_tick);
        }
        Some(Instruction::Navigate { point, wait }) if *screen.get() == Screen::Playing => {
            let game = &session.game.0;
            if let Some(file) = other
                && file
                    .navigation
                    .as_ref()
                    .is_some_and(|route| route.actor == session.seats.controlled(game).instance)
            {
                file.navigation = None;
                file.wait_for_navigation = false;
                if let Some(transcript) = transcript.as_mut() {
                    transcript.push(String::from(
                        "The new navigation command replaced the previous route.",
                    ));
                }
            }
            script.navigation = Some(Objective::new(
                Goal::Navigate(point),
                game,
                session.seats.controlled(game),
            ));
            script.wait_for_navigation = wait;
        }
        Some(Instruction::Navigate { .. }) => {
            script.fail(session.game.0.time, "navigation requires an active match");
        }
        Some(Instruction::JoinNavigation) => script.wait_for_navigation = true,
        Some(Instruction::Level { up }) => {
            if !session.in_bot_match(*screen.get()) {
                script.fail(
                    session.game.0.time,
                    "level commands are only allowed in bot matches",
                );
                return;
            }
            let span = gotel::process::Span::start("script.level");
            span.attribute(
                "script.execution",
                if INTERACTIVE { "console" } else { "file" },
            );
            span.attribute("script.direction", if up { "up" } else { "down" });
            let _guard = span.context().attach();
            let id = session.seats.controlled(&session.game.0).instance;
            let result = session.game.0.adjust_script_level(id, up);
            let outcome = if result.is_some() {
                "changed"
            } else {
                "unchanged"
            };
            info!(name: "script.level", up, outcome, "Script level request");
            span.finish(outcome, None);
            if let Some(transcript) = transcript.as_mut() {
                transcript.push(result.map_or_else(
                    || {
                        format!(
                            "Level unchanged (range 1-{}).",
                            crosswinds_sim::MAX_HERO_LEVEL
                        )
                    },
                    |level| format!("Level {level}."),
                ));
            }
        }
        Some(Instruction::SkillLevel { slot, up }) => {
            if !session.in_bot_match(*screen.get()) {
                script.fail(
                    session.game.0.time,
                    "skill level commands are only allowed in bot matches",
                );
                return;
            }
            let span = gotel::process::Span::start("script.skill_level");
            span.attribute(
                "script.execution",
                if INTERACTIVE { "console" } else { "file" },
            );
            span.attribute("script.direction", if up { "up" } else { "down" });
            let _guard = span.context().attach();
            let id = session.seats.controlled(&session.game.0).instance;
            let result = session.game.0.adjust_script_skill_level(id, slot, up);
            let outcome = if result.is_ok() {
                "changed"
            } else {
                "unchanged"
            };
            info!(name: "script.skill_level", up, outcome, "Script skill level request");
            span.finish(outcome, None);
            if let Some(transcript) = transcript.as_mut() {
                transcript.push(match result {
                    Ok(change) => format!(
                        "Skill {} level {} ({} SP remaining).",
                        change.slot + 1,
                        change.rank,
                        change.skill_points
                    ),
                    Err(reason) => format!("Skill level unchanged: {reason}."),
                });
            }
        }
        Some(Instruction::SelectCamera(role)) if screen.get().match_is_live() => {
            if !session.seats.select_view(&session.game.0, role) {
                script.fail(
                    session.game.0.time,
                    format!("cannot view the {} seat", role.label()),
                );
            }
        }
        Some(Instruction::SelectPlayer(role)) if screen.get().match_is_live() => {
            if role.hero(session.game.0.hero.team)
                != session.seats.controlled(&session.game.0).instance
            {
                release_inputs(script, &mut input, entity);
                *session.player_input = PlayerInput::default();
            }
            if !session
                .seats
                .switch_player(&session.game.0, role, &mut session.look)
            {
                script.fail(
                    session.game.0.time,
                    format!("cannot control the {} seat", role.label()),
                );
            }
        }
        Some(Instruction::ResetCameraPlayer) if screen.get().match_is_live() => {
            session.seats.reset_player();
        }
        Some(Instruction::ResetCameraView) if screen.get().match_is_live() => {
            session.seats.reset_view(&session.game.0, &mut session.look);
            if let Some(shake) = session.shake.as_deref_mut() {
                *shake = Default::default();
            }
        }
        Some(
            Instruction::SelectCamera(_)
            | Instruction::SelectPlayer(_)
            | Instruction::ResetCameraPlayer
            | Instruction::ResetCameraView,
        ) => {
            script.fail(
                session.game.0.time,
                "seat and camera commands require an active match",
            );
        }
        Some(Instruction::Objective(goal)) if *screen.get() == Screen::Playing => {
            let game = &session.game.0;
            script.objective = Some(Objective::new(goal, game, session.seats.controlled(game)));
        }
        Some(Instruction::Objective(goal)) => {
            script.fail(
                session.game.0.time,
                format!("{goal:?} requires an active match"),
            );
        }
        Some(Instruction::NewGame(mode)) => {
            if *screen.get() != Screen::Title {
                script.fail(
                    session.game.0.time,
                    format!("cannot start a new game from {:?}", screen.get()),
                );
                return;
            }
            let Ok(hero) = mode.starting_hero() else {
                script.fail(
                    session.game.0.time,
                    format!("{mode:?} is not available yet"),
                );
                return;
            };
            let _script_context = script.run.as_ref().map(|run| run.context().attach());
            crate::menu::mode_selected("bots", "script");
            release_inputs(script, &mut input, entity);
            let arena = matches!(mode, MatchMode::Arena(..));
            let (seed, seed_source) = match mode {
                MatchMode::Arena(Some(seed), _) => (
                    crosswinds_sim::RandomSeed::from_u64(seed),
                    crosswinds_sim::RandomSeedSource::Explicit,
                ),
                _ => session
                    .random_seed
                    .as_deref()
                    .copied()
                    .unwrap_or_default()
                    .resolve(),
            };
            if arena {
                reset_arena_match(
                    hero,
                    seed,
                    &mut session.game,
                    &mut session.look,
                    &mut session.previous,
                );
            } else {
                reset_bot_match(
                    hero,
                    seed,
                    &mut session.game,
                    &mut session.look,
                    &mut session.previous,
                );
            }
            crate::menu::local_game_started(if arena { "arena" } else { "bots" }, seed_source);
            if !arena
                && script
                    .commands
                    .iter()
                    .take_while(|command| !matches!(command, Instruction::QuitGame))
                    .any(|command| match command {
                        Instruction::SelectCamera(role) | Instruction::SelectPlayer(role) => {
                            *role != TeamRole::Top
                        }
                        Instruction::Assert(condition) | Instruction::Wait(condition, _) => {
                            condition.needs_squad()
                        }
                        _ => false,
                    })
            {
                session.game.0 = MatchState::squad_practice_with_seed(hero, seed);
                *session.previous = crate::positions(&session.game.0);
            }
            *session.seats = ScriptSeats::default();
            script.checks = checks::CheckState::default();
            script.waiting_for_screen = Some(Screen::Playing);
            session.next.set(Screen::Playing);
        }
        Some(Instruction::QuitGame) => {
            release_inputs(script, &mut input, entity);
            script.objective = None;
            script.navigation = None;
            script.wait_for_navigation = false;
            *session.seats = ScriptSeats::default();
            script.speed = speed::Speed::default();
            script.speed_override = false;
            if INTERACTIVE {
                if let Some(file) = other {
                    file.stop_requested = file.active;
                }
                if let Some(transcript) = transcript.as_mut() {
                    transcript.push("Returned to the title screen.".into());
                }
                if let Some(batch) = session.batch.as_mut() {
                    batch.cancel(&mut session.game.0);
                }
                if let Some(history) = session.history.as_mut() {
                    history.stop_replay();
                }
                if let Some(online) = session.online.as_mut() {
                    online.leave();
                }
            }
            script.end_batch(&mut fixed, on_tick);
            if *screen.get() != Screen::Title {
                script.waiting_for_screen = Some(Screen::Title);
                session.next.set(Screen::Title);
            }
        }
        Some(Instruction::QuitCrosswinds) => {
            if let Some(recorder) = session.recorder.as_mut() {
                recorder.preserve_scripted_exit();
            }
            if INTERACTIVE {
                if let Some(file) = other {
                    file.stop_requested = file.active;
                }
                if let Some(batch) = session.batch.as_mut() {
                    batch.cancel(&mut session.game.0);
                }
                if let Some(history) = session.history.as_mut() {
                    history.stop_replay();
                }
            }
            script.end_batch(&mut fixed, on_tick);
            finish_script(script, &mut input, entity);
            if transition.is_some() {
                session.next.set_if_different(Screen::Exiting);
            } else {
                session.exit.write(AppExit::Success);
            }
        }
        None if script.navigation.is_some() => {}
        None if INTERACTIVE => {
            if let Some(run) = script.run.take() {
                run.complete();
            }
            script.active = false;
        }
        None => {
            if let Some(transcript) = transcript.as_mut() {
                transcript.push(String::from("Script finished."));
            }
            script.end_batch(&mut fixed, on_tick);
            *session.player_input = PlayerInput::default();
            session
                .seats
                .default_player(&session.game.0, &mut session.look);
            finish_script(script, &mut input, entity);
        }
    }
}

fn release_inputs(script: &mut ScriptInput, input: &mut VirtualInput, window: Entity) {
    for button in script.held.drain(..) {
        input.button(window, button, ButtonState::Released);
    }
}

fn finish_script(script: &mut ScriptInput, input: &mut VirtualInput, window: Entity) {
    if let Some(run) = script.run.take() {
        run.complete();
    }
    release_inputs(script, input, window);
    script.active = false;
    script.speed = speed::Speed::default();
    script.speed_override = false;
    script.paused = false;
    script.suspended_at = None;
    script.restore_held = false;
    script.step_tick = false;
    script.stop_requested = false;
    script.waiting = None;
    script.objective = None;
    script.navigation = None;
    info!(name: "script.finished", "Game script finished");
}

impl ScriptInput {
    fn end_batch(&mut self, fixed: &mut Time<Fixed>, on_tick: bool) {
        if on_tick {
            self.skip_tick = true;
            speed::discard_batch(fixed);
        }
    }

    fn fail(&mut self, time: f32, reason: impl std::fmt::Display) {
        self.fail_as(time, "script.execution", reason);
    }

    fn fail_as(&mut self, time: f32, error_type: &'static str, reason: impl std::fmt::Display) {
        if let Some(run) = self.run.take() {
            run.fail(error_type);
        }
        let tick = (f64::from(time) * f64::from(crosswinds_sim::MATCH_TICK_HZ)).round() as u64;
        self.failure = Some(format!(
            "Script line {}, tick {tick}, {}: {reason}",
            self.current.line, self.current.text
        ));
    }

    #[cfg(any(debug_assertions, test))]
    pub(crate) fn request_step(&mut self) {
        self.paused = true;
        self.step_tick = true;
        self.step_dispatched = false;
    }

    fn defer_timers(&mut self, duration: f32) {
        if let Some(wait) = &mut self.waiting {
            wait.deadline += duration;
        }
        for objective in self.objective.iter_mut().chain(self.navigation.iter_mut()) {
            objective.defer(duration);
        }
    }

    pub(crate) fn consume_step(&mut self) {
        self.step_tick = false;
    }
}

pub(crate) fn can_tick(
    script: Option<Res<ScriptInput>>,
    online: Option<Res<crate::net::Online>>,
    history: Option<Res<crate::action_recording::History>>,
    (captures, recorder): (
        Option<Res<screenshots::CapturePlan>>,
        Option<Res<crate::recording::Recorder>>,
    ),
    screen: Option<Res<State<Screen>>>,
    batch: Option<Res<batch::LocalScripts>>,
    transition: Option<Res<crate::view_transition::ViewTransition>>,
    console: Option<Res<console::Interactive>>,
) -> bool {
    if recorder.is_some_and(|recorder| recorder.frame_due()) {
        return false;
    }
    if batch.is_some_and(|batch| batch.active())
        && captures
            .as_ref()
            .is_some_and(|plan| plan.script_captures_pending())
    {
        return false;
    }
    let tape = history
        .as_deref()
        .is_some_and(|history| history.playing_tape());
    if tape && history.is_some_and(|history| history.console_paused) {
        return false;
    }
    if (tape || script.as_ref().is_some_and(|script| script.active))
        && transition.is_some_and(|transition| transition.blocks_input())
    {
        return false;
    }
    online.is_some_and(|online| online.round.is_some())
        || (!console.is_some_and(|console| console.runner.skip_tick)
            && script.is_none_or(|script| {
                !script.skip_tick
                    && !captures.is_some_and(|plan| plan.script_captures_pending())
                    && !screen.is_some_and(|screen| {
                        *screen.get() == Screen::Playing
                            && script
                                .waiting_for_screen
                                .is_some_and(|expected| expected != Screen::Playing)
                    })
                    && ((!script.active && !tape) || !script.paused || script.step_tick)
            }))
}

fn remember_checks<const INTERACTIVE: bool>(
    mut file: ResMut<ScriptInput>,
    mut console: Option<ResMut<console::Interactive>>,
    game: Res<Game>,
    seats: Res<ScriptSeats>,
    screen: Res<State<Screen>>,
) {
    let script = if INTERACTIVE {
        let Some(console) = console.as_mut() else {
            return;
        };
        &mut console.runner
    } else {
        &mut *file
    };
    if !screen.get().match_is_live()
        || !script.active
        || script.suspended_at.is_some()
        || script.failure.is_some()
    {
        return;
    }
    script.checks.record(&game.0);
    let Some(mut wait) = script.waiting.take() else {
        return;
    };
    let actor = seats.controlled(&game.0);
    let body = wait
        .condition
        .observe(&game.0, actor, &script.checks, wait.locked);
    if body.is_some_and(|body| wait.condition.matches(body)) {
        return;
    }
    if game.0.time >= wait.deadline || game.0.outcome != crosswinds_sim::MatchOutcome::InProgress {
        let error_type = if game.0.outcome == crosswinds_sim::MatchOutcome::InProgress {
            "script.wait_timeout"
        } else {
            "script.match_finished"
        };
        script.fail_as(
            game.0.time,
            error_type,
            format!(
                "wait ended before the condition became true (observed {})",
                wait.condition.actual(body)
            ),
        );
    } else {
        wait.locked = wait.locked.or_else(|| body.map(checks::Observed::identity));
        script.waiting = Some(wait);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn director_accepts_camera_controls_but_not_gameplay() {
        assert!(Script::director("camera select: 2|key: ControlLeft down|key: LeftShift down|mouse move: x=100 y=50|sleep: 1|screenshot|key: LeftShift up|key: ControlLeft up").is_ok());
        for command in [
            "player select: 2",
            "key: 1",
            "mouse click: left",
            "mouse move: x=100 y=50",
            "key: ControlRight down|key: ShiftLeft down|mouse move: x=100 y=50",
            "key: ControlLeft down|key: ShiftLeft down|key: ControlLeft up|mouse move: x=100 y=50",
            "new game: bot-match",
            "quit: game",
            "speed: 8x",
        ] {
            assert!(Script::director(command).is_err(), "{command}");
        }
    }

    #[test]
    fn director_waits_for_the_match_before_starting() {
        let mut app = App::new();
        app.insert_resource(DirectorMode);
        app.add_plugins(Script::director("sleep: 1|screenshot").unwrap());
        assert_eq!(
            app.world().resource::<ScriptInput>().waiting_for_screen,
            Some(Screen::Playing)
        );
    }

    #[test]
    fn print_screen_uses_the_same_script_capture_as_screenshot() {
        let standard = "new game: bot-match|Escape|screenshot|quit: crosswinds";
        for name in ["PrintScreen", "printscreen", "key: PrintScreen"] {
            let alias = standard.replace("screenshot", name);
            let standard = Script::parse(standard, true).unwrap();
            let alias = Script::parse(&alias, true).unwrap();
            assert_eq!(alias.0, standard.0);
        }
    }
    use crate::PlayerInput;
    use bevy::{input::InputPlugin, state::app::StatesPlugin, time::TimeUpdateStrategy};
    use crosswinds_sim::{HeroId, MATCH_TICK_HZ, MatchState};
    use std::time::Duration;

    #[test]
    fn parses_seat_numbers_and_camera_resets() {
        let parsed = Script::parse(
            "new game: bot-match|camera select: 5|player select: 3|key down: w|sleep 5|key up: w|camera reset: player|camera reset: view",
            true,
        )
        .unwrap();
        assert_eq!(parsed.0[1], Instruction::SelectCamera(TeamRole::Adc));
        assert_eq!(parsed.0[2], Instruction::SelectPlayer(TeamRole::Mid));
        assert_eq!(
            parsed.0[3],
            Instruction::Button(Button::Key(KeyCode::KeyW), Gesture::Down)
        );
        assert_eq!(parsed.0[4], Instruction::Sleep(5.0));
        assert_eq!(
            parsed.0[5],
            Instruction::Button(Button::Key(KeyCode::KeyW), Gesture::Up)
        );
        assert_eq!(
            &parsed.0[6..],
            &[Instruction::ResetCameraPlayer, Instruction::ResetCameraView]
        );
        for invalid in [
            "camera select: 0",
            "player select: 6",
            "camera select: 1.5",
            "camera reset: all",
        ] {
            assert!(
                Script::parse_at(invalid, true, Screen::Playing).is_err(),
                "{invalid}"
            );
        }
        assert!(Script::parse("new game: bot-match|quit: game|camera select: 3", true).is_err());
    }

    #[test]
    fn scripted_input_follows_selected_player_and_camera_switches_independently() {
        use bevy::window::CursorOptions;

        let game = MatchState::new(HeroId::Sable);
        let primary_spawn = game.hero.position;
        let home_camera = ShoulderLook::for_spawn(game.hero.facing.to_array()).camera(
            game.terrain(),
            Vec3::from_array(primary_spawn.to_array()),
            false,
        );
        let mid = TeamRole::Mid.hero(game.hero.team);
        let script = "new game: bot-match|player select: 3|key down: w|sleep: 1.4|key up: w|mouse move: x=160 y=290|sleep: 0.8|screenshot|camera select: 3|sleep: 0.5|camera reset: view|sleep: 0.2|camera reset: player|camera reset: view|sleep: 0.2";
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, InputPlugin))
            .insert_state(Screen::Title)
            .add_message::<CursorMoved>()
            .insert_resource(crate::positions(&game))
            .insert_resource(Game(game))
            .init_resource::<PlayerInput>()
            .init_resource::<ShoulderLook>()
            .init_resource::<crate::settings::ClientSettings>()
            .insert_resource(Time::<Fixed>::from_hz(f64::from(MATCH_TICK_HZ)))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                17,
            )))
            .add_systems(
                PreUpdate,
                (crate::shoulder::update_look, crate::sample_input)
                    .chain()
                    .after(InputSystems)
                    .run_if(frame_controls)
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(FixedUpdate, crate::tick.run_if(in_state(Screen::Playing)))
            .add_systems(Update, crate::present_camera)
            .add_plugins(Script::parse(script, true).unwrap());
        app.world_mut()
            .spawn((Window::default(), CursorOptions::default(), PrimaryWindow));
        let camera = app
            .world_mut()
            .spawn((crate::CameraRig, Transform::IDENTITY))
            .id();
        let mut initial_mid = None;
        let mut moved_while_viewing_home = false;
        let mut viewed_mid = false;
        let mut reset_while_viewing_mid = false;
        let mut returned_home = false;
        for _ in 0..340 {
            app.update();
            let world = app.world();
            let game = &world.resource::<Game>().0;
            let Some(hero) = game.hero_instance(mid) else {
                continue;
            };
            let (start, facing) = *initial_mid.get_or_insert((hero.position, hero.facing));
            let seats = world.resource::<ScriptSeats>();
            let view = world.get::<Transform>(camera).unwrap();
            if seats.viewed(game).instance == mid {
                viewed_mid = true;
                assert_eq!(seats.controlled(game).instance, mid);
                assert!(view.translation.distance(home_camera.translation) > 1.0);
                let neutral = ShoulderLook::for_spawn(hero.facing.to_array()).camera(
                    game.terrain(),
                    Vec3::from_array(hero.position.to_array()),
                    false,
                );
                reset_while_viewing_mid |= view.rotation.dot(neutral.rotation).abs() > 0.99999;
            } else if *world.resource::<State<Screen>>().get() == Screen::Playing {
                assert!(view.translation.abs_diff_eq(home_camera.translation, 0.001));
                assert!(view.rotation.dot(home_camera.rotation).abs() > 0.99999);
                if hero.position.distance(start) > 2.0 && hero.facing.dot(facing) < 0.9 {
                    moved_while_viewing_home = true;
                }
                returned_home |= viewed_mid;
            }
            assert_eq!(game.hero.position, primary_spawn);
        }
        assert!(moved_while_viewing_home && viewed_mid && reset_while_viewing_mid && returned_home);
    }

    #[test]
    fn parses_inline_and_file_commands() {
        let example = "Enter|PageUp|mouse move: x=100 y=200|mouse click: left|F4|3|key: w down|sleep: 5.2|key: w up|2|screenshot";
        let inline = Script::parse_at(example, true, Screen::Playing).unwrap();
        let file = Script::parse_at(&example.replace('|', "\r\n"), false, Screen::Playing).unwrap();
        assert_eq!(inline.0, file.0);
        assert_eq!(
            inline.0[1],
            Instruction::Button(Button::Key(KeyCode::PageUp), Gesture::Tap)
        );
        assert_eq!(inline.0[7], Instruction::Sleep(5.2));
        assert!(inline.has_screenshots());
        assert_eq!(
            Script::parse_at(
                "x|X|Spacebar|F12|mouse click: left down|mouse click: left up",
                true,
                Screen::Playing,
            )
            .unwrap()
            .0,
            [
                Instruction::Button(Button::Key(KeyCode::KeyX), Gesture::Tap),
                Instruction::Button(Button::Key(KeyCode::KeyX), Gesture::Tap),
                Instruction::Button(Button::Key(KeyCode::Space), Gesture::Tap),
                Instruction::Button(Button::Key(KeyCode::F12), Gesture::Tap),
                Instruction::Button(Button::Mouse(MouseButton::Left), Gesture::Down),
                Instruction::Button(Button::Mouse(MouseButton::Left), Gesture::Up),
            ]
        );
    }

    #[test]
    fn rejects_invalid_commands_with_line_or_segment_number() {
        for body in [
            "Enter|sleep: NaN",
            "Enter|key: w over",
            "Enter|mouse move: x=0 x=1",
            "Enter|mouse click: nope",
        ] {
            assert!(Script::parse(body, true).err().unwrap().starts_with("2:"));
        }
        assert!(Script::parse("# Empty\r\n", false).is_err());
        assert!(
            screenshots::cli()
                .try_get_matches_from([
                    "crosswinds-client",
                    "--script-file",
                    "script.txt",
                    "--script",
                    "Enter",
                ])
                .is_err()
        );
    }

    #[test]
    fn validates_session_commands_before_launch() {
        for script in [
            "new game: bot-match|quit: game|screenshot|new game: bot-match|quit: crosswinds",
            "new game: bot-match|quit: game|s|escape|new game: bot-match",
            "new game: bot-match|quit: crosswinds|# end",
        ] {
            assert!(Script::parse(script, true).is_ok(), "{script}");
        }
        for (script, expected) in [
            ("Enter|2", "1: scripts launched"),
            ("start game: bot-match", "1: unknown command"),
            ("new game: campaign", "1: campaign is not available"),
            (
                "new game: bot-match|quit: crosswinds|screenshot",
                "2: quit: crosswinds must be the final command",
            ),
            (
                "new game: bot-match|new game: bot-match",
                "2: a new game can only start from the title screen",
            ),
            (
                "new game: bot-match|Escape|new game: bot-match",
                "3: a new game can only start from the title screen",
            ),
            (
                "new game: bot-match|Escape|H|new game: bot-match",
                "4: a new game can only start from the title screen",
            ),
            (
                "new game: bot-match|quit: game|mouse click: left|new game: bot-match",
                "4: a new game can only start from the title screen",
            ),
        ] {
            assert!(
                Script::parse(script, true)
                    .err()
                    .unwrap()
                    .starts_with(expected),
                "{script}"
            );
        }
        assert!(
            Script::parse_at(
                "quit: game|screenshot|new game: bot-match",
                true,
                Screen::Playing
            )
            .is_ok()
        );
        assert!(Script::parse_at("new game: bot-match", true, Screen::Playing).is_err());
    }

    #[test]
    fn new_game_waits_for_a_tick_and_quit_can_return_or_exit() {
        let mut app = App::new();
        let game = MatchState::new(HeroId::Sable);
        let script = "new game: bot-match|key: x down|quit: game|screenshot|new game: bot-match|key: y down|quit: crosswinds";
        app.add_plugins((MinimalPlugins, StatesPlugin, InputPlugin))
            .insert_state(Screen::Title)
            .add_message::<CursorMoved>()
            .insert_resource(crate::positions(&game))
            .insert_resource(Game(game))
            .init_resource::<PlayerInput>()
            .init_resource::<ShoulderLook>()
            .init_resource::<crate::settings::ClientSettings>()
            .insert_resource(Time::<Fixed>::from_hz(f64::from(MATCH_TICK_HZ)))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(4)))
            .add_systems(
                FixedUpdate,
                crate::tick
                    .run_if(in_state(Screen::Playing))
                    .run_if(can_tick),
            )
            .add_plugins(Script::parse(script, true).unwrap());
        app.world_mut().spawn((
            Window::default(),
            bevy::window::CursorOptions::default(),
            PrimaryWindow,
        ));
        let mut first_match = false;
        let mut returned_to_title = false;
        let mut second_match = false;
        let mut exited = false;
        for _ in 0..100 {
            app.update();
            let world = app.world();
            let screen = world.resource::<State<Screen>>().get();
            let keys = &world.resource::<ScriptDevice>().keys;
            if keys.just_pressed(KeyCode::KeyX) {
                assert_eq!(*screen, Screen::Playing);
                assert!(world.resource::<Game>().0.time > 0.0);
                first_match = true;
            }
            if first_match && *screen == Screen::Title {
                returned_to_title = true;
            }
            if keys.just_pressed(KeyCode::KeyY) {
                assert!(returned_to_title && !keys.pressed(KeyCode::KeyX));
                assert_eq!(*screen, Screen::Playing);
                assert!(world.resource::<Game>().0.time > 0.0);
                second_match = true;
            }
            if app.should_exit().is_some() {
                assert!(second_match);
                exited = true;
                break;
            }
        }
        assert!(exited);
    }

    #[test]
    fn navigation_blocks_by_default_and_async_joins_after_other_input() {
        let goal = Vec2::new(-161.256, -58.189);
        for (body, asynchronous) in [
            ("navigate: x=-161.256 y=-58.189|key: x down", false),
            (
                "navigate: x=-161.256 y=-58.189 async|key: x down|sleep: 0.2|key: y down|navigate: wait|key: x up",
                true,
            ),
        ] {
            let mut app = App::new();
            let game = MatchState::new(HeroId::Sable);
            app.add_plugins((MinimalPlugins, StatesPlugin, InputPlugin))
                .insert_state(Screen::Playing)
                .add_message::<CursorMoved>()
                .insert_resource(crate::positions(&game))
                .insert_resource(Game(game))
                .init_resource::<PlayerInput>()
                .init_resource::<crate::shoulder::ShoulderLook>()
                .init_resource::<crate::settings::ClientSettings>()
                .insert_resource(Time::<Fixed>::from_hz(f64::from(MATCH_TICK_HZ)))
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                    17,
                )))
                .add_systems(FixedUpdate, crate::tick.run_if(can_tick))
                .add_plugins(Script::parse_at(body, true, Screen::Playing).unwrap());
            app.world_mut().spawn((
                Window::default(),
                bevy::window::CursorOptions::default(),
                PrimaryWindow,
            ));
            let mut pressed = false;
            let mut pressed_during_sleep_route = false;
            for _ in 0..1500 {
                app.update();
                let world = app.world();
                let keys = &world.resource::<ScriptDevice>().keys;
                let arrived = world.resource::<Game>().0.hero.position.xz().distance(goal) <= 0.45;
                if keys.just_pressed(KeyCode::KeyX) {
                    assert_eq!(arrived, !asynchronous);
                    pressed = true;
                    if !asynchronous {
                        break;
                    }
                }
                if keys.just_pressed(KeyCode::KeyY) {
                    assert!(!arrived);
                    pressed_during_sleep_route = true;
                }
                if asynchronous && keys.just_released(KeyCode::KeyX) {
                    assert!(arrived && pressed_during_sleep_route);
                    break;
                }
            }
            assert!(pressed);
            if asynchronous {
                assert!(pressed_during_sleep_route);
                assert!(
                    app.world()
                        .resource::<Game>()
                        .0
                        .hero
                        .position
                        .xz()
                        .distance(goal)
                        <= 0.45
                );
                assert!(
                    !app.world()
                        .resource::<ScriptDevice>()
                        .keys
                        .pressed(KeyCode::KeyX)
                );
            }
        }
    }
}
