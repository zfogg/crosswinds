use bevy::{
    prelude::*,
    window::{CursorOptions, PrimaryWindow},
};

use crate::{CameraRig, Game};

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

pub(crate) fn cursor_aim(
    window: &Window,
    camera: &Camera,
    camera_transform: &GlobalTransform,
    origin: Vec3,
) -> Option<(Vec2, Vec3)> {
    if !window.focused {
        return None;
    }
    let cursor = window.cursor_position()?;
    let ray = camera.viewport_to_world(camera_transform, cursor).ok()?;
    if ray.direction.y >= -0.001 {
        return None;
    }
    let distance = (origin.y - ray.origin.y) / ray.direction.y;
    let direction = (ray.get_point(distance) - origin).try_normalize()?;
    (distance > 0.0).then_some((cursor, direction))
}

pub(crate) fn update_reticle(
    mut windows: Query<(&Window, &mut CursorOptions), With<PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform), With<CameraRig>>,
    mut reticle: Query<(&mut Node, &mut Visibility), With<AimReticle>>,
    game: Res<Game>,
) {
    let (Ok((window, mut options)), Ok((mut node, mut visibility))) =
        (windows.single_mut(), reticle.single_mut())
    else {
        return;
    };
    let origin = Vec3::from_array(game.0.hero.position.to_array());
    let aim = camera
        .single()
        .ok()
        .and_then(|(camera, transform)| cursor_aim(window, camera, transform, origin));
    options.visible = aim.is_none();
    if let Some((cursor, _)) = aim {
        node.left = Val::Px(cursor.x - SIZE * 0.5);
        node.top = Val::Px(cursor.y - SIZE * 0.5);
        *visibility = Visibility::Visible;
    } else {
        *visibility = Visibility::Hidden;
    }
}
