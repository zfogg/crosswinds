use std::{collections::VecDeque, path::Path};

use bevy::{
    ecs::{
        message::{MessageCursor, MessageUpdateSystems},
        system::SystemParam,
    },
    input::{
        ButtonState,
        keyboard::KeyboardInput,
        mouse::{MouseButtonInput, MouseMotion, MouseWheel},
    },
    picking::{Pickable, PickingSystems},
    prelude::*,
    window::{CursorMoved, CursorOptions, PrimaryWindow, WindowEvent},
};

use gotel::{
    opentelemetry::{KeyValue, metrics::Counter},
    process::Span,
};

use crate::{
    Game,
    action_recording::History,
    menu::{LiveMatch, Screen},
    net::Online,
    ui_style as style,
};

use super::{Button, Script, ScriptInput, VirtualInput, batch::LocalScripts};

const SCROLLBACK: usize = 256;
const HISTORY: usize = 64;
const INPUT_LIMIT: usize = 16 * 1024;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct FramePlayback;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct RouteInput;

pub(crate) struct ScriptConsole;

impl Plugin for ScriptConsole {
    fn build(&self, app: &mut App) {
        if let Some(meter) = gotel::process::meter("crosswinds") {
            app.insert_resource(ConsoleMetrics(
                meter.u64_counter("script.console.submissions").build(),
            ));
        }
        app.init_resource::<Interactive>()
            .init_resource::<Transcript>()
            .add_systems(Startup, spawn)
            .add_systems(OnExit(LiveMatch), release_match_input)
            .add_systems(
                First,
                route
                    .in_set(RouteInput)
                    .after(MessageUpdateSystems)
                    .before(PickingSystems::Input),
            )
            .add_systems(Update, render);
    }
}

#[derive(Resource)]
struct ConsoleMetrics(Counter<u64>);

#[derive(Resource, Default)]
pub(crate) struct Interactive {
    pub(super) runner: ScriptInput,
    pub(crate) open: bool,
    ctrl: [bool; 2],
    input: String,
    caret: usize,
    history: VecDeque<String>,
    recall: Option<usize>,
    draft: String,
    scroll: usize,
}

impl Interactive {
    pub(super) fn requested_speed(&self, screen: Screen) -> Option<super::speed::Speed> {
        (screen == Screen::Playing && self.runner.speed_override).then_some(self.runner.speed)
    }

    pub(crate) fn pointer(&self) -> Option<Vec2> {
        self.runner.pointer()
    }

    pub(crate) fn needs_device(&self) -> bool {
        self.runner.active || !self.runner.held.is_empty()
    }

    fn insert(&mut self, text: &str) {
        let text: String = text
            .chars()
            .filter(|c| !c.is_control())
            .scan(self.input.len(), |size, c| {
                *size += c.len_utf8();
                (*size <= INPUT_LIMIT).then_some(c)
            })
            .collect();
        self.input.insert_str(self.caret, &text);
        self.caret += text.len();
    }

    fn recall(&mut self, older: bool) {
        if self.history.is_empty() {
            return;
        }
        self.recall = if older {
            Some(match self.recall {
                Some(index) => index.saturating_sub(1),
                None => {
                    self.draft.clone_from(&self.input);
                    self.history.len() - 1
                }
            })
        } else {
            self.recall
                .and_then(|index| (index + 1 < self.history.len()).then_some(index + 1))
        };
        self.input.clone_from(match self.recall {
            Some(index) => &self.history[index],
            None => &self.draft,
        });
        self.caret = self.input.len();
    }

