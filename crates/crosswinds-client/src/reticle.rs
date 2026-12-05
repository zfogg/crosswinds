use bevy::{prelude::*, window::PrimaryWindow};

use crate::shoulder::ShoulderLook;

const SIZE: f32 = 24.0;

#[derive(Component)]
pub(crate) struct AimReticle;

pub(crate) fn spawn_reticle(mut commands: Commands) {
    commands
        .spawn((
            AimReticle,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(SIZE),
                height: Val::Px(SIZE),
                ..default()
            },
            GlobalZIndex(10),
            Visibility::Hidden,
        ))
        .with_children(|parent| {
            for (left, top, width, height) in [
                (0.0, 10.0, 8.0, 4.0),
                (16.0, 10.0, 8.0, 4.0),
                (10.0, 0.0, 4.0, 8.0),
                (10.0, 16.0, 4.0, 8.0),
            ] {
                parent.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(left),
                        top: Val::Px(top),
                        width: Val::Px(width),
                        height: Val::Px(height),
                        border: UiRect::all(Val::Px(1.0)),
                        ..default()
                    },
                    BorderColor::all(Color::srgb(0.03, 0.09, 0.12)),
                    BackgroundColor(Color::srgb(0.78, 0.96, 1.0)),
                ));
            }
        });
}

pub(crate) fn update_reticle(
    window: Query<&Window, With<PrimaryWindow>>,
    mut reticle: Query<(&mut Node, &mut Visibility), With<AimReticle>>,
    look: Res<ShoulderLook>,
    game: Res<crate::Game>,
    seats: Option<Res<crate::script::ScriptSeats>>,
) {
    let (Ok(window), Ok((mut node, mut visibility))) = (window.single(), reticle.single_mut())
    else {
        return;
    };
    let looking_at_controlled = seats
        .as_ref()
        .is_none_or(|seats| seats.viewed(&game.0).instance == seats.controlled(&game.0).instance);
    if look.captured && !look.orbiting() && looking_at_controlled {
        node.left = Val::Px((window.width() - SIZE) * 0.5);
        node.top = Val::Px((window.height() - SIZE) * 0.5);
        *visibility = Visibility::Visible;
    } else {
        *visibility = Visibility::Hidden;
    }
}
