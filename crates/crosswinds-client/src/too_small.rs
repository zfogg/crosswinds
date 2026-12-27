use bevy::{
    input::InputSystems,
    prelude::*,
    ui::Pressed,
    ui_widgets::Button,
    window::{CursorOptions, PrimaryWindow, WindowMode},
};
use gotel::process::Span;

use crate::{
    Game, PlayerInput,
    menu::{Screen, SettingsTab},
    settings::{self, ClientSettings, DisplayMode, Monitors, WindowChrome},
    shoulder, ui_style as style,
};

/// Minimum logical UI viewport required by the largest UI screen (Arena HUD).
/// Window resize constraints enforce this across the entire client so no screen
/// can be resized below a usable minimum.
pub(crate) const GLOBAL_MINIMUM_LAYOUT: Vec2 = Vec2::new(640.0, 384.0);

const DISPLAY_ERROR_RED: Color = Color::srgb(0.95, 0.28, 0.32);
const DISPLAY_ERROR_BORDER: Color = Color::srgb(0.86, 0.22, 0.26);

pub(crate) struct MinimumViewport;

impl Plugin for MinimumViewport {
    fn build(&self, app: &mut App) {
        app.init_resource::<ViewportFit>()
            .add_systems(PreUpdate, measure.after(InputSystems))
            .add_systems(Update, (render, restore_window).chain());
    }
}

#[derive(Resource, Default)]
pub(crate) struct ViewportFit(Option<FitIssue>);

#[derive(Clone, Copy, PartialEq)]
enum FitIssue {
    DisplayTooSmall(DisplayWarning),
    /// Deprecated fallback when the OS window is shrunk below the current
    /// screen's minimum despite resize constraints.
    WindowTooSmall(Warning),
}

#[derive(Clone, Copy, PartialEq)]
struct DisplayWarning {
    monitor: UVec2,
    minimum: UVec2,
    compactness: f32,
}

#[derive(Clone, Copy, PartialEq)]
struct Warning {
    minimum: UVec2,
    compactness: f32,
}

pub(crate) fn fits(viewport: Option<Res<ViewportFit>>) -> bool {
    viewport.is_none_or(|viewport| viewport.0.is_none())
}

/// Deprecated "Window too small" recovery overlay kept as a safety fallback.
#[derive(Component)]
pub(crate) struct TooSmallOverlay;

/// Fullscreen-centered error overlay shown everywhere when the current monitor
/// cannot fit [`GLOBAL_MINIMUM_LAYOUT`] even in fullscreen.
#[derive(Component)]
pub(crate) struct DisplayTooSmallOverlay;

#[derive(Component)]
struct RestoreWindow;

/// The minimum is for the essential content and controls. Optional rows can
/// scroll. HUD space includes the gap between the upper and lower readouts.
fn minimum_layout(screen: Screen, arena: bool) -> Vec2 {
    let (width, height) = match screen {
        Screen::Loading | Screen::LoadFailed | Screen::Exiting => (320, 200),
        Screen::Title => (480, 300),
        Screen::EscMenu | Screen::LeaveConfirm => (360, 260),
        Screen::TitleSettings(tab) | Screen::MatchSettings(tab) => match tab {
            SettingsTab::Display => (520, 340),
            SettingsTab::Controls | SettingsTab::Aim | SettingsTab::Audio => (448, 320),
        },
        Screen::Heroes => (496, 360),
        Screen::CampaignQueue => (480, 320),
        Screen::Leaderboard(_) => (520, 320),
        Screen::Social => (490, 340),
        Screen::OnlineRoom => (576, 360),
        Screen::OnlineLoading => (360, 220),
        Screen::Playing if arena => (640, 384),
        Screen::Playing => (576, 360),
        Screen::Debug(..) => (512, 320),
        Screen::Results => (580, 360),
    };
    Vec2::new(width as f32, height as f32)
}

fn minimum_pixels(layout: Vec2, dpi: f32, interface: f32) -> UVec2 {
    (layout * (dpi * interface)).ceil().as_uvec2()
}

pub(crate) fn global_minimum_pixels(dpi: f32, interface: f32) -> UVec2 {
    minimum_pixels(GLOBAL_MINIMUM_LAYOUT, dpi, interface)
}

