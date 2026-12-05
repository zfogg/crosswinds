use crate::{
    bindings::{ALL, Control, KeyBinding},
    menu::Screen,
    settings::{ClientSettings, DisplayMode, PlayerSettings},
};
use bevy::{picking::hover::Hovered, ui::Pressed, ui_widgets::Button};
use bevy::{
    prelude::*,
    text::FontSize,
    window::{Monitor, PrimaryMonitor},
};

pub(crate) struct SettingsMenu;

impl Plugin for SettingsMenu {
    fn build(&self, app: &mut App) {
        app.init_resource::<SettingsPage>()
            .add_systems(OnEnter(Screen::TitleSettings), spawn)
            .add_systems(OnEnter(Screen::PauseSettings), spawn)
            .add_systems(OnExit(Screen::TitleSettings), despawn)
            .add_systems(OnExit(Screen::PauseSettings), despawn)
            .add_systems(
                Update,
                (interact, refresh)
                    .chain()
                    .run_if(|state: Res<State<Screen>>| {
                        matches!(state.get(), Screen::TitleSettings | Screen::PauseSettings)
                    }),
            );
    }
}

#[derive(Clone, Copy, Default, Component, PartialEq, Eq)]
enum Page {
    #[default]
    Display,
    Controls,
    AimAudio,
}

#[derive(Default, Resource)]
struct SettingsPage {
    page: Page,
    rebinding: Option<Control>,
}

#[derive(Clone, Copy, Component)]
enum Action {
    Page(Page),
    Mode(DisplayMode),
    Resolution(i32),
    Bind(Control),
    Change(Preference, f32),
    Back,
}

#[derive(Component)]
enum Label {
    Binding(Control),
    Resolution,
    Preference(Preference),
    SaveStatus,
}

#[derive(Clone, Copy)]
enum Preference {
    Vsync,
    Volume,
    Sensitivity,
    Invert,
    Shake,
}

impl Preference {
    fn show(self, parent: &mut ChildSpawnerCommands) {
        let label = Label::Preference(self);
        match self {
            Self::Volume | Self::Sensitivity => adjustment(
                parent,
                label,
                Action::Change(self, -0.1),
                Action::Change(self, 0.1),
            ),
            _ => button(
                parent,
                "",
                Action::Change(self, 0.0),
                Val::Percent(100.0),
                Some(label),
            ),
        }
    }

    fn change(self, values: &mut PlayerSettings, step: f32) {
        match self {
            Self::Vsync => values.vsync = !values.vsync,
            Self::Volume => values.master_volume = (values.master_volume + step).clamp(0.0, 1.0),
            Self::Sensitivity => {
                values.mouse_sensitivity = (values.mouse_sensitivity + step).clamp(0.05, 10.0);
            }
            Self::Invert => values.invert_y = !values.invert_y,
            Self::Shake => values.camera_shake = !values.camera_shake,
        }
    }

    fn text(self, values: &PlayerSettings) -> String {
        let enabled = |state| if state { "On" } else { "Off" };
        match self {
            Self::Vsync => format!("VSync   {}", enabled(values.vsync)),
            Self::Volume => format!("Master volume   {:.0}%", values.master_volume * 100.0),
            Self::Sensitivity => format!("Mouse sensitivity   {:.2}", values.mouse_sensitivity),
            Self::Invert => format!("Invert Y   {}", enabled(values.invert_y)),
            Self::Shake => format!("Camera shake   {}", enabled(values.camera_shake)),
        }
    }
}

#[derive(Component)]
struct SettingsOverlay;

const BASE: Color = Color::srgb(0.08, 0.17, 0.22);
const EMPHASIS: Color = Color::srgb(0.17, 0.34, 0.39);

fn font(size: f32) -> TextFont {
    TextFont {
        font_size: FontSize::Px(size),
        ..default()
    }
}

