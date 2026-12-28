use std::{fmt, sync::Mutex};

use avian3d::{
    collider_tree::{ColliderTreeProxy, ColliderTreeProxyFlags, ColliderTrees},
    prelude::{
        Collider, CollisionLayers, LayerMask, Position, Rotation, ShapeCastConfig, SimpleCollider,
        SpatialQuery, SpatialQueryFilter,
    },
};
use bevy_ecs::{system::SystemState, world::World};
use bevy_math::Dir3;
use glam::{Quat, Vec3};

use crate::{
    CollisionFootprint, HERO_CAPSULE_RADIUS, HERO_CAPSULE_SEGMENT, HeroId, MINION_RADIUS, Terrain,
};

const COVER: u32 = 1 << 0;
const DECK: u32 = 1 << 1;
const SHORTCUT: u32 = 1 << 2;
const ANCHOR: u32 = 1 << 3;
const SECONDARY_SHORTCUT: u32 = 1 << 4;

#[derive(Clone, Copy)]
pub(crate) enum GroundedBody {
    Hero,
    Minion,
    Wall,
}

pub(crate) struct SweepHit {
    pub fraction: f32,
    pub normal: Vec3,
}

pub(crate) struct TerrainQueries {
    world: World,
    query: Mutex<SystemState<SpatialQuery<'static, 'static>>>,
    hero: Collider,
    hero_lobes: [(f32, Collider); HeroId::ALL.len()],
    minion: Collider,
}

impl fmt::Debug for TerrainQueries {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TerrainQueries").finish_non_exhaustive()
    }
}

impl TerrainQueries {
    pub fn new(map: &Terrain) -> Self {
        let mut world = World::new();
        let mut trees = ColliderTrees::default();
        let mut insert = |center: Vec3, rotation: Quat, collider: Collider, layer: u32| {
            let aabb = collider.aabb(center, rotation, 0.0);
            let layers = CollisionLayers::new(layer, LayerMask::ALL);
            let entity = world
                .spawn((Position(center), Rotation(rotation), aabb, layers, collider))
                .id();
            trees.static_tree.add_proxy(
                aabb.into(),
                ColliderTreeProxy {
                    collider: entity,
                    body: None,
                    layers,
                    flags: if layer == ANCHOR {
                        ColliderTreeProxyFlags::SENSOR
                    } else {
                        ColliderTreeProxyFlags::empty()
                    },
                },
            );
        };
        for (deck, layer) in map
            .decks()
            .iter()
            .map(|deck| (deck, DECK))
            .chain(map.anchor_site().map(|_| (map.shortcut(), SHORTCUT)))
            .chain(
                map.secondary_shortcut()
                    .map(|deck| (deck, SECONDARY_SHORTCUT)),
            )
        {
            let [width, height, length] = deck.size.to_array();
            insert(
                deck.center,
                deck.rotation,
                Collider::cuboid(width, height, length),
                layer,
            );
        }
        for cover in map.cover().iter().filter(|_| !map.has_moving_cover()) {
            let [width, height, length] = cover.size;
            insert(
                Vec3::from_array(cover.center),
                Quat::IDENTITY,
                Collider::cuboid(width, height, length),
                COVER,
            );
        }
        for placement in &map.outcrops.placements {
            let center = Vec3::from_array(placement.center);
            let mut scale = Vec3::from_array(placement.size);
            if center.x > 0.0 {
                scale.x = -scale.x;
                scale.z = -scale.z;
            }
            let points: Vec<_> = map
                .outcrops
                .profile
                .iter()
                .map(|point| Vec3::from_array(*point) * scale)
                .collect();
            let collider =
                Collider::convex_hull(&points).expect("rock profile must enclose a volume");
            insert(center, Quat::IDENTITY, collider, COVER);
        }
        if let Some(anchor) = map.anchor_site() {
            insert(
                Vec3::from_array(anchor.position),
                Quat::IDENTITY,
                Collider::cylinder(anchor.radius, 4.0),
                ANCHOR,
            );
        }
        if let Some(arena) = map.arena_site() {
            insert(
                Vec3::NEG_Y * (arena.floor_depth * 0.5),
                Quat::IDENTITY,
                Collider::cylinder(arena.floor_radius, arena.floor_depth),
                DECK,
            );
        }
        // Static map geometry can be indexed once without running Avian's physics schedule.
        trees.static_tree.rebuild_full();
        world.insert_resource(trees);
        let query = Mutex::new(SystemState::new(&mut world));
        Self {
            world,
            query,
            hero: Collider::capsule(HERO_CAPSULE_RADIUS, HERO_CAPSULE_SEGMENT),
            hero_lobes: HeroId::ALL.map(|hero| {
                let radius = CollisionFootprint::hero_lobe_radius(hero);
                (radius, Collider::capsule(radius, 1.50))
            }),
            minion: Collider::sphere(MINION_RADIUS),
        }
    }