fn evaluate_fit(
    window_size: UVec2,
    monitor_size: Option<UVec2>,
    screen_min: UVec2,
    global_min: UVec2,
    chrome: UVec2,
    decorated_windowed: bool,
    dpi: f32,
    scale: f32,
) -> Option<FitIssue> {
    let compactness_for = |available_px: UVec2| {
        let available = available_px.as_vec2() / (dpi * scale);
        (available / Vec2::new(320.0, 200.0))
            .min_element()
            .clamp(0.32, 1.0)
    };

    if let Some(monitor) = monitor_size
        && monitor.cmplt(global_min).any()
    {
        return Some(FitIssue::DisplayTooSmall(DisplayWarning {
            monitor,
            minimum: global_min,
            compactness: compactness_for(window_size.max(UVec2::ONE)),
        }));
    }

    // When the monitor can fit our minimum in fullscreen, allow a decorated
    // windowed view down to the monitor minus OS titlebar chrome without
    // falsely triggering the deprecated "Window too small" overlay.
    let effective_screen_min = match monitor_size {
        Some(monitor) if decorated_windowed => {
            let max_decorated = monitor.saturating_sub(chrome).max(UVec2::ONE);
            screen_min.min(max_decorated)
        }
        _ => screen_min,
    };

    window_size.cmplt(effective_screen_min).any().then(|| {
        FitIssue::WindowTooSmall(Warning {
            minimum: effective_screen_min,
            compactness: compactness_for(window_size),
        })
    })
}

pub(crate) fn measure(
    screen: Res<State<Screen>>,
    game: Res<Game>,
    settings: Res<ClientSettings>,
    monitors: Monitors,
    chrome: Option<Res<WindowChrome>>,
    mut windows: Query<(&Window, &mut CursorOptions), With<PrimaryWindow>>,
    mut fit: ResMut<ViewportFit>,
    mut input: ResMut<PlayerInput>,
) {
    let Ok((window, mut cursor)) = windows.single_mut() else {
        return;
    };
    let size = window.physical_size();
    let layout = minimum_layout(*screen.get(), game.0.arena_tickets().is_some());
    let dpi = window
        .scale_factor()
        .clamp(settings::MIN_DPI, settings::MAX_DPI);
    let native_scale = window.resolution.base_scale_factor().max(settings::MIN_DPI);
    let scale = settings.values().ui_scale;
    let screen_min = minimum_pixels(layout, dpi, scale);
    let global_min = global_minimum_pixels(dpi, scale);
    let monitor_size = settings::current_monitor(window, &monitors)
        .map(|(_, monitor)| settings::monitor_size(monitor));
    let chrome_px = chrome.as_deref().map_or_else(
        || settings::estimated_window_chrome(native_scale),
        |c| c.size(native_scale),
    );
    let decorated_windowed = window.decorations && window.mode == WindowMode::Windowed;

    let issue = evaluate_fit(
        size,
        monitor_size,
        screen_min,
        global_min,
        chrome_px,
        decorated_windowed,
        dpi,
        scale,
    );

    let prev_tag = fit.0.map(|i| match i {
        FitIssue::DisplayTooSmall(w) => (1u8, w.minimum),
        FitIssue::WindowTooSmall(w) => (2u8, w.minimum),
    });
    let next_tag = issue.map(|i| match i {
        FitIssue::DisplayTooSmall(w) => (1u8, w.minimum),
        FitIssue::WindowTooSmall(w) => (2u8, w.minimum),
    });
    if prev_tag != next_tag {
        let transition = Span::start("display.viewport");
        let outcome = match issue {
            Some(FitIssue::DisplayTooSmall(_)) => "display_too_small",
            Some(FitIssue::WindowTooSmall(_)) => "too_small",
            None => "restored",
        };
        transition.finish(outcome, None);
    }
    if issue.is_some() {
        shoulder::set_cursor_capture(&mut cursor, false);
        input.movement = Vec3::ZERO;
        input.pending.clear();
        input.held_ground_slots = [false; 4];
        input.placement = None;
    }
    if fit.0 != issue {
        fit.0 = issue;
    }
}

