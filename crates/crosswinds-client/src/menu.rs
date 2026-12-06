use bevy::{picking::hover::Hovered, ui::Pressed, ui_widgets::Button};
use bevy::{
    prelude::*,
    text::FontSize,
    window::{CursorOptions, PrimaryWindow},
};
use crosswinds_sim::{HeroDefinition, HeroId, MatchCommand, MatchOutcome, MatchState};

use crate::view_transition::{SlideXyAligned, ViewAnimation, ViewTransition, ViewTransitions};
use crate::{Game, PlayerInput, PreviousPositions, ShoulderLook, modal, positions, shoulder};
use crate::{hero_picker, ui_style as style};

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, States)]
pub(crate) enum Screen {
    #[default]
    Loading,
    LoadFailed,
    Title,
    TitleSettings,
    Heroes,
    CampaignQueue,
    OnlineRoom,
    OnlineLoading,
    Playing,
    EscMenu,
    LeaveConfirm,
    MatchSettings,
    DebugTitle,
    DebugMatch,
    DebugResults,
    Results,
}

impl Screen {
    pub(crate) fn match_is_live(self) -> bool {
        matches!(
            self,
            Self::Playing
                | Self::EscMenu
                | Self::LeaveConfirm
                | Self::MatchSettings
                | Self::DebugMatch
                | Self::OnlineLoading
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct LiveMatch;

impl ComputedStates for LiveMatch {
    type SourceStates = Screen;
    const ALLOW_SAME_STATE_TRANSITIONS: bool = false;

    fn compute(screen: Screen) -> Option<Self> {
        screen.match_is_live().then_some(Self)
    }
}

#[derive(Clone, Copy, Component)]
enum Action {
    Heroes,
    Online,
    Title,
    Play(HeroId),
    Try(HeroId),
    OpenEscMenu,
    Debug,
    Resume,
    Rematch,
    QueueAgain,
    Settings,
    ExitCrosswinds,
    CancelLeave,
    ConfirmLeave,
}

impl Action {
    fn destination(self, screen: Screen) -> Screen {
        match self {
            Self::Heroes => Screen::Heroes,
            Self::Online => Screen::CampaignQueue,
            Self::QueueAgain => Screen::CampaignQueue,
            Self::Title => Screen::Title,
            Self::Play(_) | Self::Try(_) | Self::Resume | Self::Rematch => Screen::Playing,
            Self::OpenEscMenu => Screen::EscMenu,
            Self::Debug if screen == Screen::Title => Screen::DebugTitle,
            Self::Debug if screen == Screen::Results => Screen::DebugResults,
            Self::Debug => Screen::DebugMatch,
            Self::Settings if screen == Screen::EscMenu => Screen::MatchSettings,
            Self::Settings => Screen::TitleSettings,
            Self::ExitCrosswinds => screen,
            Self::CancelLeave => Screen::EscMenu,
            Self::ConfirmLeave => Screen::Title,
        }
    }
}

pub(crate) fn reset_bot_match(
    hero: HeroId,
    game: &mut Game,
    look: &mut ShoulderLook,
    previous: &mut PreviousPositions,
) {
    game.0 = MatchState::new(hero);
    *look = ShoulderLook::for_spawn(game.0.hero.facing.to_array());
    *previous = positions(&game.0);
}

const HERO_SHORTCUTS: [(KeyCode, &str); 9] = [
    (KeyCode::Digit1, "1"),
    (KeyCode::Digit2, "2"),
    (KeyCode::Digit3, "3"),
    (KeyCode::Digit4, "4"),
    (KeyCode::Digit5, "5"),
    (KeyCode::Digit6, "6"),
    (KeyCode::Digit7, "7"),
    (KeyCode::Digit8, "8"),
    (KeyCode::Digit9, "9"),
];

#[derive(Component)]
struct Overlay;

#[derive(Default, Resource)]
struct LeaveRequest(Option<Action>);

pub(crate) struct MatchMenu;

impl Plugin for MatchMenu {
    fn build(&self, app: &mut App) {
        app.init_state::<Screen>()
            .add_computed_state::<LiveMatch>()
            .add_plugins(ViewTransitions)
            .init_resource::<LeaveRequest>()
            .add_systems(OnEnter(Screen::Loading), show_menu)
            .add_systems(OnEnter(Screen::LoadFailed), show_menu)
            .add_systems(OnEnter(Screen::Title), show_menu)
            .add_systems(OnEnter(Screen::Heroes), show_menu)
            .add_systems(OnEnter(Screen::EscMenu), show_menu)
            .add_systems(OnEnter(Screen::LeaveConfirm), show_menu)
            .add_systems(OnEnter(Screen::Results), show_menu)
            .add_systems(OnExit(Screen::Title), clear_menu)
            .add_systems(OnExit(Screen::Loading), clear_menu)
            .add_systems(OnExit(Screen::Heroes), clear_menu)
            .add_systems(OnExit(Screen::EscMenu), clear_menu)
            .add_systems(OnExit(Screen::LeaveConfirm), clear_menu)
            .add_systems(OnExit(Screen::Results), clear_menu)
            .add_systems(OnExit(Screen::Playing), suspend_controls)
            .add_systems(Update, menu_input);
    }
}

fn show_menu(
    mut commands: Commands,
    screen: Res<State<Screen>>,
    game: Res<Game>,
    online: Option<Res<crate::net::Online>>,
    assets: Option<Res<AssetServer>>,
    leave: Res<LeaveRequest>,
) {
    let mut actions = Vec::new();
    let (heading, detail) = match screen.get() {
        Screen::Loading => ("Crosswinds", "Loading Gale Reach"),
        Screen::LoadFailed => (
            "Crosswinds",
            "Gale Reach could not load. Restart to try again.",
        ),
        Screen::Title => {
            actions.push((Action::Heroes, "Enter", "Bot Match".to_owned()));
            actions.push((Action::Online, "C", "Campaign".into()));
            actions.push((Action::Settings, "S", "Settings".into()));
            ("Crosswinds", "Select game mode")
        }
        Screen::Heroes => {
            for (index, hero) in HeroDefinition::roster().iter().enumerate() {
                let shortcut = HERO_SHORTCUTS.get(index).map_or("", |&(_, label)| label);
                actions.push((Action::Play(hero.id), shortcut, hero.name.clone()));
                let name = hero
                    .name
                    .split_once(',')
                    .map_or(hero.name.as_str(), |(name, _)| name);
                actions.push((Action::Try(hero.id), "", format!("Try {name}")));
            }
            actions.push((Action::Title, "Esc", "Back".into()));
            ("Choose a hero", "Lead Tide on Gale Reach.")
        }
        Screen::EscMenu => {
            actions.push((Action::Resume, "Esc", "Resume".into()));
            actions.push((Action::Settings, "S", "Settings".into()));
            actions.push((Action::Title, "", "Exit match".into()));
            actions.push((Action::ExitCrosswinds, "", "Exit Crosswinds".into()));
            ("Match menu", "Match is live")
        }
        Screen::LeaveConfirm => {
            let quitting = matches!(leave.0, Some(Action::ExitCrosswinds));
            actions.push((Action::CancelLeave, "Esc", "Stay in match".into()));
            actions.push((
                Action::ConfirmLeave,
                "",
                if quitting {
                    "Quit Crosswinds"
                } else {
                    "Leave match"
                }
                .into(),
            ));
            ("Leave this match?", "The other players will keep playing.")
        }
        Screen::TitleSettings
        | Screen::MatchSettings
        | Screen::DebugTitle
        | Screen::DebugMatch
        | Screen::DebugResults => {
            return;
        }
        Screen::Results => {
            if online
                .as_ref()
                .is_some_and(|session| session.round.is_some())
            {
                if online.as_ref().is_some_and(|session| session.managed) {
                    actions.push((Action::QueueAgain, "R", "Queue again".into()));
                } else {
                    actions.push((Action::Rematch, "R", "Return to room".into()));
                }
                actions.push((Action::Title, "", "Exit match".into()));
            } else {
                actions.push((Action::Rematch, "R", "Play again".into()));
                actions.push((Action::Heroes, "H", "Hero select".into()));
            }
            match game.0.outcome {
                MatchOutcome::TideVictory => ("Tide wins", "Gale's core has fallen."),
                MatchOutcome::GaleVictory => ("Gale wins", "Tide's core has fallen."),
                MatchOutcome::InProgress => return,
            }
        }
        Screen::Playing | Screen::CampaignQueue | Screen::OnlineRoom | Screen::OnlineLoading => {
            return;
        }
    };
    let contents = |panel: &mut ChildSpawnerCommands| {
        let result = (*screen.get() == Screen::Results).then(|| {
            (
                &game.0,
                online.as_ref().and_then(|online| online.round.as_ref()),
            )
        });
        draw_menu(panel, heading, detail, actions, assets.as_deref(), result)
    };
    if matches!(screen.get(), Screen::EscMenu | Screen::LeaveConfirm) {
        modal::spawn(&mut commands, Overlay, 430.0, contents);
        return;
    }
    let veil = if matches!(screen.get(), Screen::Title | Screen::Heroes) {
        0.28
    } else if matches!(screen.get(), Screen::Loading | Screen::LoadFailed) {
        1.0
    } else {
        0.78
    };
    commands
        .spawn((
            Overlay,
            style::FocusScope,
            GlobalZIndex(20),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Start,
                padding: UiRect::all(Val::Px(22.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.05, 0.08, veil)),
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: Val::Percent(100.0),
                    max_width: Val::Px(
                        if matches!(screen.get(), Screen::Heroes | Screen::Results) {
                            920.0
                        } else {
                            430.0
                        },
                    ),
                    max_height: Val::Percent(100.0),
                    overflow: Overflow::scroll_y(),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(7.0),
                    padding: UiRect::all(Val::Px(22.0)),
                    border_radius: BorderRadius::all(Val::Px(20.0)),
                    ..default()
                },
                BackgroundColor(style::PANEL),
                hero_picker::ScrollPanel,
            ))
            .with_children(contents);
        });
}

