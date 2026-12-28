//! Static cover boxes, rock outcrops, rising arena cover, and wall clearance helpers.

use std::sync::{OnceLock, RwLock};

use glam::{Vec2, Vec3, Vec3Swizzles};
use parry3d::{
    math::Vector,
    shape::{Cuboid, Shape},
};
use serde::{Deserialize, Serialize};

use crate::{
    modes::arena::cover::{COVER_COUNT, CoverClock},
    physics::{cast, collision::SweepHit},
};

use super::Terrain;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct TerrainBox {
    pub center: [f32; 3],
    pub size: [f32; 3],
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct RockOutcrops {
    pub profile: Vec<[f32; 3]>,
    pub placements: Vec<TerrainBox>,
}

#[derive(Debug)]
pub(crate) struct MovingCover {
    center_clearance: f32,
    clock: RwLock<CoverClock>,
}

impl Terrain {
    pub(crate) fn wall_floor_with_bridges(
        &self,
        footprint: crate::CollisionFootprint,
        shortcut: bool,
        secondary_shortcut: bool,
    ) -> Option<f32> {
        let position = footprint.position;
        if !position.is_finite()
            || (position.xz().abs() + Vec2::splat(footprint.radius))
                .cmpgt(Vec2::from_array(self.bounds) * 0.5)
                .any()
        {
            return None;
        }
        let primary = (shortcut && self.anchor.is_some()).then(|| self.shortcut());
        let secondary = secondary_shortcut
            .then(|| self.secondary_shortcut())
            .flatten();
        self.support_at(
            position,
            position.y + footprint.bottom,
            footprint.radius,
            primary,
            secondary,
            false,
        )
    }

    pub(crate) fn wall_overlaps_cover(&self, footprint: crate::CollisionFootprint) -> bool {
        self.queries().wall_overlaps_cover(footprint)
    }

    pub fn cover(&self) -> &[TerrainBox] {
        &self.cover
    }

    pub(crate) fn with_moving_cover(&self, seed: u64) -> Self {
        Self {
            bounds: self.bounds,
            minions_per_wave: self.minions_per_wave,
            minion_health: self.minion_health,
            surfaces: self.surfaces.clone(),
            decks: OnceLock::new(),
            deck_cells: OnceLock::new(),
            shortcut: OnceLock::new(),
            secondary_shortcut: OnceLock::new(),
            queries: OnceLock::new(),
            cover: self.cover.clone(),
            pushables: self.pushables.clone(),
            push_event: self.push_event,
            moving_cover: Some(MovingCover {
                center_clearance: self
                    .cover
                    .iter()
                    .map(|slot| (slot.center[2].abs() - slot.size[2] * 0.5).max(0.0))
                    .min_by(f32::total_cmp)
                    .unwrap_or(0.0),
                clock: RwLock::new(CoverClock::new(seed, &self.cover)),
            }),
            outcrops: self.outcrops.clone(),
            lanes: self.lanes.clone(),
            connections: self.connections.clone(),
            drop_edges: self.drop_edges.clone(),
            camps: self.camps.clone(),
            wind_lifts: self.wind_lifts.clone(),
            bushes: self.bushes.clone(),
            cores: self.cores.clone(),
            towers: self.towers.clone(),
            anchor: self.anchor.clone(),
            arena: self.arena.clone(),
        }
    }

    pub(crate) fn cover_seed(&self) -> Option<u64> {
        Some(
            self.moving_cover
                .as_ref()?
                .clock
                .read()
                .expect("Arena cover lock")
                .seed,
        )
    }

    pub(crate) fn update_cover(&self, now: f32, seed: Option<u64>) {
        if let Some(clock) = &self.moving_cover {
            let mut clock = clock.clock.write().expect("Arena cover lock");
            if let Some(seed) = seed.filter(|&seed| seed != clock.seed) {
                *clock = CoverClock::new(seed, &self.cover);
            }
            clock.advance(now, &self.cover);
        }
    }

    pub fn cover_heights(&self) -> Option<[f32; COVER_COUNT]> {
        Some(
            self.moving_cover
                .as_ref()?
                .clock
                .read()
                .expect("Arena cover lock")
                .tops,
        )
    }

    pub fn cover_heights_at(&self, seconds: f32) -> Option<[f32; COVER_COUNT]> {
        Some(
            self.moving_cover
                .as_ref()?
                .clock
                .read()
                .expect("Arena cover lock")
                .heights_at(&self.cover, seconds),
        )
    }

    pub(crate) fn has_moving_cover(&self) -> bool {
        self.moving_cover.is_some()
    }

    pub(super) fn sweep_cover(
        &self,
        from: Vec3,
        delta: Vec3,
        bounds: Vec3,
        shape: &dyn Shape,
    ) -> Option<SweepHit> {
        self.sweep_cover_indexed(from, delta, bounds, shape)
            .map(|(_, hit)| hit)
    }

    pub(super) fn sweep_cover_indexed(
        &self,
        from: Vec3,
        delta: Vec3,
        bounds: Vec3,
        shape: &dyn Shape,
    ) -> Option<(usize, SweepHit)> {
        let moving = self.moving_cover.as_ref()?;
        let end = from + delta;
        if from.z.abs().max(end.z.abs()) + bounds.z < moving.center_clearance {
            return None;
        }
        let tops = moving.clock.read().expect("Arena cover lock").tops;
        let min = from.min(end) - bounds;
        let max = from.max(end) + bounds;
        self.cover
            .iter()
            .zip(tops)
            .enumerate()
            .filter_map(|(index, (slot, top))| {
                if top <= 0.003 {
                    return None;
                }
                let center = Vec3::from_array(slot.center).with_y(top * 0.5);
                let half = Vec3::from_array(slot.size).with_y(top) * 0.5;
                if (center + half).cmplt(min).any() || (center - half).cmpgt(max).any() {
                    return None;
                }
                let box_shape = Cuboid::new(Vector::from_array(half.to_array()));
                let hit = cast(from, delta, shape, center, &box_shape)?;
                Some((
                    index,
                    SweepHit {
                        fraction: hit.time_of_impact,
                        normal: Vec3::from_array(hit.normal2.to_array()),
                    },
                ))
            })
            .min_by(|a, b| a.1.fraction.total_cmp(&b.1.fraction))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rock_spires_stop_shots_at_the_convex_mesh() {
        let map = Terrain::gale_reach();
        for side in [-1.0, 1.0] {
            let center = Vec3::new(side * 10.0, 2.0, side * -115.0);
            let cast_down = |point: Vec3| {
                map.sphere_cast(
                    (point + Vec3::Y * 9.0).to_array(),
                    point.to_array(),
                    crate::PROJECTILE_RADIUS,
                )
            };
            assert!(cast_down(center).is_some());
            let empty_corner = center + Vec3::new(-side * 8.55, 0.0, -side * 7.2);
            assert!(cast_down(empty_corner).is_none());
        }
    }

    #[test]
    fn stormway_ruins_screen_the_alcoves_and_leave_the_main_shooting_lane_open() {
        let map = Terrain::gale_reach();
        let bolt = |start: Vec3, end: Vec3| {
            map.sphere_cast(start.to_array(), end.to_array(), crate::PROJECTILE_RADIUS)
        };
        assert!(bolt(Vec3::new(-31.5, 0.5, -23.52), Vec3::new(31.5, 0.5, 23.52)).is_none());
        for mirror in [-1.0_f32, 1.0] {
            let point = |x, y, z| Vec3::new(x * (1.5 * mirror), y, z * (1.6 * mirror));
            let high_road = point(9.0, 8.0, 13.68);
            let alcove = point(-11.518, 1.0, 20.204);
            assert!(bolt(high_road, alcove).is_some());

            let corner = point(-8.0, 1.0, 3.0);
            let exposed = point(-8.0, 1.0, -5.0);
            assert!(bolt(exposed, corner).is_some());
            let route = [
                corner,
                point(-5.5, 1.0, 3.0),
                point(-5.5, 1.0, -5.0),
                exposed,
            ];
            for edge in route.windows(2) {
                let reached = map.move_capsule(edge[0], edge[1] - edge[0], false, false);
                assert!(reached.distance(edge[1]) < 0.05, "blocked at {reached}");
            }
        }
    }

    #[test]
    fn high_road_side_ramps_offer_cover_until_the_outer_tower_corner() {
        let map = Terrain::gale_reach();
        for mirror in [-1.0_f32, 1.0] {
            let point = |x, y, z| Vec3::new(x * (1.5 * mirror), y, z * (1.6 * mirror));
            let exposed_lane = point(-58.0, 6.2, -121.7);
            let lower_ramp = point(-79.0, 5.0, -119.0);
            let staging = point(-83.0, 5.0, -131.0);
            let exit = point(-75.8, 5.0, -139.0);
            let tower = point(-72.948, 4.9, -139.503);
            for (from, to) in [(exposed_lane, lower_ramp), (tower, staging)] {
                assert!(
                    map.sphere_cast(from.to_array(), to.to_array(), crate::PROJECTILE_RADIUS)
                        .is_some(),
                    "exposed shot from {from} to {to}"
                );
            }
            assert!(exit.distance(tower) < 4.6);
            assert!(
                map.sphere_cast(exit.to_array(), tower.to_array(), crate::PROJECTILE_RADIUS)
                    .is_none()
            );
        }
    }

    #[test]
    fn mooring_yards_have_hard_cover_and_room_to_circle_the_warehouse() {
        let map = Terrain::gale_reach();
        for mirror in [-1.0, 1.0] {
            let point = |x, z| Vec3::new(x * (1.5 * mirror), -2.0, z * (1.6 * mirror));
            let outside = point(-91.5, 61.2);
            let through = point(-77.5, 61.2);
            assert!(
                map.sphere_cast(outside.to_array(), through.to_array(), 0.096)
                    .is_some()
            );
            let stopped = map.move_capsule(outside, through - outside, false, false);
            assert!(stopped.distance(through) > 10.0);

            let route = [
                point(-91.5, 54.5),
                point(-91.5, 66.9),
                point(-77.5, 66.9),
                point(-77.5, 54.5),
            ];
            for edge in route.windows(2) {
                let reached = map.move_capsule(edge[0], edge[1] - edge[0], false, false);
                assert!(reached.distance(edge[1]) < 0.05, "blocked at {reached}");
            }
            let quay = route[1];
            let edge = map.move_capsule(quay, Vec3::Z * mirror * 9.0, false, false);
            assert!((108.0..110.0).contains(&edge.z.abs()));
        }
    }
}
