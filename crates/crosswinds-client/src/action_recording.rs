use std::{
    collections::{BTreeMap, VecDeque},
    fs, io,
    path::{Path, PathBuf},
};

use bevy::{
    input::ButtonState,
    prelude::*,
    state::state::{StateTransitionEvent, StateTransitionSystems},
    tasks::{Task, block_on, poll_once},
    window::{PrimaryWindow, WindowEvent},
};
use chrono::{DateTime, Utc};
use crosswinds_protocol::{GameplayEvent, MatchId, NetEntityId, PlayerId, Snapshot};
use crosswinds_sim::{HeroId, HeroInstanceId, MatchCommand, MatchState, RandomSeed};
use serde::{Deserialize, Serialize};

use crate::{
    Game, PlayerInput, PreviousPositions, ShoulderLook,
    menu::Screen,
    script::{ScriptInput, ScriptSeats},
};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct Frame {
    pub(crate) look: ShoulderLook,
    pub(crate) commands: Vec<MatchCommand>,
}

impl Frame {
    fn valid(&self) -> bool {
        self.look.is_finite()
            && self.commands.iter().all(|command| match command {
                MatchCommand::Move { direction }
                | MatchCommand::Face { direction }
                | MatchCommand::Aim { direction }
                | MatchCommand::AimAt { point: direction } => {
                    direction.iter().all(|value| value.is_finite())
                }
                MatchCommand::Rematch => false,
                _ => true,
            })
    }
}

#[derive(Clone, Debug)]
struct Action {
    at: DateTime<Utc>,
    text: String,
}

#[derive(Clone, Debug)]
struct RecordedFrame {
    actions: Vec<Action>,
    frame: Frame,
}

/// Fixed fallback seed used when replaying or seeking legacy tapes recorded
/// before `seed:` headers were written.
const LEGACY_TAPE_SEED: RandomSeed = RandomSeed::from_u64(0);

#[derive(Clone, Debug)]
pub(crate) struct Tape {
    hero: HeroId,
    seed: Option<u64>,
    frames: Vec<RecordedFrame>,
}

impl Tape {
    fn replay_seed(&self) -> RandomSeed {
        self.seed.map_or(LEGACY_TAPE_SEED, RandomSeed::from_u64)
    }

    fn new_match(&self) -> MatchState {
        MatchState::new_with_seed(self.hero, self.replay_seed())
    }

    pub(crate) fn parse(body: &str) -> Result<Self, String> {
        let mut lines = body.lines().enumerate().filter_map(|(index, line)| {
            let line = line.split_once('#').map_or(line, |(code, _)| code).trim();
            (!line.is_empty()).then_some((index + 1, line))
        });
        let (_, header) = lines.next().ok_or("recording is empty")?;
        let hero = header
            .strip_prefix("record: ")
            .and_then(HeroId::from_slug)
            .ok_or("1: record expects a valid hero name")?;
        let mut seed = None;
        let mut frames = Vec::new();
        let mut reading = false;
        let mut actions = Vec::new();
        for (line, command) in lines {
            if let Some(value) = command.strip_prefix("seed: ") {
                if reading || !frames.is_empty() || seed.is_some() {
                    return Err(format!(
                        "{line}: seed must appear once before the first tick"
                    ));
                }
                seed = Some(
                    value
                        .parse()
                        .map_err(|_| format!("{line}: seed expects an unsigned 64-bit integer"))?,
                );
            } else if let Some(value) = command.strip_prefix("tick: ") {
                if reading || value.parse::<usize>().ok() != Some(frames.len() + 1) {
                    return Err(format!("{line}: expected tick {}", frames.len() + 1));
                }
                reading = true;
            } else if let Some(value) = command.strip_prefix("frame: ").filter(|_| reading) {
                let frame: Frame =
                    ron::from_str(value).map_err(|error| format!("{line}: {error}"))?;
                if !frame.valid() {
                    return Err(format!("{line}: invalid input frame"));
                }
                frames.push(RecordedFrame {
                    actions: std::mem::take(&mut actions),
                    frame,
                });
                reading = false;
            } else if let Some(value) = command.strip_prefix("event: ").filter(|_| reading) {
                let (at, text) = value
                    .split_once(' ')
                    .ok_or_else(|| format!("{line}: expected timestamp and input"))?;
                let at = at
                    .parse()
                    .map_err(|_| format!("{line}: expected UTC timestamp"))?;
                actions.push(Action {
                    at,
                    text: text.into(),
                });
            } else {
                return Err(format!("{line}: expected a tick or a recording frame"));
            }
        }
        if reading || frames.is_empty() {
            return Err("recording must contain complete ticks".into());
        }
        Ok(Self { hero, seed, frames })
    }

