use glam::Vec3;

pub(crate) const BOLT_RADIUS: f32 = 0.12;
pub(crate) const HERO_HIT_RADIUS: f32 = 0.65;

#[derive(Debug)]
pub(crate) struct Bolt {
    pub position: Vec3,
    pub direction: Vec3,
    pub speed: f32,
    pub remaining: f32,
    pub damage: f32,
}

/// Tests the bolt against a moving sphere in relative space. The end of the
/// segment is clipped to the bolt's remaining range before this query.
pub(crate) fn hits_hero(from: Vec3, to: Vec3, hero_from: Vec3, hero_to: Vec3) -> bool {
    let start = from - hero_from;
    let travel = (to - hero_to) - start;
    let length_squared = travel.length_squared();
    let fraction = if length_squared > 0.0 {
        (-start.dot(travel) / length_squared).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (start + fraction * travel).length_squared() <= (BOLT_RADIUS + HERO_HIT_RADIUS).powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_target_crosses_between_ticks() {
        let start = Vec3::ZERO;
        let end = Vec3::X * 10.0;
        let target = Vec3::X * 5.0;
        assert!(hits_hero(
            start,
            end,
            target - Vec3::Z * 4.0,
            target + Vec3::Z * 4.0,
        ));
        assert!(!hits_hero(
            start,
            end,
            target - Vec3::Z * 8.0,
            target + Vec3::Z,
        ));
    }
}
