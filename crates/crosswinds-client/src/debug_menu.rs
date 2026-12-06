use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use bevy::{
    input::mouse::{MouseScrollUnit, MouseWheel},
    picking::hover::Hovered,
    prelude::*,
    ui::Pressed,
};
use chrono::{DateTime, Utc};

use crate::{
    Game,
    action_recording::{History, scripts_directory},
    menu::{DebugOrigin, DebugPage as Page, Screen},
    modal,
    script::{Script, ScriptInput, ScriptSeats},
};

const FILE_ROWS: usize = 6;
const ACTION_ROWS: usize = 9;

pub(crate) struct DebugMenu;

impl Plugin for DebugMenu {
    fn build(&self, app: &mut App) {
        app.init_resource::<Panel>()
            .add_computed_state::<DebugOpen>()
            .add_systems(
                Update,
                (
                    prepare_page.run_if(resource_changed::<State<Screen>>),
                    interact,
                    draw,
                    refresh_history,
                )
                    .chain()
                    .run_if(|open: Option<Res<State<DebugOpen>>>| open.is_some()),
            );
        for origin in [DebugOrigin::Title, DebugOrigin::Match, DebugOrigin::Results] {
            app.add_systems(OnEnter(DebugOpen(origin)), enter)
                .add_systems(OnExit(DebugOpen(origin)), close);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct DebugOpen(DebugOrigin);

impl ComputedStates for DebugOpen {
    type SourceStates = Screen;
    const ALLOW_SAME_STATE_TRANSITIONS: bool = false;

    fn compute(screen: Screen) -> Option<Self> {
        match screen {
            Screen::Debug(origin, _) => Some(Self(origin)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Default)]
enum EventFilter {
    #[default]
    All,
    Combat,
    Movement,
}

impl EventFilter {
    fn next(self) -> Self {
        match self {
            Self::All => Self::Combat,
            Self::Combat => Self::Movement,
            Self::Movement => Self::All,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::All => "All actions",
            Self::Combat => "Combat",
            Self::Movement => "Movement",
        }
    }

    fn accepts(self, row: &str) -> bool {
        let action = row
            .split_once("  Tick ")
            .and_then(|(_, tail)| tail.split_once("  "))
            .map_or(row, |(_, action)| action);
        match self {
            Self::All => true,
            Self::Combat => ["Cast ", "Basic attack", "Rank up ", "Ability "]
                .iter()
                .any(|prefix| action.starts_with(prefix)),
            Self::Movement => ["Move", "Face ", "Aim "]
                .iter()
                .any(|prefix| action.starts_with(prefix)),
        }
    }
}

#[derive(Default, Resource)]
struct Panel {
    actor: u8,
    offset: usize,
    previous_count: usize,
    files: Vec<SavedScript>,
    text: Option<String>,
    source: String,
    status: String,
    rebuild: bool,
    filter: EventFilter,
}

struct SavedScript {
    path: PathBuf,
    modified: SystemTime,
}

fn saved_scripts(directory: &Path) -> std::io::Result<Vec<SavedScript>> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut scripts = Vec::new();
    for entry in entries {
        let entry = entry?;
        if entry.file_type()?.is_file()
            && entry
                .path()
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(crate::script::FILE_EXTENSION))
        {
            scripts.push(SavedScript {
                path: entry.path(),
                modified: entry.metadata()?.modified()?,
            });
        }
    }
    scripts.sort_unstable_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| b.path.cmp(&a.path))
    });
    Ok(scripts)
}

#[derive(Component)]
struct Overlay;

#[derive(Clone, Copy, Component)]
enum ButtonAction {
    History,
    Scripts,
    Back,
    Export,
    PreviousActor,
    NextActor,
    Older,
    Newer,
    Paste,
    Pick(usize),
    Run,
    Filter,
    ReplayRow(usize),
}