    fn write(&self, mut output: impl io::Write) -> io::Result<()> {
        let hero = self.hero.kit().slug();
        writeln!(output, "record: {hero}")?;
        if let Some(seed) = self.seed {
            writeln!(output, "seed: {seed}")?;
        }
        for (i, RecordedFrame { actions, frame }) in self.frames.iter().enumerate() {
            writeln!(output, "tick: {}", i + 1)?;
            for action in actions {
                writeln!(output, "event: {} {}", action.at.to_rfc3339(), action.text)?;
            }
            writeln!(
                output,
                "frame: {}",
                ron::to_string(frame).map_err(io::Error::other)?
            )?;
        }
        output.flush()
    }
}

#[derive(Default, Resource)]
pub(crate) struct History {
    tape: Option<Tape>,
    queued: Vec<Action>,
    pub(crate) rows: BTreeMap<u8, Vec<String>>,
    pub(crate) revision: u64,
    pending: Option<Tape>,
    seek: Option<Task<IndexedReplay>>,
    prepared: Option<IndexedReplay>,
    playback: VecDeque<RecordedFrame>,
    pub(crate) replaying: bool,
    pub(crate) console_paused: bool,
    console_tick: u64,
    #[cfg(debug_assertions)]
    pub(crate) replay_status: ReplayStatus,
    native_match: bool,
    online_match: Option<MatchId>,
    online_tick: u64,
    online_event: Option<(u64, u16)>,
    online_positions: BTreeMap<u8, ([f32; 3], Option<crosswinds_protocol::AbilitySlot>)>,
}

struct IndexedReplay {
    game: MatchState,
    look: ShoulderLook,
    playback: VecDeque<RecordedFrame>,
    elapsed_ticks: usize,
}

fn replay_from(tape: Tape, tick: usize) -> IndexedReplay {
    let mut game = tape.new_match();
    let mut look = ShoulderLook::for_spawn(game.hero.facing.to_array());
    let mut playback = VecDeque::from(tape.frames);
    let elapsed_ticks = tick.saturating_sub(1).min(playback.len());
    for record in playback.drain(..elapsed_ticks) {
        look = record.frame.look;
        game.step(record.frame.commands);
    }
    IndexedReplay {
        game,
        look,
        playback,
        elapsed_ticks,
    }
}

#[cfg(debug_assertions)]
#[derive(Default)]
pub(crate) struct ReplayStatus {
    pub(crate) tick: u64,
    pub(crate) command_tick: u64,
    pub(crate) command: String,
}

impl History {
    pub(crate) fn stage(&mut self, tape: Tape) {
        self.seek = None;
        self.pending = Some(tape);
    }

    #[cfg(debug_assertions)]
    pub(crate) fn stage_tick(&mut self, tick: usize) -> bool {
        let Some(tape) = self
            .tape
            .as_ref()
            .filter(|tape| (1..=tape.frames.len()).contains(&tick))
        else {
            return false;
        };
        let tape = tape.clone();
        self.seek = Some(
            bevy::tasks::AsyncComputeTaskPool::get().spawn(async move { replay_from(tape, tick) }),
        );
        true
    }

    pub(crate) fn capture(
        &mut self,
        game: &MatchState,
        look: &ShoulderLook,
        commands: &[MatchCommand],
        scripted: bool,
    ) {
        if game.time == 0.0 {
            self.online_match = None;
            self.native_match = !scripted;
            if self.native_match {
                self.rows.clear();
                self.revision += 1;
                self.tape = Some(Tape {
                    hero: game.hero.definition.id,
                    seed: Some(game.random_seed().as_u64()),
                    frames: Vec::new(),
                });
            }
        }
        if !self.native_match || game.outcome != crosswinds_sim::MatchOutcome::InProgress {
            self.queued.clear();
            return;
        }
        let Some(tape) = &mut self.tape else { return };
        let tick = tape.frames.len() + 1;
        let actions = std::mem::take(&mut self.queued);
        for action in &actions {
            push_row(&mut self.rows, game.hero.instance, tick as u64, action);
        }
        if !actions.is_empty() {
            self.revision += 1;
        }
        tape.frames.push(RecordedFrame {
            actions,
            frame: Frame {
                look: look.clone(),
                commands: commands.into(),
            },
        });
    }

    pub(crate) fn observe(&mut self, game: &MatchState) {
        if !self.native_match {
            return;
        }
        let tick = self.tape.as_ref().map_or(0, |tape| tape.frames.len()) as u64;
        let now = Utc::now();
        for &(actor, command) in game.recent_actions() {
            if actor != game.hero.instance {
                self.observe_action(actor, tick, now, describe_command(command));
            }
        }
    }

