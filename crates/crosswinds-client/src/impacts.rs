use bevy::{prelude::*, text::FontSize, ui::widget::TextShadow};
use crosswinds_sim::{Combatant, SimEvent, Terrain};

use crate::{CameraRig, Game, menu::LiveMatch, presentation_time, tick, tick_event_time};

pub(crate) struct DamageReadouts;

impl Plugin for DamageReadouts {
    fn build(&self, app: &mut App) {
        app.add_systems(FixedUpdate, spawn.after(tick).run_if(in_state(LiveMatch)))
            .add_systems(
                PostUpdate,
                present
                    .after(bevy::transform::TransformSystems::Propagate)
                    .run_if(in_state(LiveMatch)),
            )
            .add_systems(OnExit(LiveMatch), clear);
    }
}

#[derive(Component)]
struct FloatingDamage {
    point: Vec3,
    at: f32,
    offset: f32,
    color: Color,
}

const LIFETIME: f32 = 0.68;
const SHADOW_COLOR: Color = Color::srgb(0.025, 0.035, 0.055);

fn spawn(mut commands: Commands, game: Res<Game>, fixed: Res<Time<Fixed>>) {
    let game = &game.0;
    let player_team = game.hero.team;
    for (index, event) in game.events.iter().enumerate() {
        let SimEvent::Damage(hit) = *event else {
            continue;
        };
        if hit.position.distance_squared(game.hero.position) > 32.0 * 32.0 {
            continue;
        }
        let incoming = matches!(hit.target, Combatant::Hero { team, .. } if team == player_team);
        let outgoing = matches!(hit.source, Combatant::Hero { team, .. } if team == player_team);
        let color = if incoming {
            Color::srgb(1.0, 0.44, 0.35)
        } else if outgoing {
            Color::srgb(1.0, 0.90, 0.49)
        } else {
            Color::srgb(0.93, 0.97, 1.0)
        };
        let lift = match hit.target {
            Combatant::Minion { .. } => 0.48,
            Combatant::Neutral { kind, .. } => kind.radius() * 1.4,
            Combatant::Hero { .. } => 1.16,
            Combatant::Tower { .. } => 0.9,
            Combatant::Barge { .. } => 0.2,
        };
        let value = if hit.amount > 0.0 {
            format!("{:.0}", hit.amount.max(1.0))
        } else {
            "Blocked".to_owned()
        };
        commands.spawn((
            FloatingDamage {
                point: Vec3::from_array(hit.position.to_array()) + Vec3::Y * lift,
                at: tick_event_time(game.time, fixed.timestep().as_secs_f32(), hit.tick_fraction),
                offset: (index % 5) as f32 * 7.0 - 14.0,
                color,
            },
            Text::new(value),
            TextFont {
                font_size: FontSize::Px(if incoming || outgoing { 17.0 } else { 13.0 }),
                ..default()
            },
            TextColor(color),
            TextShadow {
                offset: Vec2::splat(1.5),
                color: SHADOW_COLOR,
            },
            TextLayout::justify(Justify::Center),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(72.0),
                ..default()
            },
            GlobalZIndex(4),
            Visibility::Hidden,
        ));
    }
}

type DamageLabels<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static FloatingDamage,
        &'static mut Node,
        &'static mut TextColor,
        &'static mut TextShadow,
        &'static mut Visibility,
    ),
>;

fn present(
    mut commands: Commands,
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    view: Query<(&Camera, &GlobalTransform), With<CameraRig>>,
    mut readouts: DamageLabels,
) {
    let Ok((camera, view)) = view.single() else {
        return;
    };
    let Some(viewport) = camera.logical_viewport_size() else {
        return;
    };
    let time = presentation_time(game.0.time, &fixed);
    for (entity, hit, mut node, mut color, mut shadow, mut visible) in &mut readouts {
        let age = time - hit.at;
        if age >= LIFETIME {
            commands.entity(entity).despawn();
            continue;
        }
        if age < 0.0 {
            continue;
        }
        let blocked = Terrain::gale_reach()
            .sphere_cast_in_match(
                view.translation().to_array(),
                hit.point.to_array(),
                0.02,
                game.0.shortcut_active(),
            )
            .is_some_and(|fraction| fraction < 0.98);
        let Ok(point) = camera.world_to_viewport(view, hit.point) else {
            *visible = Visibility::Hidden;
            continue;
        };
        if blocked || !point.cmpge(Vec2::ZERO).all() || !point.cmple(viewport).all() {
            *visible = Visibility::Hidden;
            continue;
        }
        let phase = age / LIFETIME;
        node.left = Val::Px(point.x - 36.0 + hit.offset * (0.6 + phase));
        node.top = Val::Px(point.y - 36.0 * phase);
        let opacity = ((1.0 - phase) * 2.5).min(1.0);
        color.0 = hit.color.with_alpha(opacity);
        shadow.color = SHADOW_COLOR.with_alpha(opacity);
        *visible = Visibility::Visible;
    }
}

fn clear(mut commands: Commands, readouts: Query<Entity, With<FloatingDamage>>) {
    for entity in &readouts {
        commands.entity(entity).despawn();
    }
}