fn enter(mut panel: ResMut<Panel>, game: Res<Game>, seats: Res<ScriptSeats>) {
    *panel = Panel {
        actor: seats.controlled(&game.0).instance.0,
        rebuild: true,
        ..default()
    };
}

fn prepare_page(screen: Res<State<Screen>>, mut panel: ResMut<Panel>) {
    panel.offset = 0;
    panel.previous_count = 0;
    panel.status.clear();
    panel.rebuild = true;
    if matches!(screen.get(), Screen::Debug(_, Page::Scripts)) {
        match scripts_directory().and_then(|path| saved_scripts(&path)) {
            Ok(files) => panel.files = files,
            Err(error) => panel.status = error.to_string(),
        }
    }
}

fn close(mut commands: Commands, roots: Query<Entity, With<Overlay>>) {
    for root in &roots {
        commands.entity(root).despawn();
    }
}

fn interact(
    (screen, mut next): (Res<State<Screen>>, ResMut<NextState<Screen>>),
    (game, mut online): (Res<Game>, ResMut<crate::net::Online>),
    (keys, mut wheel): (Res<ButtonInput<KeyCode>>, MessageReader<MouseWheel>),
    mut buttons: Query<(
        &ButtonAction,
        &Hovered,
        Option<Ref<Pressed>>,
        &mut BackgroundColor,
    )>,
    mut panel: ResMut<Panel>,
    (mut history, mut input): (ResMut<History>, ResMut<ScriptInput>),
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    transition: Option<Res<crate::view_transition::ViewTransition>>,
) {
    if !crate::view_transition::accepts_input(transition) {
        wheel.clear();
        return;
    }
    let Screen::Debug(origin, page) = *screen.get() else {
        return;
    };
    let resume = origin.resume();
    if keys.just_pressed(KeyCode::Backquote) {
        next.set(resume);
        return;
    }
    let mut action = None;
    for (&button, hovered, pressed, mut color) in &mut buttons {
        color.set_if_neq(BackgroundColor(modal::button_color(
            hovered.get(),
            pressed.is_some(),
        )));
        if pressed.is_some_and(|pressed| pressed.is_added()) {
            action = Some(button);
        }
    }
    let mut scroll = 0i32;
    for event in wheel.read() {
        scroll += match event.unit {
            MouseScrollUnit::Line => (event.y * -3.0).round() as i32,
            MouseScrollUnit::Pixel => (-event.y / 20.0).round() as i32,
        };
    }
    if keys.just_pressed(KeyCode::PageDown) {
        action = Some(ButtonAction::Older);
    } else if keys.just_pressed(KeyCode::PageUp) {
        action = Some(ButtonAction::Newer);
    } else if keys.just_pressed(KeyCode::Escape) {
        action = Some(ButtonAction::Back);
    } else if page == Page::Home {
        if keys.just_pressed(KeyCode::KeyH) {
            action = Some(ButtonAction::History);
        }
        if keys.just_pressed(KeyCode::KeyR) {
            action = Some(ButtonAction::Scripts);
        }
    } else if page == Page::History {
        if keys.just_pressed(KeyCode::ArrowLeft) {
            action = Some(ButtonAction::PreviousActor);
        }
        if keys.just_pressed(KeyCode::ArrowRight) {
            action = Some(ButtonAction::NextActor);
        }
        if keys.just_pressed(KeyCode::KeyE) {
            action = Some(ButtonAction::Export);
        }
        if keys.just_pressed(KeyCode::KeyF) {
            action = Some(ButtonAction::Filter);
        }
        if keys.just_pressed(KeyCode::Enter) {
            action = Some(ButtonAction::ReplayRow(0));
        }
    } else if page == Page::Scripts {
        if keys.just_pressed(KeyCode::KeyV) {
            action = Some(ButtonAction::Paste);
        }
        if keys.just_pressed(KeyCode::Enter) {
            action = Some(ButtonAction::Run);
        }
    }

    if let Some(action) = action {
        if let Some(destination) = match action {
            ButtonAction::History => Some(Screen::Debug(origin, Page::History)),
            ButtonAction::Scripts => Some(Screen::Debug(origin, Page::Scripts)),
            ButtonAction::Back if page == Page::Home => Some(resume),
            ButtonAction::Back => Some(Screen::Debug(origin, Page::Home)),
            _ => None,
        } {
            next.set(destination);
            return;
        }
        panel.rebuild = true;
        match action {
            ButtonAction::History | ButtonAction::Scripts | ButtonAction::Back => unreachable!(),
            ButtonAction::Filter => {
                panel.filter = panel.filter.next();
                panel.offset = 0;
                panel.previous_count = 0;
            }
            ButtonAction::ReplayRow(index) => {
                let tick = visible_rows(&panel, &history)
                    .nth(index)
                    .and_then(action_tick);
                panel.status = if online.round.is_some() {
                    "Replay jumps are available for offline recordings.".into()
                } else if let Some(tick) = tick.filter(|tick| history.stage_tick(*tick)) {
                    format!("Opening playback at tick {tick}...")
                } else {
                    "That event is outside the current offline recording.".into()
                };
            }
            ButtonAction::Export => {
                panel.status = if online.round.is_some() {
                    "Replay export is available for Bot Matches.".into()
                } else {
                    match scripts_directory().and_then(|path| history.export(&path)) {
                        Ok(path) => format!("Exported {}", path.display()),
                        Err(error) => error.to_string(),
                    }
                };
            }
            ButtonAction::PreviousActor | ButtonAction::NextActor => {
                let mut actors: Vec<_> = game.0.heroes().map(|hero| hero.instance.0).collect();
                actors.sort_unstable();
                if let Some(index) = actors.iter().position(|&id| id == panel.actor) {
                    let step = if matches!(action, ButtonAction::NextActor) {
                        1
                    } else {
                        actors.len() - 1
                    };
                    panel.actor = actors[(index + step) % actors.len()];
                }
                panel.offset = 0;
                panel.previous_count = 0;
            }
            ButtonAction::Older => scroll = page_size(page) as i32,
            ButtonAction::Newer => scroll = -(page_size(page) as i32),
            ButtonAction::Paste => {
                match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
                    Ok(text) => {
                        panel.source = "Pasted script".into();
                        panel.text = Some(text);
                        panel.status.clear();
                    }
                    Err(error) => panel.status = format!("Could not paste script. {error}"),
                }
            }
            ButtonAction::Pick(index) => {
                if let Some(file) = panel.files.get(index) {
                    match fs::read_to_string(&file.path) {
                        Ok(text) => {
                            panel.source = file
                                .path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into();
                            panel.text = Some(text);
                            panel.status.clear();
                        }
                        Err(error) => panel.status = format!("Could not read script. {error}"),
                    }
                }
            }
            ButtonAction::Run => {
                let Some(text) = &panel.text else {
                    panel.status = "Paste or select a script first.".into();
                    return;
                };
                if online.round.is_some() {
                    let viewport = crate::net::script_viewport(window.single().ok());
                    match online.run_script(vec![(0, text.clone())], viewport) {
                        Ok(()) => next.set(resume),
                        Err(error) => panel.status = error,
                    }
                    return;
                }
                if input.active || history.playing_tape() {
                    panel.status = "A script is already running.".into();
                    return;
                }
                let inline = !text.trim().contains('\n') && text.contains('|');
                let initial = if text.trim_start().starts_with("new game:") {
                    Screen::Title
                } else {
                    resume
                };
                match Script::parse_at(text, inline, initial) {
                    Ok(script) => {
                        script.launch(&mut input, &mut history, initial);
                        next.set(initial);
                    }
                    Err(error) => panel.status = error,
                }
            }
        }
    }
    if scroll != 0 && page != Page::Home {
        let count = if page == Page::History {
            filtered_rows(&panel, &history).count()
        } else {
            panel.files.len()
        };
        panel.offset = panel
            .offset
            .saturating_add_signed(scroll as isize)
            .min(count.saturating_sub(page_size(page)));
        panel.rebuild = true;
    }
}

