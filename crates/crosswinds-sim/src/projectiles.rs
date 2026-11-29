use glam::Vec3;
use parry3d::shape::Ball;

use crate::{HeroState, Team, terrain::cast_fraction};

pub(crate) const BOLT_RADIUS: f32 = 0.12;
pub(crate) const HERO_HIT_RADIUS: f32 = 0.65;

#[derive(Debug)]
pub(crate) struct Bolt {
    pub team: Team,
    pub position: Vec3,
    pub previous: Vec3,
    pub direction: Vec3,
    pub speed: f32,
    pub remaining: f32,
    pub damage: f32,
    pub effect: BoltEffect,
}

#[derive(Default, Debug)]
pub(crate) enum BoltEffect {
    #[default]
    Stop,
    Pierce {
        hit_hero: bool,
        hit_minions: Vec<u32>,
    },
    Snare(f32),
}

impl BoltEffect {
    pub fn can_hit_hero(&self) -> bool {
        !matches!(self, Self::Pierce { hit_hero: true, .. })
    }

    pub fn can_hit_minion(&self, id: u32) -> bool {
        !matches!(self, Self::Pierce { hit_minions, .. } if hit_minions.contains(&id))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ProjectileFrame {
    pub previous: [f32; 3],
    pub position: [f32; 3],
    pub direction: [f32; 3],
    pub team: Team,
}

impl Bolt {
    pub(crate) fn basic(hero: &HeroState, direction: Vec3) -> Self {
        Self {
            team: hero.team,
            position: hero.position,
            previous: hero.position,
            direction,
            speed: 30.0,
            remaining: hero.definition.attack_range,
            damage: hero.definition.attack_damage,
            effect: BoltEffect::Stop,
        }
    }
}

/// Tests the bolt against a moving sphere in relative space. The end of the
/// segment is clipped to the bolt's remaining range before this query.
pub(crate) fn hero_hit_fraction(
    from: Vec3,
    to: Vec3,
    hero_from: Vec3,
    hero_to: Vec3,
) -> Option<f32> {
    unit_hit_fraction(from, to, hero_from, hero_to, HERO_HIT_RADIUS)
}

pub(crate) fn unit_hit_fraction(
    from: Vec3,
    to: Vec3,
    unit_from: Vec3,
    unit_to: Vec3,
    radius: f32,
) -> Option<f32> {
    cast_fraction(
        from - unit_from,
        (to - from) - (unit_to - unit_from),
        &Ball::new(BOLT_RADIUS),
        Vec3::ZERO,
        &Ball::new(radius),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_target_crosses_between_ticks() {
        let start = Vec3::ZERO;
        let end = Vec3::X * 10.0;
        let target = Vec3::X * 5.0;
        assert!(
            hero_hit_fraction(start, end, target - Vec3::Z * 4.0, target + Vec3::Z * 4.0,)
                .is_some()
        );
        assert!(hero_hit_fraction(start, end, target - Vec3::Z * 8.0, target + Vec3::Z,).is_none());
    }
}
