use std::collections::VecDeque;

use glam::{Quat, Vec2, Vec3};

use crate::{HeroInstanceId, HeroState, MATCH_TICK_SECONDS, MatchCommand, MatchState, TeamRole};

use super::{
    AimPose, Goal, LookAngles, MAX_SCRIPT_BYTES, Objective, ObjectiveInput, ObjectiveView, Speed,
    Target, TickSleep,
    checks::{CheckState, Condition, Identity},
    inline_segments, parse_point, parse_sleep_seconds,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    Forward,
    Back,
    Left,
    Right,
    Attack,
    Ability(usize),
    Rank(usize),
}

#[derive(Clone, Copy)]
enum Gesture {
    Tap,
    Down,
    Up,
}

enum Command {
    Input(Key, Gesture),
    Motion(Vec2),
    Scroll(f32),
    Sleep(f64),
    Speed(Speed),
    Select(TeamRole),
    Exit(ScriptExit),
    Screenshot,
    Navigate(Vec2, bool),
    JoinNavigation,
    Objective(Goal),
    Assert(Condition),
    Wait(Condition, f32),
    ResetView,
}

/// Validated gameplay instructions for one already-started seat.
pub struct Program(VecDeque<(usize, String, Command)>);

impl Program {
    pub fn parse(source: &str, viewport: [u16; 2]) -> Result<Self, String> {
        Self::parse_inner(source, viewport, false)
    }

    fn parse_inner(
        source: &str,
        viewport: [u16; 2],
        allow_bot_match: bool,
    ) -> Result<Self, String> {
        if source.len() > MAX_SCRIPT_BYTES {
            return Err("Script exceeds 16 KiB".into());
        }
        let center = Vec2::new(f32::from(viewport[0]), f32::from(viewport[1])) * 0.5;
        let mut commands = VecDeque::new();
        let mut first = true;
        for (index, line) in source.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            for text in inline_segments(line) {
                let text = text.trim();
                if !text.is_empty() {
                    let skip = first
                        && allow_bot_match
                        && text.split_once(':').is_some_and(|(name, value)| {
                            name.trim_end().eq_ignore_ascii_case("new game")
                                && value.trim().eq_ignore_ascii_case("bot-match")
                        });
                    first = false;
                    if skip {
                        continue;
                    }
                    if matches!(commands.back(), Some((_, _, Command::Exit(_)))) {
                        return Err(format!(
                            "Line {}: quit must be the final command",
                            index + 1
                        ));
                    }
                    let command = parse_command(text, center)
                        .map_err(|error| format!("Line {}: {error}", index + 1))?;
                    commands.push_back((index + 1, text.into(), command));
                }
            }
        }
        if commands.is_empty() && (!allow_bot_match || first) {
            return Err("Script has no gameplay commands".into());
        }
        Ok(Self(commands))
    }
}