    fn edit(&mut self, key: &KeyboardInput) -> Option<String> {
        if key.state != ButtonState::Pressed {
            return None;
        }
        let left = self.input[..self.caret]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index);
        let right = self.caret
            + self.input[self.caret..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
        match key.key_code {
            KeyCode::Enter | KeyCode::NumpadEnter if !key.repeat => {
                self.caret = 0;
                self.recall = None;
                self.draft.clear();
                self.scroll = 0;
                let input = std::mem::take(&mut self.input);
                let line = input.trim();
                if line.is_empty() {
                    return None;
                }
                if self.history.back().is_none_or(|last| last != line) {
                    if self.history.len() == HISTORY {
                        self.history.pop_front();
                    }
                    self.history.push_back(line.into());
                }
                return Some(line.into());
            }
            KeyCode::ArrowUp => self.recall(true),
            KeyCode::ArrowDown if self.recall.is_some() => self.recall(false),
            KeyCode::ArrowLeft => self.caret = left,
            KeyCode::ArrowRight => self.caret = right,
            KeyCode::Home => self.caret = 0,
            KeyCode::End => self.caret = self.input.len(),
            KeyCode::PageUp => self.scroll = self.scroll.saturating_add(8),
            KeyCode::PageDown => self.scroll = self.scroll.saturating_sub(8),
            KeyCode::Backspace => {
                self.input.drain(left..self.caret);
                self.caret = left;
            }
            KeyCode::Delete => {
                self.input.drain(self.caret..right);
            }
            KeyCode::KeyV if self.ctrl.contains(&true) => {
                if let Ok(text) = arboard::Clipboard::new().and_then(|mut board| board.get_text()) {
                    self.insert(&text);
                }
            }
            _ if !self.ctrl.contains(&true) => {
                if let Some(text) = &key.text {
                    self.insert(text);
                }
            }
            _ => {}
        }
        None
    }
}

#[derive(Resource)]
pub(crate) struct Transcript {
    lines: VecDeque<String>,
}

impl Default for Transcript {
    fn default() -> Self {
        Self {
            lines: VecDeque::from(["Type help<Enter> for commands and examples.".into()]),
        }
    }
}

impl Transcript {
    pub(crate) fn push(&mut self, message: String) {
        for line in message.lines() {
            if self.lines.len() == SCROLLBACK {
                self.lines.pop_front();
            }
            self.lines.push_back(line.chars().take(512).collect());
        }
    }
}

fn directive(line: &str) -> Option<(&'static str, &str)> {
    let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    ["help", "start", "pause", "resume", "takeover"]
        .into_iter()
        .find(|name| word.eq_ignore_ascii_case(name))
        .map(|name| (name, rest.trim()))
}

pub(super) fn is_directive(line: &str) -> bool {
    directive(line).is_some() && !line.to_ascii_lowercase().starts_with("start game:")
}

pub(super) fn tick_commands(
    console: Option<Res<Interactive>>,
    screen: Res<State<Screen>>,
    online: Option<Res<Online>>,
) -> bool {
    console.is_some_and(|console| console.runner.active)
        && *screen.get() == Screen::Playing
        && !online.is_some_and(|online| online.round.is_some())
}

pub(super) fn frame_commands(
    console: Option<Res<Interactive>>,
    screen: Res<State<Screen>>,
    online: Option<Res<Online>>,
    captures: Option<Res<crate::screenshots::CapturePlan>>,
) -> bool {
    console.is_some_and(|console| {
        console.runner.active
            && (*screen.get() != Screen::Playing
                || online.is_some_and(|online| online.round.is_some())
                || captures.is_some_and(|captures| captures.script_captures_pending()))
    })
}

#[derive(SystemParam)]
struct Playback<'w, 's> {
    file: ResMut<'w, ScriptInput>,
    history: ResMut<'w, History>,
    batch: Option<ResMut<'w, LocalScripts>>,
    online: Option<ResMut<'w, Online>>,
    viewport: Local<'s, [u16; 2]>,
}

