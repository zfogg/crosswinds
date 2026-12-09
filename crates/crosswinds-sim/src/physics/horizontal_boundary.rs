use glam::Vec2;

/// A boundary on the horizontal plane, oriented from friendly territory toward foe territory.
pub trait HorizontalFoeBoundary {
    /// Signed distance from the boundary, positive on the foe side.
    fn distance_into_foe_side(&self, position: Vec2) -> f32;

    fn is_on_foe_side(&self, position: Vec2) -> bool {
        self.distance_into_foe_side(position) > 0.0
    }
}

/// The friendly view of an oriented horizontal boundary.
pub trait HorizontalFriendlyBoundary {
    /// Signed distance from the boundary, positive on the friendly side.
    fn distance_into_friendly_side(&self, position: Vec2) -> f32;

    fn is_on_friendly_side(&self, position: Vec2) -> bool {
        self.distance_into_friendly_side(position) > 0.0
    }
}

impl<T: HorizontalFoeBoundary + ?Sized> HorizontalFriendlyBoundary for T {
    fn distance_into_friendly_side(&self, position: Vec2) -> f32 {
        -self.distance_into_foe_side(position)
    }
}

/// A line through a point in the horizontal plane. Its normal points toward the foe.
#[derive(Clone, Copy, Debug)]
pub struct HorizontalLine {
    point: Vec2,
    toward_foe: Vec2,
}

impl HorizontalLine {
    pub fn new(point: Vec2, toward_foe: Vec2) -> Option<Self> {
        Some(Self {
            point,
            toward_foe: toward_foe.try_normalize()?,
        })
    }
}

impl HorizontalFoeBoundary for HorizontalLine {
    fn distance_into_foe_side(&self, position: Vec2) -> f32 {
        (position - self.point).dot(self.toward_foe)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friendly_and_foe_boundaries_have_opposite_sides() {
        let line = HorizontalLine::new(Vec2::new(3.0, 4.0), Vec2::Y * 2.0).unwrap();
        for (point, foe_distance) in [
            (Vec2::new(99.0, 6.0), 2.0),
            (Vec2::new(-99.0, 2.0), -2.0),
            (Vec2::new(99.0, 4.0), 0.0),
        ] {
            assert_eq!(line.distance_into_foe_side(point), foe_distance);
            assert_eq!(line.distance_into_friendly_side(point), -foe_distance);
            assert_eq!(line.is_on_foe_side(point), foe_distance > 0.0);
            assert_eq!(line.is_on_friendly_side(point), foe_distance < 0.0);
        }
        assert!(HorizontalLine::new(Vec2::ZERO, Vec2::ZERO).is_none());
    }
}
