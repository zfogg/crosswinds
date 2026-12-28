use crate::{
    bindings::{ALL, Control, KeyBinding},
    devices::{self, AudioDevices, CliDeviceOverrides},
    dropdown::{self, DropdownId, DropdownManager, DropdownOption, DropdownPicked},
    frame_pacing::NativeRefresh,
    menu::{Screen, SettingsTab as Page},
    modal::{self, font},
    settings::{
        self, CastMode, ClientSettings, DisplayMode, DisplayNotice, Monitors, PlayerSettings,
        ReticleStyle,
    },
    ui_style as style,
};
use bevy::{
    a11y::AccessibilityNode,
    feathers::controls::{ColorInputValue, FeathersColorInput},
    picking::Pickable,
    prelude::*,
    ui::{Checked, InteractionDisabled, Pressed},
    ui_widgets::{
        Button, Checkbox, Slider, SliderPrecision, SliderStep, SliderThumb, SliderValue,
        TrackClick, ValueChange,
    },
    window::PrimaryWindow,
};

pub(crate) struct SettingsMenu;

impl Plugin for SettingsMenu {
    fn build(&self, app: &mut App) {
        app.init_resource::<SettingsPage>()
            .init_resource::<DropdownManager>()
            .add_message::<DropdownPicked>()
            .add_computed_state::<SettingsOpen>()
            .add_systems(OnEnter(SettingsOpen), spawn)
            .add_systems(OnExit(SettingsOpen), despawn)
            .add_systems(
                Update,
                (interact.run_if(crate::too_small::fits), refresh)
                    .chain()
                    .after(dropdown::DropdownSystems)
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

const DROPDOWN_MONITOR: DropdownId = DropdownId("settings.monitor");
const DROPDOWN_SPEAKERS: DropdownId = DropdownId("settings.speakers");
const DROPDOWN_MICROPHONE: DropdownId = DropdownId("settings.microphone");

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
    Slider(SliderKind),
    SaveStatus,
}

#[derive(Clone, Copy)]
enum Preference {
    Vsync,
    FrameRate,
    Sensitivity,
    CastMode,
    ReticleStyle,
    ReticleOpacity,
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
            Self::Sensitivity => setting_slider(parent, SliderKind::Sensitivity, 1.0, false),
            Self::UiScale => setting_slider(parent, SliderKind::UiScale, 1.0, false),
            Self::ReticleOpacity => setting_slider(parent, SliderKind::ReticleOpacity, 0.9, false),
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

#[derive(Clone, Copy, Component, Debug, Eq, PartialEq)]
enum SliderKind {
    Minimap,
    Sensitivity,
    UiScale,
    ReticleOpacity,
    Master,
    Music,
    Effects,
    Voice,
}
impl SliderKind {
    fn limits(self) -> (f32, f32) {
        match self {
            Self::Sensitivity => (0.05, 10.0),
            Self::UiScale => (0.75, 1.5),
            _ => (0.0, 1.0),
        }
    }
    fn value(self, v: &PlayerSettings) -> f32 {
        match self {
            Self::Minimap => v.minimap_opacity,
            Self::Sensitivity => v.mouse_sensitivity,
            Self::UiScale => v.ui_scale,
            Self::ReticleOpacity => v.reticle_opacity,
            Self::Master => v.master_volume,
            Self::Music => v.music_volume,
            Self::Effects => v.effects_volume,
            Self::Voice => v.voice_volume,
        }
    }
    fn set(self, v: &mut PlayerSettings, value: f32) {
        match self {
            Self::Minimap => v.minimap_opacity = value,
            Self::Sensitivity => v.mouse_sensitivity = value,
            Self::UiScale => v.ui_scale = value,
            Self::ReticleOpacity => v.reticle_opacity = value,
            Self::Master => v.master_volume = value,
            Self::Music => v.music_volume = value,
            Self::Effects => v.effects_volume = value,
            Self::Voice => v.voice_volume = value,
        }
    }
    fn muted(self, v: &PlayerSettings) -> bool {
        match self {
            Self::Master => v.master_muted,
            Self::Music => v.music_muted,
            Self::Effects => v.effects_muted,
            Self::Voice => v.voice_muted,
            _ => false,
        }
    }
    fn toggle(self, v: &mut PlayerSettings) {
        match self {
            Self::Master => v.master_muted = !v.master_muted,
            Self::Music => v.music_muted = !v.music_muted,
            Self::Effects => v.effects_muted = !v.effects_muted,
            Self::Voice => v.voice_muted = !v.voice_muted,
            _ => {}
        }
    }
    fn text(self, v: &PlayerSettings) -> String {
        let name = match self {
            Self::Minimap => "Minimap opacity",
            Self::Sensitivity => "Mouse sensitivity",
            Self::UiScale => "Interface size",
            Self::ReticleOpacity => "Reticle opacity",
            Self::Master => "Master volume",
            Self::Music => "Music",
            Self::Effects => "Effects",
            Self::Voice => "Voice chat",
        };
        if self == Self::Sensitivity {
            format!("{name}   {:.2}", self.value(v))
        } else {
            format!("{name}   {:.0}%", self.value(v) * 100.0)
        }
    }
    fn fraction(self, value: f32) -> f32 {
        let (min, max) = self.limits();
        ((value - min) / (max - min)).clamp(0.0, 1.0)
    }
}
#[derive(Component)]
struct SettingThumb(SliderKind);

#[derive(Component)]
struct MuteMark(SliderKind);
fn setting_slider(parent: &mut ChildSpawnerCommands, kind: SliderKind, value: f32, mute: bool) {
    const THUMB: f32 = 14.0;
    let fraction = kind.fraction(value);
    parent
        .spawn(Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            ..default()
        })
        .with_children(|row| {
            row.spawn((
                Label::Slider(kind),
                Text::default(),
                font(14.0),
                Node {
                    width: Val::Px(170.0),
                    ..default()
                },
            ));
            let mut slider = row.spawn((
                kind,
                Slider {
                    track_click: TrackClick::Snap,
                    ..default()
                },
                SliderValue(fraction),
                SliderStep(0.01),
                SliderPrecision(2),
                Node {
                    height: Val::Px(30.0),
                    flex_grow: 1.0,
                    align_items: AlignItems::Center,
                    ..default()
                },
            ));
            slider
                .observe(update_setting_slider)
                .with_children(|slider| {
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
                            SettingThumb(kind),
                            BackgroundColor(style::PINK),
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Percent(fraction * 100.0),
                                width: Val::Px(THUMB),
                                height: Val::Px(THUMB),
                                border_radius: BorderRadius::MAX,
                                ..default()
                            },
                        ));
                });
            slider.queue(move |mut entity: EntityWorldMut| {
                if let Some(mut node) = entity.get_mut::<AccessibilityNode>() {
                    node.set_label(format!("{kind:?}"));
                }
            });
            if mute {
                row.spawn((
                    Checkbox,
                    kind,
                    Node {
                        width: Val::Px(82.0),
                        height: Val::Px(36.0),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::End,
                        column_gap: Val::Px(5.0),
                        ..default()
                    },
                ))
                .observe(update_mute)
                .with_children(|check| {
                    check.spawn((Text::new("Mute"), font(12.0), Pickable::IGNORE));
                    check
                        .spawn((
                            Pickable::IGNORE,
                            BackgroundColor(Color::WHITE),
                            Node {
                                width: Val::Px(26.0),
                                height: Val::Px(26.0),
                                border_radius: BorderRadius::all(Val::Px(4.0)),
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::Center,
                                ..default()
                            },
                        ))
                        .with_children(|square| {
                            square
                                .spawn((
                                    MuteMark(kind),
                                    Pickable::IGNORE,
                                    Node {
                                        width: Val::Percent(100.0),
                                        height: Val::Percent(100.0),
                                        display: Display::None,
                                        position_type: PositionType::Absolute,
                                        ..default()
                                    },
                                ))
                                .with_children(|mark| {
                                    for (left, top, width, angle) in
                                        [(5.0, 14.0, 8.0, 0.78), (10.0, 11.0, 14.0, -0.78)]
                                    {
                                        mark.spawn((
                                            Pickable::IGNORE,
                                            BackgroundColor(Color::BLACK),
                                            UiTransform::from_rotation(Rot2::radians(angle)),
                                            Node {
                                                position_type: PositionType::Absolute,
                                                left: Val::Px(left),
                                                top: Val::Px(top),
                                                width: Val::Px(width),
                                                height: Val::Px(3.5),
                                                border_radius: BorderRadius::MAX,
                                                ..default()
                                            },
                                        ));
                                    }
                                });
                        });
                });
            }
        });
}
fn record_settings_change(kind: SliderKind, control: &'static str) {
    use gotel::opentelemetry::{Context, trace::SpanKind};
    let operation = gotel::process::Span::at(
        "settings.changed",
        SpanKind::Internal,
        &Context::current(),
        std::time::SystemTime::now(),
    );
    let name = match kind {
        SliderKind::Minimap => "minimap_opacity",
        SliderKind::Sensitivity => "sensitivity",
        SliderKind::UiScale => "ui_scale",
        SliderKind::ReticleOpacity => "reticle_opacity",
        SliderKind::Master => "master",
        SliderKind::Music => "music",
        SliderKind::Effects => "effects",
        SliderKind::Voice => "voice",
    };
    operation.attribute("settings.name", name);
    operation.attribute("settings.control", control);
    operation.finish("updated", None);
}