    pub(crate) fn observe_action(
        &mut self,
        actor: HeroInstanceId,
        tick: u64,
        at: DateTime<Utc>,
        text: String,
    ) {
        push_row(&mut self.rows, actor, tick, &Action { at, text });
        self.revision += 1;
    }

    pub(crate) fn observe_online(
        &mut self,
        snapshot: &Snapshot,
        local: PlayerId,
        input_tick: Option<u64>,
    ) {
        if self.online_match != Some(snapshot.match_id) || snapshot.tick < self.online_tick {
            self.online_match = Some(snapshot.match_id);
            self.online_tick = 0;
            self.online_event = None;
            self.online_positions.clear();
            self.rows.clear();
            self.revision += 1;
        }
        if let Some(tick) = input_tick {
            let actor = HeroInstanceId(local.0);
            for action in self.queued.drain(..) {
                push_row(&mut self.rows, actor, tick, &action);
                self.revision += 1;
            }
        }
        if snapshot.tick <= self.online_tick {
            return;
        }
        self.online_tick = snapshot.tick;
        let now = Utc::now();
        for hero in &snapshot.heroes {
            if hero.player == local || hero.vitals.is_none() {
                self.online_positions.remove(&hero.player.0);
                continue;
            }
            let actor = HeroInstanceId(hero.player.0);
            let cast = hero.cast.map(|cast| cast.slot);
            let Some((position, previous_cast)) =
                self.online_positions.insert(actor.0, (hero.position, cast))
            else {
                continue;
            };
            if position != hero.position {
                let [x, y, z] = hero.position;
                self.observe_action(
                    actor,
                    snapshot.tick,
                    now,
                    format!("Move  {x:.2}, {y:.2}, {z:.2}"),
                );
            }
            if cast != previous_cast
                && let Some(cast) = cast
            {
                self.observe_action(actor, snapshot.tick, now, format!("Cast  {cast:?}"));
            }
        }
        for event in &snapshot.events {
            let id = (event.tick, event.ordinal);
            if self.online_event.is_some_and(|last| id <= last) {
                continue;
            }
            self.online_event = Some(id);
            if let GameplayEvent::Attack {
                source: NetEntityId::Hero(player),
                ..
            } = event.effect
                && player != local
                && snapshot
                    .heroes
                    .iter()
                    .any(|hero| hero.player == player && hero.vitals.is_some())
            {
                self.observe_action(
                    HeroInstanceId(player.0),
                    event.tick,
                    now,
                    "Basic attack".into(),
                );
            }
        }
    }

    pub(crate) fn next_frame(
        &mut self,
        console: Option<&mut crate::script::console::Transcript>,
    ) -> Option<Frame> {
        let record = self.playback.pop_front()?;
        self.console_tick += 1;
        if let Some(console) = console {
            for action in &record.actions {
                console.push(format!("Tape tick {}  {}", self.console_tick, action.text));
            }
            if self.playback.is_empty() {
                console.push("Recorded playback finished.".into());
            }
        }
        #[cfg(debug_assertions)]
        {
            self.replay_status.tick += 1;
            if let Some(action) = record.actions.last() {
                self.replay_status.command.clone_from(&action.text);
                self.replay_status.command_tick = self.replay_status.tick;
            }
        }
        if self.playback.is_empty() {
            info!("Recorded match finished. Press a key or click to resume.");
        }
        Some(record.frame)
    }

    pub(crate) fn playing_tape(&self) -> bool {
        self.replaying && !self.playback.is_empty()
    }

    pub(crate) fn stop_replay(&mut self) {
        self.playback.clear();
        self.replaying = false;
        self.console_paused = false;
    }

    pub(crate) fn has_recording(&self) -> bool {
        self.tape
            .as_ref()
            .is_some_and(|tape| !tape.frames.is_empty())
    }

    pub(crate) fn export(&self, directory: &Path) -> io::Result<PathBuf> {
        let tape = self
            .tape
            .as_ref()
            .filter(|tape| !tape.frames.is_empty())
            .ok_or_else(|| io::Error::other("Play a Bot Match to record a script."))?;
        fs::create_dir_all(directory)?;
        let output = directory.join(crate::capture_file::name(
            "actions",
            crate::script::FILE_EXTENSION,
        ));
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&output)?;
        if let Err(error) = tape.write(io::BufWriter::new(file)) {
            let _ = fs::remove_file(&output);
            return Err(error);
        }
        Ok(output)
    }
}

fn push_row(
    rows: &mut BTreeMap<u8, Vec<String>>,
    actor: HeroInstanceId,
    tick: u64,
    action: &Action,
) {
    rows.entry(actor.0).or_default().push(format!(
        "{}  Tick {tick}  {}",
        action.at.format("%Y-%m-%d %H:%M:%S%.3fZ"),
        action.text,
    ));
}