fn parse_command(text: &str, center: Vec2) -> Result<Command, String> {
    let verb = text.split_whitespace().next().unwrap_or_default();
    if ["start", "pause", "resume", "takeover"]
        .iter()
        .any(|command| verb.eq_ignore_ascii_case(command))
    {
        return Err("start, pause, resume, and takeover are scripting console commands".into());
    }
    let Some((name, value)) = text.split_once(':') else {
        if text.eq_ignore_ascii_case("screenshot") || text.eq_ignore_ascii_case("PrintScreen") {
            return Ok(Command::Screenshot);
        }
        if let Some((name, value)) = text.split_once(char::is_whitespace)
            && name.eq_ignore_ascii_case("sleep")
        {
            return parse_sleep_seconds(value).map(Command::Sleep);
        }
        return parse_input(text, key, None);
    };
    let value = value.trim();
    match name.trim().to_ascii_lowercase().as_str() {
        "key" => parse_input(value, key, None),
        "key down" => parse_input(value, key, Some(Gesture::Down)),
        "key up" => parse_input(value, key, Some(Gesture::Up)),
        "mouse click" => parse_input(
            value,
            |button| button.eq_ignore_ascii_case("left").then_some(Key::Attack),
            None,
        ),
        "mouse move" => parse_point(value, ["x", "y"]).map(|point| Command::Motion(point - center)),
        "mouse delta" => parse_point(value, ["x", "y"]).map(Command::Motion),
        "scroll" => parse_point(value, ["x", "y"]).map(|delta| Command::Scroll(delta.y)),
        "sleep" => parse_sleep_seconds(value).map(Command::Sleep),
        "speed" => Speed::parse(value).map(Command::Speed),
        "player select" => value
            .parse()
            .ok()
            .and_then(TeamRole::from_number)
            .map(Command::Select)
            .ok_or("Expected a team role number from 1 to 5".into()),
        "quit" => match value.to_ascii_lowercase().as_str() {
            "game" => Ok(Command::Exit(ScriptExit::Match)),
            "crosswinds" => Ok(Command::Exit(ScriptExit::Crosswinds)),
            _ => Err("quit expects game or crosswinds".into()),
        },
        "navigate" if value.eq_ignore_ascii_case("wait") => Ok(Command::JoinNavigation),
        "navigate" => {
            let (point, block) = match value.rsplit_once(char::is_whitespace) {
                Some((point, mode)) if mode.eq_ignore_ascii_case("async") => (point, false),
                _ => (value, true),
            };
            parse_point(point, ["x", "y"]).map(|point| Command::Navigate(point, block))
        }
        "engage" => {
            let target = match value.to_ascii_lowercase().as_str() {
                "bot" => Target::Bot,
                "minion" => Target::Minion,
                "tower" => Target::Tower,
                _ => return Err("Expected bot, minion, or tower".into()),
            };
            Ok(Command::Objective(Goal::Engage(target)))
        }
        "wait for" => match value.to_ascii_lowercase().as_str() {
            "death" => Ok(Command::Objective(Goal::Death)),
            "respawn" => Ok(Command::Objective(Goal::Respawn)),
            _ => Err("Expected death or respawn".into()),
        },
        "assert" => Condition::parse(value).map(Command::Assert),
        "wait" => Condition::parse_wait(value)
            .map(|(condition, timeout)| Command::Wait(condition, timeout)),
        "camera reset" if value.eq_ignore_ascii_case("view") => Ok(Command::ResetView),
        _ => Err(format!(
            "Command {name:?} is unavailable in an authoritative gameplay script"
        )),
    }
}

fn parse_input(
    text: &str,
    resolve: impl FnOnce(&str) -> Option<Key>,
    fixed_gesture: Option<Gesture>,
) -> Result<Command, String> {
    let mut parts = text.split_whitespace();
    let name = parts.next().ok_or("Expected a gameplay key")?;
    let button = resolve(name).ok_or_else(|| format!("Unsupported gameplay key {name:?}"))?;
    let gesture = match (
        fixed_gesture,
        parts.next().map(str::to_ascii_lowercase).as_deref(),
        parts.next(),
    ) {
        (Some(gesture), None, None) => gesture,
        (None, None, None) => Gesture::Tap,
        (None, Some("down"), None) => Gesture::Down,
        (None, Some("up"), None) => Gesture::Up,
        _ => return Err("Expected a key with optional down or up".into()),
    };
    Ok(Command::Input(button, gesture))
}

fn key(name: &str) -> Option<Key> {
    Some(match name.to_ascii_lowercase().as_str() {
        "w" | "keyw" => Key::Forward,
        "s" | "keys" => Key::Back,
        "a" | "keya" => Key::Left,
        "d" | "keyd" => Key::Right,
        "space" | "spacebar" => Key::Attack,
        "1" | "digit1" | "numpad1" => Key::Ability(0),
        "2" | "digit2" | "numpad2" => Key::Ability(1),
        "3" | "digit3" | "numpad3" => Key::Ability(2),
        "4" | "digit4" | "numpad4" => Key::Ability(3),
        "f1" => Key::Rank(0),
        "f2" => Key::Rank(1),
        "f3" => Key::Rank(2),
        "f4" => Key::Rank(3),
        _ => return None,
    })
}

