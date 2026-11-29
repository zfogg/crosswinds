use glam::Vec3;
use parry3d::shape::Ball;

use crate::{
    AttackOutcome, AttackResolution, CombatBody, Combatant, HeroState, SimEvent, Team,
    terrain::cast_fraction,
};

pub const BOLT_RADIUS: f32 = 0.096;

#[derive(Debug)]
pub(crate) struct Bolt {
    pub team: Team,
    pub source: Combatant,
    pub position: Vec3,
    pub previous: Vec3,
    pub direction: Vec3,
    pub speed: f32,
    pub gravity: f32,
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectileImpact {
    pub from: Vec3,
    pub center: Vec3,
    pub direction: Vec3,
    pub team: Team,
    pub tick_fraction: f32,
    pub stopped: bool,
    pub outcome: AttackOutcome,
}

impl Bolt {
    pub(crate) fn resolve(
        &self,
        events: &mut Vec<SimEvent>,
        end: Vec3,
        contact: f32,
        step_fraction: f32,
        outcome: AttackOutcome,
        stopped: bool,
    ) {
        let center = self.position.lerp(end, contact);
        events.push(SimEvent::ProjectileImpact(ProjectileImpact {
            from: self.position,
            center,
            direction: self.direction,
            team: self.team,
            tick_fraction: contact * step_fraction,
            stopped,
            outcome,
        }));
        events.push(AttackResolution::event(self.source, outcome, center));
    }

    pub(crate) fn basic(hero: &HeroState, direction: Vec3) -> Self {
        Self {
            team: hero.team,
            source: hero.combatant(),
            position: hero.position,
            previous: hero.position,
            direction,
            speed: 30.0,
            gravity: 0.0,
            remaining: hero.definition.attack_range,
            damage: hero.definition.attack_damage,
            effect: BoltEffect::Stop,
        }
    }

    pub(crate) fn arcing_orb(hero: &HeroState, target: Vec3, power: f32) -> Self {
        let offset = target - hero.position;
        let duration = (offset.length() / 13.0).clamp(0.42, 1.25);
        let gravity = 19.0;
        let velocity = offset / duration + Vec3::Y * (gravity * duration * 0.5);
        let mut bolt = Self::basic(hero, velocity.normalize_or_zero());
        bolt.speed = velocity.length();
        bolt.gravity = gravity;
        bolt.remaining = 30.0;
        bolt.damage *= 1.85 * power;
        bolt
    }
}

/// Tests the bolt against a moving sphere in relative space. The end of the
/// segment is clipped to the bolt's remaining range before this query.
#[cfg(test)]
fn hero_hit_fraction(from: Vec3, to: Vec3, hero_from: Vec3, hero_to: Vec3) -> Option<f32> {
    unit_hit_fraction(from, to, hero_from, hero_to, crate::HERO_CAPSULE_RADIUS)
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
