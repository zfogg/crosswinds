use std::sync::LazyLock;

use crate::{AnchorSite, Team, TowerLine};
use glam::Vec3;
use parry3d::{
    math::{Pose, Vector},
    query::{ShapeCastHit, ShapeCastOptions, cast_shapes},
    shape::{Ball, Capsule, Cuboid, Shape},
};
use serde::Deserialize;

pub const HERO_CAPSULE_RADIUS: f32 = 0.65;
pub const HERO_CAPSULE_SEGMENT: f32 = 1.4;
const SKIN: f32 = 0.015;

#[derive(Debug, Deserialize)]
pub struct TerrainBox {
    pub center: [f32; 3],
    pub size: [f32; 3],
}

#[derive(Debug, Deserialize)]
pub struct Terrain {
    pub ground: TerrainBox,
    pub cover: Vec<TerrainBox>,
    pub lanes: Vec<Lane>,
    pub cores: Vec<CoreSite>,
    pub towers: Vec<TowerSite>,
    pub anchor: AnchorSite,
}

#[derive(Debug, Deserialize)]
pub struct Lane {
    pub id: String,
    pub waypoints: Vec<[f32; 3]>,
    pub bypass: Option<Vec<[f32; 3]>>,
}

#[derive(Debug, Deserialize)]
pub struct CoreSite {
    pub team: Team,
    pub position: [f32; 3],
    pub hero_spawn: [f32; 3],
}

#[derive(Debug, Deserialize)]
pub struct TowerSite {
    pub team: Team,
    pub line: TowerLine,
    pub lane: Option<String>,
    pub position: [f32; 3],
}

impl Terrain {
    pub(crate) fn ground_point(&self, point: Vec3) -> Option<Vec3> {
        let center = Vec3::from_array(self.ground.center);
        let half = Vec3::from_array(self.ground.size) * 0.5;
        let offset = point - center;
        (offset.x.abs() <= half.x && offset.z.abs() <= half.z)
            .then_some(point.with_y(center.y + half.y))
    }
    pub fn core_position(&self, team: Team) -> Vec3 {
        Vec3::from_array(self.core(team).position)
    }

    pub fn hero_spawn(&self, team: Team) -> Vec3 {
        Vec3::from_array(self.core(team).hero_spawn)
    }

    pub(crate) fn spawn_heading(&self, team: Team) -> Vec3 {
        (self.core_position(team.opponent()) - self.hero_spawn(team))
            .with_y(0.0)
            .normalize_or_zero()
    }

    fn core(&self, team: Team) -> &CoreSite {
        self.cores
            .iter()
            .find(|core| core.team == team)
            .expect("the map needs one core per team")
    }