fn page_size(page: Page) -> usize {
    if page == Page::History {
        ACTION_ROWS
    } else {
        FILE_ROWS
    }
}

fn draw(
    mut commands: Commands,
    screen: Res<State<Screen>>,
    roots: Query<Entity, With<Overlay>>,
    mut panel: ResMut<Panel>,
    history: Res<History>,
    game: Res<Game>,
) {
    let Screen::Debug(_, page) = *screen.get() else {
        return;
    };
    if !std::mem::take(&mut panel.rebuild) {
        return;
    }
    for root in &roots {
        commands.entity(root).despawn();
    }
    modal::spawn(&mut commands, Overlay, 690.0, |root| {
        let heading = match page {
            Page::Home => "Debug",
            Page::History => "Action History",
            Page::Scripts => "Run Script",
        };
        root.spawn((
            Text::new(heading),
            modal::font(27.0),
            TextColor(modal::HEADING),
        ));
        match page {
            Page::Home => {
                modal::button(root, ButtonAction::History, "Action History   H");
                modal::button(root, ButtonAction::Scripts, "Run Script   R");
                modal::button(root, ButtonAction::Back, "Close   Esc");
            }
            Page::History => {
                let id = crosswinds_sim::HeroInstanceId(panel.actor);
                let name = game
                    .0
                    .hero_instance(id)
                    .map_or("Player", |hero| &hero.definition.name);
                let seat = id.team_role().map_or(String::new(), |(team, role)| {
                    format!("{team:?} / {}", role.label())
                });
                root.spawn((
                    Text::new(format!("{name}   {seat}")),
                    modal::font(15.0),
                    TextColor(modal::SECONDARY),
                ));
                root.spawn(toolbar()).with_children(|row| {
                    modal::button(row, ButtonAction::PreviousActor, "< Player");
                    modal::button(row, ButtonAction::NextActor, "Player >");
                    modal::button(
                        row,
                        ButtonAction::Filter,
                        &format!("{}  F", panel.filter.label()),
                    );
                });
                if history.has_recording() {
                    root.spawn((
                        Text::new("Select a row to replay from that tick"),
                        modal::font(12.0),
                        TextColor(modal::SECONDARY),
                    ));
                }
                for index in 0..ACTION_ROWS {
                    root.spawn((
                        ButtonAction::ReplayRow(index),
                        bevy::ui_widgets::Button,
                        Hovered::default(),
                        HistoryRow(index),
                        BackgroundColor(crate::ui_style::SURFACE),
                        Node {
                            display: Display::None,
                            min_height: Val::Px(20.0),
                            padding: UiRect::horizontal(Val::Px(7.0)),
                            border_radius: BorderRadius::all(Val::Px(5.0)),
                            ..default()
                        },
                    ))
                    .with_child((
                        HistoryText::Row(index),
                        Text::default(),
                        modal::font(13.0),
                    ));
                }
                root.spawn((HistoryText::Empty, Text::default(), modal::font(13.0)));
                root.spawn((
                    HistoryText::Count,
                    Text::default(),
                    modal::font(13.0),
                    TextColor(modal::SECONDARY),
                ));
                root.spawn(toolbar()).with_children(|row| {
                    modal::button(row, ButtonAction::Newer, "Newer");
                    modal::button(row, ButtonAction::Older, "Older");
                    if history.has_recording() {
                        modal::button(row, ButtonAction::Export, "Export match   E");
                    }
                    modal::button(row, ButtonAction::Back, "Back   Esc");
                });
            }
            Page::Scripts => {
                root.spawn(toolbar()).with_children(|row| {
                    modal::button(row, ButtonAction::Paste, "Paste Script   V");
                    modal::button(row, ButtonAction::Run, "Run   Enter");
                    modal::button(row, ButtonAction::Back, "Back   Esc");
                });
                if !panel.source.is_empty() {
                    root.spawn((
                        Text::new(format!("Selected  {}", panel.source)),
                        modal::font(13.0),
                        TextColor(modal::SECONDARY),
                    ));
                }
                if panel.files.is_empty() {
                    root.spawn((
                        Text::new(
                            "No saved scripts. Paste one or export a match from Action History.",
                        ),
                        modal::font(14.0),
                    ));
                }
                for (index, file) in panel
                    .files
                    .iter()
                    .enumerate()
                    .skip(panel.offset)
                    .take(FILE_ROWS)
                {
                    let time = DateTime::<Utc>::from(file.modified).format("%Y-%m-%d %H:%M:%SZ");
                    let name = file.path.file_name().unwrap_or_default().to_string_lossy();
                    let short: String = name.chars().take(48).collect();
                    let suffix = if short.len() < name.len() { "..." } else { "" };
                    let label = format!("{time}  {short}{suffix}");
                    modal::button(root, ButtonAction::Pick(index), &label);
                }
                if panel.files.len() > FILE_ROWS {
                    root.spawn(toolbar()).with_children(|row| {
                        modal::button(row, ButtonAction::Newer, "Newer");
                        modal::button(row, ButtonAction::Older, "Older");
                    });
                }
            }
        }
        if !panel.status.is_empty() {
            root.spawn((
                Text::new(panel.status.clone()),
                modal::font(13.0),
                TextColor(modal::SECONDARY),
            ));
        }
    });
}

