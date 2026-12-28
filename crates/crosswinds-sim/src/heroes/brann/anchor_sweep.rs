//! Brann's tertiary skill: Anchor Sweep.

use glam::Vec3;

use super::clear;
use crate::{
    AbilityId, AbilityMeta, AbilityReach, Combatant, Hurtbox, MatchState, SkillShape, Terrain,
};

pub const META: AbilityMeta = AbilityMeta {
    id: AbilityId::BrannAnchorSweep,
    telemetry_name: "brann_sweep",
    metric_name: "brann_anchor_sweep",
    metric_index: 2,
    uses_ground_target: false,
    reach: AbilityReach::fixed(SkillShape::ArcSlash, "3.4 m"),
    tooltip: "Swing your heavy iron in a 3.4m arc, cleaving nearby foes and driving back the frontline.",
    sound_cue: 2,
};

pub(crate) fn sweep_hits(map: &Terrain, from: Vec3, aim: Vec3, target: Hurtbox) -> bool {
    let offset = target.position - from;
    let ground = offset.with_y(0.0);
    offset.y.abs() <= 1.5
        && ground.length() <= 3.4 + target.radius
        && aim.dot(ground.normalize_or_zero()) >= std::f32::consts::FRAC_1_SQRT_2
        && clear(map, from, target.position)
}

impl MatchState {
    pub(crate) fn cast_brann_anchor_sweep(
        &mut self,
        killer: Combatant,
        origin: Vec3,
        aim: Vec3,
        power: f32,
    ) {
        let terrain = self.map.clone();
        let map = &*terrain;
        self.strike_hostile_units(
            killer,
            AbilityId::BrannAnchorSweep,
            76.0 * power,
            |target| sweep_hits(map, origin, aim, target),
        );
    }
}
