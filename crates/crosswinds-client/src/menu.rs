use bevy::{picking::hover::Hovered, ui::Pressed, ui_widgets::Button};
use bevy::{
    prelude::*,
    text::FontSize,
    window::{CursorOptions, PrimaryWindow},
};
use crosswinds_sim::{HeroDefinition, HeroId, MatchCommand, MatchOutcome, MatchState};

use crate::{Game, PlayerInput, PreviousPositions, ShoulderLook, positions, shoulder};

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
    MatchSettings,
    Results,
}

impl Screen {
    pub(crate) fn match_is_live(self) -> bool {
        matches!(
            self,
            Self::Playing | Self::EscMenu | Self::MatchSettings | Self::OnlineLoading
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
    OpenEscMenu,
    Resume,
    Rematch,
    Settings,
    ExitCrosswinds,
}

impl Action {
    fn destination(self, screen: Screen) -> Screen {
        match self {
            Self::Heroes => Screen::Heroes,
            Self::Online => Screen::CampaignQueue,
            Self::Title => Screen::Title,
            Self::Play(_) | Self::Resume | Self::Rematch => Screen::Playing,
            Self::OpenEscMenu => Screen::EscMenu,
            Self::Settings if screen == Screen::EscMenu => Screen::MatchSettings,
            Self::Settings => Screen::TitleSettings,
            Self::ExitCrosswinds => screen,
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

pub(crate) const MATCH_MENU_PANEL: Color = Color::srgba(0.025, 0.065, 0.09, 0.70);
pub(crate) const MATCH_MENU_VEIL: Color = Color::srgba(0.02, 0.05, 0.08, 0.24);

pub(crate) struct MatchMenu;

impl Plugin for MatchMenu {
    fn build(&self, app: &mut App) {
        app.init_state::<Screen>()
            .add_computed_state::<LiveMatch>()
            .init_resource::<MenuFade>()
            .add_systems(Update, update_menu_fade.after(menu_input))
            .add_systems(OnEnter(Screen::Loading), show_menu)
            .add_systems(OnEnter(Screen::LoadFailed), show_menu)
            .add_systems(OnEnter(Screen::Title), show_menu)
            .add_systems(OnEnter(Screen::Heroes), show_menu)
            .add_systems(OnEnter(Screen::EscMenu), show_menu)
            .add_systems(OnEnter(Screen::Results), show_menu)
            .add_systems(OnExit(Screen::Title), clear_menu)
            .add_systems(OnExit(Screen::Loading), clear_menu)
            .add_systems(OnExit(Screen::Heroes), clear_menu)
            .add_systems(OnExit(Screen::EscMenu), clear_menu)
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
            }
            actions.push((Action::Title, "Esc", "Back".into()));
            ("Choose a hero", "Lead Tide on Gale Reach.")
        }
        Screen::EscMenu => {
            actions.push((Action::Resume, "Esc", "Back to game".into()));
            actions.push((Action::Settings, "S", "Settings".into()));
            actions.push((Action::Title, "", "Exit match".into()));
            actions.push((Action::ExitCrosswinds, "", "Exit Crosswinds".into()));
            ("Match menu", "")
        }
        Screen::TitleSettings | Screen::MatchSettings => return,
        Screen::Results => {
            if online
                .as_ref()
                .is_some_and(|session| session.round.is_some())
            {
                if !online.as_ref().is_some_and(|session| session.managed) {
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
    let esc_menu = *screen.get() == Screen::EscMenu;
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
            GlobalZIndex(20),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: if esc_menu {
                    JustifyContent::Center
                } else {
                    JustifyContent::Start
                },
                padding: UiRect::all(Val::Px(22.0)),
                ..default()
            },
            BackgroundColor(if esc_menu {
                MATCH_MENU_VEIL
            } else {
                Color::srgba(0.02, 0.05, 0.08, veil)
            }),
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: Val::Percent(100.0),
                    max_width: Val::Px(430.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(7.0),
                    padding: UiRect::all(Val::Px(22.0)),
                    ..default()
                },
                BackgroundColor(if esc_menu {
                    MATCH_MENU_PANEL
                } else {
                    Color::srgb(0.035, 0.105, 0.15)
                }),
            ))
            .with_children(|panel| {
                panel.spawn((
                    Text::new(heading),
                    TextFont {
                        font_size: FontSize::Px(34.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.82, 0.96, 1.0)),
                ));
                if !detail.is_empty() {
                    panel.spawn((
                        Text::new(detail),
                        TextFont {
                            font_size: FontSize::Px(15.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.64, 0.81, 0.87)),
                        Node {
                            margin: UiRect::bottom(Val::Px(7.0)),
                            ..default()
                        },
                    ));
                }
                for (action, key, label) in actions {
                    panel
                        .spawn((
                            Button,
                            Hovered::default(),
                            action,
                            Node {
                                min_height: Val::Px(35.0),
                                padding: UiRect::horizontal(Val::Px(11.0)),
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::SpaceBetween,
                                ..default()
                            },
                            BackgroundColor(button_color(false, false)),
                        ))
                        .with_children(|row| {
                            row.spawn((
                                Text::new(label),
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
                                    TextColor(Color::srgb(0.65, 0.88, 0.95)),
                                ));
                            }
                        });
                }
            });
        });
}

fn button_color(hovered: bool, pressed: bool) -> Color {
    if pressed {
        Color::srgb(0.16, 0.32, 0.39)
    } else if hovered {
        Color::srgb(0.11, 0.25, 0.32)
    } else {
        Color::srgb(0.08, 0.17, 0.22)
    }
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
    ),
>;

fn menu_input(
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<State<Screen>>,
    (mut next, mut fade): (ResMut<NextState<Screen>>, ResMut<MenuFade>),
    (mut game, mut look, mut previous): (
        ResMut<Game>,
        ResMut<ShoulderLook>,
        ResMut<PreviousPositions>,
    ),
    mut exit: MessageWriter<AppExit>,
    mut buttons: MenuButtons,
    mut online: Option<ResMut<crate::net::Online>>,
) {
    if fade.blocks_input() {
        return;
    }
    let mut click = None;
    for (hovered, pressed, &action, mut color) in &mut buttons {
        color.set_if_neq(BackgroundColor(button_color(
            hovered.get(),
            pressed.is_some(),
        )));
        if pressed.is_some_and(|state| state.is_added()) {
            click = Some(action);
        }
    }
    let action = click.or_else(|| keyboard_action(*screen.get(), &keys));
    let Some(action) = action else {
        return;
    };
    match action {
        Action::ExitCrosswinds => {
            exit.write(AppExit::Success);
            return;
        }
        Action::Play(hero) => reset_bot_match(hero, &mut game, &mut look, &mut previous),
        Action::Title => {
            if let Some(session) = &mut online
                && session.round.is_some()
            {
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
    if matches!(
        (*screen.get(), target),
        (Screen::Title, Screen::Heroes | Screen::CampaignQueue) | (Screen::Heroes, Screen::Title)
    ) {
        fade.go(target);
    } else {
        next.set(target);
    }
}

fn keyboard_action(screen: Screen, keys: &ButtonInput<KeyCode>) -> Option<Action> {
    action_for_key(screen, |key| keys.just_pressed(key))
}

pub(crate) fn keyboard_destination(screen: Screen, key: KeyCode) -> Screen {
    action_for_key(screen, |candidate| candidate == key)
        .map_or(screen, |action| action.destination(screen))
}

fn action_for_key(screen: Screen, pressed: impl Fn(KeyCode) -> bool) -> Option<Action> {
    match screen {
        Screen::Title | Screen::EscMenu if pressed(KeyCode::KeyS) => Some(Action::Settings),
        Screen::Title if pressed(KeyCode::KeyC) => Some(Action::Online),
        Screen::Title => pressed(KeyCode::Enter).then_some(Action::Heroes),
        Screen::Loading
        | Screen::LoadFailed
        | Screen::TitleSettings
        | Screen::MatchSettings
        | Screen::CampaignQueue
        | Screen::OnlineRoom
        | Screen::OnlineLoading => None,
        Screen::Heroes if pressed(KeyCode::Escape) => Some(Action::Title),
        Screen::Heroes => HERO_SHORTCUTS
            .into_iter()
            .zip(HeroDefinition::roster())
            .find_map(|((key, _), hero)| pressed(key).then_some(Action::Play(hero.id))),
        Screen::Playing => pressed(KeyCode::Escape).then_some(Action::OpenEscMenu),
        Screen::EscMenu if pressed(KeyCode::Escape) => Some(Action::Resume),
        Screen::Results if pressed(KeyCode::KeyR) => Some(Action::Rematch),
        Screen::EscMenu | Screen::Results => pressed(KeyCode::KeyH).then_some(Action::Heroes),
    }
}

#[derive(Default, Resource)]
pub(crate) struct MenuFade {
    stage: Option<FadeStage>,
    elapsed: f32,
}

#[derive(Clone, Copy)]
enum FadeStage {
    Out(Screen),
    Change,
    In,
}

impl MenuFade {
    pub(crate) fn blocks_input(&self) -> bool {
        self.stage.is_some()
    }

    pub(crate) fn go(&mut self, target: Screen) {
        if self.stage.is_none() {
            self.stage = Some(FadeStage::Out(target));
            self.elapsed = 0.0;
        }
    }
}

#[derive(Component)]
struct FadeVeil;

fn update_menu_fade(
    mut commands: Commands,
    mut fade: ResMut<MenuFade>,
    mut next: ResMut<NextState<Screen>>,
    time: Res<Time<Real>>,
    mut overlays: Query<(Entity, &mut BackgroundColor), With<FadeVeil>>,
) {
    let Some(stage) = fade.stage else {
        return;
    };
    let duration = match stage {
        FadeStage::Out(_) => 0.16,
        FadeStage::Change => 0.0,
        FadeStage::In => 0.24,
    };
    fade.elapsed += time.delta_secs().min(0.05);
    let progress = if duration > 0.0 {
        (fade.elapsed / duration).min(1.0)
    } else {
        1.0
    };
    let eased = progress * progress * (3.0 - 2.0 * progress);
    let alpha = match stage {
        FadeStage::Out(target) if progress == 1.0 => {
            fade.stage = Some(FadeStage::Change);
            next.set(target);
            1.0
        }
        FadeStage::Out(_) => eased,
        FadeStage::Change => {
            fade.stage = Some(FadeStage::In);
            fade.elapsed = 0.0;
            1.0
        }
        FadeStage::In if progress == 1.0 => {
            fade.stage = None;
            for (entity, _) in &overlays {
                commands.entity(entity).despawn();
            }
            return;
        }
        FadeStage::In => 1.0 - eased,
    };
    let shade = BackgroundColor(Color::srgba(0.02, 0.05, 0.08, alpha));
    if let Ok((_, mut color)) = overlays.single_mut() {
        *color = shade;
    } else {
        commands.spawn((
            FadeVeil,
            Pickable::IGNORE,
            GlobalZIndex(90),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            shade,
        ));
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
            while app.world().resource::<MenuFade>().blocks_input() {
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
}
