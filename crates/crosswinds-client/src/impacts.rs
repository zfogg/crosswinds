use bevy::{prelude::*, text::FontSize, ui::widget::TextShadow};
use crosswinds_sim::{
    CcKind, Combatant, DamageKind, KestralTransition, PassiveTriggerKind, SimEvent, Terrain,
};

use crate::{CameraRig, Game, menu::LiveMatch, presentation_time, tick, tick_event_time};

pub(crate) struct DamageReadouts;

impl Plugin for DamageReadouts {
    fn build(&self, app: &mut App) {
        app.init_resource::<DirectionalHitTicks>()
            .add_systems(Startup, spawn_hit_ticks)
            .add_systems(FixedUpdate, spawn.after(tick).run_if(in_state(LiveMatch)))
            .add_systems(
                PostUpdate,
                (present, present_hit_ticks)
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
    lifetime: f32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HitDirection {
    Front,
    Back,
    Left,
    Right,
}

impl HitDirection {
    fn index(self) -> usize {
        match self {
            Self::Front => 0,
            Self::Back => 1,
            Self::Left => 2,
            Self::Right => 3,
        }
    }
}

#[derive(Component)]
struct HitTickMarker(HitDirection);

#[derive(Default, Resource)]
struct DirectionalHitTicks {
    /// Remaining intensity (`0.0..=1.0`) per cardinal screen-edge indicator relative to camera.
    intensity: [f32; 4],
    /// World positions of incoming damage hits recorded during the latest fixed tick.
    pending_sources: Vec<Vec3>,
}

const LIFETIME: f32 = 0.68;
const CALLOUT_LIFETIME: f32 = 0.95;
const HIT_TICK_DECAY_PER_SEC: f32 = 1.9;
const SHADOW_COLOR: Color = Color::srgb(0.025, 0.035, 0.055);
const HIT_TICK_COLOR: Color = Color::srgb(1.0, 0.28, 0.24);

fn spawn_hit_ticks(mut commands: Commands) {
    let specs = [
        (
            HitDirection::Front,
            Val::Percent(47.0),
            Val::Percent(38.0),
            Val::Px(34.0),
            Val::Px(5.0),
        ),
        (
            HitDirection::Back,
            Val::Percent(47.0),
            Val::Percent(61.0),
            Val::Px(34.0),
            Val::Px(5.0),
        ),
        (
            HitDirection::Left,
            Val::Percent(41.0),
            Val::Percent(48.0),
            Val::Px(5.0),
            Val::Px(34.0),
        ),
        (
            HitDirection::Right,
            Val::Percent(58.5),
            Val::Percent(48.0),
            Val::Px(5.0),
            Val::Px(34.0),
        ),
    ];
    for (dir, left, top, width, height) in specs {
        commands.spawn((
            HitTickMarker(dir),
            BackgroundColor(HIT_TICK_COLOR.with_alpha(0.0)),
            GlobalZIndex(18),
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                left,
                top,
                width,
                height,
                ..default()
            },
        ));
    }
}

fn spawn(
    mut commands: Commands,
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    mut ticks: ResMut<DirectionalHitTicks>,
) {
    let game = &game.0;
    let player_id = game.hero.instance;
    let player_team = game.hero.team;
    for (index, event) in game.events.iter().enumerate() {
        match *event {
            SimEvent::Damage(hit) => {
                if matches!(hit.target, Combatant::Hero { id, .. } if id == player_id)
                    && (hit.amount > 0.0 || hit.mitigated > 0.0)
                    && let Some(source_pos) = combatant_position(game, hit.source)
                {
                    ticks.pending_sources.push(source_pos);
                }
                if hit.position.distance_squared(game.hero.position) > 32.0 * 32.0 {
                    continue;
                }
                let incoming =
                    matches!(hit.target, Combatant::Hero { team, .. } if team == player_team);
                let outgoing =
                    matches!(hit.source, Combatant::Hero { team, .. } if team == player_team);
                let color = if incoming {
                    Color::srgb(1.0, 0.44, 0.35)
                } else if matches!(hit.kind, DamageKind::Passive(_)) && outgoing {
                    Color::srgb(0.84, 0.68, 1.0)
                } else if outgoing {
                    Color::srgb(1.0, 0.90, 0.49)
                } else {
                    Color::srgb(0.93, 0.97, 1.0)
                };
                let lift = match hit.target {
                    Combatant::Minion { .. } => 0.48,
                    Combatant::Hero { .. } => 1.16,
                    Combatant::Tower { .. } => 0.9,
                    Combatant::Barge { .. } => 0.2,
                };
                let value = if hit.amount > 0.0 {
                    format!("{:.0}", hit.amount.max(1.0))
                } else if hit.mitigated > 0.0 {
                    "Absorbed".to_owned()
                } else {
                    "Blocked".to_owned()
                };
                spawn_floating_label(
                    &mut commands,
                    Vec3::from_array(hit.position.to_array()) + Vec3::Y * lift,
                    tick_event_time(game.time, fixed.timestep().as_secs_f32(), hit.tick_fraction),
                    (index % 5) as f32 * 7.0 - 14.0,
                    color,
                    value,
                    if incoming || outgoing { 17.0 } else { 13.0 },
                    LIFETIME,
                    72.0,
                );
            }
            SimEvent::CrowdControlApplied { target, kind, .. } => {
                let label = match kind {
                    CcKind::Stun => "STUNNED",
                    CcKind::Root => "ROOTED",
                    CcKind::Silence => "SILENCED",
                    CcKind::Slow { .. } => continue,
                };
                let Some(pos) = combatant_position(game, target) else {
                    continue;
                };
                if pos.distance_squared(Vec3::from_array(game.hero.position.to_array()))
                    > 32.0 * 32.0
                {
                    continue;
                }
                spawn_floating_label(
                    &mut commands,
                    pos + Vec3::Y * 1.65,
                    game.time,
                    0.0,
                    Color::srgb(1.0, 0.56, 0.30),
                    label.to_owned(),
                    14.5,
                    CALLOUT_LIFETIME,
                    112.0,
                );
            }
            SimEvent::PassiveTriggered { kind, position, .. } => {
                let label = match kind {
                    PassiveTriggerKind::BrannAnchorSlam => "ANCHOR SLAM!",
                    PassiveTriggerKind::IoneArcFlash => "ARC FLASH!",
                    PassiveTriggerKind::SableTailwind => "TAILWIND!",
                    _ => continue,
                };
                let pos = Vec3::from_array(position.to_array());
                if pos.distance_squared(Vec3::from_array(game.hero.position.to_array()))
                    > 32.0 * 32.0
                {
                    continue;
                }
                spawn_floating_label(
                    &mut commands,
                    pos + Vec3::Y * 1.55,
                    game.time,
                    0.0,
                    Color::srgb(0.76, 0.62, 1.0),
                    label.to_owned(),
                    14.0,
                    CALLOUT_LIFETIME,
                    128.0,
                );
            }
            SimEvent::Kestral(KestralTransition::CrossCutWallSpark) => {
                let hero_pos = Vec3::from_array(game.hero.position.to_array());
                let Some(pos) = game
                    .heroes()
                    .filter(|h| {
                        h.definition.id == crosswinds_sim::HeroId::Kestral
                            && !h.hidden_from_viewer
                            && !game.hero_hidden_in_bush(game.hero.team, h)
                    })
                    .map(|h| Vec3::from_array(h.position.to_array()))
                    .filter(|p| p.distance_squared(hero_pos) <= 32.0 * 32.0)
                    .min_by(|a, b| {
                        a.distance_squared(hero_pos)
                            .total_cmp(&b.distance_squared(hero_pos))
                    })
                else {
                    continue;
                };
                spawn_floating_label(
                    &mut commands,
                    pos + Vec3::Y * 1.6,
                    game.time,
                    0.0,
                    Color::srgb(1.0, 0.84, 0.36),
                    "WALL SPARK!".to_owned(),
                    14.5,
                    CALLOUT_LIFETIME,
                    128.0,
                );
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_floating_label(
    commands: &mut Commands,
    point: Vec3,
    at: f32,
    offset: f32,
    color: Color,
    value: String,
    font_size: f32,
    lifetime: f32,
    width: f32,
) {
    commands.spawn((
        FloatingDamage {
            point,
            at,
            offset,
            color,
            lifetime,
        },
        Text::new(value),
        TextFont {
            font_size: FontSize::Px(font_size),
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
            width: Val::Px(width),
            ..default()
        },
        GlobalZIndex(4),
        Visibility::Hidden,
    ));
}

fn combatant_position(game: &crosswinds_sim::MatchState, combatant: Combatant) -> Option<Vec3> {
    match combatant {
        Combatant::Hero { id, .. } => game
            .hero_instance(id)
            .filter(|hero| {
                !hero.hidden_from_viewer && !game.hero_hidden_in_bush(game.hero.team, hero)
            })
            .map(|hero| Vec3::from_array(hero.position.to_array())),
        Combatant::Minion { id, .. } => game
            .minions()
            .iter()
            .find(|unit| unit.id() == id)
            .map(|unit| Vec3::from_array(unit.position.to_array())),
        Combatant::Tower { id, .. } => game
            .towers()
            .iter()
            .find(|tower| tower.id == id)
            .map(|tower| Vec3::from_array(tower.position.to_array())),
        Combatant::Barge { .. } => game.arena_barge().and_then(|status| match status {
            crosswinds_sim::modes::arena::BargeStatus::UnderTow { position, .. } => {
                Some(Vec3::from_array(position))
            }
            _ => None,
        }),
    }
}

fn classify_hit_direction(
    camera_forward: Vec3,
    camera_right: Vec3,
    hero_pos: Vec3,
    source_pos: Vec3,
) -> HitDirection {
    let to_source = (source_pos - hero_pos).with_y(0.0);
    let forward = camera_forward.with_y(0.0).normalize_or_zero();
    let right = camera_right.with_y(0.0).normalize_or_zero();
    if to_source.length_squared() < 1e-4 || forward == Vec3::ZERO || right == Vec3::ZERO {
        return HitDirection::Front;
    }
    let dir = to_source.normalize();
    let f = dir.dot(forward);
    let r = dir.dot(right);
    if f.abs() >= r.abs() {
        if f >= 0.0 {
            HitDirection::Front
        } else {
            HitDirection::Back
        }
    } else if r >= 0.0 {
        HitDirection::Right
    } else {
        HitDirection::Left
    }
}

fn present_hit_ticks(
    time: Res<Time<Real>>,
    game: Res<Game>,
    view: Query<&GlobalTransform, With<CameraRig>>,
    mut ticks: ResMut<DirectionalHitTicks>,
    mut markers: Query<(&HitTickMarker, &mut BackgroundColor, &mut Visibility)>,
) {
    let ticks = &mut *ticks;
    let dt = time.delta_secs();
    for slot in &mut ticks.intensity {
        *slot = (*slot - dt * HIT_TICK_DECAY_PER_SEC).max(0.0);
    }
    if let Ok(transform) = view.single() {
        let hero_pos = Vec3::from_array(game.0.hero.position.to_array());
        let forward = transform.forward().as_vec3();
        let right = transform.right().as_vec3();
        for source_pos in ticks.pending_sources.drain(..) {
            let dir = classify_hit_direction(forward, right, hero_pos, source_pos);
            ticks.intensity[dir.index()] = 1.0;
        }
    } else {
        ticks.pending_sources.clear();
    }
    for (marker, mut color, mut visibility) in &mut markers {
        let alpha = ticks.intensity[marker.0.index()] * 0.85;
        if alpha <= 0.01 {
            visibility.set_if_neq(Visibility::Hidden);
        } else {
            visibility.set_if_neq(Visibility::Visible);
            color.0 = HIT_TICK_COLOR.with_alpha(alpha);
        }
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
        if age >= hit.lifetime {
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
        let phase = age / hit.lifetime;
        let half_width = match node.width {
            Val::Px(w) => w * 0.5,
            _ => 36.0,
        };
        node.left = Val::Px(point.x - half_width + hit.offset * (0.6 + phase));
        node.top = Val::Px(point.y - 36.0 * phase);
        let opacity = ((1.0 - phase) * 2.5).min(1.0);
        color.0 = hit.color.with_alpha(opacity);
        shadow.color = SHADOW_COLOR.with_alpha(opacity);
        *visible = Visibility::Visible;
    }
}

fn clear(
    mut commands: Commands,
    readouts: Query<Entity, With<FloatingDamage>>,
    mut ticks: ResMut<DirectionalHitTicks>,
    mut markers: Query<&mut Visibility, With<HitTickMarker>>,
) {
    for entity in &readouts {
        commands.entity(entity).despawn();
    }
    ticks.intensity = [0.0; 4];
    ticks.pending_sources.clear();
    for mut visibility in &mut markers {
        *visibility = Visibility::Hidden;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directional_hit_classifier_maps_all_four_cardinal_quadrants() {
        let forward = Vec3::NEG_Z;
        let right = Vec3::X;
        let hero = Vec3::ZERO;
        assert_eq!(
            classify_hit_direction(forward, right, hero, Vec3::new(0.0, 0.0, -10.0)),
            HitDirection::Front
        );
        assert_eq!(
            classify_hit_direction(forward, right, hero, Vec3::new(0.0, 0.0, 10.0)),
            HitDirection::Back
        );
        assert_eq!(
            classify_hit_direction(forward, right, hero, Vec3::new(10.0, 0.0, 0.0)),
            HitDirection::Right
        );
        assert_eq!(
            classify_hit_direction(forward, right, hero, Vec3::new(-10.0, 0.0, 0.0)),
            HitDirection::Left
        );
    }

    #[test]
    fn combatant_position_hides_concealed_and_bush_hidden_enemies() {
        use crosswinds_sim::{CombatBody, HeroId, MatchState, concealment_bushes};

        let mut game = MatchState::new(HeroId::Sable);
        let enemy = game.enemy.combatant();

        // Visible enemy in open ground resolves normally.
        game.enemy.position =
            game.hero.position + crosswinds_sim::presentation::Position::new(4.0, 0.0, 0.0);
        assert!(combatant_position(&game, enemy).is_some());

        // Online scrubbed replica (`hidden_from_viewer == true`, position zeroed) must return None
        // instead of pointing directional hit ticks toward map origin (0, 0, 0).
        game.enemy.hidden_from_viewer = true;
        game.enemy.position = crosswinds_sim::presentation::Position::ZERO;
        assert_eq!(combatant_position(&game, enemy), None);

        // Offline enemy concealed inside an unscouted bush must also return None.
        game.enemy.hidden_from_viewer = false;
        let bush = concealment_bushes(game.terrain())
            .next()
            .expect("Gale Reach bush");
        game.enemy.position = bush.center + crosswinds_sim::presentation::Position::Y;
        game.hero.position =
            bush.center + crosswinds_sim::presentation::Position::new(35.0, 1.0, 0.0);
        assert_eq!(combatant_position(&game, enemy), None);
    }
}