fn describe_command(command: MatchCommand) -> String {
    let vector = |label, [x, y, z]: [f32; 3]| format!("{label} ({x:.3}, {y:.3}, {z:.3})");
    match command {
        MatchCommand::Move { direction } => vector("Move", direction),
        MatchCommand::Face { direction } => vector("Face", direction),
        MatchCommand::Aim { direction } => vector("Aim", direction),
        MatchCommand::AimAt { point } => vector("Aim at", point),
        MatchCommand::BasicAttack => "Basic attack".into(),
        MatchCommand::Cast { ability } => format!("Cast {ability:?}"),
        MatchCommand::RankUp { ability } => format!("Rank up {ability:?}"),
        MatchCommand::Recall => "Recall".into(),
        MatchCommand::BuyItem { item } => format!("Buy item {}", item.0),
        MatchCommand::SellItem { slot } => format!("Sell item slot {slot}"),
        MatchCommand::SelectRelic { relic } => format!("Select relic {relic:?}"),
        MatchCommand::UseRelic => "Use relic".into(),
        MatchCommand::Rematch => "Rematch".into(),
    }
}

pub(crate) struct ActionRecording;

pub(crate) fn accepting_live_input(history: Option<Res<History>>) -> bool {
    !history.is_some_and(|history| history.replaying)
}

impl Plugin for ActionRecording {
    fn build(&self, app: &mut App) {
        app.init_resource::<History>()
            .add_systems(
                PreUpdate,
                (start, record_window_input)
                    .chain()
                    .after(crate::script::console::FramePlayback),
            )
            .add_systems(
                StateTransition,
                apply_playback.in_set(StateTransitionSystems::TransitionSchedules),
            );
    }
}

fn start(
    mut history: ResMut<History>,
    screen: Res<State<Screen>>,
    mut next: ResMut<NextState<Screen>>,
) {
    if matches!(
        *screen.get(),
        Screen::Loading | Screen::LoadFailed | Screen::Exiting
    ) || history.prepared.is_some()
    {
        return;
    }
    if !matches!(screen.get(), Screen::Debug(..)) {
        history.seek = None;
    }
    let replay = if let Some(tape) = history.pending.take() {
        info!(hero = ?tape.hero, ticks = tape.frames.len(), "Starting recorded match");
        replay_from(tape, 1)
    } else if let Some(task) = &mut history.seek
        && let Some(replay) = block_on(poll_once(task))
    {
        history.seek = None;
        replay
    } else {
        return;
    };
    history.prepared = Some(replay);
    next.set(Screen::Playing);
}

fn apply_playback(
    mut events: MessageReader<StateTransitionEvent<Screen>>,
    mut history: ResMut<History>,
    (mut game, mut look, mut previous): (
        ResMut<Game>,
        ResMut<ShoulderLook>,
        ResMut<PreviousPositions>,
    ),
    (mut input, mut seats): (ResMut<PlayerInput>, ResMut<ScriptSeats>),
) {
    let Some(entered) = events.read().last().map(|event| event.entered) else {
        return;
    };
    let Some(replay) = history
        .prepared
        .take()
        .filter(|_| entered == Some(Screen::Playing))
    else {
        return;
    };
    let IndexedReplay {
        game: restored,
        look: restored_look,
        playback,
        elapsed_ticks: _elapsed_ticks,
    } = replay;
    game.0 = restored;
    *look = restored_look;
    *previous = crate::positions(&game.0);
    *input = PlayerInput::default();
    *seats = ScriptSeats::default();
    history.queued.clear();
    history.native_match = false;
    history.playback = playback;
    history.replaying = true;
    history.console_paused = false;
    history.console_tick = _elapsed_ticks as u64;
    #[cfg(debug_assertions)]
    {
        history.replay_status = ReplayStatus {
            tick: _elapsed_ticks as u64,
            ..default()
        };
    }
}