impl Playback<'_, '_> {
    fn submit(
        &mut self,
        line: &str,
        console: &mut Interactive,
        transcript: &mut Transcript,
        screen: Screen,
        now: f32,
        window: Entity,
        input: &mut VirtualInput,
    ) -> Result<(), String> {
        let live_online = self
            .online
            .as_ref()
            .is_some_and(|online| online.round.is_some());
        if let Some((verb, rest)) = directive(line) {
            if verb != "start" && !rest.is_empty() {
                return Err(format!("{verb} takes no arguments."));
            }
            match verb {
                "help" => {
                    let help = include_str!("console_help.txt");
                    transcript.push(help.into());
                    // Start at the introduction, with room for the first commands.
                    console.scroll = help.lines().count().saturating_sub(13);
                }
                "start" => {
                    if matches!(
                        screen,
                        Screen::Loading | Screen::OnlineLoading | Screen::Exiting
                    ) {
                        return Err("Wait for the current screen to finish loading.".into());
                    }
                    if self.file.active
                        || self.history.playing_tape()
                        || self.batch.as_ref().is_some_and(|batch| batch.pending())
                    {
                        return Err("A script is already active.".into());
                    }
                    let path = rest
                        .strip_prefix('"')
                        .and_then(|path| path.strip_suffix('"'))
                        .unwrap_or(rest);
                    if path.is_empty() || path.contains('"') {
                        return Err("Usage: start <path-to-script>".into());
                    }
                    let (path, body) = super::read_script_file(Path::new(path))
                        .map_err(|error| error.to_string())?;
                    let name = path
                        .file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy()
                        .into_owned();
                    if live_online {
                        let online = self.online.as_mut().unwrap();
                        if online.console_script.is_some() {
                            return Err("A hosted script is already active.".into());
                        }
                        online.run_script(vec![(0, body)], *self.viewport)?;
                        online.console_script = Some(name.clone());
                    } else {
                        let script = Script::parse_at(&body, false, screen)
                            .map_err(|error| format!("{}:{error}", path.display()))?;
                        if script.1.is_some() && screen != Screen::Title {
                            return Err("Start a recorded tape from the title screen.".into());
                        }
                        script.launch(&mut self.file, &mut self.history, screen);
                        self.file.name = Some(name.clone());
                    }
                    transcript.push(format!("Starting {name}."));
                }
                "pause" | "resume" => {
                    let pause = verb == "pause";
                    if self.file.active {
                        if pause {
                            if self.file.suspended_at.is_none() {
                                input.protected.clone_from(&console.runner.held);
                                for &button in &self.file.held {
                                    input.button(window, button, ButtonState::Released);
                                }
                                if let Some(button) = self.file.release.take() {
                                    self.file.held.retain(|held| *held != button);
                                }
                                self.file.suspended_at = Some(now);
                            }
                        } else if let Some(suspended_at) = self.file.suspended_at.take() {
                            self.file.defer_timers(now - suspended_at);
                            self.file.restore_held = true;
                        }
                    } else if let Some(batch) = self.batch.as_mut().filter(|batch| batch.active()) {
                        batch.set_paused(pause, now);
                    } else if self.history.playing_tape() {
                        self.history.console_paused = pause;
                    } else if let Some(online) = self
                        .online
                        .as_mut()
                        .filter(|online| online.console_script.is_some())
                    {
                        online.control_script(pause)?;
                        return Ok(());
                    } else {
                        return Err("There is no active script.".into());
                    }
                    transcript.push(
                        if pause {
                            "Playback paused."
                        } else {
                            "Playback resumed."
                        }
                        .into(),
                    );
                }
                "takeover" => {
                    if !self.history.replaying {
                        return Err("There is no recorded tape to take over.".into());
                    }
                    self.history.stop_replay();
                    transcript.push("Recorded playback ended. You control the match.".into());
                }
                _ => unreachable!(),
            }
            return Ok(());
        }

        if matches!(
            screen,
            Screen::Loading | Screen::OnlineLoading | Screen::Exiting
        ) {
            return Err("Wait for the current screen to finish loading.".into());
        }
        let Script(commands, tape, source) = Script::parse_source(line, true, screen, false)?;
        if tape.is_some() {
            return Err("Use start <path-to-recording> to play a recorded tape.".into());
        }
        if live_online
            && commands
                .iter()
                .any(|command| !super::session::online_interactive(command))
        {
            return Err(
                "Use start <path-to-script> on a debug host for this gameplay command.".into(),
            );
        }
        if self.history.playing_tape()
            && commands.iter().any(|command| {
                !matches!(
                    command,
                    super::Instruction::Screenshot
                        | super::Instruction::QuitGame
                        | super::Instruction::QuitCrosswinds
                )
            })
        {
            return Err(
                "Enter takeover to control the recorded match, or pause and resume the tape."
                    .into(),
            );
        }
        console.runner.commands.extend(commands);
        console.runner.source.extend(source);
        console.runner.active = true;
        Ok(())
    }
}

