use crate::{
    bindings::{ALL, Control, KeyBinding},
    frame_pacing::NativeRefresh,
    menu::{Screen, SettingsTab as Page},
    modal::{self, font},
    settings::{self, ClientSettings, DisplayMode, DisplayNotice, Monitors, PlayerSettings},
    ui_style as style,
};
use bevy::{
    a11y::AccessibilityNode,
    picking::Pickable,
    prelude::*,
    ui::{InteractionDisabled, Pressed},
    ui_widgets::{
        Button, Slider, SliderPrecision, SliderStep, SliderThumb, SliderValue, TrackClick,
        ValueChange,
    },
    window::PrimaryWindow,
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
                (interact.run_if(crate::too_small::fits), refresh)
                    .chain()
                    .run_if(in_state(SettingsOpen)),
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
    Dpi(i32),
    Bind(Control),
    Change(Preference, f32),
    DefaultFrameRate,
    Back,
}

#[derive(Component)]
enum Label {
    Binding(Control),
    Resolution,
    Dpi,
    DisplayNotice,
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
            Self::Volume | Self::Sensitivity | Self::UiScale => adjustment(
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
            crate::ui_style::HoverMotion::button(false),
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
                adjustment(form, Label::Dpi, Action::Dpi(-1), Action::Dpi(1));
                form.spawn((
                    Label::DisplayNotice,
                    Text::default(),
                    font(13.0),
                    TextColor(style::PEACH),
                ));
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
                for setting in [
                    Preference::Sensitivity,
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
    (monitors, windows): (Monitors, Query<&Window, With<PrimaryWindow>>),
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
            Action::Back => back(*screen.get(), &mut next),
            Action::Mode(mode) => settings::select_mode(
                &mut settings,
                mode,
                windows
                    .single()
                    .ok()
                    .and_then(|window| settings::current_monitor(window, &monitors))
                    .map(|(_, monitor)| monitor),
            ),
            Action::Resolution(step) => {
                let monitor = windows
                    .single()
                    .ok()
                    .and_then(|window| settings::current_monitor(window, &monitors))
                    .map(|(_, monitor)| monitor);
                let sizes = settings::resolution_presets(monitor, settings.values().window_mode);
                settings.change(|values| {
                    let current = (values.window_width, values.window_height);
                    let next = if step > 0 {
                        sizes.iter().find(|size| (size.x, size.y) > current)
                    } else {
                        sizes.iter().rev().find(|size| (size.x, size.y) < current)
                    };
                    if let Some(size) = next {
                        values.window_width = size.x;
                        values.window_height = size.y;
                    }
                });
            }
            Action::Dpi(step) => settings.change(|values| {
                let current = values
                    .dpi_scale
                    .map_or(0, |scale| (scale * 4.0).round() as i32 - 1);
                let next = (current + step).clamp(0, 15);
                values.dpi_scale = (next != 0).then_some((next + 1) as f32 / 4.0);
            }),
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
    mut commands: Commands,
    settings: Res<ClientSettings>,
    page: Res<SettingsPage>,
    screen: Res<State<Screen>>,
    mut pages: Query<(&Page, &mut Node), Without<Label>>,
    mut labels: Query<(&Label, &mut Text, Option<&mut Node>)>,
    mut buttons: Query<(
        Entity,
        &Action,
        &mut crate::ui_style::HoverMotion,
        Has<InteractionDisabled>,
    )>,
    (monitors, windows, notice): (
        Monitors,
        Query<&Window, With<PrimaryWindow>>,
        Option<Res<DisplayNotice>>,
    ),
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
    let window = windows.single().ok();
    let monitor = window
        .and_then(|window| settings::current_monitor(window, &monitors))
        .map(|(_, monitor)| monitor);
    let presets = settings::resolution_presets(monitor, values.window_mode);
    let size = (values.window_width, values.window_height);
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
                "{}   {} × {} px",
                if values.window_mode == DisplayMode::Fullscreen {
                    "Resolution"
                } else {
                    "Windowed size"
                },
                values.window_width,
                values.window_height
            ),
            Label::Dpi => values.dpi_scale.map_or_else(
                || {
                    format!(
                        "DPI scale   Auto ({:.2}×)",
                        window.map_or(1.0, Window::scale_factor)
                    )
                },
                |scale| format!("DPI scale   {scale:.2}×"),
            ),
            Label::DisplayNotice => {
                let message = notice.as_ref().and_then(|notice| notice.0).unwrap_or("");
                if let Some(mut node) = node {
                    node.display = if message.is_empty() {
                        Display::None
                    } else {
                        Display::Flex
                    };
                }
                message.into()
            }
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
    for (entity, action, mut motion, disabled) in &mut buttons {
        let selected = match *action {
            Action::Page(tab) => active == tab,
            Action::Mode(mode) => values.window_mode == mode,
            Action::Bind(control) => page.rebinding == Some(control),
            _ => false,
        };
        motion.select(selected);
        let unavailable = match *action {
            Action::Mode(mode) => !settings::mode_available(mode, monitor),
            Action::Resolution(step) => !presets.iter().any(|preset| {
                if step > 0 {
                    (preset.x, preset.y) > size
                } else {
                    (preset.x, preset.y) < size
                }
            }),
            Action::Dpi(step) if step > 0 => {
                values.dpi_scale.is_some_and(|dpi| dpi >= settings::MAX_DPI)
            }
            Action::Dpi(_) => values.dpi_scale.is_none(),
            _ => false,
        };
        if unavailable != disabled {
            if unavailable {
                commands.entity(entity).insert(InteractionDisabled);
            } else {
                commands.entity(entity).remove::<InteractionDisabled>();
            }
        }
    }
}

fn despawn(mut commands: Commands, overlays: Query<Entity, With<SettingsOverlay>>) {
    for entity in &overlays {
        commands.entity(entity).despawn();
    }
}
