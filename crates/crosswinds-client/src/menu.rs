use bevy::{
    prelude::*,
    text::FontSize,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};
use crosswinds_sim::{DisplayMode, HeroDefinition, HeroId, MatchCommand, MatchOutcome, MatchState};

use crate::{
    Game, PlayerInput, PreviousPositions, ShoulderLook, positions, settings::ClientSettings,
};

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, States)]
pub(crate) enum Screen {
    #[default]
    Title,
    TitleSettings,
    Heroes,
    Playing,
    Paused,
    PauseSettings,
    Results,
}

#[derive(Clone, Copy, Component)]
enum Action {
    Heroes,
    Title,
    Play(HeroId),
    Pause,
    Resume,
    Rematch,
    Settings,
    SettingsBack,
    Display(DisplayMode),
}

#[derive(Component)]
struct Overlay;

pub(crate) struct MatchMenu;

impl Plugin for MatchMenu {
    fn build(&self, app: &mut App) {
        app.init_state::<Screen>()
            .add_systems(OnEnter(Screen::Title), show_menu)
            .add_systems(OnEnter(Screen::TitleSettings), show_menu)
            .add_systems(OnEnter(Screen::Heroes), show_menu)
            .add_systems(OnEnter(Screen::Paused), show_menu)
            .add_systems(OnEnter(Screen::PauseSettings), show_menu)
            .add_systems(OnEnter(Screen::Results), show_menu)
            .add_systems(OnExit(Screen::Title), clear_menu)
            .add_systems(OnExit(Screen::TitleSettings), clear_menu)
            .add_systems(OnExit(Screen::Heroes), clear_menu)
            .add_systems(OnExit(Screen::Paused), clear_menu)
            .add_systems(OnExit(Screen::PauseSettings), clear_menu)
            .add_systems(OnExit(Screen::Results), clear_menu)
            .add_systems(OnExit(Screen::Playing), suspend_controls)
            .add_systems(Update, (menu_input, display_mode_buttons));
    }
}

fn show_menu(mut commands: Commands, screen: Res<State<Screen>>, game: Res<Game>) {
    let mut actions = Vec::new();
    let (heading, detail) = match screen.get() {
        Screen::Title => {
            actions.push((Action::Heroes, "Enter", "Play offline".to_owned()));
            actions.push((Action::Settings, "S", "Settings".into()));
            ("Crosswinds", "Gale Reach / One player versus bots")
        }
        Screen::Heroes => {
            for (key, hero) in ["1", "2", "3"].into_iter().zip(HeroDefinition::roster()) {
                actions.push((Action::Play(hero.id), key, hero.name.clone()));
            }
            actions.push((Action::Title, "Esc", "Back".into()));
            ("Choose a hero", "Lead Tide on Gale Reach.")
        }
        Screen::Paused => {
            actions.push((Action::Resume, "Esc", "Resume match".into()));
            actions.push((Action::Settings, "S", "Settings".into()));
            actions.push((Action::Heroes, "H", "Hero select".into()));
            (
                "Match paused",
                "Click the arena after resuming to capture the mouse.",
            )
        }
        Screen::TitleSettings | Screen::PauseSettings => {
            for (mode, key, label) in [
                (DisplayMode::Windowed, "F9", "Windowed"),
                (
                    DisplayMode::FullscreenWindowed,
                    "F10",
                    "Fullscreen windowed",
                ),
                (DisplayMode::Fullscreen, "F11", "Exclusive fullscreen"),
            ] {
                actions.push((Action::Display(mode), key, label.into()));
            }
            actions.push((Action::SettingsBack, "Esc", "Back".into()));
            ("Display settings", "Changes take effect immediately.")
        }
        Screen::Results => {
            actions.push((Action::Rematch, "R", "Play again".into()));
            actions.push((Action::Heroes, "H", "Hero select".into()));
            match game.0.outcome {
                MatchOutcome::TideVictory => ("Tide wins", "Gale’s core has fallen."),
                MatchOutcome::GaleVictory => ("Gale wins", "Tide’s core has fallen."),
                MatchOutcome::InProgress => return,
            }
        }
        Screen::Playing => return,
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
                padding: UiRect::all(Val::Px(22.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.05, 0.08, 0.78)),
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
                BackgroundColor(Color::srgb(0.035, 0.105, 0.15)),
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
                for (action, key, label) in actions {
                    panel
                        .spawn((
                            Button,
                            action,
                            Node {
                                min_height: Val::Px(35.0),
                                padding: UiRect::horizontal(Val::Px(11.0)),
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::SpaceBetween,
                                ..default()
                            },
                            BackgroundColor(button_color(Interaction::None)),
                        ))
                        .with_children(|row| {
                            row.spawn((
                                Text::new(label),
                                TextFont {
                                    font_size: FontSize::Px(17.0),
                                    ..default()
                                },
                            ));
                            row.spawn((
                                Text::new(key),
                                TextFont {
                                    font_size: FontSize::Px(14.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.65, 0.88, 0.95)),
                            ));
                        });
                }
            });
        });
}

