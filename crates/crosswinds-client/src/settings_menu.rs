use crate::{
    bindings::{ALL, Control, KeyBinding},
    frame_pacing::NativeRefresh,
    menu::{Screen, SettingsTab as Page},
    modal::{self, font},
    settings::{CastMode, ClientSettings, DisplayMode, PlayerSettings, ReticleStyle},
    ui_style as style,
};
use bevy::{
    a11y::AccessibilityNode,
    picking::{Pickable, hover::Hovered},
    prelude::*,
    ui::Pressed,
    ui_widgets::{
        Button, Slider, SliderPrecision, SliderStep, SliderThumb, SliderValue, TrackClick,
        ValueChange,
    },
    window::{Monitor, PrimaryMonitor},
};

pub(crate) struct SettingsMenu;

impl Plugin for SettingsMenu {
    fn build(&self, app: &mut App) {
        app.init_resource::<SettingsPage>()
            .add_computed_state::<SettingsOpen>()
            .add_systems(OnEnter(SettingsOpen), spawn)
            .add_systems(OnExit(SettingsOpen), despawn)
            .add_systems(
                Update,
                (interact, refresh).chain().run_if(in_state(SettingsOpen)),
            );
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct SettingsOpen;

impl ComputedStates for SettingsOpen {
    type SourceStates = Screen;
    const ALLOW_SAME_STATE_TRANSITIONS: bool = false;

    fn compute(screen: Screen) -> Option<Self> {
        matches!(screen, Screen::TitleSettings(_) | Screen::MatchSettings(_)).then_some(Self)
    }
}

#[derive(Default, Resource)]
struct SettingsPage {
    rebinding: Option<Control>,
}

#[derive(Clone, Copy, Component)]
enum Action {
    Page(Page),
    Mode(DisplayMode),
    Resolution(i32),
    Bind(Control),
    Change(Preference, f32),
    ReticleColor([f32; 3]),
    DefaultFrameRate,
    Back,
}

#[derive(Component)]
enum Label {
    Binding(Control),
    Resolution,
    Preference(Preference),
    MinimapOpacity,
    SaveStatus,
}

#[derive(Clone, Copy)]
enum Preference {
    Vsync,
    FrameRate,
    Volume,
    Sensitivity,
    CastMode,
    ReticleStyle,
    ReticleOpacity,
    ReticleRed,
    ReticleGreen,
    ReticleBlue,
    Invert,
    Shake,
    UiScale,
    ReducedMotion,
    #[cfg(debug_assertions)]
    ScriptOverlay,
}

impl Preference {
    fn show(self, parent: &mut ChildSpawnerCommands) {
        let label = Label::Preference(self);
        match self {
            Self::FrameRate => adjustment(
                parent,
                label,
                Action::Change(self, -5.0),
                Action::Change(self, 5.0),
            ),
            Self::Volume
            | Self::Sensitivity
            | Self::UiScale
            | Self::ReticleOpacity
            | Self::ReticleRed
            | Self::ReticleGreen
            | Self::ReticleBlue => adjustment(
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

    fn change(self, values: &mut PlayerSettings, step: f32, default_fps: u32) {
        match self {
            Self::Vsync => values.vsync = !values.vsync,
            Self::FrameRate => {
                let current = values.max_fps.unwrap_or(default_fps);
                values.max_fps = Some(current.saturating_add_signed(step as i32));
            }
            Self::Volume => values.master_volume = (values.master_volume + step).clamp(0.0, 1.0),
            Self::Sensitivity => {
                values.mouse_sensitivity = (values.mouse_sensitivity + step).clamp(0.05, 10.0);
            }
            Self::CastMode => {
                values.cast_mode = match values.cast_mode {
                    CastMode::Regular => CastMode::Quick,
                    CastMode::Quick => CastMode::Instant,
                    CastMode::Instant => CastMode::Regular,
                };
            }
            Self::ReticleStyle => {
                values.reticle_style = match values.reticle_style {
                    ReticleStyle::ThreeDimensional => ReticleStyle::FloorLine,
                    ReticleStyle::FloorLine => ReticleStyle::ThreeDimensional,
                };
            }
            Self::ReticleOpacity => {
                values.reticle_opacity = (values.reticle_opacity + step).clamp(0.0, 1.0)
            }
            Self::ReticleRed => {
                values.reticle_color[0] = (values.reticle_color[0] + step).clamp(0.0, 1.0)
            }
            Self::ReticleGreen => {
                values.reticle_color[1] = (values.reticle_color[1] + step).clamp(0.0, 1.0)
            }
            Self::ReticleBlue => {
                values.reticle_color[2] = (values.reticle_color[2] + step).clamp(0.0, 1.0)
            }
            Self::Invert => values.invert_y = !values.invert_y,
            Self::Shake => values.camera_shake = !values.camera_shake,
            Self::UiScale => values.ui_scale = (values.ui_scale + step).clamp(0.75, 1.5),
            Self::ReducedMotion => values.reduced_motion = !values.reduced_motion,
            #[cfg(debug_assertions)]
            Self::ScriptOverlay => values.debug_script_ui = !values.debug_script_ui,
        }
    }

    fn text(self, values: &PlayerSettings) -> String {
        let enabled = |state| if state { "On" } else { "Off" };
        match self {
            Self::Vsync => format!("VSync   {}", enabled(values.vsync)),
            Self::FrameRate => match values.max_fps {
                None if cfg!(debug_assertions) => "Frame limit   Default (60 FPS)".into(),
                None => "Frame limit   Monitor refresh".into(),
                Some(0) => "Frame limit   Unlimited".into(),
                Some(fps) => format!("Frame limit   {fps} FPS"),
            },
            Self::Volume => format!("Master volume   {:.0}%", values.master_volume * 100.0),
            Self::Sensitivity => format!("Mouse sensitivity   {:.2}", values.mouse_sensitivity),
            Self::CastMode => format!("Casting mode   {:?}", values.cast_mode),
            Self::ReticleStyle => format!(
                "Reticle style   {}",
                match values.reticle_style {
                    ReticleStyle::ThreeDimensional => "3D",
                    ReticleStyle::FloorLine => "2D floor line",
                }
            ),
            Self::ReticleOpacity => {
                format!("Reticle opacity   {:.0}%", values.reticle_opacity * 100.0)
            }
            Self::ReticleRed => format!("Reticle red   {:.0}%", values.reticle_color[0] * 100.0),
            Self::ReticleGreen => {
                format!("Reticle green   {:.0}%", values.reticle_color[1] * 100.0)
            }
            Self::ReticleBlue => format!("Reticle blue   {:.0}%", values.reticle_color[2] * 100.0),
            Self::Invert => format!("Invert Y   {}", enabled(values.invert_y)),
            Self::Shake => format!("Camera shake   {}", enabled(values.camera_shake)),
            Self::UiScale => format!("Interface size   {:.0}%", values.ui_scale * 100.0),
            Self::ReducedMotion => format!("Reduced motion   {}", enabled(values.reduced_motion)),
            #[cfg(debug_assertions)]
            Self::ScriptOverlay => format!(
                "Script playback panel   {}",
                enabled(values.debug_script_ui)
            ),
        }
    }
}

#[derive(Component)]
struct SettingsOverlay;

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
            BackgroundColor(modal::BUTTON),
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

fn opacity_slider(parent: &mut ChildSpawnerCommands, value: f32) {
    const THUMB: f32 = 14.0;
    parent
        .spawn(Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(12.0),
            ..default()
        })
        .with_children(|row| {
            row.spawn((
                Label::MinimapOpacity,
                Text::default(),
                font(14.0),
                Node {
                    width: Val::Px(158.0),
                    ..default()
                },
            ));
            let mut slider = row.spawn((
                Slider {
                    track_click: TrackClick::Snap,
                    ..default()
                },
                SliderValue(value),
                SliderStep(0.05),
                SliderPrecision(2),
                Node {
                    height: Val::Px(30.0),
                    flex_grow: 1.0,
                    align_items: AlignItems::Center,
                    ..default()
                },
            ));
            slider.observe(update_opacity).with_children(|slider| {
                slider.spawn((
                    Pickable::IGNORE,
                    BackgroundColor(style::RULE),
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(4.0),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                ));
                slider
                    .spawn((
                        Pickable::IGNORE,
                        Node {
                            position_type: PositionType::Absolute,
                            right: Val::Px(THUMB),
                            left: Val::ZERO,
                            height: Val::Px(THUMB),
                            ..default()
                        },
                    ))
                    .with_child((
                        SliderThumb,
                        BackgroundColor(style::PINK),
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Percent(value * 100.0),
                            width: Val::Px(THUMB),
                            height: Val::Px(THUMB),
                            border_radius: BorderRadius::MAX,
                            ..default()
                        },
                    ));
            });
            slider.queue(|mut entity: EntityWorldMut| {
                if let Some(mut node) = entity.get_mut::<AccessibilityNode>() {
                    node.set_label("Minimap opacity");
                }
            });
        });
}

fn update_opacity(
    event: On<ValueChange<f32>>,
    mut settings: ResMut<ClientSettings>,
    mut commands: Commands,
    mut thumb: Single<&mut Node, With<SliderThumb>>,
    transition: Option<Res<crate::view_transition::ViewTransition>>,
) {
    if crate::view_transition::accepts_input(transition) {
        settings.change(|values| values.minimap_opacity = event.value);
        let opacity = settings.values().minimap_opacity;
        commands.entity(event.source).insert(SliderValue(opacity));
        thumb.left = Val::Percent(opacity * 100.0);
    }
}

fn spawn(mut commands: Commands, mut page: ResMut<SettingsPage>, settings: Res<ClientSettings>) {
    *page = SettingsPage::default();
    modal::spawn(&mut commands, SettingsOverlay, 576.0, |panel| {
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
                        button(modes, text, Action::Mode(mode), Val::Percent(32.0), None);
                    }
                });
                adjustment(
                    form,
                    Label::Resolution,
                    Action::Resolution(-1),
                    Action::Resolution(1),
                );
                Preference::Vsync.show(form);
                Preference::FrameRate.show(form);
                button(
                    form,
                    "Use default frame limit",
                    Action::DefaultFrameRate,
                    Val::Percent(100.0),
                    None,
                );
                Preference::UiScale.show(form);
                opacity_slider(form, settings.values().minimap_opacity);
                Preference::ReducedMotion.show(form);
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
                form.spawn((
                    Text::new("Reticle color"),
                    font(14.0),
                    TextColor(style::CREAM),
                ));
                form.spawn(Node {
                    display: Display::Flex,
                    column_gap: Val::Px(8.0),
                    ..default()
                })
                .with_children(|row| {
                    for color in [
                        [0.35, 0.82, 1.0],
                        [0.36, 0.95, 0.72],
                        [1.0, 0.75, 0.3],
                        [1.0, 0.46, 0.62],
                        [0.77, 0.56, 1.0],
                        [1.0, 1.0, 1.0],
                    ] {
                        row.spawn((
                            Button,
                            Hovered::default(),
                            Action::ReticleColor(color),
                            BackgroundColor(modal::BUTTON),
                            Node {
                                width: Val::Px(32.0),
                                height: Val::Px(32.0),
                                padding: UiRect::all(Val::Px(4.0)),
                                border_radius: BorderRadius::all(Val::Px(8.0)),
                                ..default()
                            },
                        ))
                        .with_child((
                            BackgroundColor(Color::srgb(color[0], color[1], color[2])),
                            Node {
                                width: Val::Percent(100.0),
                                height: Val::Percent(100.0),
                                border_radius: BorderRadius::all(Val::Px(5.0)),
                                ..default()
                            },
                            Pickable::IGNORE,
                        ));
                    }
                });
                for setting in [
                    Preference::Sensitivity,
                    Preference::CastMode,
                    Preference::ReticleStyle,
                    Preference::ReticleOpacity,
                    Preference::ReticleRed,
                    Preference::ReticleGreen,
                    Preference::ReticleBlue,
                    Preference::Invert,
                    Preference::Shake,
                    #[cfg(debug_assertions)]
                    Preference::ScriptOverlay,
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
}

fn interact(
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<State<Screen>>,
    mut next: ResMut<NextState<Screen>>,
    monitors: Query<&Monitor, With<PrimaryMonitor>>,
    native_refresh: Option<Res<NativeRefresh>>,
    mut settings: ResMut<ClientSettings>,
    mut page: ResMut<SettingsPage>,
    buttons: Query<&Action, Added<Pressed>>,
    transition: Option<Res<crate::view_transition::ViewTransition>>,
) {
    if !crate::view_transition::accepts_input(transition) {
        return;
    }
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
                page.rebinding = None;
                next.set_if_different(if matches!(screen.get(), Screen::MatchSettings(_)) {
                    Screen::MatchSettings(selected)
                } else {
                    Screen::TitleSettings(selected)
                });
            }
            Action::Bind(control) => page.rebinding = Some(control),
            Action::ReticleColor(color) => settings.change(|values| values.reticle_color = color),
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
                let default_fps = native_refresh
                    .as_deref()
                    .map_or(60, NativeRefresh::default_limit);
                settings.change(|values| preference.change(values, step, default_fps));
            }
            Action::DefaultFrameRate => settings.change(|values| values.max_fps = None),
        }
    }
}

