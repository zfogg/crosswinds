use glam::Vec3;

use crate::{
    AttackOutcome, AttackResolution, CcKind, CcOutcome, CollisionFootprint, CombatBody, Combatant,
    CrowdControllable, Foe, HERO_CAPSULE_RADIUS, HeroInstanceId, HeroState, HorizontalCollider,
    Hurtbox, SEAT_COUNT, SeatMap, SimEvent, Terrain, Tower,
    modes::arena::Barge,
    physics::{cast_fraction, collision::GroundedBody, locomotion::BodyInteraction},
};
use parry3d::shape::Ball;

#[derive(Debug)]
pub struct Shockwave {
    pub id: u32,
    pub origin: Vec3,
    pub radius: f32,
    pub max_radius: f32,
    power: f32,
    damage_scale: f32,
    caster: Combatant,
    hit_heroes: Vec<HeroInstanceId>,
    hit_minions: Vec<u32>,
    hit_neutrals: Vec<u32>,
    hit_barge: Option<u32>,
    hit_banners: Vec<HeroInstanceId>,
}

impl Shockwave {
    pub(crate) fn new(origin: Vec3, power: f32, caster: Combatant) -> Self {
        Self {
            id: 0,
            origin,
            radius: 0.0,
            max_radius: 7.25 * power.sqrt(),
            power,
            damage_scale: 1.0,
            caster,
            hit_heroes: Vec::new(),
            hit_minions: Vec::new(),
            hit_neutrals: Vec::new(),
            hit_barge: None,
            hit_banners: Vec::new(),
        }
    }

    pub(crate) fn set_damage_scale(&mut self, scale: f32) {
        self.damage_scale = scale;
    }