fn render(
    mut commands: Commands,
    fit: Res<ViewportFit>,
    previous: Query<Entity, Or<(With<TooSmallOverlay>, With<DisplayTooSmallOverlay>)>>,
) {
    if !fit.is_changed() {
        return;
    }
    for entity in &previous {
        commands.entity(entity).despawn();
    }
    match fit.0 {
        None => {}
        Some(FitIssue::DisplayTooSmall(warning)) => {
            render_display_too_small(&mut commands, warning)
        }
        Some(FitIssue::WindowTooSmall(warning)) => render_window_too_small(&mut commands, warning),
    }
}

fn render_display_too_small(commands: &mut Commands, warning: DisplayWarning) {
    let scale = warning.compactness;
    let px = |value: f32| Val::Px(value * scale);
    commands
        .spawn((
            DisplayTooSmallOverlay,
            style::FocusScope,
            bevy::picking::Pickable::default(),
            GlobalZIndex(1001),
            BackgroundColor(style::INK),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                padding: UiRect::all(px(14.0)),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                BackgroundColor(style::PANEL),
                BorderColor::all(DISPLAY_ERROR_BORDER),
                Node {
                    width: Val::Percent(100.0),
                    max_width: px(520.0),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    padding: UiRect::all(px(20.0)),
                    row_gap: px(10.0),
                    border: UiRect::all(Val::Px(1.5)),
                    border_radius: BorderRadius::all(px(14.0)),
                    ..default()
                },
            ))
            .with_children(|card| {
                card.spawn((
                    BackgroundColor(DISPLAY_ERROR_RED),
                    Node {
                        width: Val::Percent(100.0),
                        height: px(4.0),
                        border_radius: BorderRadius::all(px(2.0)),
                        ..default()
                    },
                ));
                card.spawn((
                    Text::new("Display resolution too small"),
                    TextLayout::justify(Justify::Center),
                    style::heading(27.0 * scale),
                    TextColor(Color::WHITE),
                ));
                card.spawn((
                    Text::new(format!(
                        "Error: current display {} × {} px cannot render the minimum {} × {} px in fullscreen.",
                        warning.monitor.x,
                        warning.monitor.y,
                        warning.minimum.x,
                        warning.minimum.y,
                    )),
                    TextLayout::justify(Justify::Center),
                    style::heading(16.0 * scale),
                    TextColor(DISPLAY_ERROR_RED),
                ));
                card.spawn((
                    Text::new(
                        "Increase your monitor resolution, move Crosswinds to a larger display, or lower your DPI / interface scale.",
                    ),
                    TextLayout::justify(Justify::Center),
                    style::text(15.0 * scale),
                    TextColor(Color::WHITE),
                ));
            });
        });
}

fn render_window_too_small(commands: &mut Commands, warning: Warning) {
    let scale = warning.compactness;
    let px = |value: f32| Val::Px(value * scale);
    commands
        .spawn((
            TooSmallOverlay,
            style::FocusScope,
            bevy::picking::Pickable::default(),
            GlobalZIndex(1000),
            BackgroundColor(style::INK),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                padding: UiRect::all(px(10.0)),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                BackgroundColor(style::PANEL),
                Node {
                    width: Val::Percent(100.0),
                    max_width: px(460.0),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(px(14.0)),
                    row_gap: px(7.0),
                    border_radius: BorderRadius::all(px(14.0)),
                    ..default()
                },
            ))
            .with_children(|card| {
                card.spawn(Node {
                    column_gap: px(3.0),
                    ..default()
                })
                .with_children(|strip| {
                    for color in [style::PINK, style::PEACH, style::MINT] {
                        strip.spawn((
                            BackgroundColor(color),
                            Node {
                                flex_grow: 1.0,
                                height: px(4.0),
                                ..default()
                            },
                        ));
                    }
                });
                card.spawn((
                    Text::new("Window too small"),
                    style::heading(27.0 * scale),
                    TextColor(style::CREAM),
                ));
                card.spawn((
                    Text::new(format!(
                        "Minimum for this screen  {} × {} px",
                        warning.minimum.x, warning.minimum.y
                    )),
                    style::text(16.0 * scale),
                    TextColor(style::MINT),
                ));
                card.spawn((
                    RestoreWindow,
                    Button,
                    style::HoverMotion::button(true),
                    BackgroundColor(style::PINK),
                    Node {
                        padding: UiRect::axes(px(9.0), px(6.0)),
                        border_radius: BorderRadius::all(px(7.0)),
                        ..default()
                    },
                ))
                .with_child((
                    Text::new("Restore window size  ·  F9"),
                    style::heading(15.0 * scale),
                    TextColor(style::INK),
                ));
            });
        });
}