fn update_mute(
    event: On<ValueChange<bool>>,
    kinds: Query<&SliderKind, With<Checkbox>>,
    mut settings: ResMut<ClientSettings>,
    mut commands: Commands,
) {
    let Ok(&kind) = kinds.get(event.source) else {
        return;
    };
    if kind.muted(settings.values()) != event.value {
        settings.change(|values| kind.toggle(values));
        record_settings_change(kind, "mute");
    }
    if event.value {
        commands.entity(event.source).insert(Checked);
    } else {
        commands.entity(event.source).remove::<Checked>();
    }
}

fn update_setting_slider(
    event: On<ValueChange<f32>>,
    kinds: Query<&SliderKind>,
    mut settings: ResMut<ClientSettings>,
    mut commands: Commands,
    transition: Option<Res<crate::view_transition::ViewTransition>>,
) {
    if !crate::view_transition::accepts_input(transition) {
        return;
    }
    let Ok(&kind) = kinds.get(event.source) else {
        return;
    };
    let (min, max) = kind.limits();
    let fraction = event.value.clamp(0.0, 1.0);
    settings.change(|values| kind.set(values, min + fraction * (max - min)));
    if event.is_final {
        record_settings_change(kind, "slider");
    }
    commands.entity(event.source).insert(SliderValue(fraction));
}