    pub fn lane_route(&self, lane: usize, team: Team) -> impl Iterator<Item = Vec3> + '_ {
        self.routed_lane(lane, team, true)
    }

    pub(crate) fn routed_lane(
        &self,
        lane: usize,
        team: Team,
        bridge: bool,
    ) -> impl Iterator<Item = Vec3> + '_ {
        let lane = &self.lanes[lane];
        let points = if bridge {
            &lane.waypoints
        } else {
            lane.bypass.as_ref().unwrap_or(&lane.waypoints)
        };
        let team_order = (0..points.len()).map(move |i| {
            if team == Team::Tide {
                i
            } else {
                points.len() - 1 - i
            }
        });
        std::iter::once(self.core_position(team))
            .chain(team_order.map(|i| Vec3::from_array(points[i])))
            .chain(std::iter::once(self.core_position(team.opponent())))
    }
    pub fn gale_reach() -> &'static Self {
        static MAP: LazyLock<Terrain> = LazyLock::new(|| {
            ron::from_str(include_str!("../../../assets/maps/gale_reach.ron"))
                .expect("Gale Reach must define ground and cover")
        });
        &MAP
    }

    /// Nearest terrain collision as a fraction along the requested movement.
    pub fn sphere_cast(&self, start: [f32; 3], end: [f32; 3], radius: f32) -> Option<f32> {
        let from = Vec3::from_array(start);
        let delta = Vec3::from_array(end) - from;
        let ball = Ball::new(radius);
        std::iter::once(&self.ground)
            .chain(&self.cover)
            .filter_map(|solid| solid.cast(from, delta, &ball).map(|hit| hit.time_of_impact))
            .min_by(f32::total_cmp)
    }

    pub(crate) fn on_bridge(&self, position: Vec3) -> bool {
        let deck = &self.anchor.deck;
        let delta = position - Vec3::from_array(deck.center);
        let x = (delta.x.abs() - deck.size[0] * 0.5).max(0.0);
        let z = (delta.z.abs() - deck.size[2] * 0.5).max(0.0);
        x * x + z * z <= HERO_CAPSULE_RADIUS * HERO_CAPSULE_RADIUS
    }

    pub(crate) fn move_capsule(
        &self,
        start: Vec3,
        step: Vec3,
        slide: bool,
        bridge_open: bool,
    ) -> Vec3 {
        let capsule = Capsule::new_y(HERO_CAPSULE_SEGMENT * 0.5, HERO_CAPSULE_RADIUS);
        let closed_gate = (!bridge_open && !self.on_bridge(start)).then_some(&self.anchor.deck);
        let floor = Vec3::from_array(self.ground.center);
        let extents = Vec3::from_array(self.ground.size) * 0.5;
        let floor_limit = |target: Vec3| {
            Vec3::new(
                target.x.clamp(
                    floor.x - extents.x + HERO_CAPSULE_RADIUS,
                    floor.x + extents.x - HERO_CAPSULE_RADIUS,
                ),
                start.y,
                target.z.clamp(
                    floor.z - extents.z + HERO_CAPSULE_RADIUS,
                    floor.z + extents.z - HERO_CAPSULE_RADIUS,
                ),
            )
        };
        let mut position = start;
        let mut delta = floor_limit(start + step) - start;
        for _ in 0..if slide { 3 } else { 1 } {
            let distance = delta.length();
            if distance <= f32::EPSILON {
                break;
            }
            let hit = self
                .cover
                .iter()
                .chain(closed_gate)
                .filter_map(|solid| solid.cast(position, delta, &capsule))
                .min_by(|a, b| a.time_of_impact.total_cmp(&b.time_of_impact));
            let Some(hit) = hit else {
                return position + delta;
            };
            position += delta * (hit.time_of_impact - SKIN / distance).max(0.0);
            let normal = Vec3::new(hit.normal2.x, 0.0, hit.normal2.z).normalize_or_zero();
            let remaining = delta * (1.0 - hit.time_of_impact);
            let tangent = remaining - normal * remaining.dot(normal).min(0.0);
            delta = floor_limit(position + tangent) - position;
        }
        position
    }
}

impl TerrainBox {
    fn cast(&self, from: Vec3, delta: Vec3, shape: &dyn Shape) -> Option<ShapeCastHit> {
        let cuboid = Cuboid::new(Vector::from_array(self.size) * 0.5);
        cast(from, delta, shape, Vec3::from_array(self.center), &cuboid)
    }
}

pub(crate) fn cast_fraction(
    from: Vec3,
    delta: Vec3,
    shape: &dyn Shape,
    target: Vec3,
    target_shape: &dyn Shape,
) -> Option<f32> {
    cast(from, delta, shape, target, target_shape).map(|hit| hit.time_of_impact)
}

fn cast(
    from: Vec3,
    delta: Vec3,
    shape: &dyn Shape,
    target: Vec3,
    target_shape: &dyn Shape,
) -> Option<ShapeCastHit> {
    cast_shapes(
        &Pose::from_translation(Vector::from_array(from.to_array())),
        Vector::from_array(delta.to_array()),
        shape,
        &Pose::from_translation(Vector::from_array(target.to_array())),
        Vector::ZERO,
        target_shape,
        ShapeCastOptions {
            max_time_of_impact: 1.0,
            ..Default::default()
        },
    )
    .expect("Gale Reach uses supported convex shapes")
}