fn button(
    parent: &mut ChildSpawnerCommands,
    text: &str,
    action: Action,
    width: Val,
    label: Option<Label>,
) {
    parent
        .spawn((
            Button,
            Hovered::default(),
            action,
            BackgroundColor(BASE),
            Node {
                min_height: Val::Px(if matches!(action, Action::Bind(_)) {
                    26.0
                } else {
                    31.0
                }),
                width,
                padding: UiRect::horizontal(Val::Px(6.0)),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|button| {
            let mut child = button.spawn((
                Text::new(text),
                TextLayout::justify(Justify::Center),
                font(13.0),
                TextColor(Color::srgb(0.88, 0.95, 0.96)),
            ));
            if let Some(label) = label {
                child.insert(label);
            }
        });
}

fn adjustment(parent: &mut ChildSpawnerCommands, label: Label, down: Action, up: Action) {
    parent
        .spawn(Node {
            column_gap: Val::Px(6.0),
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|row| {
            row.spawn((
                label,
                Text::default(),
                font(14.0),
                Node {
                    flex_grow: 1.0,
                    ..default()
                },
            ));
            button(row, "-", down, Val::Px(35.0), None);
            button(row, "+", up, Val::Px(35.0), None);
        });
}

fn spawn(mut commands: Commands, mut page: ResMut<SettingsPage>) {
    *page = SettingsPage::default();
    commands
        .spawn((
            SettingsOverlay,
            GlobalZIndex(20),
            BackgroundColor(Color::srgba(0.02, 0.05, 0.08, 0.24)),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                padding: UiRect::all(Val::Px(8.0)),
                ..default()
            },
        ))
        .with_children(|overlay| {
            overlay
                .spawn((
                    BackgroundColor(Color::srgba(0.025, 0.065, 0.09, 0.70)),
                    Node {
                        width: Val::Percent(100.0),
                        max_width: Val::Px(576.0),
                        padding: UiRect::all(Val::Px(18.0)),
                        row_gap: Val::Px(10.0),
                        flex_direction: FlexDirection::Column,
                        ..default()
                    },
                ))
                .with_children(|panel| {
                    panel.spawn((Text::new("Settings"), font(25.0)));
                    panel
                        .spawn(Node {
                            column_gap: Val::Px(5.0),
                            ..default()
                        })
                        .with_children(|tabs| {
                            for (text, page) in [
                                ("Display", Page::Display),
                                ("Controls", Page::Controls),
                                ("Aim and audio", Page::AimAudio),
                            ] {
                                button(tabs, text, Action::Page(page), Val::Percent(32.0), None);
                            }
                        });
                    panel
                        .spawn((
                            Page::Display,
                            Node {
                                flex_direction: FlexDirection::Column,
                                row_gap: Val::Px(5.0),
                                ..default()
                            },
                        ))
                        .with_children(|form| {
                            form.spawn(Node {
                                column_gap: Val::Px(5.0),
                                ..default()
                            })
                            .with_children(|modes| {
                                for (text, mode) in [
                                    ("Windowed", DisplayMode::Windowed),
                                    ("Fullscreen windowed", DisplayMode::FullscreenWindowed),
                                    ("Exclusive fullscreen", DisplayMode::Fullscreen),
                                ] {
                                    button(
                                        modes,
                                        text,
                                        Action::Mode(mode),
                                        Val::Percent(32.0),
                                        None,
                                    );
                                }
                            });
                            adjustment(
                                form,
                                Label::Resolution,
                                Action::Resolution(-1),
                                Action::Resolution(1),
                            );
                            Preference::Vsync.show(form);
                        });
                    panel
                        .spawn((
                            Page::Controls,
                            Node {
                                display: Display::None,
                                flex_wrap: FlexWrap::Wrap,
                                column_gap: Val::Px(5.0),
                                row_gap: Val::Px(4.0),
                                ..default()
                            },
                        ))
                        .with_children(|form| {
                            for control in ALL {
                                button(
                                    form,
                                    "",
                                    Action::Bind(control),
                                    Val::Percent(49.0),
                                    Some(Label::Binding(control)),
                                );
                            }
                        });
                    panel
                        .spawn((
                            Page::AimAudio,
                            Node {
                                display: Display::None,
                                flex_direction: FlexDirection::Column,
                                row_gap: Val::Px(5.0),
                                ..default()
                            },
                        ))
                        .with_children(|form| {
                            for setting in [
                                Preference::Sensitivity,
                                Preference::Invert,
                                Preference::Shake,
                                Preference::Volume,
                            ] {
                                setting.show(form);
                            }
                        });
                    panel.spawn((
                        Label::SaveStatus,
                        Text::default(),
                        font(13.0),
                        TextColor(Color::srgb(1.0, 0.78, 0.61)),
                        Node {
                            display: Display::None,
                            ..default()
                        },
                    ));
                    button(panel, "Back  Esc", Action::Back, Val::Percent(100.0), None);
                });
        });
}

fn interact(
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<State<Screen>>,
    mut next: ResMut<NextState<Screen>>,
    monitors: Query<&Monitor, With<PrimaryMonitor>>,
    mut settings: ResMut<ClientSettings>,
    mut page: ResMut<SettingsPage>,
    buttons: Query<&Action, Added<Pressed>>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        if page.rebinding.take().is_none() {
            back(*screen.get(), &mut next);
        }
        return;
    }
    if let Some(control) = page.rebinding
        && let Some(key) = keys
            .get_just_pressed()
            .copied()
            .find_map(KeyBinding::from_key)
    {
        settings.rebind(control, key);
        page.rebinding = None;
        return;
    }
    for &action in &buttons {
        match action {
            Action::Page(selected) => {
                page.page = selected;
                page.rebinding = None;
            }
            Action::Bind(control) => page.rebinding = Some(control),
            Action::Back => back(*screen.get(), &mut next),
            Action::Mode(DisplayMode::Fullscreen) => {
                if let Ok(monitor) = monitors.single() {
                    let values = settings.values();
                    let size = UVec2::new(values.window_width, values.window_height);
                    if let Some(mode) = monitor.video_modes.iter().min_by_key(|mode| {
                        u64::from(mode.physical_size.x.abs_diff(size.x))
                            + u64::from(mode.physical_size.y.abs_diff(size.y))
                    }) {
                        settings.change(|values| {
                            values.window_mode = DisplayMode::Fullscreen;
                            values.window_width = mode.physical_size.x;
                            values.window_height = mode.physical_size.y;
                        });
                    }
                }
            }
            Action::Mode(mode) => settings.set_display_mode(mode),
            Action::Resolution(step) => {
                let mut sizes = vec![(640, 360), (1280, 720), (1920, 1080)];
                if let Ok(monitor) = monitors.single() {
                    if settings.values().window_mode == DisplayMode::Fullscreen {
                        sizes.clear();
                    }
                    sizes.extend(
                        monitor
                            .video_modes
                            .iter()
                            .map(|mode| (mode.physical_size.x, mode.physical_size.y)),
                    );
                }
                sizes.sort_unstable();
                sizes.dedup();
                settings.change(|values| {
                    let current = (values.window_width, values.window_height);
                    let next = if step > 0 {
                        sizes
                            .iter()
                            .find(|&&size| size > current)
                            .or_else(|| sizes.first())
                    } else {
                        sizes
                            .iter()
                            .rev()
                            .find(|&&size| size < current)
                            .or_else(|| sizes.last())
                    };
                    if let Some(&(width, height)) = next {
                        values.window_width = width;
                        values.window_height = height;
                    }
                });
            }
            Action::Change(preference, step) => {
                settings.change(|values| preference.change(values, step))
            }
        }
    }
}

fn back(screen: Screen, next: &mut NextState<Screen>) {
    next.set(if screen == Screen::PauseSettings {
        Screen::Paused
    } else {
        Screen::Title
    });
}

fn refresh(
    settings: Res<ClientSettings>,
    page: Res<SettingsPage>,
    mut pages: Query<(&Page, &mut Node), Without<Label>>,
    mut labels: Query<(&Label, &mut Text, Option<&mut Node>)>,
    mut buttons: Query<(&Action, &Hovered, Has<Pressed>, &mut BackgroundColor)>,
) {
    for (tab, mut node) in &mut pages {
        let visibility = if *tab == page.page {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != visibility {
            node.display = visibility;
        }
    }
    let values = settings.values();
    for (label, mut text, node) in &mut labels {
        let value = match *label {
            Label::Binding(control) => {
                let key = if page.rebinding == Some(control) {
                    "Press a key"
                } else {
                    settings.bindings().get(control).label()
                };
                format!("{}  {key}", control.name())
            }
            Label::Resolution => format!(
                "{}   {} x {}",
                if values.window_mode == DisplayMode::Fullscreen {
                    "Resolution"
                } else {
                    "Window size"
                },
                values.window_width,
                values.window_height
            ),
            Label::Preference(preference) => preference.text(values),
            Label::SaveStatus => {
                let display = if settings.save_failed() {
                    Display::Flex
                } else {
                    Display::None
                };
                if let Some(mut node) = node
                    && node.display != display
                {
                    node.display = display;
                }
                "Couldn't save settings. Retrying…".into()
            }
        };
        if **text != value {
            **text = value;
        }
    }
    for (action, hovered, pressed, mut color) in &mut buttons {
        let selected = match *action {
            Action::Page(tab) => page.page == tab,
            Action::Mode(mode) => values.window_mode == mode,
            Action::Bind(control) => page.rebinding == Some(control),
            _ => false,
        };
        let desired = if selected || hovered.get() || pressed {
            EMPHASIS
        } else {
            BASE
        };
        if color.0 != desired {
            color.0 = desired;
        }
    }
}

fn despawn(mut commands: Commands, overlays: Query<Entity, With<SettingsOverlay>>) {
    for entity in &overlays {
        commands.entity(entity).despawn();
    }
}