#[derive(Default)]
struct Control {
    movement: Vec3,
    facing: Vec3,
    commands: Vec<MatchCommand>,
}

impl ObjectiveInput for Control {
    fn movement(&mut self, movement: Vec3) {
        self.movement = movement;
    }
    fn facing(&mut self, facing: Vec3) {
        self.facing = facing;
    }
    fn command(&mut self, command: MatchCommand) {
        self.commands.push(command);
    }
}

struct EngineView {
    angles: LookAngles,
    zoom: f32,
}

impl ObjectiveView for EngineView {
    fn face(&mut self, direction: Vec3) {
        self.angles.face(direction);
    }
    fn heading(&self) -> Quat {
        self.angles.heading()
    }
    fn aim_pose(&self, map: &crate::Terrain, position: Vec3, bridge: bool) -> AimPose {
        self.angles.aim_pose(map, position, bridge, self.zoom)
    }
    fn orbiting(&self) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub enum ScriptExit {
    #[default]
    None,
    Match,
    Crosswinds,
}

struct ScriptStep {
    commands: Vec<MatchCommand>,
    speed: Option<Speed>,
    exit: ScriptExit,
    screenshot: bool,
    finished: bool,
}

impl ScriptStep {
    fn finished() -> Self {
        Self {
            commands: Vec::new(),
            speed: None,
            exit: ScriptExit::None,
            screenshot: false,
            finished: true,
        }
    }
}

struct ScriptPlayback {
    program: Program,
    owner: HeroInstanceId,
    actor: HeroInstanceId,
    look: EngineView,
    held: Vec<Key>,
    release: Option<Key>,
    sleep: TickSleep,
    wait: Option<(Condition, f32, Option<Identity>)>,
    checks: CheckState,
    objective: Option<Objective>,
    navigation: Option<Objective>,
    joining_navigation: bool,
    line: usize,
    dispatched: Option<String>,
}

fn initial_look(hero: &HeroState) -> EngineView {
    EngineView {
        angles: LookAngles::new((-hero.facing.x).atan2(-hero.facing.z), -0.16),
        zoom: 0.0,
    }
}

impl ScriptPlayback {
    pub fn new(program: Program, hero: &HeroState) -> Self {
        Self {
            program,
            owner: hero.instance,
            actor: hero.instance,
            look: initial_look(hero),
            held: Vec::new(),
            release: None,
            sleep: TickSleep::default(),
            wait: None,
            checks: CheckState::default(),
            objective: None,
            navigation: None,
            joining_navigation: false,
            line: 0,
            dispatched: None,
        }
    }

    pub fn owner(&self) -> HeroInstanceId {
        self.owner
    }

    fn step(&mut self, game: &MatchState) -> Result<ScriptStep, String> {
        self.advance(game)
            .map_err(|error| format!("Line {}: {error}", self.line))
    }

