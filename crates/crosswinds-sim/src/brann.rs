use glam::Vec3;

use crate::{
    CombatBody, HERO_CAPSULE_RADIUS, Terrain, combat_body::Hurtbox, terrain::cast_fraction,
};
use parry3d::shape::Ball;

#[derive(Debug)]
pub struct Shockwave {
    pub origin: Vec3,
    pub radius: f32,
    pub max_radius: f32,
    power: f32,
    hit_hero: bool,
    hit_minions: Vec<u32>,
}

impl Shockwave {
    pub(crate) fn new(origin: Vec3, power: f32) -> Self {
        Self {
            origin,
            radius: 0.0,
            max_radius: 7.25 * power.sqrt(),
            power,
            hit_hero: false,
            hit_minions: Vec::new(),
        }
    }

    pub(crate) fn step(
        &mut self,
        dt: f32,
        map: &Terrain,
        bridge_open: bool,
        caster: crate::Team,
        enemy: &mut crate::HeroState,
        minions: &mut [crate::Minion],
    ) -> usize {
        let previous = self.radius;
        self.radius = (self.radius + dt * 15.0).min(self.max_radius);
        let can_reach = |body: Hurtbox| {
            let delta = body.position - self.origin;
            let distance = delta.with_y(0.0).length();
            body.team != caster
                && delta.y.abs() <= 1.8
                && distance - body.radius <= self.radius
                && distance + body.radius >= previous
                && clear(map, self.origin, body.position)
        };
        let push = |position: Vec3| {
            let direction = (position - self.origin).with_y(0.0).normalize_or_zero();
            map.move_capsule(position, direction * 1.65 * self.power, false, bridge_open)
        };
        let mut hits = 0;
        if !self.hit_hero && enemy.is_alive() && can_reach(enemy.hurtbox()) {
            enemy.take_damage(90.0 * self.power);
            enemy.position = push(enemy.position);
            self.hit_hero = true;
            hits += 1;
        }
        for unit in minions {
            if unit.is_alive() && !self.hit_minions.contains(&unit.id) && can_reach(unit.hurtbox())
            {
                unit.take_damage(90.0 * self.power);
                unit.position = push(unit.position);
                self.hit_minions.push(unit.id);
                hits += 1;
            }
        }
        hits
    }
}

pub(crate) fn clear(map: &Terrain, from: Vec3, to: Vec3) -> bool {
    map.sphere_cast(from.to_array(), to.to_array(), 0.04)
        .is_none()
}

pub(crate) fn charge_hits(map: &Terrain, from: Vec3, to: Vec3, target: Hurtbox) -> bool {
    let delta = to - from;
    if delta.length_squared() < 0.001 {
        return false;
    }
    let contact = cast_fraction(
        from,
        delta,
        &Ball::new(HERO_CAPSULE_RADIUS),
        target.position,
        &Ball::new(target.radius),
    );
    contact.is_some_and(|phase| clear(map, from + delta * phase, target.position))
}

pub(crate) fn sweep_hits(map: &Terrain, from: Vec3, aim: Vec3, target: Hurtbox) -> bool {
    let offset = target.position - from;
    let ground = offset.with_y(0.0);
    offset.y.abs() <= 1.5
        && ground.length() <= 3.4 + target.radius
        && aim.dot(ground.normalize_or_zero()) >= std::f32::consts::FRAC_1_SQRT_2
        && clear(map, from, target.position)
}