fn back(screen: Screen, next: &mut NextState<Screen>) {
    next.set(if matches!(screen, Screen::MatchSettings(_)) {
        Screen::EscMenu
    } else {
        Screen::Title
    });
}

fn refresh(
    settings: Res<ClientSettings>,
    page: Res<SettingsPage>,
    screen: Res<State<Screen>>,
    mut pages: Query<(&Page, &mut Node), Without<Label>>,
    mut labels: Query<(&Label, &mut Text, Option<&mut Node>)>,
    mut buttons: Query<(&Action, &Hovered, Has<Pressed>, &mut BackgroundColor)>,
) {
    let (Screen::TitleSettings(active) | Screen::MatchSettings(active)) = *screen.get() else {
        return;
    };
    for (tab, mut node) in &mut pages {
        let visibility = if *tab == active {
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
            Label::MinimapOpacity => {
                format!("Minimap opacity   {:.0}%", values.minimap_opacity * 100.0)
            }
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
            Action::Page(tab) => active == tab,
            Action::Mode(mode) => values.window_mode == mode,
            Action::Bind(control) => page.rebinding == Some(control),
            Action::ReticleColor(color) => values.reticle_color == color,
            _ => false,
        };
        let desired = modal::button_color(hovered.get(), selected || pressed);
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
