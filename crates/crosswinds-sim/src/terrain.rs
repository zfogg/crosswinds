use std::sync::{LazyLock, OnceLock};

use crate::{AnchorSite, Deck, MINION_RADIUS, Team, TowerLine, decks::DeckSpec};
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
const MAX_STEP_UP: f32 = 0.30;
const MAX_STEP_DOWN: f32 = 0.42;
const SUPPORT_SAMPLE: f32 = 0.24;

#[derive(Debug, Deserialize)]
pub struct TerrainBox {
    pub center: [f32; 3],
    pub size: [f32; 3],
}

#[derive(Debug, Deserialize)]
pub struct Terrain {
    pub bounds: [f32; 2],
    surfaces: Vec<DeckSpec>,
    #[serde(skip)]
    decks: OnceLock<Vec<Deck>>,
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
        self.decks()
            .iter()
            .filter_map(|deck| deck.height_at(point))
            .filter(|height| *height <= point.y + 0.16)
            .max_by(f32::total_cmp)
            .map(|height| point.with_y(height))
    }

    pub fn decks(&self) -> &[Deck] {
        self.decks
            .get_or_init(|| self.surfaces.iter().map(Deck::from_spec).collect())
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
        self.decks()
            .iter()
            .filter_map(|deck| deck.sweep_sphere(from, delta, radius))
            .chain(
                self.cover.iter().filter_map(|solid| {
                    solid.cast(from, delta, &ball).map(|hit| hit.time_of_impact)
                }),
            )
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
        self.move_grounded(
            start,
            step,
            slide,
            bridge_open,
            &capsule,
            HERO_CAPSULE_RADIUS,
            1.0,
        )
    }

    pub(crate) fn move_minion(&self, start: Vec3, step: Vec3, bridge_open: bool) -> Vec3 {
        let ball = Ball::new(MINION_RADIUS);
        self.move_grounded(
            start,
            step,
            true,
            bridge_open,
            &ball,
            MINION_RADIUS,
            MINION_RADIUS,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn move_grounded(
        &self,
        start: Vec3,
        step: Vec3,
        slide: bool,
        bridge_open: bool,
        shape: &dyn Shape,
        radius: f32,
        ground_offset: f32,
    ) -> Vec3 {
        let closed_gate = (!bridge_open && !self.on_bridge(start)).then_some(&self.anchor.deck);
        let limit = Vec3::new(
            self.bounds[0] * 0.5 - radius,
            0.0,
            self.bounds[1] * 0.5 - radius,
        );
        let clip = |point: Vec3| point.with_y(0.0).clamp(-limit, limit);
        let mut position = start;
        let mut target = clip(start + step);
        for _ in 0..if slide { 3 } else { 1 } {
            let supported = self.supported_path(position, target, radius, ground_offset);
            let delta = supported - position;
            let distance = delta.length();
            if distance <= f32::EPSILON {
                break;
            }
            let hit = self
                .cover
                .iter()
                .chain(closed_gate)
                .filter_map(|solid| solid.cast(position, delta, shape))
                .min_by(|a, b| a.time_of_impact.total_cmp(&b.time_of_impact));
            let Some(hit) = hit else {
                return supported;
            };
            position += delta * (hit.time_of_impact - SKIN / distance).max(0.0);
            let normal = Vec3::new(hit.normal2.x, 0.0, hit.normal2.z).normalize_or_zero();
            let remaining = delta * (1.0 - hit.time_of_impact);
            let tangent = remaining - normal * remaining.dot(normal).min(0.0);
            target = clip(position + tangent);
        }
        position
    }

    fn supported_path(&self, start: Vec3, end: Vec3, radius: f32, offset: f32) -> Vec3 {
        let travel = end - start.with_y(0.0);
        if travel.length_squared() <= f32::EPSILON {
            return start;
        }
        let samples = (travel.length() / SUPPORT_SAMPLE).ceil() as u32;
        let mut last = start;
        for sample in 1..=samples {
            let point = start + travel * (sample as f32 / samples as f32);
            let Some(height) = self.support_at(point, last.y - offset, radius) else {
                // Walk to the edge of the deck, even when a long dash reaches it first.
                let mut gap = point;
                for _ in 0..8 {
                    let mid = last.lerp(gap, 0.5);
                    if let Some(height) = self.support_at(mid, last.y - offset, radius) {
                        last = mid.with_y(height + offset);
                    } else {
                        gap = mid;
                    }
                }
                break;
            };
            last = point.with_y(height + offset);
        }
        last
    }

    fn support_at(&self, point: Vec3, feet: f32, radius: f32) -> Option<f32> {
        let floor = self
            .decks()
            .iter()
            .filter_map(|deck| deck.height_at(point))
            .filter(|height| (feet - MAX_STEP_DOWN..=feet + MAX_STEP_UP).contains(height))
            .max_by(f32::total_cmp)?;
        let supported = [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z]
            .into_iter()
            .all(|side| {
                self.decks()
                    .iter()
                    .filter_map(|deck| deck.height_at(point + side * radius))
                    .any(|height| (height - floor).abs() <= MAX_STEP_DOWN + 0.08)
            });
        supported.then_some(floor)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_follows_a_ramp_and_stays_on_the_correct_deck_at_a_crossing() {
        let mut map: Terrain =
            ron::from_str(include_str!("../../../assets/maps/gale_reach.ron")).unwrap();
        map.bounds = [30.0, 30.0];
        map.cover.clear();
        let deck = |start, end| DeckSpec {
            start,
            end,
            width: 4.0,
            thickness: 0.65,
        };
        map.surfaces = vec![
            deck([-8.0, 0.0, 0.0], [-4.0, 0.0, 0.0]),
            deck([-4.0, 0.0, 0.0], [4.0, 2.5, 0.0]),
            deck([4.0, 2.5, 0.0], [8.0, 2.5, 0.0]),
            deck([0.0, -2.0, -6.0], [0.0, -2.0, 6.0]),
        ];
        let start = Vec3::new(-6.0, 1.0, 0.0);
        let high = map.move_capsule(start, Vec3::X * 12.0, false, true);
        assert!(high.distance(Vec3::new(6.0, 3.5, 0.0)) < 0.01);
        let edge = map.move_capsule(high, Vec3::X * 6.0, false, true);
        assert!((edge.x - (8.0 - HERO_CAPSULE_RADIUS)).abs() < 0.003);
        assert_eq!(edge.y, 3.5);
        let lower = map.move_capsule(Vec3::new(0.0, -1.0, -4.0), Vec3::Z * 8.0, false, true);
        assert_eq!(lower, Vec3::new(0.0, -1.0, 4.0));
        let hit = map
            .sphere_cast([0.0, 8.0, 0.0], [0.0, -3.0, 0.0], 0.1)
            .unwrap();
        assert!((0.59..0.62).contains(&hit));
    }
}
