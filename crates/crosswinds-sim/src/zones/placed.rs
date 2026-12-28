use glam::Vec3;

use crate::{Allegiance, Combatant, GroundArea, HeroInstanceId, SkillId, Terrain};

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

impl GroundArea for PlacedZone {
    fn area_id(&self) -> u32 {
        self.id
    }

    fn owner_hero(&self) -> Option<HeroInstanceId> {
        match self.owner {
            Combatant::Hero { id, .. } => Some(id),
            _ => None,
        }
    }

    fn allegiance(&self) -> Allegiance {
        self.owner.allegiance()
    }

    fn skill_source(&self) -> Option<SkillId> {
        Some(match self.kind {
            ZoneKind::GroundSlow => SkillId::IoneGroundSlow,
            ZoneKind::Storm => SkillId::IoneStormZone,
        })
    }

    fn center(&self) -> Vec3 {
        self.center
    }

    fn radius(&self) -> f32 {
        self.radius
    }

    fn is_active(&self) -> bool {
        self.remaining > 0.0
    }
}