    pub fn sweep_sphere(
        &self,
        start: Vec3,
        step: Vec3,
        radius: f32,
        include_shortcut: bool,
        include_secondary_shortcut: bool,
    ) -> Option<f32> {
        let mask = COVER
            | DECK
            | if include_shortcut { SHORTCUT } else { 0 }
            | if include_secondary_shortcut {
                SECONDARY_SHORTCUT
            } else {
                0
            };
        let sphere = Collider::sphere(radius);
        if step == Vec3::ZERO {
            return self.with_query(|query| {
                let mut hit = None;
                query.shape_intersections_callback(
                    &sphere,
                    start,
                    Quat::IDENTITY,
                    &SpatialQueryFilter::from_mask(mask),
                    |_| {
                        hit = Some(0.0);
                        false
                    },
                );
                hit
            });
        }
        self.sweep(&sphere, start, step, mask)
            .map(|hit| hit.fraction)
    }

    /// Return the actual terrain contact for an effect that needs a surface.
    pub fn sphere_surface(
        &self,
        start: Vec3,
        step: Vec3,
        radius: f32,
        include_shortcut: bool,
        include_secondary_shortcut: bool,
    ) -> Option<(f32, Vec3, Vec3, u64)> {
        let mask = COVER
            | DECK
            | if include_shortcut { SHORTCUT } else { 0 }
            | if include_secondary_shortcut {
                SECONDARY_SHORTCUT
            } else {
                0
            };
        let (direction, distance) = Dir3::new_and_length(step).ok()?;
        let hit = self.with_query(|query| {
            query.cast_shape(
                &Collider::sphere(radius),
                start,
                Quat::IDENTITY,
                direction,
                &ShapeCastConfig::from_max_distance(distance.next_up()),
                &SpatialQueryFilter::from_mask(mask),
            )
        })?;
        Some((
            hit.distance / distance,
            hit.point1,
            hit.normal1,
            hit.entity.to_bits(),
        ))
    }

    pub fn sweep_motion(
        &self,
        body: GroundedBody,
        footprint: CollisionFootprint,
        step: Vec3,
    ) -> Option<SweepHit> {
        match body {
            GroundedBody::Hero => footprint
                .lobes()
                .filter_map(|(center, radius)| {
                    self.sweep(self.hero_lobe(radius), center, step, COVER)
                })
                .min_by(|a, b| a.fraction.total_cmp(&b.fraction)),
            GroundedBody::Minion => self.sweep(&self.minion, footprint.position, step, COVER),
            GroundedBody::Wall => self.sweep(
                &Self::wall_shape(footprint),
                footprint.position,
                step,
                COVER,
            ),
        }
    }

    pub fn wall_overlaps_cover(&self, footprint: CollisionFootprint) -> bool {
        self.overlaps_cover(&Self::wall_shape(footprint), footprint.position)
    }

    pub fn hero_overlaps_cover(&self, footprint: CollisionFootprint) -> bool {
        footprint
            .lobes()
            .any(|(center, radius)| self.overlaps_cover(self.hero_lobe(radius), center))
    }

    fn hero_lobe(&self, radius: f32) -> &Collider {
        if let Some((_, shape)) = self.hero_lobes.iter().find(|(known, _)| *known == radius) {
            return shape;
        }
        debug_assert!(
            radius == HERO_CAPSULE_RADIUS,
            "missing hero lobe collider for radius {radius}"
        );
        &self.hero
    }

    fn overlaps_cover(&self, shape: &Collider, position: Vec3) -> bool {
        self.with_query(|query| {
            let mut hit = false;
            query.shape_intersections_callback(
                shape,
                position,
                Quat::IDENTITY,
                &SpatialQueryFilter::from_mask(COVER),
                |_| {
                    hit = true;
                    false
                },
            );
            hit
        })
    }

    fn wall_shape(footprint: CollisionFootprint) -> Collider {
        let [width, height, depth] = footprint.wall_size().expect("wall footprint").to_array();
        Collider::cuboid(width, height, depth)
    }

    pub fn anchor_contains(&self, point: Vec3) -> bool {
        self.with_query(|query| {
            let mut inside = false;
            query.point_intersections_callback(
                point,
                &SpatialQueryFilter::from_mask(ANCHOR),
                |_| {
                    inside = true;
                    false
                },
            );
            inside
        })
    }

    fn sweep(&self, shape: &Collider, start: Vec3, step: Vec3, mask: u32) -> Option<SweepHit> {
        let (direction, distance) = Dir3::new_and_length(step).ok()?;
        let hit = self.with_query(|query| {
            query.cast_shape(
                shape,
                start,
                Quat::IDENTITY,
                direction,
                &ShapeCastConfig::from_max_distance(distance.next_up()),
                &SpatialQueryFilter::from_mask(mask),
            )
        })?;
        Some(SweepHit {
            fraction: hit.distance / distance,
            normal: hit.normal1,
        })
    }

    fn with_query<T>(&self, run: impl FnOnce(SpatialQuery<'_, '_>) -> T) -> T {
        let mut state = self.query.lock().expect("terrain query lock poisoned");
        run(state.get(&self.world).expect("static terrain query world"))
    }
}