fn button_color(interaction: Interaction) -> Color {
    match interaction {
        Interaction::None => Color::srgb(0.08, 0.17, 0.22),
        Interaction::Hovered => Color::srgb(0.11, 0.25, 0.32),
        Interaction::Pressed => Color::srgb(0.16, 0.32, 0.39),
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
    look.attack_ready = false;
    *input = PlayerInput::default();
    if let Ok(mut cursor) = cursor.single_mut() {
        cursor.grab_mode = CursorGrabMode::None;
        cursor.visible = true;
    }
}

type MenuButtons<'w, 's> = Query<
    'w,
    's,
    (
        &'static Interaction,
        &'static Action,
        &'static mut BackgroundColor,
    ),
    Changed<Interaction>,
>;

fn menu_input(
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<State<Screen>>,
    mut next: ResMut<NextState<Screen>>,
    mut game: ResMut<Game>,
    mut look: ResMut<ShoulderLook>,
    mut previous: ResMut<PreviousPositions>,
    mut buttons: MenuButtons,
) {
    let mut click = None;
    for (&interaction, &action, mut color) in &mut buttons {
        color.0 = button_color(interaction);
        if interaction == Interaction::Pressed {
            click = Some(action);
        }
    }
    let action = click.or_else(|| keyboard_action(*screen.get(), &keys));
    let Some(action) = action else {
        return;
    };
    let destination = match action {
        Action::Heroes => Screen::Heroes,
        Action::Title => Screen::Title,
        Action::Play(hero) => {
            game.0 = MatchState::new(hero);
            *look = ShoulderLook::default();
            *previous = positions(&game.0);
            Screen::Playing
        }
        Action::Pause => Screen::Paused,
        Action::Resume => Screen::Playing,
        Action::Settings if *screen.get() == Screen::Paused => Screen::PauseSettings,
        Action::Settings => Screen::TitleSettings,
        Action::SettingsBack if *screen.get() == Screen::PauseSettings => Screen::Paused,
        Action::SettingsBack => Screen::Title,
        Action::Display(_) => return,
        Action::Rematch => {
            game.0.apply_command(MatchCommand::Rematch);
            *look = ShoulderLook::default();
            *previous = positions(&game.0);
            Screen::Playing
        }
    };
    next.set(destination);
}

fn display_mode_buttons(
    mut settings: ResMut<ClientSettings>,
    buttons: Query<(&Interaction, &Action), Changed<Interaction>>,
) {
    for (&interaction, &action) in &buttons {
        if let (Interaction::Pressed, Action::Display(mode)) = (interaction, action) {
            settings.set_display_mode(mode);
        }
    }
}

fn keyboard_action(screen: Screen, keys: &ButtonInput<KeyCode>) -> Option<Action> {
    let pressed = |key| keys.just_pressed(key);
    match screen {
        Screen::Title | Screen::Paused if pressed(KeyCode::KeyS) => Some(Action::Settings),
        Screen::Title => pressed(KeyCode::Enter).then_some(Action::Heroes),
        Screen::TitleSettings | Screen::PauseSettings => {
            pressed(KeyCode::Escape).then_some(Action::SettingsBack)
        }
        Screen::Heroes if pressed(KeyCode::Escape) => Some(Action::Title),
        Screen::Heroes => [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3]
            .into_iter()
            .zip(HeroDefinition::roster())
            .find_map(|(key, hero)| pressed(key).then_some(Action::Play(hero.id))),
        Screen::Playing => pressed(KeyCode::Escape).then_some(Action::Pause),
        Screen::Paused if pressed(KeyCode::Escape) => Some(Action::Resume),
        Screen::Results if pressed(KeyCode::KeyR) => Some(Action::Rematch),
        Screen::Paused | Screen::Results => pressed(KeyCode::KeyH).then_some(Action::Heroes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;

    #[test]
    fn keyboard_flows_through_hero_select_pause_results_and_rematch() {
        let mut app = App::new();
        let initial = MatchState::new(HeroId::Sable);
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_resource::<ClientSettings>()
            .insert_resource(positions(&initial))
            .insert_resource(Game(initial))
            .init_resource::<ShoulderLook>()
            .init_resource::<PlayerInput>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_plugins(MatchMenu)
            .add_systems(FixedUpdate, crate::tick.run_if(in_state(Screen::Playing)));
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
        };
        let screen = |app: &App| *app.world().resource::<State<Screen>>().get();
        assert_eq!(screen(&app), Screen::Title);
        press(&mut app, KeyCode::KeyS);
        assert_eq!(screen(&app), Screen::TitleSettings);
        press(&mut app, KeyCode::Escape);
        assert_eq!(screen(&app), Screen::Title);
        press(&mut app, KeyCode::Enter);
        assert_eq!(screen(&app), Screen::Heroes);
        press(&mut app, KeyCode::Digit1);
        assert_eq!(screen(&app), Screen::Playing);
        assert_eq!(
            app.world().resource::<Game>().0.hero.definition.id,
            HeroId::Brann
        );

        press(&mut app, KeyCode::Escape);
        assert_eq!(screen(&app), Screen::Paused);
        press(&mut app, KeyCode::KeyS);
        assert_eq!(screen(&app), Screen::PauseSettings);
        let time = app.world().resource::<Game>().0.time;
        app.world_mut().run_schedule(FixedUpdate);
        assert_eq!(app.world().resource::<Game>().0.time, time);
        press(&mut app, KeyCode::Escape);
        assert_eq!(screen(&app), Screen::Paused);
        press(&mut app, KeyCode::Escape);
        assert_eq!(screen(&app), Screen::Playing);

        app.world_mut().resource_mut::<Game>().0.gale_core = 0.0;
        app.world_mut().run_schedule(FixedUpdate);
        app.update();
        assert_eq!(screen(&app), Screen::Results);
        press(&mut app, KeyCode::KeyR);
        assert_eq!(screen(&app), Screen::Playing);
        let match_state = &app.world().resource::<Game>().0;
        assert_eq!(match_state.gale_core, 1000.0);
        assert_eq!(match_state.hero.definition.id, HeroId::Brann);
    }
}