fn toolbar() -> Node {
    Node {
        flex_wrap: FlexWrap::Wrap,
        column_gap: Val::Px(6.0),
        row_gap: Val::Px(4.0),
        ..default()
    }
}

#[derive(Component)]
enum HistoryText {
    Row(usize),
    Empty,
    Count,
}

#[derive(Component)]
struct HistoryRow(usize);

fn filtered_rows<'a>(
    panel: &Panel,
    history: &'a History,
) -> impl DoubleEndedIterator<Item = &'a str> + use<'a> {
    let filter = panel.filter;
    history
        .rows
        .get(&panel.actor)
        .into_iter()
        .flatten()
        .map(String::as_str)
        .filter(move |row| filter.accepts(row))
}

fn visible_rows<'a>(
    panel: &Panel,
    history: &'a History,
) -> impl Iterator<Item = &'a str> + use<'a> {
    filtered_rows(panel, history)
        .rev()
        .skip(panel.offset)
        .take(ACTION_ROWS)
}

fn action_tick(row: &str) -> Option<usize> {
    row.split_once("  Tick ")?
        .1
        .split_once("  ")?
        .0
        .parse()
        .ok()
}

fn refresh_history(
    screen: Res<State<Screen>>,
    mut panel: ResMut<Panel>,
    history: Res<History>,
    mut labels: Query<(&HistoryText, &mut Text)>,
    mut buttons: Query<(&HistoryRow, &mut Node)>,
) {
    if !matches!(screen.get(), Screen::Debug(_, Page::History)) {
        return;
    }
    let count = filtered_rows(&panel, &history).count();
    if panel.offset > 0 {
        panel.offset = (panel.offset + count.saturating_sub(panel.previous_count))
            .min(count.saturating_sub(ACTION_ROWS));
    }
    panel.previous_count = count;
    let newest = visible_rows(&panel, &history).collect::<Vec<_>>();
    for (row, mut node) in &mut buttons {
        node.display = if row.0 < newest.len() {
            Display::Flex
        } else {
            Display::None
        };
    }
    let count = format!("{count} actions / Newest first");
    for (label, mut target) in &mut labels {
        let value = match *label {
            HistoryText::Row(index) => newest.get(index).copied().unwrap_or(""),
            HistoryText::Empty if newest.is_empty() => "No actions recorded for this player.",
            HistoryText::Empty => "",
            HistoryText::Count => &count,
        };
        if target.0 != value {
            target.0 = value.into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;
    use crosswinds_sim::{HeroId, MatchState};

    #[test]
    fn history_filters_keep_replay_ticks() {
        let row = "2026-12-06T00:00:00Z  Tick 38  Cast SablePiercingShot";
        assert!(EventFilter::Combat.accepts(row));
        assert!(!EventFilter::Movement.accepts(row));
        assert_eq!(action_tick(row), Some(38));
    }

    #[test]
    fn history_defaults_to_the_local_hero_and_updates_the_selected_hero() {
        let game = MatchState::squad_practice(HeroId::Sable);
        let local = game.hero.instance;
        let teammate = crosswinds_sim::TeamRole::Jungler.hero(game.hero.team);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<MouseWheel>()
            .insert_state(Screen::Debug(DebugOrigin::Match, Page::Home))
            .insert_resource(Game(game))
            .insert_resource(crate::net::Online::new(None))
            .init_resource::<History>()
            .init_resource::<ScriptInput>()
            .init_resource::<ScriptSeats>()
            .add_plugins(DebugMenu);
        app.update();
        assert_eq!(app.world().resource::<Panel>().actor, local.0);
        let now = Utc::now();
        app.world_mut().resource_mut::<History>().observe_action(
            local,
            12,
            now,
            "local attack".into(),
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyH);
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<Screen>>().get(),
            Screen::Debug(DebugOrigin::Match, Page::History)
        );
        let text = |app: &mut App| {
            let mut rows: Vec<_> = app
                .world_mut()
                .query::<(&HistoryText, &Text)>()
                .iter(app.world())
                .filter_map(|(label, text)| {
                    if let HistoryText::Row(index) = label {
                        Some((*index, text.as_str()))
                    } else {
                        None
                    }
                })
                .collect();
            rows.sort_unstable_by_key(|&(index, _)| index);
            rows.into_iter()
                .map(|(_, text)| text)
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert!(text(&mut app).contains("local attack"));
        app.world_mut().resource_mut::<History>().observe_action(
            teammate,
            13,
            now,
            "old move".into(),
        );
        app.world_mut().resource_mut::<History>().observe_action(
            teammate,
            14,
            now,
            "new cast".into(),
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowRight);
        app.update();
        let rows = text(&mut app);
        assert!(!rows.contains("local attack"));
        assert!(rows.find("new cast").unwrap() < rows.find("old move").unwrap());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut().resource_mut::<History>().observe_action(
            teammate,
            15,
            now,
            "live attack".into(),
        );
        app.update();
        assert!(
            text(&mut app)
                .lines()
                .next()
                .unwrap()
                .contains("live attack")
        );
    }

    #[test]
    fn saved_scripts_are_newest_first_and_other_files_are_skipped() {
        let directory =
            std::env::temp_dir().join(format!("crosswinds-script-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&directory).unwrap();
        for (name, seconds) in [
            ("old.crosswinds-script", 1),
            ("new.crosswinds-script", 2),
            ("notes.txt", 3),
        ] {
            let path = directory.join(name);
            let file = fs::File::create(path).unwrap();
            file.set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds))
                .unwrap();
        }
        let files = saved_scripts(&directory).unwrap();
        assert_eq!(
            files
                .iter()
                .map(|file| file.path.file_name().unwrap().to_string_lossy())
                .collect::<Vec<_>>(),
            ["new.crosswinds-script", "old.crosswinds-script"]
        );
        for name in [
            "old.crosswinds-script",
            "new.crosswinds-script",
            "notes.txt",
        ] {
            fs::remove_file(directory.join(name)).unwrap();
        }
        fs::remove_dir(directory).unwrap();
    }
}
