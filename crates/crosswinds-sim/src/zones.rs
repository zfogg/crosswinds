use glam::Vec3;

use crate::{Combatant, Terrain};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoneKind {
    GroundSlow,
    Storm,
}

impl ZoneKind {
    pub(crate) fn radius(self, power: f32) -> f32 {
        match self {
            Self::GroundSlow => 2.7 * power.sqrt(),
            Self::Storm => 3.2 * power.sqrt(),
        }
    }
}

#[derive(Debug)]
pub struct PlacedZone {
    pub id: u32,
    pub center: Vec3,
    pub radius: f32,
    pub remaining: f32,
    pub kind: ZoneKind,
    pub owner: Combatant,
    pub(crate) until_pulse: f32,
    pub(crate) damage: f32,
}

impl PlacedZone {
    pub(crate) fn new(kind: ZoneKind, center: Vec3, power: f32, owner: Combatant) -> Self {
        let (remaining, damage) = match kind {
            ZoneKind::GroundSlow => (3.0, 0.0),
            ZoneKind::Storm => (4.0, 32.0 * power),
        };
        Self {
            id: 0,
            center,
            radius: kind.radius(power),
            remaining,
            kind,
            owner,
            until_pulse: 0.0,
            damage,
        }
    }

    pub(crate) fn reaches(&self, map: &Terrain, feet: Vec3, bridge: bool) -> bool {
        let offset = feet - self.center;
        if offset.with_y(0.0).length_squared() > self.radius * self.radius || offset.y.abs() > 3.0 {
            return false;
        }
        let reached = map.zone_reach(self.center, feet, bridge);
        let difference = reached - feet;
        difference.with_y(0.0).length_squared() < 0.015 * 0.015 && difference.y.abs() < 0.20
    }
}