fn draw_menu(
    panel: &mut ChildSpawnerCommands,
    heading: &str,
    detail: &str,
    actions: Vec<(Action, &str, String)>,
    assets: Option<&AssetServer>,
    result: Option<(&MatchState, Option<&crate::net::Playback>)>,
) {
    panel.spawn((
        Text::new(heading),
        style::heading(38.0),
        TextColor(style::CREAM),
    ));
    if !detail.is_empty() {
        panel.spawn((
            Text::new(detail),
            TextFont {
                font_size: FontSize::Px(15.0),
                ..default()
            },
            TextColor(style::MUTED),
            Node {
                margin: UiRect::bottom(Val::Px(7.0)),
                ..default()
            },
        ));
    }
    if let Some((game, round)) = result {
        crate::debrief::draw(panel, game, round);
    }
    if actions
        .iter()
        .any(|(action, _, _)| matches!(action, Action::Play(_)))
    {
        panel.spawn(hero_picker::list()).with_children(|cards| {
            for (action, key, _) in &actions {
                if let Action::Play(id) = action
                    && let Some(hero) = HeroDefinition::roster().iter().find(|hero| hero.id == *id)
                {
                    hero_picker::card(cards, hero, assets, *action, key);
                }
            }
        });
    }
    let (practice, actions): (Vec<_>, Vec<_>) = actions
        .into_iter()
        .filter(|(action, _, _)| !matches!(action, Action::Play(_)))
        .partition(|(action, _, _)| matches!(action, Action::Try(_)));
    if !practice.is_empty() {
        panel.spawn(hero_picker::list()).with_children(|row| {
            for (action, key, label) in practice {
                menu_button(row, action, key, label);
            }
        });
    }
    for (action, key, label) in actions {
        menu_button(panel, action, key, label);
    }
}