    fn advance(&mut self, game: &MatchState) -> Result<ScriptStep, String> {
        let mut hero = game
            .hero_instance(self.actor)
            .ok_or("The scripted seat is unavailable")?;
        self.checks.record(game);
        if let Some((condition, deadline, locked)) = &mut self.wait {
            let observed = condition.observe(game, hero, &self.checks, *locked);
            if observed.is_some_and(|body| condition.matches(body)) {
                self.wait = None;
            } else if game.time >= *deadline {
                return Err(format!(
                    "Wait timed out (observed {})",
                    condition.actual(observed)
                ));
            } else {
                *locked = locked.or_else(|| observed.map(|body| body.identity()));
            }
        }
        self.sleep.advance();
        let mut control = Control::default();
        let mut speed = None;
        let mut screenshot = false;
        let mut motion = Vec2::ZERO;
        let edge = if let Some(key) = self.release.take() {
            self.input(key, Gesture::Up)
        } else if !self.sleep.pending()
            && self.wait.is_none()
            && self.objective.is_none()
            && (!self.joining_navigation || self.navigation.is_none())
        {
            match self.program.0.pop_front() {
                Some((line, text, command)) => {
                    self.line = line;
                    if !matches!(command, Command::Exit(_) if self.navigation.is_some()) {
                        self.dispatched = Some(text.clone());
                    }
                    match command {
                        Command::Input(key, gesture) => self.input(key, gesture),
                        Command::Motion(delta) => {
                            motion = delta;
                            None
                        }
                        Command::Scroll(lines) => {
                            self.look.zoom = super::scroll_zoom(self.look.zoom, lines);
                            None
                        }
                        Command::Sleep(seconds) => {
                            self.sleep = TickSleep::new(seconds);
                            None
                        }
                        Command::Speed(rate) => {
                            speed = Some(rate);
                            None
                        }
                        Command::Select(role) => {
                            let target = role.hero(hero.team);
                            if target != hero.instance {
                                self.actor = target;
                                hero = game
                                    .hero_instance(target)
                                    .ok_or("Selected seat is unavailable")?;
                                self.look = initial_look(hero);
                                self.held.clear();
                                self.navigation = None;
                            }
                            None
                        }
                        Command::Exit(exit) if self.navigation.is_some() => {
                            self.joining_navigation = true;
                            self.program.0.push_front((line, text, Command::Exit(exit)));
                            None
                        }
                        Command::Exit(exit) => {
                            return Ok(ScriptStep {
                                exit,
                                ..ScriptStep::finished()
                            });
                        }
                        Command::Screenshot => {
                            screenshot = true;
                            None
                        }
                        Command::Navigate(point, block) => {
                            self.navigation =
                                Some(Objective::new(Goal::Navigate(point), game, hero));
                            self.joining_navigation = block;
                            None
                        }
                        Command::JoinNavigation => {
                            self.joining_navigation = true;
                            None
                        }
                        Command::Objective(goal) => {
                            self.objective = Some(Objective::new(goal, game, hero));
                            None
                        }
                        Command::Assert(condition) => {
                            let actual = condition.observe(game, hero, &self.checks, None);
                            if !actual.is_some_and(|body| condition.matches(body)) {
                                return Err(format!(
                                    "Assertion failed (observed {})",
                                    condition.actual(actual)
                                ));
                            }
                            None
                        }
                        Command::Wait(condition, timeout) => {
                            let actual = condition.observe(game, hero, &self.checks, None);
                            if !actual.is_some_and(|body| condition.matches(body)) {
                                self.wait = Some((
                                    condition,
                                    game.time + timeout,
                                    actual.map(|body| body.identity()),
                                ));
                            }
                            None
                        }
                        Command::ResetView => {
                            self.look = initial_look(hero);
                            None
                        }
                    }
                }
                None if self.navigation.is_none() => return Ok(ScriptStep::finished()),
                None => None,
            }
        } else {
            None
        };
        self.look.angles.mouse(motion * 0.0025);
        self.look.angles.advance(MATCH_TICK_SECONDS);
        let directional = |key| f32::from(u8::from(self.held.contains(&key)));
        control.movement = self.look.heading()
            * Vec3::new(
                directional(Key::Right) - directional(Key::Left),
                0.0,
                directional(Key::Back) - directional(Key::Forward),
            );
        control.facing = self.look.heading() * Vec3::NEG_Z;
        if let Some((key, pressed)) = edge {
            self.action(game, hero, key, pressed, &mut control);
        }
        for (goal, face_route) in [
            (&mut self.objective, true),
            (&mut self.navigation, self.joining_navigation),
        ] {
            if let Some(objective) = goal
                && objective.advance(game, &mut control, &mut self.look, face_route)?
            {
                *goal = None;
                control.movement = Vec3::ZERO;
            }
        }
        let mut commands = vec![
            MatchCommand::Move {
                direction: control.movement.to_array(),
            },
            MatchCommand::Face {
                direction: control.facing.to_array(),
            },
        ];
        commands.extend(control.commands);
        Ok(ScriptStep {
            commands,
            speed,
            exit: ScriptExit::None,
            screenshot,
            finished: false,
        })
    }

