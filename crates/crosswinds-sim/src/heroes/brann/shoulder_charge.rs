//! Brann's primary skill: Shoulder Charge.

use glam::Vec3;
use parry3d::shape::Ball;

use super::clear;
use crate::{
    AbilityId, AbilityMeta, AbilityReach, Combatant, HERO_CAPSULE_RADIUS, HeroInstanceId, Hurtbox,
    MatchState, SimEvent, SkillShape,
    physics::{cast_fraction, locomotion::BodyInteraction},
};

pub const META: AbilityMeta = AbilityMeta {
    id: AbilityId::BrannShoulderCharge,
    telemetry_name: "brann_charge",
    metric_name: "brann_shoulder_charge",
    metric_index: 0,
    uses_ground_target: false,
    reach: AbilityReach::fixed(SkillShape::Dash, "3 m"),
    tooltip: "Surge like a breaking prow, dashing 3m forward to slam enemies in your lane for heavy physical impact.",
    sound_cue: 0,
};

pub(crate) fn charge_hits(map: &crate::Terrain, from: Vec3, to: Vec3, target: Hurtbox) -> bool {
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

impl MatchState {
    pub(crate) fn cast_brann_shoulder_charge(
        &mut self,
        id: HeroInstanceId,
        killer: Combatant,
        origin: Vec3,
        direction: Vec3,
        power: f32,
    ) {
        let terrain = self.map.clone();
        let map = &*terrain;
        let start = origin;
        let end = self.hero_motion(
            self.hero_instance(id).expect("active caster"),
            direction * 3.0 * power,
            false,
            BodyInteraction::Block,
        );
        self.hero_instance_mut(id).expect("active caster").position = end;
        self.strike_hostile_units(
            killer,
            AbilityId::BrannShoulderCharge,
            45.0 * power,
            |target| charge_hits(map, start, end + direction * 0.02, target),
        );
        self.events.push(SimEvent::Dash);
        self.events.push(SimEvent::AbilityDash {
            ability: AbilityId::BrannShoulderCharge,
            distance: start.distance(end),
        });
    }
}