fn menu_button(panel: &mut ChildSpawnerCommands, action: Action, key: &str, label: String) {
    let primary = matches!(
        action,
        Action::Heroes
            | Action::Resume
            | Action::QueueAgain
            | Action::Rematch
            | Action::CancelLeave
    );
    let ink = if primary { style::INK } else { style::CREAM };
    panel
        .spawn((
            Button,
            Hovered::default(),
            action,
            Node {
                min_height: Val::Px(35.0),
                flex_grow: if matches!(action, Action::Try(_)) {
                    1.0
                } else {
                    0.0
                },
                padding: UiRect::horizontal(Val::Px(11.0)),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                border_radius: BorderRadius::all(Val::Px(8.0)),
                ..default()
            },
            BackgroundColor(style::control_color(primary, false)),
        ))
        .with_children(|row| {
            row.spawn((
                Text::new(label),
                TextColor(ink),
                TextFont {
                    font_size: FontSize::Px(17.0),
                    ..default()
                },
            ));
            if !key.is_empty() {
                row.spawn((
                    Text::new(key),
                    TextFont {
                        font_size: FontSize::Px(14.0),
                        ..default()
                    },
                    TextColor(ink),
                ));
            }
        });
}

fn clear_menu(mut commands: Commands, roots: Query<Entity, With<Overlay>>) {
    for root in &roots {
        commands.entity(root).despawn();
    }
}

