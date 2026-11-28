use std::sync::LazyLock;

use glam::Vec3;
use parry3d::{
    math::{Pose, Vector},
    query::{ShapeCastOptions, cast_shapes},
    shape::{Ball, Cuboid, Shape},
};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct TerrainBox {
    pub center: [f32; 3],
    pub size: [f32; 3],
}

#[derive(Debug, Deserialize)]
pub struct Terrain {
    pub ground: TerrainBox,
    pub cover: Vec<TerrainBox>,
}

impl Terrain {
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
            .filter_map(|solid| {
                let cuboid = Cuboid::new(Vector::from_array(solid.size) * 0.5);
                cast_fraction(from, delta, &ball, Vec3::from_array(solid.center), &cuboid)
            })
            .min_by(f32::total_cmp)
    }
}

pub(crate) fn cast_fraction(
    from: Vec3,
    delta: Vec3,
    shape: &dyn Shape,
    target: Vec3,
    target_shape: &dyn Shape,
) -> Option<f32> {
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
    .map(|hit| hit.time_of_impact)
}
