use glam::Vec3;

use crate::{
    AttackOutcome, AttackResolution, CombatBody, Combatant, HERO_CAPSULE_RADIUS, HeroInstanceId,
    HeroState, SimEvent, Terrain, combat_body::Hurtbox, modes::arena::Barge,
    terrain::cast_fraction,
};
use parry3d::shape::Ball;

#[derive(Debug)]
pub struct Shockwave {
    pub id: u32,
    pub origin: Vec3,
    pub radius: f32,
    pub max_radius: f32,
    power: f32,
    caster: Combatant,
    hit_heroes: Vec<HeroInstanceId>,
    hit_minions: Vec<u32>,
    hit_barge: Option<u32>,
}

impl Shockwave {
    pub(crate) fn new(origin: Vec3, power: f32, caster: Combatant) -> Self {
        Self {
            id: 0,
            origin,
            radius: 0.0,
            max_radius: 7.25 * power.sqrt(),
            power,
            caster,
            hit_heroes: Vec::new(),
            hit_minions: Vec::new(),
            hit_barge: None,
        }
    }

    pub fn owner(&self) -> Combatant {
        self.caster
    }

    pub(crate) fn step(
        &mut self,
        dt: f32,
        map: &Terrain,
        bridge_open: bool,
        heroes: &mut [&mut HeroState],
        minions: &mut [crate::Minion],
        barge: Option<&mut Barge>,
        events: &mut Vec<SimEvent>,
    ) {
        let previous = self.radius;
        self.radius = (self.radius + dt * 15.0).min(self.max_radius);
        let can_reach = |body: Hurtbox| {
            let delta = body.position - self.origin;
            let distance = delta.with_y(0.0).length();
            body.team != self.caster.team()
                && delta.y.abs() <= 1.8
                && distance - body.radius <= self.radius
                && distance + body.radius >= previous
                && clear(map, self.origin, body.position)
        };
        let knockback = |position: Vec3| {
            let direction = (position - self.origin).with_y(0.0).normalize_or_zero();
            direction * (1.65 * self.power)
        };
        for hero in heroes {
            if !hero.is_alive()
                || self.hit_heroes.contains(&hero.instance)
                || !can_reach(hero.hurtbox())
            {
                continue;
            }
            hero.position =
                map.move_capsule(hero.position, knockback(hero.position), false, bridge_open);
            hero.receive_hit(self.caster, 90.0 * self.power, events);
            self.hit_heroes.push(hero.instance);
            events.push(AttackResolution::event(
                self.caster,
                AttackOutcome::Hit,
                hero.position,
            ));
        }
        for unit in minions {
            if unit.is_alive() && !self.hit_minions.contains(&unit.id) && can_reach(unit.hurtbox())
            {
                unit.position = map.move_minion(unit.position, knockback(unit.position), false);
                unit.receive_hit(self.caster, 90.0 * self.power, events);
                self.hit_minions.push(unit.id);
                events.push(AttackResolution::event(
                    self.caster,
                    AttackOutcome::Hit,
                    unit.position,
                ));
            }
        }
        if let Some(body) = barge
            && body.is_alive()
            && self.hit_barge != Some(body.id)
            && can_reach(body.hurtbox())
        {
            body.receive_hit(self.caster, 90.0 * self.power, events);
            self.hit_barge = Some(body.id);
            events.push(AttackResolution::event(
                self.caster,
                AttackOutcome::Hit,
                body.position,
            ));
        }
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

#[cfg(test)]
mod tests {
    use crate::{HeroId, MINION_RADIUS, MatchState, Team, test_arena};

    use super::*;

    #[test]
    fn shockwave_knockback_sweeps_the_minions_own_body() {
        let map = test_arena();
        let mut game = MatchState::on_map(HeroId::Brann, map);
        game.tick(2.0);
        let mut minions = game
            .waves
            .units
            .iter_mut()
            .filter(|unit| unit.team == Team::Gale);
        minions.next().unwrap().position = Vec3::new(-5.4, MINION_RADIUS, -2.6);
        minions.next().unwrap().position = Vec3::new(-5.4, MINION_RADIUS, 0.0);
        let mut wave = Shockwave::new(Vec3::new(-8.0, 1.0, -2.6), 1.0, game.hero.combatant());
        wave.step(
            0.3,
            map,
            false,
            &mut [&mut game.enemy],
            &mut game.waves.units,
            None,
            &mut game.events,
        );
        let mut minions = game
            .waves
            .units
            .iter()
            .filter(|unit| unit.team == Team::Gale);
        let blocked = minions.next().unwrap();
        let clear = minions.next().unwrap();
        assert!((-5.4..=-4.95).contains(&blocked.position.x));
        assert!(clear.position.x > -4.5);
        assert_eq!(clear.position.y, MINION_RADIUS);
    }
}
