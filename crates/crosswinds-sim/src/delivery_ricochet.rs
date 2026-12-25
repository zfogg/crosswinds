//! Target selection for a priority parcel leaving the far side of a screen.

use crate::{PROJECTILE_RADIUS, TerrainBox};
use glam::Vec3;

const SEARCH_RADIUS: f32 = 8.0;

/// Start just beyond the contacted face, keeping the impact's lateral position.
pub(crate) fn screen_exit(hit: Vec3, normal: Vec3, bounds: &TerrainBox) -> Option<(Vec3, Vec3)> {
    if !hit.is_finite() || !normal.is_finite() {
        return None;
    }
    let normal = normal.with_y(0.0).try_normalize()?;
    let (through, thickness) = if normal.x.abs() > normal.z.abs() {
        (Vec3::new(-normal.x.signum(), 0.0, 0.0), bounds.size[0])
    } else {
        (Vec3::new(0.0, 0.0, -normal.z.signum()), bounds.size[2])
    };
    if !thickness.is_finite() || thickness <= 0.0 {
        return None;
    }
    Some((
        hit + through * (thickness + PROJECTILE_RADIUS * 2.0 + 0.02),
        through,
    ))
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Candidate {
    pub key: u32,
    pub hero: bool,
    pub position: Vec3,
}

/// Select a visible target on the far side without bypassing intervening cover.
/// Heroes are preferred, then aim alignment, distance, and stable ID break ties.
pub(crate) fn target(
    exit: Vec3,
    screen_center: Vec3,
    through_screen: Vec3,
    aim: Vec3,
    candidates: impl IntoIterator<Item = Candidate>,
    mut visible: impl FnMut(&Candidate) -> bool,
    mut clear: impl FnMut(Vec3, Vec3) -> bool,
) -> Option<Candidate> {
    let through = through_screen.with_y(0.0).try_normalize()?;
    let aim = aim.with_y(0.0).try_normalize()?;
    if !exit.is_finite() || !screen_center.is_finite() {
        return None;
    }
    candidates
        .into_iter()
        .filter_map(|candidate| {
            if !candidate.position.is_finite()
                || (candidate.position.y - exit.y).abs() > 2.5
                || (candidate.position - screen_center).dot(through) <= 0.1
            {
                return None;
            }
            let offset = (candidate.position - exit).with_y(0.0);
            let distance = offset.length();
            if !(0.05..=SEARCH_RADIUS).contains(&distance)
                || !visible(&candidate)
                || !clear(exit, candidate.position)
            {
                return None;
            }
            Some((candidate, aim.dot(offset / distance), distance))
        })
        .min_by(|(a, a_aim, a_distance), (b, b_aim, b_distance)| {
            b.hero
                .cmp(&a.hero)
                .then_with(|| b_aim.total_cmp(a_aim))
                .then_with(|| a_distance.total_cmp(b_distance))
                .then_with(|| a.key.cmp(&b.key))
        })
        .map(|(candidate, _, _)| candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_a_visible_hero_on_the_far_side_aligned_with_aim() {
        let candidates = [
            Candidate {
                key: 1,
                hero: false,
                position: Vec3::new(0.0, 1.0, 3.0),
            },
            Candidate {
                key: 2,
                hero: true,
                position: Vec3::new(2.0, 1.0, 4.0),
            },
            Candidate {
                key: 3,
                hero: true,
                position: Vec3::new(0.0, 1.0, 5.0),
            },
            Candidate {
                key: 4,
                hero: true,
                position: Vec3::new(0.0, 1.0, -2.0),
            },
        ];
        let chosen = target(
            Vec3::new(0.0, 1.0, 1.0),
            Vec3::ZERO,
            Vec3::Z,
            Vec3::Z,
            candidates,
            |_| true,
            |_, _| true,
        )
        .unwrap();
        assert_eq!(chosen.key, 3);
    }

    #[test]
    fn does_not_target_hidden_occluded_or_distant_bodies() {
        let candidates = [
            Candidate {
                key: 1,
                hero: true,
                position: Vec3::new(0.0, 1.0, 3.0),
            },
            Candidate {
                key: 2,
                hero: true,
                position: Vec3::new(1.0, 1.0, 4.0),
            },
            Candidate {
                key: 3,
                hero: true,
                position: Vec3::new(0.0, 1.0, 20.0),
            },
        ];
        assert!(
            target(
                Vec3::new(0.0, 1.0, 1.0),
                Vec3::ZERO,
                Vec3::Z,
                Vec3::Z,
                candidates,
                |c| c.key != 1,
                |_, to| to.x == 0.0
            )
            .is_none()
        );
    }
}