fn record_window_input(
    console: Option<Res<crate::script::console::Interactive>>,
    mut history: ResMut<History>,
    mut events: MessageReader<WindowEvent>,
    screen: Res<State<Screen>>,
    window: Query<Entity, With<PrimaryWindow>>,
    script: Res<ScriptInput>,
) {
    let Ok(window) = window.single() else {
        events.clear();
        return;
    };
    if console.is_some_and(|console| console.open) {
        events.clear();
        return;
    }
    if history.replaying && history.playback.is_empty() {
        for event in events.read() {
            if matches!(event, WindowEvent::KeyboardInput(key)
                if key.window == window && key.state == ButtonState::Pressed && !key.repeat)
                || matches!(event, WindowEvent::MouseButtonInput(button)
                    if button.window == window && button.state == ButtonState::Pressed)
            {
                history.replaying = false;
            }
        }
        return;
    }
    if !screen.get().match_is_live() || history.replaying || script.active {
        events.clear();
        return;
    }
    let state = |state| {
        if state == ButtonState::Pressed {
            "down"
        } else {
            "up"
        }
    };
    for event in events.read() {
        let text = match event {
            WindowEvent::KeyboardInput(key) if key.window == window && !key.repeat => {
                format!("key: {:?} {}", key.key_code, state(key.state))
            }
            WindowEvent::MouseButtonInput(button) if button.window == window => {
                format!(
                    "mouse click: {} {}",
                    format!("{:?}", button.button).to_lowercase(),
                    state(button.state)
                )
            }
            WindowEvent::MouseMotion(motion) => {
                format!("mouse delta: x={} y={}", motion.delta.x, motion.delta.y)
            }
            WindowEvent::CursorMoved(cursor) if cursor.window == window => format!(
                "mouse move: x={} y={}",
                cursor.position.x, cursor.position.y
            ),
            WindowEvent::MouseWheel(wheel) if wheel.window == window => {
                format!("scroll: x={} y={} {:?}", wheel.x, wheel.y, wheel.unit)
            }
            WindowEvent::WindowFocused(focus) if focus.window == window => {
                format!("focus: {}", focus.focused)
            }
            _ => continue,
        };
        if matches!(
            *screen.get(),
            Screen::Debug(crate::menu::DebugOrigin::Match, _)
        ) {
            continue;
        }
        history.queued.push(Action {
            at: Utc::now(),
            text,
        });
    }
}