    fn input(&mut self, key: Key, gesture: Gesture) -> Option<(Key, bool)> {
        match gesture {
            Gesture::Up => {
                let held = self.held.contains(&key);
                self.held.retain(|&existing| existing != key);
                held.then_some((key, false))
            }
            Gesture::Tap | Gesture::Down => {
                if matches!(gesture, Gesture::Tap) {
                    self.release = Some(key);
                }
                if self.held.contains(&key) {
                    return None;
                }
                self.held.push(key);
                Some((key, true))
            }
        }
    }

    fn action(
        &self,
        game: &MatchState,
        hero: &HeroState,
        key: Key,
        pressed: bool,
        control: &mut Control,
    ) {
        let attack = match key {
            Key::Rank(slot) if pressed => {
                if let Some(ability) = hero.definition.abilities.get(slot) {
                    control.command(MatchCommand::RankUp {
                        ability: ability.id,
                    });
                }
                return;
            }
            Key::Ability(slot) => {
                let Some(ability) = hero.definition.abilities.get(slot) else {
                    return;
                };
                if pressed == ability.id.uses_ground_target() {
                    return;
                }
                MatchCommand::Cast {
                    ability: ability.id,
                }
            }
            Key::Attack if pressed => MatchCommand::BasicAttack,
            _ => return,
        };
        let pose = self
            .look
            .aim_pose(game.terrain(), hero.position, game.shortcut_active());
        let point = game
            .aim_contact(
                pose.translation.to_array(),
                (pose.translation + pose.forward() * 55.0).to_array(),
            )
            .point;
        control.command(MatchCommand::AimAt {
            point: point.to_array(),
        });
        control.command(attack);
    }
}

/// Scripts addressed relative to the submitting seat. Zero is self, positive
/// roles are teammates, and negative roles are opponents.
pub struct ScriptBatch {
    scripts: Vec<ScriptPlayback>,
    exit: ScriptExit,
    suspended_at: Option<f32>,
}

pub struct BatchStep {
    pub commands: Vec<(HeroInstanceId, MatchCommand)>,
    pub speed: Option<Speed>,
    pub exit: ScriptExit,
    pub screenshot: bool,
    pub finished: bool,
    pub errors: Vec<String>,
    pub dispatched: Vec<String>,
}

impl ScriptBatch {
    pub fn compile(
        game: &MatchState,
        submitter: HeroInstanceId,
        sources: &[(i8, String)],
        viewport: [u16; 2],
        online: bool,
    ) -> Result<Self, String> {
        if sources.is_empty() || sources.len() > 10 {
            return Err("Expected one to ten scripts".into());
        }
        if sources
            .iter()
            .map(|(_, source)| source.len())
            .sum::<usize>()
            > MAX_SCRIPT_BYTES
        {
            return Err("Script batch exceeds 16 KiB".into());
        }
        let (team, _) = submitter.team_role().ok_or("Invalid submitting seat")?;
        let opponent = match team {
            crate::Team::Tide => crate::Team::Gale,
            crate::Team::Gale => crate::Team::Tide,
        };
        let mut claims: Vec<HeroInstanceId> = Vec::new();
        let mut scripts = Vec::new();
        for (target, source) in sources {
            let id = if *target == 0 {
                submitter
            } else {
                let role = TeamRole::from_number(target.unsigned_abs())
                    .ok_or("Expected role 1 through 5")?;
                let id = role.hero(if *target > 0 { team } else { opponent });
                if id == submitter {
                    return Err("Use --script or --script-file to script your own player".into());
                }
                id
            };
            let hero = game
                .hero_instance(id)
                .ok_or("Script target has no hero in this match")?;
            let program = Program::parse_inner(source, viewport, !online && *target == 0)
                .map_err(|error| format!("Seat {}: {error}", id.0 + 1))?;
            let mut reserved = vec![id];
            for (line, _, command) in &program.0 {
                match command {
                    Command::Select(role) => {
                        let seat = role.hero(hero.team);
                        if game.hero_instance(seat).is_none() {
                            return Err(format!(
                                "Seat {}, line {line}: selected seat has no hero",
                                id.0 + 1
                            ));
                        }
                        if !reserved.contains(&seat) {
                            reserved.push(seat);
                        }
                    }
                    Command::Speed(Speed::Uncapped) if online => {
                        return Err(format!(
                            "Seat {}, line {line}: online scripts require a timed speed",
                            id.0 + 1
                        ));
                    }
                    Command::Screenshot if online => {
                        return Err(format!(
                            "Seat {}, line {line}: use --screenshot for client captures",
                            id.0 + 1
                        ));
                    }
                    _ => {}
                }
            }
            if let Some(conflict) = reserved.iter().find(|seat| claims.contains(*seat)) {
                return Err(format!(
                    "Seat {} is already controlled or selected by another script",
                    conflict.0 + 1
                ));
            }
            claims.extend(reserved);
            scripts.push(ScriptPlayback::new(program, hero));
        }
        scripts.sort_by_key(|script| (script.owner() != submitter, script.owner().0));
        Ok(Self {
            scripts,
            exit: ScriptExit::None,
            suspended_at: None,
        })
    }

