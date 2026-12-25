//! Fading, surface-attached projectile marks.
use bevy::{
    asset::RenderAssetUsages,
    light::NotShadowCaster,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use crosswinds_sim::{Combatant, ImpactMarkTarget, SimEvent, TerrainSurface};

use crate::{
    Game,
    delivery_banner_visual::Banner,
    menu::LiveMatch,
    minion_visual::MinionModel,
    movable_terrain::WallModel,
    presentation::{Actor, TowerVisual},
    presentation_time,
    scenery::{ArenaCoverModel, CoreModel},
    tick, tick_event_time,
    ui::arena_hud::BargeModel,
};

const PER_SURFACE_LIMIT: usize = 7;
const TOTAL_LIMIT: usize = 256;
const MARK_LIFETIME: f32 = 18.0;
const FADE_SECONDS: f32 = 4.0;

/// Implemented by rendered objects that can carry marks as they move.
trait MarkReceiver {
    fn accepts_mark(&self, target: ImpactMarkTarget, game: &Game) -> bool;
}

impl MarkReceiver for Actor {
    fn accepts_mark(&self, target: ImpactMarkTarget, game: &Game) -> bool {
        let ImpactMarkTarget::Body(Combatant::Hero { id, .. }) = target else {
            return false;
        };
        match *self {
            Actor::Player => game.0.hero.instance == id,
            Actor::Enemy => game.0.enemy.instance == id,
            Actor::Remote(instance) => instance == id,
        }
    }
}

impl MarkReceiver for MinionModel {
    fn accepts_mark(&self, target: ImpactMarkTarget, _: &Game) -> bool {
        matches!(target, ImpactMarkTarget::Body(Combatant::Minion { id, .. }) if id == self.id)
    }
}

impl MarkReceiver for WallModel {
    fn accepts_mark(&self, target: ImpactMarkTarget, _: &Game) -> bool {
        target == ImpactMarkTarget::Movable(self.id)
    }
}

impl MarkReceiver for ArenaCoverModel {
    fn accepts_mark(&self, target: ImpactMarkTarget, _: &Game) -> bool {
        target == ImpactMarkTarget::Terrain(TerrainSurface::ArenaCover(self.index as u32))
    }
}

impl MarkReceiver for TowerVisual {
    fn accepts_mark(&self, target: ImpactMarkTarget, game: &Game) -> bool {
        matches!(target, ImpactMarkTarget::Body(Combatant::Tower { id, team })
            if game.0.towers().get(self.0).is_some_and(|tower| tower.id == id && tower.team == team))
    }
}

impl MarkReceiver for CoreModel {
    fn accepts_mark(&self, target: ImpactMarkTarget, _: &Game) -> bool {
        target == ImpactMarkTarget::Core(self.0)
    }
}

impl MarkReceiver for BargeModel {
    fn accepts_mark(&self, target: ImpactMarkTarget, _: &Game) -> bool {
        matches!(target, ImpactMarkTarget::Body(Combatant::Barge { .. }))
    }
}

impl MarkReceiver for Banner {
    fn accepts_mark(&self, target: ImpactMarkTarget, _: &Game) -> bool {
        target == ImpactMarkTarget::Banner(u32::from(self.0.0))
    }
}

#[derive(Resource)]
struct MarkAssets {
    mesh: Handle<Mesh>,
    texture: Handle<Image>,
}

#[derive(Clone, Copy)]
struct PendingMark {
    target: ImpactMarkTarget,
    point: Vec3,
    normal: Vec3,
    at: f32,
}

#[derive(Resource, Default)]
struct MarkHistory {
    pending: Vec<PendingMark>,
    active: Vec<ActiveMark>,
}

struct ActiveMark {
    target: ImpactMarkTarget,
    entity: Entity,
    material: Handle<StandardMaterial>,
    born: f32,
    layer: usize,
}

fn available_layer(used: impl IntoIterator<Item = usize>) -> Option<usize> {
    let mut occupied = [false; PER_SURFACE_LIMIT];
    for layer in used {
        if let Some(slot) = occupied.get_mut(layer) {
            *slot = true;
        }
    }
    occupied.iter().position(|used| !used)
}

pub(crate) struct ImpactMarks;
impl Plugin for ImpactMarks {
    fn build(&self, app: &mut App) {
        app.init_resource::<MarkHistory>()
            .add_systems(Startup, make_assets)
            .add_systems(FixedUpdate, collect.after(tick).run_if(in_state(LiveMatch)))
            .add_systems(
                PostUpdate,
                (spawn, fade)
                    .chain()
                    .after(bevy::transform::TransformSystems::Propagate),
            )
            .add_systems(OnExit(LiveMatch), clear);
    }
}

fn make_assets(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    const SIDE: u32 = 256;
    let mut pixels = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let px = (x as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0;
            let py = (y as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0;
            let angle = py.atan2(px);
            let radius = (px * px + py * py).sqrt();
            let edge = 0.73 + 0.07 * (angle * 7.0).sin() + 0.035 * (angle * 13.0).cos();
            let alpha = ((edge - radius) * 9.0).clamp(0.0, 1.0);
            let alpha = alpha * (0.75 + 0.25 * ((radius * 27.0).sin() * 0.5 + 0.5));
            pixels.extend_from_slice(&[35, 25, 22, (alpha * 225.0) as u8]);
        }
    }
    let texture = images.add(Image::new(
        Extent3d {
            width: SIDE,
            height: SIDE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    ));
    commands.insert_resource(MarkAssets {
        texture,
        mesh: meshes.add(Rectangle::new(0.34, 0.34)),
    });
}

fn collect(game: Res<Game>, fixed: Res<Time<Fixed>>, mut history: ResMut<MarkHistory>) {
    for event in &game.0.events {
        if let SimEvent::ImpactMark {
            target,
            point,
            normal,
            tick_fraction,
            ..
        } = *event
        {
            if point.is_finite()
                && normal.is_finite()
                && normal.length_squared() > 0.5
                && tick_fraction.is_finite()
                && (0.0..=1.0).contains(&tick_fraction)
            {
                history.pending.push(PendingMark {
                    target,
                    point: point.into(),
                    normal: normal.into(),
                    at: tick_event_time(game.0.time, fixed.timestep().as_secs_f32(), tick_fraction),
                });
            }
        }
    }
}

type Roots<'w, 's, T> = Query<
    'w,
    's,
    (
        Entity,
        &'static T,
        &'static GlobalTransform,
        &'static Visibility,
    ),
>;

fn closest<T: Component + MarkReceiver>(
    roots: &Roots<T>,
    mark: PendingMark,
    game: &Game,
) -> Option<(Entity, GlobalTransform)> {
    roots
        .iter()
        .filter(|(_, model, _, visibility)| {
            **visibility != Visibility::Hidden && model.accepts_mark(mark.target, game)
        })
        .min_by(|a, b| {
            a.2.translation()
                .distance_squared(mark.point)
                .total_cmp(&b.2.translation().distance_squared(mark.point))
        })
        .map(|(entity, _, transform, _)| (entity, *transform))
}

fn spawn(
    mut commands: Commands,
    game: Res<Game>,
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    assets: Res<MarkAssets>,
    mut history: ResMut<MarkHistory>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    actors: Roots<Actor>,
    minions: Roots<MinionModel>,
    walls: Roots<WallModel>,
    covers: Roots<ArenaCoverModel>,
    towers: Roots<TowerVisual>,
    cores: Roots<CoreModel>,
    barges: Roots<BargeModel>,
    banners: Roots<Banner>,
) {
    let now = presentation_time(game.0.time, &fixed);
    let mut pending = Vec::new();
    history.pending.retain(|mark| {
        if now >= mark.at {
            pending.push(*mark);
            false
        } else {
            true
        }
    });
    for mark in pending {
        let parent = match mark.target {
            ImpactMarkTarget::Body(Combatant::Hero { .. }) => closest(&actors, mark, &game),
            ImpactMarkTarget::Body(Combatant::Minion { .. }) => closest(&minions, mark, &game),
            ImpactMarkTarget::Body(Combatant::Tower { .. }) => closest(&towers, mark, &game),
            ImpactMarkTarget::Body(Combatant::Barge { .. }) => closest(&barges, mark, &game),
            ImpactMarkTarget::Movable(_) => closest(&walls, mark, &game),
            ImpactMarkTarget::Terrain(TerrainSurface::ArenaCover(_)) => {
                closest(&covers, mark, &game)
            }
            ImpactMarkTarget::Terrain(TerrainSurface::Static(_)) => None,
            ImpactMarkTarget::Core(_) => closest(&cores, mark, &game),
            ImpactMarkTarget::Banner(_) => closest(&banners, mark, &game),
        };
        if parent.is_none()
            && !matches!(
                mark.target,
                ImpactMarkTarget::Terrain(TerrainSurface::Static(_))
            )
        {
            continue;
        }
        while history
            .active
            .iter()
            .filter(|item| item.target == mark.target)
            .count()
            >= PER_SURFACE_LIMIT
        {
            let index = history
                .active
                .iter()
                .position(|item| item.target == mark.target)
                .unwrap();
            commands
                .entity(history.active.remove(index).entity)
                .try_despawn();
        }
        if history.active.len() >= TOTAL_LIMIT {
            commands
                .entity(history.active.remove(0).entity)
                .try_despawn();
        }
        let normal = mark.normal.normalize();
        let layer = available_layer(
            history
                .active
                .iter()
                .filter(|item| item.target == mark.target)
                .map(|item| item.layer),
        )
        .expect("a mark layer is available after enforcing the limit");
        let position = mark.point + normal * (0.006 + layer as f32 * 0.0004);
        // This runs after propagation, so give the new mark its world pose now.
        let global = GlobalTransform::from(
            Transform::from_translation(position)
                .with_rotation(Quat::from_rotation_arc(Vec3::Z, normal)),
        );
        let (position, normal, scale) = parent.map_or((position, normal, 1.0), |(_, transform)| {
            let affine = transform.affine();
            let local_normal: Vec3 =
                (affine.matrix3.transpose() * bevy::math::Vec3A::from(normal)).into();
            let scale = transform
                .compute_transform()
                .scale
                .abs()
                .max_element()
                .max(0.01)
                .recip();
            (
                affine.inverse().transform_point3(position),
                local_normal.normalize(),
                scale,
            )
        });
        let material = materials.add(StandardMaterial {
            base_color_texture: Some(assets.texture.clone()),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            double_sided: true,
            cull_mode: None,
            ..default()
        });
        let mut entity = commands.spawn((
            Name::new("Projectile impact mark"),
            crate::cel_shading::NoCelShade,
            NotShadowCaster,
            Mesh3d(assets.mesh.clone()),
            MeshMaterial3d(material.clone()),
            global,
            Transform::from_translation(position)
                .with_rotation(Quat::from_rotation_arc(Vec3::Z, normal))
                .with_scale(Vec3::splat(scale)),
        ));
        if let Some((parent, _)) = parent {
            entity.insert(ChildOf(parent));
        }
        history.active.push(ActiveMark {
            target: mark.target,
            entity: entity.id(),
            material,
            born: time.elapsed_secs(),
            layer,
        });
    }
}

fn fade(
    mut commands: Commands,
    entities: &bevy::ecs::entity::Entities,
    time: Res<Time>,
    mut history: ResMut<MarkHistory>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    history.active.retain(|mark| {
        if !entities.contains(mark.entity) {
            return false;
        }
        let age = time.elapsed_secs() - mark.born;
        if age >= MARK_LIFETIME {
            commands.entity(mark.entity).try_despawn();
            return false;
        }
        if age >= MARK_LIFETIME - FADE_SECONDS
            && let Some(mut material) = materials.get_mut(&mark.material)
        {
            material.base_color =
                Color::WHITE.with_alpha(((MARK_LIFETIME - age) / FADE_SECONDS).clamp(0.0, 1.0));
        }
        true
    });
}

fn clear(mut commands: Commands, mut history: ResMut<MarkHistory>) {
    history.pending.clear();
    for mark in history.active.drain(..) {
        commands.entity(mark.entity).try_despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosswinds_sim::{HeroId, MatchState};
    use std::time::Duration;

    #[test]
    fn layers_are_unique_and_reused_when_old_marks_are_evicted() {
        let mut layers = Vec::new();
        for _ in 0..PER_SURFACE_LIMIT {
            let layer = available_layer(layers.iter().copied()).unwrap();
            assert!(!layers.contains(&layer));
            layers.push(layer);
        }
        assert_eq!(available_layer(layers.iter().copied()), None);
        let evicted = layers.remove(0);
        assert_eq!(available_layer(layers.iter().copied()), Some(evicted));
    }

    #[test]
    fn marks_are_capped_per_surface_and_eventually_fade() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Time<Fixed>>()
            .init_resource::<MarkHistory>()
            .init_resource::<Assets<StandardMaterial>>()
            .insert_resource(Game(MatchState::new(HeroId::Pip)))
            .insert_resource(MarkAssets {
                mesh: Handle::default(),
                texture: Handle::default(),
            })
            .add_systems(Update, (spawn, fade).chain());
        let target = ImpactMarkTarget::Terrain(TerrainSurface::Static(1));
        let other = ImpactMarkTarget::Terrain(TerrainSurface::Static(2));
        {
            let mut history = app.world_mut().resource_mut::<MarkHistory>();
            for _ in 0..9 {
                history.pending.push(PendingMark {
                    target,
                    point: Vec3::ZERO,
                    normal: Vec3::Y,
                    at: -1.0,
                });
            }
            history.pending.push(PendingMark {
                target: other,
                point: Vec3::X,
                normal: Vec3::Y,
                at: -1.0,
            });
            history.pending.push(PendingMark {
                target: other,
                point: Vec3::X,
                normal: Vec3::Y,
                at: 1.0,
            });
        }
        app.update();
        let history = app.world().resource::<MarkHistory>();
        assert_eq!(
            history
                .active
                .iter()
                .filter(|mark| mark.target == target)
                .count(),
            PER_SURFACE_LIMIT
        );
        assert_eq!(
            history
                .active
                .iter()
                .filter(|mark| mark.target == other)
                .count(),
            1
        );
        assert_eq!(
            history.pending.len(),
            1,
            "future impacts wait for their presentation tick"
        );
        let mut layers: Vec<_> = history
            .active
            .iter()
            .filter(|mark| mark.target == target)
            .map(|mark| mark.layer)
            .collect();
        layers.sort_unstable();
        layers.dedup();
        assert_eq!(layers.len(), PER_SURFACE_LIMIT);
        let mut marks = app.world_mut().query_filtered::<Entity, (With<crate::cel_shading::NoCelShade>, With<NotShadowCaster>)>();
        assert_eq!(marks.iter(app.world()).count(), PER_SURFACE_LIMIT + 1);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(MARK_LIFETIME + 1.0));
        app.update();
        assert!(app.world().resource::<MarkHistory>().active.is_empty());
    }
}