fn spawn(
    mut commands: Commands,
    mut page: ResMut<SettingsPage>,
    settings: Res<ClientSettings>,
    mut audio_devices: Option<ResMut<AudioDevices>>,
    mut dropdowns: Option<ResMut<DropdownManager>>,
) {
    *page = SettingsPage::default();
    if let Some(audio) = audio_devices.as_deref_mut() {
        audio.refresh();
    }
    if let Some(manager) = dropdowns.as_deref_mut() {
        manager.close();
    }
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
                    ("Aim", Page::Aim),
                    ("Audio", Page::Audio),
                ] {
                    button(tabs, text, Action::Page(page), Val::Percent(24.0), None);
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
                dropdown::spawn_field(form, DROPDOWN_MONITOR, "Monitor", "System default");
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
                setting_slider(
                    form,
                    SliderKind::Minimap,
                    settings.values().minimap_opacity,
                    false,
                );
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
                Page::Aim,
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
                let [r, g, b] = settings.values().reticle_color;
                let parent = form.target_entity();
                form.commands().spawn_scene(bsn! {
                    @FeathersColorInput
                    ColorInputValue(Color::srgba(r, g, b, settings.values().reticle_opacity))
                    ChildOf(parent)
                    on(update_reticle_color)
                });
                for setting in [
                    Preference::Sensitivity,
                    Preference::CastMode,
                    Preference::ReticleStyle,
                    Preference::ReticleOpacity,
                    Preference::Invert,
                    Preference::Shake,
                    #[cfg(debug_assertions)]
                    Preference::ScriptOverlay,
                ] {
                    setting.show(form);
                }
            });
        panel
            .spawn((
                Page::Audio,
                Node {
                    display: Display::None,
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(8.0),
                    ..default()
                },
            ))
            .with_children(|form| {
                dropdown::spawn_field(form, DROPDOWN_SPEAKERS, "Speakers", "System default");
                dropdown::spawn_field(form, DROPDOWN_MICROPHONE, "Microphone", "System default");
                for (kind, mute) in [
                    (SliderKind::Master, true),
                    (SliderKind::Music, true),
                    (SliderKind::Effects, true),
                    (SliderKind::Voice, true),
                ] {
                    setting_slider(form, kind, kind.value(settings.values()), mute);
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

fn update_reticle_color(
    event: On<ValueChange<Color>>,
    mut settings: ResMut<ClientSettings>,
    mut commands: Commands,
) {
    let color = event.value.to_srgba();
    settings.change(|values| {
        values.reticle_color = [color.red, color.green, color.blue];
        values.reticle_opacity = color.alpha;
    });
    commands
        .entity(event.source)
        .insert(ColorInputValue(event.value));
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
    mut dropdowns: Option<ResMut<DropdownManager>>,
    mut picked: MessageReader<DropdownPicked>,
    audio_devices: Option<Res<AudioDevices>>,
    mut cli_devices: Option<ResMut<CliDeviceOverrides>>,
) {
    if !crate::view_transition::accepts_input(transition) {
        return;
    }
    for selection in picked.read() {
        match selection.id {
            DROPDOWN_MONITOR => {
                let list = devices::enumerate_monitors(&monitors);
                if let Some(monitor) = list.get(selection.index) {
                    let chosen = monitor.entry.selection();
                    settings.change(|values| {
                        values.monitor = Some(chosen);
                    });
                    if let Some(cli) = cli_devices.as_deref_mut() {
                        cli.monitor = None;
                    }
                    record_device_settings_change("monitor");
                }
            }
            DROPDOWN_SPEAKERS => {
                if let Some(device) = audio_devices
                    .as_deref()
                    .and_then(|audio| audio.speakers.get(selection.index))
                {
                    let chosen = device.selection();
                    settings.change(|values| {
                        values.speakers = Some(chosen);
                    });
                    if let Some(cli) = cli_devices.as_deref_mut() {
                        cli.speakers = None;
                    }
                    record_device_settings_change("speakers");
                }
            }
            DROPDOWN_MICROPHONE => {
                if let Some(device) = audio_devices
                    .as_deref()
                    .and_then(|audio| audio.microphones.get(selection.index))
                {
                    let chosen = device.selection();
                    settings.change(|values| {
                        values.microphone = Some(chosen);
                    });
                    if let Some(cli) = cli_devices.as_deref_mut() {
                        cli.microphone = None;
                    }
                    record_device_settings_change("microphone");
                }
            }
            _ => {}
        }
    }
    if dropdowns.as_deref().is_some_and(DropdownManager::is_open) {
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
                if let Some(manager) = dropdowns.as_deref_mut() {
                    manager.close();
                }
                next.set_if_different(if matches!(screen.get(), Screen::MatchSettings(_)) {
                    Screen::MatchSettings(selected)
                } else {
                    Screen::TitleSettings(selected)
                });
            }
            Action::Bind(control) => page.rebinding = Some(control),
            Action::Back => {
                if let Some(manager) = dropdowns.as_deref_mut() {
                    manager.close();
                }
                back(*screen.get(), &mut next);
            }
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
                        if values.window_mode == DisplayMode::Windowed {
                            values.window_maximized = false;
                        }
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
    pickers: Query<(Entity, &ColorInputValue)>,
    mut thumbs: Query<
        (&SettingThumb, &mut Node),
        (Without<Page>, Without<Label>, Without<MuteMark>),
    >,
    mut marks: Query<
        (&MuteMark, &mut Node),
        (Without<Page>, Without<Label>, Without<SettingThumb>),
    >,
    sliders: Query<(Entity, &SliderKind, &SliderValue), With<Slider>>,
    checks: Query<(Entity, &SliderKind, Has<Checked>), With<Checkbox>>,
    mut dropdowns: Option<ResMut<DropdownManager>>,
    audio_devices: Option<Res<AudioDevices>>,
    cli_devices: Option<Res<CliDeviceOverrides>>,
) {
    let (Screen::TitleSettings(active) | Screen::MatchSettings(active)) = *screen.get() else {
        return;
    };
    let values = settings.values();
    if let Some(manager) = dropdowns.as_deref_mut() {
        let monitor_list = devices::enumerate_monitors(&monitors);
        let (active_mon, _) = devices::resolve_monitor_entry(
            &monitor_list,
            values.monitor.as_ref(),
            cli_devices.as_deref().and_then(|c| c.monitor.as_deref()),
        );
        let active_mon_idx = active_mon.map(|m| m.entry.index);
        let mon_label = active_mon
            .map(|m| m.entry.display_label())
            .unwrap_or_else(|| "System default".into());
        let mon_options = monitor_list
            .iter()
            .map(|m| DropdownOption {
                label: m.entry.display_label(),
                selected: active_mon_idx == Some(m.entry.index),
            })
            .collect();
        manager.set_options(DROPDOWN_MONITOR, mon_options, mon_label);

        if let Some(audio) = audio_devices.as_deref() {
            let speaker_cli = cli_devices.as_deref().and_then(|c| c.speakers.as_deref());
            let active_spk = speaker_cli
                .and_then(|q| devices::resolve_cli_device(&audio.speakers, q))
                .or_else(|| {
                    devices::resolve_saved_device(&audio.speakers, values.speakers.as_ref())
                })
                .or_else(|| devices::default_device(&audio.speakers));
            let active_spk_idx = active_spk.map(|d| d.index);
            let spk_label = active_spk
                .map(devices::DeviceEntry::display_label)
                .unwrap_or_else(|| "No output device".into());
            let spk_options = audio
                .speakers
                .iter()
                .map(|d| DropdownOption {
                    label: d.display_label(),
                    selected: active_spk_idx == Some(d.index),
                })
                .collect();
            manager.set_options(DROPDOWN_SPEAKERS, spk_options, spk_label);

            let mic_cli = cli_devices.as_deref().and_then(|c| c.microphone.as_deref());
            let active_mic = mic_cli
                .and_then(|q| devices::resolve_cli_device(&audio.microphones, q))
                .or_else(|| {
                    devices::resolve_saved_device(&audio.microphones, values.microphone.as_ref())
                })
                .or_else(|| devices::default_device(&audio.microphones));
            let active_mic_idx = active_mic.map(|d| d.index);
            let mic_label = active_mic
                .map(devices::DeviceEntry::display_label)
                .unwrap_or_else(|| "No input device".into());
            let mic_options = audio
                .microphones
                .iter()
                .map(|d| DropdownOption {
                    label: d.display_label(),
                    selected: active_mic_idx == Some(d.index),
                })
                .collect();
            manager.set_options(DROPDOWN_MICROPHONE, mic_options, mic_label);
        }
    }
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
    let window = windows.single().ok();
    let monitor = window
        .and_then(|window| settings::current_monitor(window, &monitors))
        .map(|(_, monitor)| monitor);
    let presets = settings::resolution_presets(monitor, values.window_mode);
    let size = (values.window_width, values.window_height);
    let [r, g, b] = values.reticle_color;
    let selected = Color::srgba(r, g, b, values.reticle_opacity);
    for (entity, picker) in &pickers {
        if picker.0 != selected {
            commands.entity(entity).insert(ColorInputValue(selected));
        }
    }
    for (entity, kind, checked) in &checks {
        if kind.muted(values) != checked {
            if checked {
                commands.entity(entity).remove::<Checked>();
            } else {
                commands.entity(entity).insert(Checked);
            }
        }
    }
    for (entity, kind, current) in &sliders {
        let value = kind.fraction(kind.value(values));
        if (current.0 - value).abs() > 0.0001 {
            commands.entity(entity).insert(SliderValue(value));
        }
    }
    for (mark, mut node) in &mut marks {
        node.display = if mark.0.muted(values) {
            Display::Flex
        } else {
            Display::None
        };
    }
    for (thumb, mut node) in &mut thumbs {
        node.left = Val::Percent(thumb.0.fraction(thumb.0.value(values)) * 100.0);
    }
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
            Label::Slider(kind) => kind.text(values),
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

fn record_device_settings_change(name: &'static str) {
    use gotel::opentelemetry::{Context, trace::SpanKind};
    let operation = gotel::process::Span::at(
        "settings.changed",
        SpanKind::Internal,
        &Context::current(),
        std::time::SystemTime::now(),
    );
    operation.attribute("settings.name", name);
    operation.attribute("settings.control", "dropdown");
    operation.finish("updated", None);
}

fn despawn(
    mut commands: Commands,
    overlays: Query<Entity, With<SettingsOverlay>>,
    popups: Query<Entity, With<dropdown::DropdownPopupOverlay>>,
    mut dropdowns: Option<ResMut<DropdownManager>>,
) {
    if let Some(manager) = dropdowns.as_deref_mut() {
        manager.close();
    }
    for entity in &popups {
        commands.entity(entity).despawn();
    }
    for entity in &overlays {
        commands.entity(entity).despawn();
    }
}

#[cfg(test)]
mod slider_tests {
    use super::*;

    #[test]
    fn audio_channels_keep_independent_volumes_and_mutes_when_serialized() {
        let mut values = PlayerSettings::default();
        for (kind, level) in [
            (SliderKind::Music, 0.2),
            (SliderKind::Effects, 0.65),
            (SliderKind::Voice, 0.4),
        ] {
            kind.set(&mut values, level);
            kind.toggle(&mut values);
        }
        let encoded = ron::to_string(&values).unwrap();
        let decoded: PlayerSettings = ron::from_str(&encoded).unwrap();
        assert_eq!(decoded, values);
        assert!(SliderKind::Music.muted(&decoded));
        assert!(SliderKind::Effects.muted(&decoded));
        assert!(SliderKind::Voice.muted(&decoded));
        assert_eq!(
            SliderKind::Master.value(&decoded),
            PlayerSettings::default().master_volume
        );
    }

    #[test]
    fn slider_ranges_map_their_endpoints_and_default_values() {
        let defaults = PlayerSettings::default();
        for kind in [
            SliderKind::Minimap,
            SliderKind::Sensitivity,
            SliderKind::UiScale,
            SliderKind::ReticleOpacity,
            SliderKind::Master,
            SliderKind::Music,
            SliderKind::Effects,
            SliderKind::Voice,
        ] {
            let (min, max) = kind.limits();
            assert_eq!(kind.fraction(min), 0.0);
            assert_eq!(kind.fraction(max), 1.0);
            assert!((0.0..=1.0).contains(&kind.fraction(kind.value(&defaults))));
        }
    }
}