    pub fn controls(&self, id: HeroInstanceId) -> bool {
        self.actors().any(|actor| actor == id)
    }

    pub fn actors(&self) -> impl Iterator<Item = HeroInstanceId> + '_ {
        self.scripts.iter().map(|script| script.actor)
    }

    pub fn requested_exit(&self) -> ScriptExit {
        self.exit
    }

    pub fn view_for(&self, id: HeroInstanceId) -> Option<(LookAngles, f32)> {
        self.scripts
            .iter()
            .find(|script| script.actor == id)
            .map(|script| (script.look.angles, script.look.zoom))
    }

    pub fn paused(&self) -> bool {
        self.suspended_at.is_some()
    }

    pub fn set_paused(&mut self, paused: bool, now: f32) {
        if paused {
            self.suspended_at.get_or_insert(now);
        } else if let Some(suspended_at) = self.suspended_at.take() {
            let duration = now - suspended_at;
            for script in &mut self.scripts {
                if let Some((_, deadline, _)) = &mut script.wait {
                    *deadline += duration;
                }
                for objective in script
                    .objective
                    .iter_mut()
                    .chain(script.navigation.iter_mut())
                {
                    objective.defer(duration);
                }
            }
        }
    }

    pub fn step(&mut self, game: &MatchState) -> BatchStep {
        if self.paused() {
            return BatchStep {
                commands: Vec::new(),
                speed: None,
                exit: ScriptExit::None,
                screenshot: false,
                finished: false,
                errors: Vec::new(),
                dispatched: Vec::new(),
            };
        }
        let mut commands = Vec::new();
        let mut speed = None;
        let mut screenshot = false;
        let mut errors = Vec::new();
        let mut dispatched = Vec::new();
        self.scripts.retain_mut(|script| {
            let result = script.step(game);
            if let Some(text) = script.dispatched.take() {
                dispatched.push(format!(
                    "Seat {}:{}  {text}",
                    script.owner().0 + 1,
                    script.line
                ));
            }
            match result {
                Ok(step) => {
                    speed = speed.or(step.speed);
                    self.exit = self.exit.max(step.exit);
                    screenshot |= step.screenshot;
                    commands.extend(
                        step.commands
                            .into_iter()
                            .map(|command| (script.actor, command)),
                    );
                    !step.finished
                }
                Err(error) => {
                    errors.push(format!("Seat {}: {error}", script.owner().0 + 1));
                    false
                }
            }
        });
        let finished = self.scripts.is_empty();
        BatchStep {
            commands,
            speed,
            screenshot,
            errors,
            dispatched,
            finished,
            exit: if finished {
                self.exit
            } else {
                ScriptExit::None
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HeroId;

    fn sources(values: &[(i8, &str)]) -> Vec<(i8, String)> {
        values
            .iter()
            .map(|(target, source)| (*target, (*source).into()))
            .collect()
    }

    #[test]
    fn bot_match_header_accepts_comments_and_preserves_line_numbers() {
        let script = "# setup\n\n  new game: bot-match | sleep: 1\nquit: game";
        let program = Program::parse_inner(script, [960, 600], true).unwrap();
        assert_eq!(
            program
                .0
                .iter()
                .map(|(line, _, _)| *line)
                .collect::<Vec<_>>(),
            [3, 4]
        );
        assert!(Program::parse(script, [960, 600]).is_err());
        assert!(Program::parse_inner("sleep: 1 | new game: bot-match", [960, 600], true).is_err());
    }

    #[test]
    fn batch_rejects_self_aliases_and_conflicting_switches_before_playback() {
        let game = MatchState::squad_practice(HeroId::Sable);
        for (sources, diagnostic) in [
            (sources(&[(1, "w")]), "Use --script or --script-file"),
            (
                sources(&[(0, "player select: 2"), (2, "w")]),
                "another script",
            ),
            (
                sources(&[(2, "player select: 3"), (3, "w")]),
                "another script",
            ),
            (sources(&[(2, "w"), (2, "a")]), "another script"),
            (sources(&[(0, "speed: 0")]), "timed speed"),
            (sources(&[(0, "quit: game|w")]), "final command"),
        ] {
            let error =
                ScriptBatch::compile(&game, game.hero.instance, &sources, [1280, 720], true)
                    .err()
                    .expect("invalid batch");
            assert!(error.contains(diagnostic), "{error}");
        }
        let gale_support = TeamRole::Support.hero(crate::Team::Gale);
        assert!(
            ScriptBatch::compile(
                &game,
                gale_support,
                &sources(&[(4, "w")]),
                [1280, 720],
                true
            )
            .err()
            .unwrap()
            .contains("--script-file")
        );
    }

    #[test]
    fn ten_seats_dispatch_on_the_same_tick_and_exit_after_the_slowest_script() {
        let mut game = MatchState::campaign([HeroId::Sable; 5], [HeroId::Sable; 5]);
        let mut sources = sources(&[
            (0, "speed: 8x|2|quit: game"),
            (2, "speed: 2x|2|sleep: 0.25|quit: crosswinds"),
        ]);
        for target in [3, 4, 5, -1, -2, -3, -4, -5] {
            sources.push((target, "speed: 4x|2|sleep: 0.1".into()));
        }
        let mut batch =
            ScriptBatch::compile(&game, game.hero.instance, &sources, [1280, 720], true).unwrap();
        let first = batch.step(&game);
        assert_eq!(first.speed, Some(Speed::Timed(8.0)));
        assert_eq!(first.commands.len(), 20);
        game.step_campaign(first.commands);
        let casts = batch.step(&game);
        let casters: std::collections::BTreeSet<_> = casts
            .commands
            .iter()
            .filter_map(|(actor, command)| {
                matches!(command, MatchCommand::Cast { .. }).then_some(actor.0)
            })
            .collect();
        assert_eq!(casters, (0..10).collect());
        game.step_campaign(casts.commands);
        for tick in 2..30 {
            let step = batch.step(&game);
            assert!(step.errors.is_empty());
            if step.finished {
                assert_eq!(tick, 18);
                assert_eq!(step.exit, ScriptExit::Crosswinds);
                return;
            }
            assert_eq!(step.exit, ScriptExit::None);
            game.step_campaign(step.commands);
        }
        panic!("the batch did not finish");
    }

    #[test]
    fn a_script_can_switch_to_an_unclaimed_ally() {
        let game = MatchState::squad_practice(HeroId::Sable);
        let mut batch = ScriptBatch::compile(
            &game,
            game.hero.instance,
            &sources(&[(0, "player select: 3|2"), (-5, "sleep: 1")]),
            [1280, 720],
            false,
        )
        .unwrap();
        assert!(
            batch
                .step(&game)
                .commands
                .iter()
                .any(|(actor, _)| actor.0 == 2)
        );
        let pressed = batch.step(&game);
        assert!(
            !pressed
                .commands
                .iter()
                .any(|(_, command)| matches!(command, MatchCommand::Cast { .. }))
        );
        assert!(
            batch.step(&game).commands.iter().any(
                |(actor, command)| actor.0 == 2 && matches!(command, MatchCommand::Cast { .. })
            )
        );
    }
}
