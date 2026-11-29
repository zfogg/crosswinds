use glam::Vec3;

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
    pub center: Vec3,
    pub radius: f32,
    pub remaining: f32,
    pub kind: ZoneKind,
    pub(crate) until_pulse: f32,
    pub(crate) damage: f32,
}

impl PlacedZone {
    pub(crate) fn new(kind: ZoneKind, center: Vec3, power: f32) -> Self {
        let (remaining, damage) = match kind {
            ZoneKind::GroundSlow => (3.0, 0.0),
            ZoneKind::Storm => (4.0, 32.0 * power),
        };
        Self {
            center,
            radius: kind.radius(power),
            remaining,
            kind,
            until_pulse: 0.0,
            damage,
        }
    }

    pub(crate) fn contains(&self, position: Vec3) -> bool {
        let offset = position - self.center;
        offset.x * offset.x + offset.z * offset.z <= self.radius * self.radius
            && offset.y.abs() <= 3.0
    }
}
