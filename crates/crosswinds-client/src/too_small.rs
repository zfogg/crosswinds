use bevy::{
    input::InputSystems,
    prelude::*,
    ui::Pressed,
    ui_widgets::Button,
    window::{CursorOptions, PrimaryWindow},
};
use gotel::process::Span;

use crate::{
    Game, PlayerInput,
    menu::{Screen, SettingsTab},
    settings::{self, ClientSettings, DisplayMode, Monitors},
    shoulder, ui_style as style,
};

pub(crate) struct MinimumViewport;

impl Plugin for MinimumViewport {
    fn build(&self, app: &mut App) {
        app.init_resource::<ViewportFit>()
            .add_systems(PreUpdate, measure.after(InputSystems))
            .add_systems(Update, (render, restore_window).chain());
    }
}

#[derive(Resource, Default)]
pub(crate) struct ViewportFit(Option<Warning>);

#[derive(Clone, Copy, PartialEq)]
struct Warning {
    minimum: UVec2,
    compactness: f32,
}

pub(crate) fn fits(viewport: Option<Res<ViewportFit>>) -> bool {
    viewport.is_none_or(|viewport| viewport.0.is_none())
}

#[derive(Component)]
pub(crate) struct TooSmallOverlay;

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

pub(crate) fn measure(
    screen: Res<State<Screen>>,
    game: Res<Game>,
    settings: Res<ClientSettings>,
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
    let scale = settings.values().ui_scale;
    let minimum = minimum_pixels(layout, dpi, scale);
    let warning = size.cmplt(minimum).any().then(|| {
        let available = size.as_vec2() / (dpi * scale);
        // The recovery page has its own compact layout and remains usable below
        // the minimum of the screen it covers.
        let compactness = (available / Vec2::new(320.0, 200.0))
            .min_element()
            .clamp(0.32, 1.0);
        Warning {
            minimum,
            compactness,
        }
    });
    if fit.0.map(|warning| warning.minimum) != warning.map(|warning| warning.minimum) {
        let transition = Span::start("display.viewport");
        transition.finish(
            if warning.is_some() {
                "too_small"
            } else {
                "restored"
            },
            None,
        );
    }
    if warning.is_some() {
        shoulder::set_cursor_capture(&mut cursor, false);
        input.movement = Vec3::ZERO;
        input.pending.clear();
        input.held_ground_slots = [false; 4];
        input.placement = None;
    }
    if fit.0 != warning {
        fit.0 = warning;
    }
}

fn render(
    mut commands: Commands,
    fit: Res<ViewportFit>,
    previous: Query<Entity, With<TooSmallOverlay>>,
) {
    if !fit.is_changed() {
        return;
    }
    for entity in &previous {
        commands.entity(entity).despawn();
    }
    let Some(warning) = fit.0 else { return };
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
    let Some(warning) = fit.0 else { return };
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
        assert_eq!(minimum_pixels(arena, 2.0, 1.25), UVec2::new(1600, 960));
        assert_eq!(minimum_pixels(title, 1.0, 1.0), UVec2::new(480, 300));
    }
}