fn suspend_controls(
    mut look: ResMut<ShoulderLook>,
    mut input: ResMut<PlayerInput>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    look.captured = false;
    *input = PlayerInput::default();
    if let Ok(mut cursor) = cursor.single_mut() {
        shoulder::set_cursor_capture(&mut cursor, false);
    }
}

type MenuButtons<'w, 's> = Query<
    'w,
    's,
    (
        &'static Hovered,
        Option<Ref<'static, Pressed>>,
        &'static Action,
        &'static mut BackgroundColor,
        Option<&'static mut BorderColor>,
    ),
>;

fn menu_input(
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<State<Screen>>,
    (mut next, mut fade, mut leave): (
        ResMut<NextState<Screen>>,
        ResMut<ViewTransition>,
        ResMut<LeaveRequest>,
    ),
    (mut game, mut look, mut previous): (
        ResMut<Game>,
        ResMut<ShoulderLook>,
        ResMut<PreviousPositions>,
    ),
    mut exit: MessageWriter<AppExit>,
    mut buttons: MenuButtons,
    (mut online, mut queue, mut practice): (
        Option<ResMut<crate::net::Online>>,
        Option<ResMut<crate::campaign_queue::Queue>>,
        Option<ResMut<crate::practice::PracticeSession>>,
    ),
) {
    if fade.blocks_input() {
        return;
    }
    let mut click = None;
    for (hovered, pressed, &action, mut color, border) in &mut buttons {
        let active = hovered.get() || pressed.is_some();
        if let Some(mut border) = border {
            border.set_if_neq(BorderColor::all(if active {
                style::PINK
            } else {
                style::RULE
            }));
        }
        color.set_if_neq(BackgroundColor(style::control_color(
            matches!(
                action,
                Action::Heroes
                    | Action::Resume
                    | Action::QueueAgain
                    | Action::Rematch
                    | Action::CancelLeave
            ),
            active,
        )));
        if pressed.is_some_and(|state| state.is_added()) {
            click = Some(action);
        }
    }
    let action = click.or_else(|| keyboard_action(*screen.get(), &keys));
    let Some(mut action) = action else {
        return;
    };
    let managed_result = *screen.get() == Screen::Results
        && online
            .as_ref()
            .is_some_and(|session| session.managed && session.round.is_some());
    if managed_result && matches!(action, Action::Rematch) {
        action = Action::QueueAgain;
    }
    if needs_leave_confirmation(
        *screen.get(),
        online
            .as_ref()
            .is_some_and(|session| session.round.is_some()),
        action,
    ) {
        leave.0 = Some(if matches!(action, Action::ExitCrosswinds) {
            action
        } else {
            Action::Title
        });
        next.set(Screen::LeaveConfirm);
        return;
    }
    if matches!(action, Action::ConfirmLeave) {
        action = leave.0.take().unwrap_or(Action::CancelLeave);
    } else if matches!(action, Action::CancelLeave) {
        leave.0 = None;
    }
    match action {
        Action::ExitCrosswinds => {
            exit.write(AppExit::Success);
            return;
        }
        Action::Play(hero) => reset_bot_match(hero, &mut game, &mut look, &mut previous),
        Action::Try(hero) => {
            if let Some(practice) = &mut practice {
                practice.begin(hero, &mut game);
                *look = ShoulderLook::for_spawn(game.0.hero.facing.to_array());
                *previous = positions(&game.0);
            }
        }
        Action::Title | Action::QueueAgain => {
            if let Some(session) = &mut online
                && session.round.is_some()
            {
                if managed_result && let Some(queue) = &mut queue {
                    queue.finish_assignment(matches!(action, Action::QueueAgain));
                }
                session.leave();
            }
        }
        Action::Rematch | Action::Heroes
            if *screen.get() == Screen::Results
                && online
                    .as_ref()
                    .is_some_and(|session| session.round.is_some()) =>
        {
            if let Some(session) = &mut online
                && !session.managed
            {
                session
                    .outgoing
                    .push(crosswinds_protocol::ClientRoomMessage::ReturnToRoom);
            }
            return;
        }
        Action::Rematch => {
            game.0.apply_command(MatchCommand::Rematch);
            *look = ShoulderLook::for_spawn(game.0.hero.facing.to_array());
            *previous = positions(&game.0);
        }
        _ => {}
    }
    let target = action.destination(*screen.get());
    match (*screen.get(), target) {
        (Screen::Title, Screen::Heroes | Screen::CampaignQueue) => {
            fade.go_with(
                target,
                ViewAnimation::FadeAndSlide(SlideXyAligned::from_turns(0.5)),
            );
        }
        (Screen::Heroes, Screen::Title) => {
            fade.go_with(
                target,
                ViewAnimation::SlideXyAligned(SlideXyAligned::from_turns(0.0)),
            );
        }
        (Screen::Heroes | Screen::Results, _)
        | (Screen::EscMenu | Screen::LeaveConfirm, Screen::Title) => fade.go(target),
        _ => next.set(target),
    }
}

