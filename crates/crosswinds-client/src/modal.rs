use bevy::{picking::hover::Hovered, prelude::*, text::FontSize, ui_widgets::Button};

pub(crate) const PANEL: Color = Color::srgba(0.025, 0.065, 0.09, 0.70);
const VEIL: Color = Color::srgba(0.02, 0.05, 0.08, 0.24);
pub(crate) const BUTTON: Color = Color::srgb(0.08, 0.17, 0.22);
pub(crate) const HEADING: Color = Color::srgb(0.82, 0.96, 1.0);
pub(crate) const SECONDARY: Color = Color::srgb(0.70, 0.87, 0.92);

pub(crate) fn spawn(
    commands: &mut Commands,
    marker: impl Component,
    width: f32,
    contents: impl FnOnce(&mut ChildSpawnerCommands),
) {
    commands
        .spawn((
            marker,
            GlobalZIndex(20),
            BackgroundColor(VEIL),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                padding: UiRect::all(Val::Px(10.0)),
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                BackgroundColor(PANEL),
                Node {
                    width: Val::Percent(100.0),
                    max_width: Val::Px(width),
                    max_height: Val::Percent(100.0),
                    padding: UiRect::all(Val::Px(18.0)),
                    row_gap: Val::Px(8.0),
                    flex_direction: FlexDirection::Column,
                    ..default()
                },
            ))
            .with_children(contents);
        });
}

pub(crate) fn font(size: f32) -> TextFont {
    TextFont::from_font_size(FontSize::Px(size))
}

pub(crate) fn button_color(hovered: bool, pressed: bool) -> Color {
    if pressed {
        Color::srgb(0.16, 0.32, 0.39)
    } else if hovered {
        Color::srgb(0.11, 0.25, 0.32)
    } else {
        BUTTON
    }
}

pub(crate) fn button(parent: &mut ChildSpawnerCommands, action: impl Component, text: &str) {
    parent
        .spawn((
            action,
            Button,
            Hovered::default(),
            BackgroundColor(BUTTON),
            Node {
                min_height: Val::Px(30.0),
                padding: UiRect::horizontal(Val::Px(10.0)),
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_child((Text::new(text), font(15.0)));
}