#[derive(SystemParam)]
struct PhysicalInput<'w> {
    keys: ResMut<'w, Messages<KeyboardInput>>,
    buttons: ResMut<'w, Messages<MouseButtonInput>>,
    motion: ResMut<'w, Messages<MouseMotion>>,
    wheel: ResMut<'w, Messages<MouseWheel>>,
    cursors: ResMut<'w, Messages<CursorMoved>>,
    raw: ResMut<'w, Messages<WindowEvent>>,
    pressed: ResMut<'w, ButtonInput<KeyCode>>,
    mouse: ResMut<'w, ButtonInput<MouseButton>>,
}

fn route(
    mut console: ResMut<Interactive>,
    mut transcript: ResMut<Transcript>,
    metrics: Option<Res<ConsoleMetrics>>,
    mut playback: Playback,
    mut devices: ParamSet<(PhysicalInput, VirtualInput)>,
    mut event_cursor: Local<MessageCursor<WindowEvent>>,
    mut windows: Query<(Entity, &Window, &mut CursorOptions), With<PrimaryWindow>>,
    screen: Res<State<Screen>>,
    game: Res<Game>,
    mut player_input: ResMut<crate::PlayerInput>,
) {
    let Ok((window, viewport, mut cursor)) = windows.single_mut() else {
        return;
    };
    let was_open = console.open;
    let mut toggled = false;
    let mut submissions = Vec::new();
    let mut physical = devices.p0();
    let mut forwarded = Vec::new();
    for event in event_cursor.read(&physical.raw) {
        if !matches!(
            event,
            WindowEvent::KeyboardInput(_)
                | WindowEvent::MouseButtonInput(_)
                | WindowEvent::MouseMotion(_)
                | WindowEvent::MouseWheel(_)
                | WindowEvent::CursorMoved(_)
                | WindowEvent::TouchInput(_)
        ) {
            forwarded.push(event.clone());
        }
        match event {
            WindowEvent::KeyboardInput(key) if key.window == window => {
                match key.key_code {
                    KeyCode::ControlLeft => console.ctrl[0] = key.state == ButtonState::Pressed,
                    KeyCode::ControlRight => console.ctrl[1] = key.state == ButtonState::Pressed,
                    _ => {}
                }
                if key.key_code == KeyCode::Backquote && console.ctrl.contains(&true) {
                    if key.state == ButtonState::Pressed && !key.repeat {
                        console.open = !console.open;
                        toggled = true;
                    }
                    continue;
                }
                if console.open
                    && let Some(line) = console.edit(key)
                {
                    submissions.push(line);
                }
            }
            WindowEvent::MouseWheel(wheel) if console.open && wheel.window == window => {
                let amount = if wheel.y > 0.0 { 3 } else { -3 };
                console.scroll = console.scroll.saturating_add_signed(amount);
            }
            WindowEvent::WindowFocused(event) if event.window == window && !event.focused => {
                console.ctrl = [false; 2];
            }
            _ => {}
        }
    }

    if toggled || was_open || console.open {
        physical.raw.clear();
        physical.raw.write_batch(forwarded);
        event_cursor.clear(&physical.raw);
        physical.keys.clear();
        physical.buttons.clear();
        physical.motion.clear();
        physical.wheel.clear();
        physical.cursors.clear();
    }
    if toggled {
        if console.open && !console.needs_device() && !playback.file.is_dispatching() {
            // Opening the editor cancels a physical ability preview, as releasing its
            // key through ButtonInput would otherwise commit the ground-target cast.
            player_input.held_ground_slots = [false; 4];
            player_input.placement = None;
        }
        for key in physical.pressed.get_pressed().copied().collect::<Vec<_>>() {
            let button = Button::Key(key);
            if !console.runner.held.contains(&button)
                && (playback.file.suspended_at.is_some() || !playback.file.held.contains(&button))
            {
                physical.pressed.reset(key);
            }
        }
        for key in physical.mouse.get_pressed().copied().collect::<Vec<_>>() {
            let button = Button::Mouse(key);
            if !console.runner.held.contains(&button)
                && (playback.file.suspended_at.is_some() || !playback.file.held.contains(&button))
            {
                physical.mouse.reset(key);
            }
        }
    }
    if console.open {
        crate::shoulder::set_cursor_capture(&mut cursor, false);
    }
    let mut input = devices.p1();
    input.device.fixed = false;
    *playback.viewport = crate::net::script_viewport(Some(viewport));
    for line in submissions {
        transcript.push(format!("> {line}"));
        let action = directive(&line).map_or("command", |(action, _)| action);
        let span = Span::start("script.console.submit");
        span.attribute("script.execution", "console");
        span.attribute("script.console.action", action);
        let result = playback.submit(
            &line,
            &mut console,
            &mut transcript,
            *screen.get(),
            game.0.time,
            window,
            &mut input,
        );
        let (outcome, reason) = match result {
            Ok(()) => ("accepted", None),
            Err(error) => {
                transcript.push(format!("Error: {error}"));
                ("rejected", Some("script.console.rejected"))
            }
        };
        if let Some(metrics) = &metrics {
            metrics.0.add(
                1,
                &[
                    KeyValue::new("script.console.action", action),
                    KeyValue::new("outcome", outcome),
                ],
            );
        }
        span.finish(outcome, reason);
    }
}

