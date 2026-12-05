use bevy::{picking::hover::Hovered, prelude::*, text::FontSize, ui::Pressed, ui_widgets::Button};

use crate::menu::{MenuFade, Screen};

pub(crate) struct CampaignQueueMenu;

impl Plugin for CampaignQueueMenu {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Screen::CampaignQueue), spawn)
            .add_systems(OnExit(Screen::CampaignQueue), despawn)
            .add_systems(Update, controls.run_if(in_state(Screen::CampaignQueue)));
    }
}

#[derive(Component)]
struct QueuePanel;

#[derive(Clone, Copy, Component)]
enum QueueControl {
    PrivateRoom,
    Back,
}

fn spawn(mut commands: Commands) {
    commands
        .spawn((
            QueuePanel,
            GlobalZIndex(24),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                padding: UiRect::all(Val::Px(22.0)),
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.05, 0.08, 0.28)),
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: Val::Percent(100.0),
                    max_width: Val::Px(430.0),
                    padding: UiRect::all(Val::Px(22.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(9.0),
                    ..default()
                },
                BackgroundColor(Color::srgb(0.035, 0.105, 0.15)),
            ))
            .with_children(|panel| {
                panel.spawn((
                    Text::new("Campaign"),
                    TextFont::from_font_size(FontSize::Px(34.0)),
                    TextColor(Color::srgb(0.82, 0.96, 1.0)),
                ));
                panel.spawn((
                    Text::new("Public matchmaking is unavailable."),
                    TextFont::from_font_size(FontSize::Px(15.0)),
                    TextColor(Color::srgb(0.64, 0.81, 0.87)),
                ));
                for (action, label) in [
                    (QueueControl::PrivateRoom, "Join a private room"),
                    (QueueControl::Back, "Back"),
                ] {
                    panel
                        .spawn((
                            action,
                            Button,
                            Hovered::default(),
                            Node {
                                min_height: Val::Px(36.0),
                                padding: UiRect::horizontal(Val::Px(11.0)),
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            BackgroundColor(Color::srgb(0.08, 0.17, 0.22)),
                        ))
                        .with_child((
                            Text::new(label),
                            TextFont::from_font_size(FontSize::Px(17.0)),
                        ));
                }
            });
        });
}

fn despawn(mut commands: Commands, panels: Query<Entity, With<QueuePanel>>) {
    for entity in &panels {
        commands.entity(entity).despawn();
    }
}

fn controls(
    keys: Res<ButtonInput<KeyCode>>,
    mut fade: ResMut<MenuFade>,
    mut buttons: Query<(
        &QueueControl,
        &Hovered,
        Option<Ref<Pressed>>,
        &mut BackgroundColor,
    )>,
) {
    if fade.blocks_input() {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        fade.go(Screen::Title);
        return;
    }
    for (&action, hovered, pressed, mut color) in &mut buttons {
        color.set_if_neq(BackgroundColor(if hovered.get() {
            Color::srgb(0.11, 0.25, 0.32)
        } else {
            Color::srgb(0.08, 0.17, 0.22)
        }));
        if pressed.is_some_and(|pressed| pressed.is_added()) {
            fade.go(match action {
                QueueControl::PrivateRoom => Screen::OnlineRoom,
                QueueControl::Back => Screen::Title,
            });
        }
    }
}