pub(crate) fn scripts_directory() -> io::Result<PathBuf> {
    dirs::data_local_dir()
        .map(|base| base.join("crosswinds").join("scripts"))
        .ok_or_else(|| io::Error::other("Crosswinds app data directory is unavailable"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{
        input::{
            keyboard::{Key, KeyboardInput, NativeKey},
            mouse::{MouseButtonInput, MouseMotion},
        },
        state::app::StatesPlugin,
        window::CursorMoved,
    };
    use crosswinds_sim::AbilityId;

    fn game_app(hero: HeroId) -> (App, Entity) {
        let state = MatchState::new(hero);
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .insert_state(Screen::Playing)
            .insert_resource(crate::positions(&state))
            .insert_resource(ShoulderLook::for_spawn(state.hero.facing.to_array()))
            .insert_resource(Game(state))
            .init_resource::<PlayerInput>()
            .init_resource::<ScriptInput>()
            .init_resource::<ScriptSeats>()
            .add_message::<WindowEvent>()
            .add_plugins(ActionRecording)
            .add_systems(FixedUpdate, crate::tick);
        let window = app.world_mut().spawn(PrimaryWindow).id();
        (app, window)
    }

    fn raw_key(window: Entity, state: ButtonState) -> WindowEvent {
        WindowEvent::KeyboardInput(KeyboardInput {
            key_code: KeyCode::KeyW,
            logical_key: Key::Unidentified(NativeKey::Unidentified),
            state,
            text: None,
            repeat: false,
            window,
        })
    }

    #[test]
    fn exported_match_replays_every_tick_with_exact_camera_and_gameplay() {
        let (mut app, window) = game_app(HeroId::Brann);
        let mut expected = Vec::new();
        for tick in 0..360 {
            let world = app.world_mut();
            if tick == 0 || tick == 100 {
                let state = if tick == 0 {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                };
                world.write_message(raw_key(window, state));
            }
            if tick == 2 || tick == 16 {
                let state = if tick == 2 {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                };
                world.write_message(WindowEvent::MouseButtonInput(MouseButtonInput {
                    button: MouseButton::Left,
                    state,
                    window,
                }));
            }
            if tick == 3 {
                world.write_message(WindowEvent::MouseMotion(MouseMotion {
                    delta: Vec2::new(0.125, -0.0625),
                }));
                world.write_message(WindowEvent::CursorMoved(CursorMoved {
                    window,
                    position: Vec2::new(571.125, 231.0625),
                    delta: None,
                }));
            }
            let mut look = world.resource_mut::<ShoulderLook>();
            look.face_script_direction(Vec3::new(1.0, 0.1, 0.2 + tick as f32 / 100.0));
            look.settle_script_turn(1.0 / 60.0);
            let facing = look.heading() * Vec3::NEG_Z;
            let mut input = world.resource_mut::<PlayerInput>();
            input.facing = facing;
            input.movement = if tick < 100 { facing } else { Vec3::ZERO };
            if tick == 2 {
                input.pending.push(MatchCommand::BasicAttack);
            }
            if tick == 108 {
                input.pending.push(MatchCommand::Cast {
                    ability: AbilityId::BrannShoulderCharge,
                });
            }
            world.run_schedule(PreUpdate);
            world.run_schedule(FixedUpdate);
            let game = &world.resource::<Game>().0;
            expected.push((
                game.time,
                game.hero.position,
                game.hero.mana,
                game.enemy.position,
            ));
        }
        let history = app.world().resource::<History>();
        let tape = history.tape.as_ref().unwrap();
        let directory =
            std::env::temp_dir().join(format!("crosswinds-export-test-{}", uuid::Uuid::new_v4()));
        let file = history.export(&directory).unwrap();
        assert_eq!(file.extension().unwrap(), "crosswinds-script");
        let script_text = fs::read_to_string(&file).unwrap();
        fs::remove_file(file).unwrap();
        fs::remove_dir(directory).unwrap();
        let restored = Tape::parse(&script_text).unwrap();
        assert_eq!(restored.frames.len(), 360);
        for (recorded, replay) in tape.frames.iter().zip(&restored.frames) {
            assert_eq!(recorded.frame, replay.frame);
        }
        let actions = |tick: usize| {
            restored.frames[tick - 1]
                .actions
                .iter()
                .map(|action| action.text.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(actions(1), ["key: KeyW down"]);
        assert_eq!(actions(3), ["mouse click: left down"]);
        assert_eq!(
            actions(4),
            [
                "mouse delta: x=0.125 y=-0.0625",
                "mouse move: x=571.125 y=231.0625"
            ]
        );
        assert_eq!(actions(17), ["mouse click: left up"]);
        assert_eq!(actions(101), ["key: KeyW up"]);
        assert!(!history.rows[&app.world().resource::<Game>().0.enemy.instance.0].is_empty());

        let (mut playback, _) = game_app(HeroId::Sable);
        let script = crate::script::Script::parse_at(&script_text, false, Screen::Title).unwrap();
        playback
            .world_mut()
            .resource_scope(|world, mut history: Mut<History>| {
                script.launch(
                    &mut world.resource_mut::<ScriptInput>(),
                    &mut history,
                    Screen::Playing,
                );
            });
        playback.world_mut().run_schedule(PreUpdate);
        assert_eq!(
            playback.world().resource::<Game>().0.hero.definition.id,
            HeroId::Sable
        );
        playback.world_mut().run_schedule(StateTransition);
        // Simulate a slow presentation rate by processing multiple fixed ticks
        // between updates. The consumed gameplay and camera data stay tick-bound.
        for group in expected.as_chunks::<6>().0 {
            for &expected in group {
                playback.world_mut().run_schedule(FixedUpdate);
                let game = &playback.world().resource::<Game>().0;
                assert_eq!(
                    (
                        game.time,
                        game.hero.position,
                        game.hero.mana,
                        game.enemy.position
                    ),
                    expected
                );
            }
            playback.world_mut().run_schedule(PreUpdate);
        }
        let actual = &playback.world().resource::<Game>().0;
        let recorded = &app.world().resource::<Game>().0;
        assert_eq!(actual.hero.definition.id, HeroId::Brann);
        assert_eq!(actual.time, recorded.time);
        assert_eq!(actual.hero.position, recorded.hero.position);
        assert_eq!(actual.hero.facing, recorded.hero.facing);
        assert_eq!(actual.hero.health, recorded.hero.health);
        assert_eq!(actual.hero.mana, recorded.hero.mana);
        assert_eq!(actual.enemy.position, recorded.enemy.position);
        assert_eq!(actual.enemy.health, recorded.enemy.health);
        assert_eq!(
            *playback.world().resource::<ShoulderLook>(),
            *app.world().resource::<ShoulderLook>()
        );
        playback.world_mut().run_schedule(FixedUpdate);
        assert_eq!(playback.world().resource::<Game>().0.time, recorded.time);
    }

    #[test]
    fn malformed_or_incomplete_recordings_do_not_start() {
        for input in [
            "record: sable\ntick: 2\nframe: ()",
            "record: sable\ntick: 1",
            "record: sable\ntick: 1\nevent: now key: W down",
            "record: other",
            "record: sable\nseed: not-a-number\ntick: 1\nframe: ()",
            "record: sable\nseed: 1\nseed: 2\ntick: 1\nframe: ()",
        ] {
            assert!(Tape::parse(input).is_err(), "{input}");
        }
    }

    #[derive(Debug, PartialEq)]
    struct StateSnapshot {
        seed: RandomSeed,
        time: f32,
        hero_id: HeroId,
        hero_position: Vec3,
        hero_facing: Vec3,
        hero_health: f32,
        hero_mana: f32,
        enemy_id: HeroId,
        enemy_position: Vec3,
        enemy_facing: Vec3,
        enemy_health: f32,
        enemy_mana: f32,
        look: ShoulderLook,
        minions: Vec<(
            u32,
            crosswinds_sim::Team,
            crosswinds_sim::MinionKind,
            Vec3,
            Vec3,
            f32,
        )>,
        towers: Vec<f32>,
    }

    fn snapshot_state(game: &MatchState, look: &ShoulderLook) -> StateSnapshot {
        StateSnapshot {
            seed: game.random_seed(),
            time: game.time,
            hero_id: game.hero.definition.id,
            hero_position: game.hero.position.to_array().into(),
            hero_facing: game.hero.facing.to_array().into(),
            hero_health: game.hero.health,
            hero_mana: game.hero.mana,
            enemy_id: game.enemy.definition.id,
            enemy_position: game.enemy.position.to_array().into(),
            enemy_facing: game.enemy.facing.to_array().into(),
            enemy_health: game.enemy.health,
            enemy_mana: game.enemy.mana,
            look: look.clone(),
            minions: game
                .minions()
                .iter()
                .map(|minion| {
                    (
                        minion.id(),
                        minion.team,
                        minion.kind,
                        minion.position.to_array().into(),
                        minion.facing.to_array().into(),
                        minion.health,
                    )
                })
                .collect(),
            towers: game.towers().iter().map(|tower| tower.health).collect(),
        }
    }

    fn tape_text(hero: HeroId, seed: Option<u64>, ticks: usize) -> String {
        let initial_seed = seed.map_or(LEGACY_TAPE_SEED, RandomSeed::from_u64);
        let spawn_facing = MatchState::new_with_seed(hero, initial_seed)
            .hero
            .facing
            .to_array();
        let mut look = ShoulderLook::for_spawn(spawn_facing);
        let mut out = format!("record: {}\n", hero.kit().slug());
        if let Some(seed) = seed {
            out.push_str(&format!("seed: {seed}\n"));
        }
        for tick in 1..=ticks {
            look.face_script_direction(Vec3::new(1.0, 0.05, -0.15 + tick as f32 / 100.0));
            look.settle_script_turn(1.0 / 60.0);
            let facing = (look.heading() * Vec3::NEG_Z).to_array();
            let mut commands = vec![
                MatchCommand::Move {
                    direction: if tick <= 120 { facing } else { [0.0; 3] },
                },
                MatchCommand::Face { direction: facing },
            ];
            if tick == 4 {
                commands.push(MatchCommand::BasicAttack);
            }
            if tick == 108 {
                commands.push(MatchCommand::Cast {
                    ability: AbilityId::BrannShoulderCharge,
                });
            }
            let frame = Frame {
                look: look.clone(),
                commands,
            };
            out.push_str(&format!(
                "tick: {tick}\nframe: {}\n",
                ron::to_string(&frame).unwrap()
            ));
        }
        out
    }

    #[test]
    fn legacy_seedless_tape_replays_and_seeks_deterministically() {
        const TOTAL_TICKS: usize = 360;
        const SEEK_TICK: usize = 180;

        let legacy_text = tape_text(HeroId::Brann, None, TOTAL_TICKS);
        assert!(!legacy_text.contains("\nseed:"));
        let tape = Tape::parse(&legacy_text).unwrap();
        assert_eq!(tape.seed, None);
        assert_eq!(tape.replay_seed(), LEGACY_TAPE_SEED);

        let run_full_replay = || {
            let (mut app, _) = game_app(HeroId::Sable);
            app.world_mut()
                .resource_mut::<History>()
                .stage(tape.clone());
            app.world_mut().run_schedule(PreUpdate);
            app.world_mut().run_schedule(StateTransition);

            let mut at_seek_entry = None;
            let mut at_seek_step = None;
            for tick in 1..=TOTAL_TICKS {
                app.world_mut().run_schedule(FixedUpdate);
                if tick == SEEK_TICK - 1 {
                    at_seek_entry = Some(snapshot_state(
                        &app.world().resource::<Game>().0,
                        app.world().resource::<ShoulderLook>(),
                    ));
                }
                if tick == SEEK_TICK {
                    at_seek_step = Some(snapshot_state(
                        &app.world().resource::<Game>().0,
                        app.world().resource::<ShoulderLook>(),
                    ));
                }
            }
            let at_end = snapshot_state(
                &app.world().resource::<Game>().0,
                app.world().resource::<ShoulderLook>(),
            );
            (at_seek_entry.unwrap(), at_seek_step.unwrap(), at_end)
        };

        let (first_entry, first_step, first_end) = run_full_replay();
        let (second_entry, second_step, second_end) = run_full_replay();

        assert_eq!(first_entry.seed, LEGACY_TAPE_SEED);
        assert!(!first_entry.minions.is_empty());
        assert_eq!(first_entry, second_entry);
        assert_eq!(first_step, second_step);
        assert_eq!(first_end, second_end);

        let mut sought = replay_from(tape.clone(), SEEK_TICK);
        assert_eq!(sought.elapsed_ticks, SEEK_TICK - 1);
        assert_eq!(snapshot_state(&sought.game, &sought.look), first_entry);
        let seek_frame = sought.playback.pop_front().unwrap().frame;
        sought.look = seek_frame.look;
        sought.game.step(seek_frame.commands);
        assert_eq!(snapshot_state(&sought.game, &sought.look), first_step);
        for record in sought.playback {
            sought.look = record.frame.look;
            sought.game.step(record.frame.commands);
        }
        assert_eq!(snapshot_state(&sought.game, &sought.look), first_end);

        #[cfg(debug_assertions)]
        {
            bevy::tasks::AsyncComputeTaskPool::get_or_init(bevy::tasks::TaskPool::default);
            let (mut seek_app, _) = game_app(HeroId::Sable);
            seek_app
                .world_mut()
                .resource_mut::<NextState<Screen>>()
                .set(Screen::Debug(
                    crate::menu::DebugOrigin::Match,
                    crate::menu::DebugPage::History,
                ));
            seek_app.world_mut().run_schedule(StateTransition);
            assert!(matches!(
                seek_app.world().resource::<State<Screen>>().get(),
                Screen::Debug(..)
            ));
            {
                let mut history = seek_app.world_mut().resource_mut::<History>();
                history.tape = Some(tape.clone());
                assert!(history.stage_tick(SEEK_TICK));
            }
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while std::time::Instant::now() < deadline {
                seek_app.world_mut().run_schedule(PreUpdate);
                if seek_app.world().resource::<History>().prepared.is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(
                seek_app.world().resource::<History>().prepared.is_some(),
                "seek task did not complete"
            );
            seek_app.world_mut().run_schedule(StateTransition);
            assert_eq!(
                snapshot_state(
                    &seek_app.world().resource::<Game>().0,
                    seek_app.world().resource::<ShoulderLook>(),
                ),
                first_entry
            );
            seek_app.world_mut().run_schedule(FixedUpdate);
            assert_eq!(
                snapshot_state(
                    &seek_app.world().resource::<Game>().0,
                    seek_app.world().resource::<ShoulderLook>(),
                ),
                first_step
            );
            for _ in (SEEK_TICK + 1)..=TOTAL_TICKS {
                seek_app.world_mut().run_schedule(FixedUpdate);
            }
            assert_eq!(
                snapshot_state(
                    &seek_app.world().resource::<Game>().0,
                    seek_app.world().resource::<ShoulderLook>(),
                ),
                first_end
            );
        }
    }

    #[test]
    fn seeded_tape_seek_preserves_recorded_seed_and_matches_full_replay() {
        const TOTAL_TICKS: usize = 240;
        const SEEK_TICK: usize = 120;
        const RECORDED_SEED: u64 = 0x5eed_cafe_1234_5678;

        let text = tape_text(HeroId::Brann, Some(RECORDED_SEED), TOTAL_TICKS);
        let tape = Tape::parse(&text).unwrap();
        assert_eq!(tape.seed, Some(RECORDED_SEED));
        assert_eq!(tape.replay_seed(), RandomSeed::from_u64(RECORDED_SEED));

        let mut full = replay_from(tape.clone(), 1);
        assert_eq!(full.game.random_seed(), RandomSeed::from_u64(RECORDED_SEED));
        let mut expected_at_seek = None;
        for tick in 1..=TOTAL_TICKS {
            let frame = full.playback.pop_front().unwrap().frame;
            full.look = frame.look;
            full.game.step(frame.commands);
            if tick == SEEK_TICK - 1 {
                expected_at_seek = Some(snapshot_state(&full.game, &full.look));
            }
        }
        let expected_at_end = snapshot_state(&full.game, &full.look);

        let mut sought = replay_from(tape, SEEK_TICK);
        assert_eq!(
            sought.game.random_seed(),
            RandomSeed::from_u64(RECORDED_SEED)
        );
        assert_eq!(
            snapshot_state(&sought.game, &sought.look),
            expected_at_seek.unwrap()
        );
        for record in sought.playback {
            sought.look = record.frame.look;
            sought.game.step(record.frame.commands);
        }
        assert_eq!(snapshot_state(&sought.game, &sought.look), expected_at_end);
    }
}