fn release_match_input(
    mut console: ResMut<Interactive>,
    file: Res<ScriptInput>,
    windows: Query<Entity, With<PrimaryWindow>>,
    mut input: VirtualInput,
) {
    if let Ok(window) = windows.single() {
        input.protected.clone_from(&file.held);
        input.device.fixed = false;
        super::release_inputs(&mut console.runner, &mut input, window);
    }
    console.runner.release = None;
    console.runner.pointer = None;
    console.runner.speed_override = false;
}

#[derive(Component)]
struct Panel;
#[derive(Component)]
struct Status;
#[derive(Component)]
struct Output;
#[derive(Component)]
pub(crate) struct ConsoleFont;
#[derive(Component)]
struct Prompt;

fn spawn(mut commands: Commands) {
    commands
        .spawn((
            Panel,
            Node {
                position_type: PositionType::Absolute,
                top: px(16),
                left: percent(3),
                width: percent(94),
                max_width: px(780),
                height: percent(52),
                min_height: px(128),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(12)),
                row_gap: px(8),
                border: UiRect::all(px(2)),
                ..default()
            },
            GlobalZIndex(100),
            BorderColor::all(style::RULE),
            BackgroundColor(style::INK),
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .with_children(|parent| {
            parent.spawn((
                Status,
                Text::new("Scripting Console"),
                TextFont::from_font_size(16.0),
                TextColor(style::CREAM),
                Pickable::IGNORE,
            ));
            parent
                .spawn((
                    Node {
                        flex_grow: 1.0,
                        min_height: px(0),
                        flex_direction: FlexDirection::Column,
                        justify_content: JustifyContent::End,
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_child((
                    Output,
                    ConsoleFont,
                    Text::new(""),
                    Node {
                        flex_shrink: 0.0,
                        ..default()
                    },
                    TextFont::from_font_size(14.0),
                    TextColor(Color::srgb_u8(190, 190, 190)),
                    Pickable::IGNORE,
                ));
            parent
                .spawn((
                    Node {
                        padding: UiRect::axes(px(8), px(5)),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    BackgroundColor(style::SURFACE),
                    Pickable::IGNORE,
                ))
                .with_child((
                    Prompt,
                    ConsoleFont,
                    Text::new(""),
                    TextFont::from_font_size(15.0),
                    TextColor(Color::srgb_u8(244, 244, 244)),
                    Pickable::IGNORE,
                ));
        });
}

fn render(
    console: Res<Interactive>,
    transcript: Res<Transcript>,
    playback: (
        Res<ScriptInput>,
        Res<History>,
        Option<Res<LocalScripts>>,
        Option<Res<Online>>,
    ),
    mut panel: Query<(&mut Visibility, &mut BorderColor), With<Panel>>,
    mut labels: Query<
        (&mut Text, Has<Status>, Has<Output>),
        Or<(With<Status>, With<Output>, With<Prompt>)>,
    >,
) {
    let Ok((mut visibility, mut border)) = panel.single_mut() else {
        return;
    };
    visibility.set_if_neq(if console.open {
        Visibility::Visible
    } else {
        Visibility::Hidden
    });
    if !console.open {
        return;
    }
    let (file, tape, batch, online) = playback;
    let source = if file.active {
        Some((
            file.name.as_deref().unwrap_or("Script"),
            file.suspended_at.is_some() || file.paused,
        ))
    } else if tape.playing_tape() {
        Some(("Recorded tape", tape.console_paused || file.paused))
    } else if let Some(batch) = batch.filter(|batch| batch.active()) {
        Some(("Multi-seat script", batch.paused()))
    } else {
        online.as_ref().and_then(|online| {
            online
                .console_script
                .as_deref()
                .map(|name| (name, online.console_script_paused))
        })
    };
    border.set_if_neq(BorderColor::all(if source.is_some() {
        Color::srgb(0.95, 0.30, 0.34)
    } else {
        style::RULE
    }));
    for (mut label, status, output) in &mut labels {
        if status {
            let status = match source {
                Some((name, true)) => format!("Paused  ·  {name}"),
                Some((name, false)) => format!("Running  ·  {name}"),
                None => "Scripting Console  ·  Ctrl + Backtick".into(),
            };
            label.set_if_neq(Text::new(status));
        } else if output {
            if transcript.is_changed() || console.is_changed() {
                let end = transcript
                    .lines
                    .len()
                    .saturating_sub(console.scroll.min(transcript.lines.len().saturating_sub(1)));
                let text = transcript
                    .lines
                    .range(end.saturating_sub(30)..end)
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join("\n");
                label.set_if_neq(Text::new(text));
            }
        } else if console.is_changed() {
            let left: String = console.input[..console.caret]
                .chars()
                .rev()
                .take(54)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let right: String = console.input[console.caret..]
                .chars()
                .take(54usize.saturating_sub(left.chars().count()))
                .collect();
            label.set_if_neq(Text::new(format!("> {left}|{right}")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::keyboard::Key;

    fn key(app: &mut App, key_code: KeyCode, text: Option<&str>, state: ButtonState) {
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        let event = KeyboardInput {
            key_code,
            logical_key: Key::Character(text.unwrap_or("").into()),
            text: text.map(Into::into),
            state,
            repeat: false,
            window,
        };
        app.world_mut().write_message(event.clone());
        app.world_mut()
            .write_message(WindowEvent::KeyboardInput(event));
    }

    fn toggle(app: &mut App) {
        key(app, KeyCode::ControlLeft, None, ButtonState::Pressed);
        key(app, KeyCode::Backquote, Some("`"), ButtonState::Pressed);
        key(app, KeyCode::ControlLeft, None, ButtonState::Released);
        app.update();
    }

    fn submit(app: &mut App, line: &str) {
        key(app, KeyCode::KeyX, Some(line), ButtonState::Pressed);
        key(app, KeyCode::Enter, None, ButtonState::Pressed);
        app.update();
    }

    #[test]
    fn help_and_level_follow_console_control_across_submissions() {
        let mut app = crate::script::headless::console_app(Script::empty());
        app.update();
        toggle(&mut app);
        assert!(app.world().resource::<Transcript>().lines[0].contains("help<Enter>"));
        submit(&mut app, "help");
        assert!(
            app.world()
                .resource::<Transcript>()
                .lines
                .iter()
                .any(|line| line.starts_with("level:"))
        );
        submit(&mut app, "new game: bot-match|level: up|player select: 3");
        for _ in 0..45 {
            app.update();
        }
        let controlled = |app: &App| {
            let game = &app.world().resource::<Game>().0;
            let hero = app
                .world()
                .resource::<super::super::ScriptSeats>()
                .controlled(game);
            assert_ne!(hero.instance, game.hero.instance);
            assert_eq!(game.hero.level, 2);
            hero.level
        };
        let initial = controlled(&app);
        submit(&mut app, "level: up");
        for _ in 0..4 {
            app.update();
        }
        assert_eq!(controlled(&app), initial + 1);
        submit(&mut app, "level: down");
        for _ in 0..4 {
            app.update();
        }
        assert_eq!(controlled(&app), initial);

        // skill level: up|down respects available skill points and refunds on down.
        submit(&mut app, "skill level: 1 up");
        for _ in 0..4 {
            app.update();
        }
        {
            use crosswinds_sim::Player;
            let game = &app.world().resource::<Game>().0;
            let hero = app
                .world()
                .resource::<super::super::ScriptSeats>()
                .controlled(game);
            assert!(hero.abilities().next().unwrap().1.rank >= 1);
        }
        let sp_before_down = {
            let game = &app.world().resource::<Game>().0;
            app.world()
                .resource::<super::super::ScriptSeats>()
                .controlled(game)
                .skill_points
        };
        submit(&mut app, "skill level: 1 down");
        for _ in 0..4 {
            app.update();
        }
        {
            let game = &app.world().resource::<Game>().0;
            let hero = app
                .world()
                .resource::<super::super::ScriptSeats>()
                .controlled(game);
            assert_eq!(hero.skill_points, sp_before_down + 1);
        }

        // Prevent level and skill level commands outside bot matches (e.g. practice drill).
        let mut practice = crate::practice::PracticeSession::default();
        let mut dummy_game = Game(crosswinds_sim::MatchState::new(
            crosswinds_sim::HeroId::Sable,
        ));
        practice.begin(
            crosswinds_sim::HeroId::Sable,
            crosswinds_sim::RandomSeed::from_u64(0),
            &mut dummy_game,
        );
        app.world_mut().insert_resource(practice);
        let level_before = controlled(&app);
        submit(&mut app, "level: up");
        for _ in 0..4 {
            app.update();
        }
        assert_eq!(controlled(&app), level_before);
        submit(&mut app, "skill level: 1 up");
        for _ in 0..4 {
            app.update();
        }
        assert!(
            app.world()
                .resource::<Transcript>()
                .lines
                .iter()
                .any(|line| line.contains("only allowed in bot matches"))
        );
    }

    #[test]
    fn console_uses_title_commands_and_contains_physical_keyboard_input() {
        let mut app = crate::script::headless::console_app(Script::empty());
        app.update();
        toggle(&mut app);
        assert!(app.world().resource::<Interactive>().open);
        assert_eq!(
            *app.world().resource::<State<Screen>>().get(),
            Screen::Title
        );
        submit(&mut app, "key: w down");
        assert!(
            app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyW)
        );
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyX)
        );
        submit(&mut app, "key: w up");
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyW)
        );
        submit(&mut app, "Enter");
        for _ in 0..40 {
            app.update();
        }
        assert_eq!(
            *app.world().resource::<State<Screen>>().get(),
            Screen::Heroes
        );
        assert!(app.world().resource::<Interactive>().open);
        toggle(&mut app);
        assert!(!app.world().resource::<Interactive>().open);
    }

    #[test]
    fn console_preserves_virtual_mouse_clicks_and_consumes_physical_clicks() {
        let mut app = crate::script::headless::console_app(Script::empty());
        app.update();
        toggle(&mut app);
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        let mut observed = app
            .world()
            .resource::<Messages<WindowEvent>>()
            .get_cursor_current();
        let physical = MouseButtonInput {
            button: MouseButton::Right,
            state: ButtonState::Pressed,
            window,
        };
        app.world_mut().write_message(physical);
        app.world_mut()
            .write_message(WindowEvent::MouseButtonInput(physical));
        submit(&mut app, "mouse move: x=20 y=35|mouse click: left");
        app.update();
        let mut saw_move = false;
        let mut saw_press = false;
        for _ in 0..4 {
            for event in observed.read(app.world().resource::<Messages<WindowEvent>>()) {
                match event {
                    WindowEvent::CursorMoved(event) => {
                        saw_move |= event.position == Vec2::new(20.0, 35.0)
                    }
                    WindowEvent::MouseButtonInput(event) => {
                        assert_ne!(event.button, MouseButton::Right);
                        saw_press |= event.button == MouseButton::Left
                            && event.state == ButtonState::Pressed;
                    }
                    _ => {}
                }
            }
            app.update();
        }
        assert!(saw_move && saw_press);
    }

    #[test]
    fn interactive_taps_while_a_file_is_waiting_for_navigation() {
        let file = Script::parse(
            "new game: bot-match|navigate: x=-161.256 y=-58.189|assert: player=self: alive",
            true,
        )
        .unwrap();
        let mut app = crate::script::headless::console_app(file);
        for _ in 0..45 {
            app.update();
        }
        assert!(app.world().resource::<ScriptInput>().navigation.is_some());
        toggle(&mut app);
        submit(&mut app, "mouse click: left");
        assert!(
            app.world()
                .resource::<super::super::ScriptDevice>()
                .mouse
                .pressed(MouseButton::Left)
        );
        assert!(app.world().resource::<ScriptInput>().navigation.is_some());
        app.update();
        assert!(
            !app.world()
                .resource::<super::super::ScriptDevice>()
                .mouse
                .pressed(MouseButton::Left)
        );
        submit(&mut app, "pause");
        let time = app.world().resource::<Game>().0.time;
        for _ in 0..12 {
            app.update();
        }
        assert!(app.world().resource::<Game>().0.time > time);
        assert!(app.world().resource::<ScriptInput>().suspended_at.is_some());
        submit(&mut app, "resume");
        let file = app.world().resource::<ScriptInput>();
        assert!(file.suspended_at.is_none());
        assert!(file.navigation.is_some());
        assert!(
            app.world()
                .resource::<Transcript>()
                .lines
                .iter()
                .any(|line| line.contains("Script:2  navigate"))
        );
    }

    #[test]
    fn starts_a_named_file_with_spaces_in_its_path() {
        let mut app = crate::script::headless::console_app(Script::empty());
        app.update();
        toggle(&mut app);
        let path = std::env::temp_dir().join(format!(
            "Crosswinds script {}.crosswinds-script",
            uuid::Uuid::new_v4()
        ));
        std::fs::write(&path, "new game: bot-match\nsleep: 10\n").unwrap();
        submit(&mut app, &format!("start \"{}\"", path.display()));
        std::fs::remove_file(&path).unwrap();
        let file = app.world().resource::<ScriptInput>();
        assert!(file.active);
        assert_eq!(
            file.name.as_deref(),
            path.file_name().and_then(|name| name.to_str())
        );
    }

    #[test]
    fn console_directives_are_not_file_instructions() {
        for directive in [
            r"start C:\My Scripts\test.crosswinds-script",
            "pause",
            "resume",
            "takeover",
        ] {
            assert!(is_directive(directive));
            assert!(
                Script::parse(&format!("new game: bot-match|{directive}"), true)
                    .err()
                    .unwrap()
                    .contains("console")
            );
        }
        assert!(!is_directive("key: Pause"));
    }
}
