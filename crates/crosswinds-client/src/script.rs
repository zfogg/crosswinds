use std::{collections::VecDeque, fs, path::PathBuf};

use bevy::{
    ecs::system::SystemParam,
    input::{
        ButtonState, InputSystems,
        keyboard::{Key, KeyboardInput, NativeKey},
        mouse::{MouseButtonInput, MouseMotion},
    },
    prelude::*,
    reflect::{
        Typed,
        enums::{DynamicEnum, DynamicVariant},
    },
    window::{CursorMoved, PrimaryWindow},
};
use clap::error::ErrorKind;

use crate::{Game, menu::Screen, screenshots};

mod scenario;
use scenario::{Goal, Objective, Target};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Instruction {
    Button(Button, Gesture),
    MouseMove(Vec2),
    Sleep(f64),
    Screenshot,
    Navigate { point: Vec2, wait: bool },
    JoinNavigation,
    Objective(Goal),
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

pub(crate) struct Script(Vec<Instruction>);

impl Script {
    pub(crate) fn from_args(args: &clap::ArgMatches) -> Result<Self, clap::Error> {
        if let Some(path) = args.get_one::<PathBuf>("script-file") {
            let body = fs::read_to_string(path).map_err(|err| {
                clap::Error::raw(
                    ErrorKind::Io,
                    format!("cannot read {}: {err}", path.display()),
                )
            })?;
            Self::parse(&body, false).map_err(|err| {
                screenshots::cli()
                    .error(ErrorKind::InvalidValue, format!("{}:{err}", path.display()))
            })
        } else if let Some(body) = args.get_one::<String>("script") {
            Self::parse(body, true).map_err(|err| {
                screenshots::cli().error(ErrorKind::InvalidValue, format!("--script:{err}"))
            })
        } else {
            Ok(Self(Vec::new()))
        }
    }

    fn parse(body: &str, inline: bool) -> Result<Self, String> {
        let separator = if inline { '|' } else { '\n' };
        let commands = body
            .trim_start_matches('\u{feff}')
            .split(separator)
            .enumerate()
            .filter_map(|(index, line)| {
                let line = line.split_once('#').map_or(line, |(code, _)| code).trim();
                (!line.is_empty())
                    .then(|| parse_instruction(line).map_err(|err| format!("{}: {err}", index + 1)))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if commands.is_empty() {
            return Err("1: no script commands".into());
        }
        Ok(Self(commands))
    }

    pub(crate) fn has_screenshots(&self) -> bool {
        self.0.contains(&Instruction::Screenshot)
    }
}

fn parse_instruction(line: &str) -> Result<Instruction, String> {
    let Some((command, value)) = line.split_once(':') else {
        return if line.eq_ignore_ascii_case("screenshot") {
            Ok(Instruction::Screenshot)
        } else {
            parse_button(line, key_code)
        };
    };
    match command.trim().to_ascii_lowercase().as_str() {
        "key" => parse_button(value, key_code),
        "mouse click" => parse_button(value, mouse_button),
        "mouse move" => parse_point(value, ["x", "y"]).map(Instruction::MouseMove),
        "navigate" => parse_navigation(value),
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
        "sleep" => {
            let seconds = value
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
                .ok_or("sleep needs finite, non-negative seconds")?;
            Ok(Instruction::Sleep(seconds))
        }
        _ => Err(format!("unknown command {command:?}")),
    }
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
    Ok(Instruction::Button(button, gesture))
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

fn parse_point(value: &str, axes: [&str; 2]) -> Result<Vec2, String> {
    let expected = || format!("expected {}=NUMBER {}=NUMBER", axes[0], axes[1]);
    let mut point = [None; 2];
    for field in value.split_whitespace() {
        let (axis, coordinate) = field.split_once('=').ok_or_else(expected)?;
        let axis = axes
            .iter()
            .position(|&candidate| candidate == axis)
            .ok_or_else(expected)?;
        let coordinate = coordinate
            .parse::<f32>()
            .ok()
            .filter(|number| number.is_finite())
            .ok_or("coordinates must be finite numbers")?;
        if point[axis].replace(coordinate).is_some() {
            return Err("each coordinate must occur once".into());
        }
    }
    match point {
        [Some(x), Some(y)] => Ok(Vec2::new(x, y)),
        _ => Err(expected()),
    }
}

#[derive(Resource)]
pub(crate) struct ScriptInput {
    commands: VecDeque<Instruction>,
    held: Vec<Button>,
    release: Option<Button>,
    wake: f64,
    pointer: Option<Vec2>,
    objective: Option<Objective>,
    navigation: Option<Objective>,
    wait_for_navigation: bool,
    pub(crate) active: bool,
}

impl Plugin for Script {
    fn build(&self, app: &mut App) {
        if !self.0.is_empty() {
            app.insert_resource(ScriptInput {
                commands: self.0.clone().into(),
                held: Vec::new(),
                release: None,
                wake: 0.0,
                pointer: None,
                objective: None,
                navigation: None,
                wait_for_navigation: false,
                active: true,
            })
            .add_systems(PreUpdate, play_script.before(InputSystems))
            .add_systems(
                FixedUpdate,
                scenario::drive_objective
                    .before(crate::tick)
                    .run_if(in_state(Screen::Playing)),
            );
        }
    }
}

#[derive(SystemParam)]
struct VirtualInput<'w> {
    keys: MessageWriter<'w, KeyboardInput>,
    buttons: MessageWriter<'w, MouseButtonInput>,
    motion: MessageWriter<'w, MouseMotion>,
    cursor: MessageWriter<'w, CursorMoved>,
}

impl VirtualInput<'_> {
    fn button(&mut self, window: Entity, button: Button, state: ButtonState) {
        match button {
            Button::Key(key_code) => {
                self.keys.write(KeyboardInput {
                    key_code,
                    logical_key: Key::Unidentified(NativeKey::Unidentified),
                    state,
                    text: None,
                    repeat: false,
                    window,
                });
            }
            Button::Mouse(button) => {
                self.buttons.write(MouseButtonInput {
                    button,
                    state,
                    window,
                });
            }
        }
    }
}

fn play_script(
    mut script: ResMut<ScriptInput>,
    clock: Res<Time<Real>>,
    screen: Res<State<Screen>>,
    game: Res<Game>,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    mut input: VirtualInput,
    mut captures: Option<ResMut<screenshots::CapturePlan>>,
) {
    if !script.active || *screen.get() == Screen::Loading {
        return;
    }
    let (entity, window) = *window;
    if let Some(button) = script.release.take() {
        script.held.retain(|&held| held != button);
        input.button(entity, button, ButtonState::Released);
        return;
    }
    if *screen.get() == Screen::LoadFailed {
        error!("game script stopped because Gale Reach could not load");
        script.commands.clear();
    }
    if (script.objective.is_some() || script.navigation.is_some())
        && *screen.get() != Screen::Playing
    {
        error!("game script stopped because the match ended or was paused");
        script.objective = None;
        script.navigation = None;
        script.commands.clear();
    }
    if (*screen.get() == Screen::Playing && game.0.time == 0.0)
        || clock.elapsed_secs_f64() < script.wake
        || script.objective.is_some()
        || (script.wait_for_navigation && script.navigation.is_some())
    {
        return;
    }
    match script.commands.pop_front() {
        Some(Instruction::Button(button, Gesture::Up)) => {
            script.held.retain(|&held| held != button);
            input.button(entity, button, ButtonState::Released);
        }
        Some(Instruction::Button(button, gesture)) => {
            if !script.held.contains(&button) {
                script.held.push(button);
            }
            input.button(entity, button, ButtonState::Pressed);
            if gesture == Gesture::Tap {
                script.release = Some(button);
            }
        }
        Some(Instruction::MouseMove(point)) => {
            if *screen.get() == Screen::Playing && !script.held.contains(&Button::Key(KeyCode::Tab))
            {
                let center = window.resolution.size() * 0.5;
                input.motion.write(MouseMotion {
                    delta: point - center,
                });
            } else {
                let delta = script.pointer.replace(point).map(|old| point - old);
                input.cursor.write(CursorMoved {
                    window: entity,
                    position: point,
                    delta,
                });
            }
        }
        Some(Instruction::Sleep(seconds)) => script.wake = clock.elapsed_secs_f64() + seconds,
        Some(Instruction::Screenshot) => {
            if let Some(captures) = captures.as_deref_mut() {
                captures.request_from_script();
            }
        }
        Some(Instruction::Navigate { point, wait }) if *screen.get() == Screen::Playing => {
            script.navigation = Some(Objective::new(Goal::Navigate(point), &game.0));
            script.wait_for_navigation = wait;
        }
        Some(Instruction::Navigate { .. }) => {
            error!("Game script failed to navigate: navigation requires an active match");
            script.commands.clear();
        }
        Some(Instruction::JoinNavigation) => script.wait_for_navigation = true,
        Some(Instruction::Objective(goal)) if *screen.get() == Screen::Playing => {
            script.objective = Some(Objective::new(goal, &game.0));
        }
        Some(Instruction::Objective(goal)) => {
            error!("Game script failed {goal:?}: objectives require an active match");
            script.commands.clear();
        }
        None if script.navigation.is_some() => {}
        None => {
            for button in script.held.drain(..) {
                input.button(entity, button, ButtonState::Released);
            }
            script.active = false;
            info!("Game script finished");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PlayerInput;
    use bevy::{input::InputPlugin, state::app::StatesPlugin, time::TimeUpdateStrategy};
    use crosswinds_sim::{HeroId, MATCH_TICK_HZ, MatchState};
    use std::time::Duration;

    #[test]
    fn parses_inline_and_file_commands() {
        let example = "Enter|PageUp|mouse move: x=100 y=200|mouse click: left|F4|3|key: w down|sleep: 5.2|key: w up|2|screenshot";
        let inline = Script::parse(example, true).unwrap();
        let file = Script::parse(&example.replace('|', "\r\n"), false).unwrap();
        assert_eq!(inline.0, file.0);
        assert_eq!(
            inline.0[1],
            Instruction::Button(Button::Key(KeyCode::PageUp), Gesture::Tap)
        );
        assert_eq!(inline.0[7], Instruction::Sleep(5.2));
        assert!(inline.has_screenshots());
        assert_eq!(
            Script::parse(
                "x|X|Spacebar|F12|mouse click: left down|mouse click: left up",
                true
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
                .insert_resource(Time::<Fixed>::from_hz(f64::from(MATCH_TICK_HZ)))
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                    17,
                )))
                .add_systems(FixedUpdate, crate::tick)
                .add_plugins(Script::parse(body, true).unwrap());
            app.world_mut().spawn((Window::default(), PrimaryWindow));
            let mut pressed = false;
            let mut pressed_during_sleep_route = false;
            for _ in 0..1500 {
                app.update();
                let world = app.world();
                let keys = world.resource::<ButtonInput<KeyCode>>();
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
                        .resource::<ButtonInput<KeyCode>>()
                        .pressed(KeyCode::KeyX)
                );
            }
        }
    }
}