fn needs_leave_confirmation(screen: Screen, connected: bool, action: Action) -> bool {
    connected
        && screen == Screen::EscMenu
        && matches!(
            action,
            Action::Title | Action::Heroes | Action::ExitCrosswinds
        )
}

fn keyboard_action(screen: Screen, keys: &ButtonInput<KeyCode>) -> Option<Action> {
    action_for_key(screen, |key| keys.just_pressed(key))
}

pub(crate) fn keyboard_destination(screen: Screen, key: KeyCode) -> Screen {
    if cfg!(debug_assertions) && key == KeyCode::Backquote {
        match screen {
            Screen::DebugTitle => return Screen::Title,
            Screen::DebugMatch => return Screen::Playing,
            Screen::DebugResults => return Screen::Results,
            _ => {}
        }
    }
    action_for_key(screen, |candidate| candidate == key)
        .map_or(screen, |action| action.destination(screen))
}

fn action_for_key(screen: Screen, pressed: impl Fn(KeyCode) -> bool) -> Option<Action> {
    match screen {
        Screen::Title | Screen::Playing | Screen::Results
            if cfg!(debug_assertions) && pressed(KeyCode::Backquote) =>
        {
            Some(Action::Debug)
        }
        Screen::Title | Screen::EscMenu if pressed(KeyCode::KeyS) => Some(Action::Settings),
        Screen::Title if pressed(KeyCode::KeyC) => Some(Action::Online),
        Screen::Title => pressed(KeyCode::Enter).then_some(Action::Heroes),
        Screen::Loading
        | Screen::LoadFailed
        | Screen::TitleSettings
        | Screen::MatchSettings
        | Screen::CampaignQueue
        | Screen::DebugTitle
        | Screen::DebugMatch
        | Screen::DebugResults
        | Screen::OnlineRoom
        | Screen::OnlineLoading => None,
        Screen::Heroes if pressed(KeyCode::Escape) => Some(Action::Title),
        Screen::Heroes => HERO_SHORTCUTS
            .into_iter()
            .zip(HeroDefinition::roster())
            .find_map(|((key, _), hero)| pressed(key).then_some(Action::Play(hero.id))),
        Screen::Playing => pressed(KeyCode::Escape).then_some(Action::OpenEscMenu),
        Screen::EscMenu if pressed(KeyCode::Escape) => Some(Action::Resume),
        Screen::LeaveConfirm => pressed(KeyCode::Escape).then_some(Action::CancelLeave),
        Screen::Results if pressed(KeyCode::KeyR) => Some(Action::Rematch),
        Screen::EscMenu | Screen::Results => pressed(KeyCode::KeyH).then_some(Action::Heroes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;

    #[test]
    fn play_shortcuts_are_inactive_during_startup() {
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::Enter);
        keys.press(KeyCode::Digit1);
        assert!(keyboard_action(Screen::Loading, &keys).is_none());
        assert!(keyboard_action(Screen::LoadFailed, &keys).is_none());
        assert!(matches!(
            keyboard_action(Screen::Title, &keys),
            Some(Action::Heroes)
        ));
        assert_eq!(
            keyboard_destination(Screen::Title, KeyCode::KeyC),
            Screen::CampaignQueue
        );
    }

    #[test]
    fn match_keeps_running_with_gameplay_input_disabled_in_menus() {
        #[derive(Default, Resource)]
        struct MatchEntries(usize);

        let mut app = App::new();
        let initial = MatchState::new(HeroId::Sable);
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_millis(17),
            ))
            .init_resource::<crate::settings::ClientSettings>()
            .insert_resource(positions(&initial))
            .insert_resource(Game(initial))
            .init_resource::<ShoulderLook>()
            .init_resource::<PlayerInput>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<MatchEntries>()
            .add_plugins((MatchMenu, crate::settings_menu::SettingsMenu))
            .add_systems(OnEnter(LiveMatch), |mut entries: ResMut<MatchEntries>| {
                entries.0 += 1
            })
            .add_systems(
                PreUpdate,
                crate::sample_input.run_if(in_state(Screen::Playing)),
            )
            .add_systems(FixedUpdate, crate::tick.run_if(in_state(LiveMatch)));
        app.world_mut()
            .resource_mut::<NextState<Screen>>()
            .set(Screen::Title);
        app.update();
        let press = |app: &mut App, key| {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
            app.update();
            while app.world().resource::<ViewTransition>().blocks_input() {
                app.update();
            }
        };
        let screen = |app: &App| *app.world().resource::<State<Screen>>().get();
        assert_eq!(screen(&app), Screen::Title);
        press(&mut app, KeyCode::KeyS);
        assert_eq!(screen(&app), Screen::TitleSettings);
        press(&mut app, KeyCode::Escape);
        assert_eq!(screen(&app), Screen::Title);
        press(&mut app, KeyCode::Enter);
        assert_eq!(screen(&app), Screen::Heroes);
        let mut menu_actions = app.world_mut().query::<&Action>();
        let hero_buttons: Vec<_> = menu_actions
            .iter(app.world())
            .filter_map(|action| match action {
                Action::Play(hero) => Some(*hero),
                _ => None,
            })
            .collect();
        let roster = HeroDefinition::roster();
        assert_eq!(hero_buttons.len(), roster.len());
        for (index, hero) in roster.iter().enumerate() {
            assert!(hero_buttons.contains(&hero.id));
            if let Some(&(key, _)) = HERO_SHORTCUTS.get(index) {
                let mut keys = ButtonInput::default();
                keys.press(key);
                assert!(matches!(
                    keyboard_action(Screen::Heroes, &keys),
                    Some(Action::Play(id)) if id == hero.id
                ));
            }
        }
        press(&mut app, KeyCode::Digit1);
        assert_eq!(screen(&app), Screen::Playing);
        assert_eq!(
            app.world().resource::<Game>().0.hero.definition.id,
            HeroId::Brann
        );

        app.world_mut().resource_mut::<ShoulderLook>().captured = true;
        press(&mut app, KeyCode::Escape);
        assert_eq!(screen(&app), Screen::EscMenu);
        assert!(!app.world().resource::<ShoulderLook>().captured);
        let camera_heading = app.world().resource::<ShoulderLook>().heading();
        let check_live_menu = |app: &mut App| {
            let before = &app.world().resource::<Game>().0;
            let (time, position) = (before.time, before.hero.position);
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .press(MouseButton::Left);
            press(app, KeyCode::KeyW);
            press(app, KeyCode::Space);
            app.world_mut()
                .resource_mut::<PlayerInput>()
                .pending
                .push(MatchCommand::Move {
                    direction: Vec3::X.to_array(),
                });
            app.world_mut().run_schedule(FixedUpdate);
            let game = &app.world().resource::<Game>().0;
            assert!(game.time > time);
            assert_eq!(game.hero.position, position);
            assert_eq!(
                app.world().resource::<ShoulderLook>().heading(),
                camera_heading
            );
            let input = app.world().resource::<PlayerInput>();
            assert_eq!(input.movement, Vec3::ZERO);
            assert!(input.pending.is_empty());
            assert_eq!(app.world().resource::<MatchEntries>().0, 1);
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .reset_all();
        };
        check_live_menu(&mut app);
        press(&mut app, KeyCode::KeyS);
        assert_eq!(screen(&app), Screen::MatchSettings);
        check_live_menu(&mut app);
        press(&mut app, KeyCode::Escape);
        assert_eq!(screen(&app), Screen::EscMenu);
        press(&mut app, KeyCode::Escape);
        assert_eq!(screen(&app), Screen::Playing);
        assert_eq!(app.world().resource::<MatchEntries>().0, 1);

        press(&mut app, KeyCode::Escape);
        press(&mut app, KeyCode::KeyS);
        assert_eq!(screen(&app), Screen::MatchSettings);
        app.world_mut().resource_mut::<Game>().0.gale_core = 0.0;
        app.world_mut().run_schedule(FixedUpdate);
        app.update();
        assert_eq!(screen(&app), Screen::Results);
        press(&mut app, KeyCode::KeyR);
        assert_eq!(screen(&app), Screen::Playing);
        let match_state = &app.world().resource::<Game>().0;
        assert_eq!(match_state.gale_core, 1000.0);
        assert_eq!(match_state.hero.definition.id, HeroId::Brann);

        let click = |app: &mut App, find: fn(&Action) -> bool| {
            let button = app
                .world_mut()
                .query::<(Entity, &Action)>()
                .iter(app.world())
                .find(|(_, action)| find(action))
                .unwrap()
                .0;
            app.world_mut().entity_mut(button).insert(Pressed);
            app.update();
            app.update();
            while app.world().resource::<ViewTransition>().blocks_input() {
                app.update();
            }
        };
        press(&mut app, KeyCode::Escape);
        click(&mut app, |action| matches!(action, Action::Resume));
        assert_eq!(screen(&app), Screen::Playing);
        press(&mut app, KeyCode::Escape);
        click(&mut app, |action| matches!(action, Action::Title));
        assert_eq!(screen(&app), Screen::Title);
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Digit1);
        press(&mut app, KeyCode::Escape);
        let mut exits = app.world().resource::<Messages<AppExit>>().get_cursor();
        click(&mut app, |action| matches!(action, Action::ExitCrosswinds));
        assert!(
            exits
                .read(app.world().resource::<Messages<AppExit>>())
                .any(|exit| *exit == AppExit::Success)
        );
    }

    #[test]
    fn leaving_an_online_match_requires_confirmation_and_keeps_the_match_live() {
        assert!(needs_leave_confirmation(
            Screen::EscMenu,
            true,
            Action::Title
        ));
        assert!(needs_leave_confirmation(
            Screen::EscMenu,
            true,
            Action::ExitCrosswinds
        ));
        assert!(!needs_leave_confirmation(
            Screen::EscMenu,
            false,
            Action::Title
        ));
        assert!(!needs_leave_confirmation(
            Screen::Results,
            true,
            Action::Title
        ));
        assert!(Screen::LeaveConfirm.match_is_live());
        assert_eq!(
            keyboard_destination(Screen::LeaveConfirm, KeyCode::Escape),
            Screen::EscMenu
        );
    }
}