    pub fn owner(&self) -> Combatant {
        self.caster
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn step(
        &mut self,
        dt: f32,
        map: &Terrain,
        bridge_open: bool,
        secondary_bridge_open: bool,
        heroes: &mut SeatMap<&mut HeroState>,
        minions: &mut [crate::Minion],
        neutrals: &mut [&mut crate::NeutralUnit],
        towers: &[Tower],
        walls: &[crate::PushableWall],
        barge: Option<&mut Barge>,
        banners: &mut Vec<crate::DeliveryZone>,
        events: &mut Vec<SimEvent>,
    ) {
        let previous = self.radius;
        self.radius = (self.radius + dt * 15.0).min(self.max_radius);
        let can_reach = |body: Hurtbox| {
            let delta = body.position - self.origin;
            let distance = delta.with_y(0.0).length();
            body.is_foe_of(self.caster.team())
                && delta.y.abs() <= 1.8
                && distance - body.radius <= self.radius
                && distance + body.radius >= previous
                && clear(map, self.origin, body.position)
        };
        let knockback = |position: Vec3| {
            let direction = (position - self.origin).with_y(0.0).normalize_or_zero();
            direction * (1.65 * self.power)
        };
        let fixed = towers.iter().filter_map(Tower::collision_footprint).chain(
            walls
                .iter()
                .filter_map(HorizontalCollider::collision_footprint),
        );
        let hero_slots = heroes.as_mut_slice();
        for index in 0..SEAT_COUNT {
            let (before, tail) = hero_slots.split_at_mut(index);
            let (slot, after) = tail.split_first_mut().expect("active seat");
            let Some(hero) = slot.as_deref_mut() else {
                continue;
            };
            if !hero.is_alive()
                || self.hit_heroes.contains(&hero.instance)
                || !can_reach(hero.hurtbox())
            {
                continue;
            }
            let blockers = before
                .iter()
                .flatten()
                .chain(after.iter().flatten())
                .filter_map(|hero| hero.collision_footprint())
                .chain(
                    minions
                        .iter()
                        .filter_map(crate::Minion::collision_footprint),
                )
                .chain(fixed.clone());
            let inner_ring =
                (hero.position - self.origin).with_y(0.0).length() <= self.max_radius * 0.5;
            hero.position = map.move_with_bodies_and_bridges(
                CollisionFootprint::hero(hero.definition.id, hero.position, hero.facing),
                knockback(hero.position),
                false,
                bridge_open,
                secondary_bridge_open,
                GroundedBody::Hero,
                BodyInteraction::Block,
                blockers,
            );
            hero.receive_ability_hit(
                self.caster,
                90.0 * self.power * self.damage_scale,
                crate::AbilityId::BrannShockwave,
                events,
            );
            if inner_ring
                && matches!(
                    hero.apply_cc_with_events(self.caster, CcKind::Stun, 0.6, events),
                    CcOutcome::Applied { .. }
                )
            {
                events.push(SimEvent::AbilityControl(crate::AbilityId::BrannShockwave));
            }
            self.hit_heroes.push(hero.instance);
            events.push(AttackResolution::event(
                self.caster,
                AttackOutcome::Hit,
                hero.position,
            ));
        }
        for index in 0..minions.len() {
            let (before, tail) = minions.split_at_mut(index);
            let (unit, after) = tail.split_first_mut().expect("active minion");
            if unit.is_alive() && !self.hit_minions.contains(&unit.id) && can_reach(unit.hurtbox())
            {
                let inner_ring =
                    (unit.position - self.origin).with_y(0.0).length() <= self.max_radius * 0.5;
                let blockers = before
                    .iter()
                    .chain(after.iter())
                    .filter_map(crate::Minion::collision_footprint)
                    .chain(
                        heroes
                            .values()
                            .filter_map(|hero| hero.collision_footprint()),
                    )
                    .chain(fixed.clone());
                unit.position = map.move_with_bodies(
                    CollisionFootprint::minion(unit.position),
                    knockback(unit.position),
                    false,
                    false,
                    GroundedBody::Minion,
                    BodyInteraction::Block,
                    blockers,
                );
                unit.receive_ability_hit(
                    self.caster,
                    90.0 * self.power * self.damage_scale,
                    crate::AbilityId::BrannShockwave,
                    events,
                );
                if inner_ring
                    && unit.is_alive()
                    && let CcOutcome::Applied {
                        effective_duration, ..
                    } = unit.apply_cc(CcKind::Stun, 0.6)
                {
                    events.push(SimEvent::CrowdControlApplied {
                        source: self.caster,
                        target: unit.combatant(),
                        kind: CcKind::Stun,
                        duration: effective_duration,
                    });
                }
                self.hit_minions.push(unit.id);
                events.push(AttackResolution::event(
                    self.caster,
                    AttackOutcome::Hit,
                    unit.position,
                ));
            }
        }
        for unit in neutrals.iter_mut() {
            if unit.is_alive() && !self.hit_neutrals.contains(&unit.id) && can_reach(unit.hurtbox())
            {
                let inner_ring =
                    (unit.position - self.origin).with_y(0.0).length() <= self.max_radius * 0.5;
                if !unit.kind.profile().hard_cc_immune {
                    let blockers = heroes
                        .values()
                        .filter_map(|hero| hero.collision_footprint())
                        .chain(fixed.clone());
                    unit.position = map.move_with_bodies(
                        CollisionFootprint::neutral(unit.position, unit.radius()),
                        knockback(unit.position),
                        false,
                        false,
                        GroundedBody::Minion,
                        BodyInteraction::Block,
                        blockers,
                    );
                }
                unit.receive_ability_hit(
                    self.caster,
                    90.0 * self.power * self.damage_scale,
                    crate::AbilityId::BrannShockwave,
                    events,
                );
                if inner_ring
                    && unit.is_alive()
                    && let CcOutcome::Applied {
                        effective_duration, ..
                    } = unit.apply_cc(CcKind::Stun, 0.6)
                {
                    events.push(SimEvent::CrowdControlApplied {
                        source: self.caster,
                        target: unit.combatant(),
                        kind: CcKind::Stun,
                        duration: effective_duration,
                    });
                }
                self.hit_neutrals.push(unit.id);
                events.push(AttackResolution::event(
                    self.caster,
                    AttackOutcome::Hit,
                    unit.position,
                ));
            }
        }
        banners.retain_mut(|banner| {
            let position = banner.banner_center();
            if !self.hit_banners.contains(&banner.owner)
                && can_reach(Hurtbox::from_team(
                    position,
                    crate::DELIVERY_BANNER_RADIUS,
                    banner.team,
                ))
                && banner.damage(self.caster.team(), 90.0 * self.power * self.damage_scale)
            {
                self.hit_banners.push(banner.owner);
                events.push(AttackResolution::event(
                    self.caster,
                    AttackOutcome::Hit,
                    position,
                ));
                if banner.health <= 0.0 {
                    events.push(SimEvent::DeliveryZone(
                        crate::DeliveryZoneTransition::Destroyed,
                    ));
                    return false;
                }
            }
            true
        });
        if let Some(body) = barge
            && body.is_alive()
            && self.hit_barge != Some(body.id)
            && can_reach(body.hurtbox())
        {
            body.receive_ability_hit(
                self.caster,
                90.0 * self.power * self.damage_scale,
                crate::AbilityId::BrannShockwave,
                events,
            );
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
    if (target.position.y - from.y).abs() > 1.2 {
        return false;
    }
    let contact = cast_fraction(
        from,
        delta.with_y(0.0),
        &Ball::new(HERO_CAPSULE_RADIUS),
        target.position.with_y(from.y),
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
        let mut heroes = SeatMap::default();
        heroes.insert(game.enemy.instance, &mut game.enemy);
        wave.step(
            0.3,
            map,
            false,
            false,
            &mut heroes,
            &mut game.waves.units,
            &mut [],
            &[],
            &[],
            None,
            &mut Vec::new(),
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