fn restore_window(
    fit: Res<ViewportFit>,
    keys: Res<ButtonInput<KeyCode>>,
    clicks: Query<(), (With<RestoreWindow>, Added<Pressed>)>,
    monitors: Monitors,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut settings: ResMut<ClientSettings>,
) {
    let Some(FitIssue::WindowTooSmall(warning)) = fit.0 else {
        return;
    };
    if !keys.just_pressed(KeyCode::F9) && clicks.is_empty() {
        return;
    }
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    let monitor = settings::current_monitor(&window, &monitors).map(|(_, monitor)| monitor);
    let ceiling = monitor
        .map_or(settings::MAX_VIDEO_SIZE, settings::monitor_size)
        .min(settings::MAX_VIDEO_SIZE);
    let requested = warning.minimum.max(UVec2::new(960, 540));
    let target = settings::resolution_presets(monitor, DisplayMode::Windowed)
        .into_iter()
        .find(|size| size.cmpge(requested).all())
        .unwrap_or_else(|| requested.min(ceiling));
    if !settings::video_size_allowed(target) {
        return;
    }
    settings.change(|values| {
        values.window_mode = DisplayMode::Windowed;
        values.window_width = target.x;
        values.window_height = target.y;
        values.window_maximized = false;
        if target.cmplt(warning.minimum).any() {
            let current = window.scale_factor();
            let ratio = (target.as_vec2() / warning.minimum.as_vec2()).min_element();
            values.dpi_scale =
                Some((current * ratio * 0.95).clamp(settings::MIN_DPI, settings::MAX_DPI));
        }
    });
    window
        .resolution
        .set_physical_resolution(target.x, target.y);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimum_changes_with_screen_dpi_and_interface_scale() {
        let title = minimum_layout(Screen::Title, false);
        let campaign = minimum_layout(Screen::Playing, false);
        let arena = minimum_layout(Screen::Playing, true);
        assert!(title.cmplt(campaign).all());
        assert!(campaign.cmplt(arena).all());
        assert_eq!(arena, GLOBAL_MINIMUM_LAYOUT);
        assert_eq!(minimum_pixels(arena, 2.0, 1.25), UVec2::new(1600, 960));
        assert_eq!(minimum_pixels(title, 1.0, 1.0), UVec2::new(480, 300));
    }

    #[test]
    fn display_too_small_triggers_only_when_monitor_cannot_fit_fullscreen_minimum() {
        let global_min = global_minimum_pixels(1.0, 1.0);
        let chrome = UVec2::new(0, 32);

        // Monitor too small even for fullscreen -> DisplayTooSmall
        let too_small_display = evaluate_fit(
            UVec2::new(600, 360),
            Some(UVec2::new(600, 360)),
            global_min,
            global_min,
            chrome,
            true,
            1.0,
            1.0,
        );
        assert!(matches!(
            too_small_display,
            Some(FitIssue::DisplayTooSmall(_))
        ));

        // Monitor fits fullscreen minimum (640x400 >= 640x384), even though
        // decorated windowed max (640x368) is shorter due to OS titlebar -> allowed!
        let tight_windowed = evaluate_fit(
            UVec2::new(640, 368),
            Some(UVec2::new(640, 400)),
            global_min,
            global_min,
            chrome,
            true,
            1.0,
            1.0,
        );
        assert!(tight_windowed.is_none());

        // Normal monitor at or above global minimum -> fits cleanly!
        let normal = evaluate_fit(
            UVec2::new(640, 384),
            Some(UVec2::new(1920, 1080)),
            global_min,
            global_min,
            chrome,
            true,
            1.0,
            1.0,
        );
        assert!(normal.is_none());
    }
}
