use glam::Vec3;

use crate::{HeroInstanceId, NeutralKind, TowerLine};

#[derive(Clone, Copy, Debug)]
pub enum TargetKind {
    Hero(HeroInstanceId),
    Minion,
    Neutral(NeutralKind),
    Tower(TowerLine),
    Barge,
    Core { protected: bool },
}

#[derive(Clone, Copy, Debug)]
pub struct TargetVitals {
    pub kind: TargetKind,
    pub health: f32,
    pub max_health: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct AimContact {
    pub point: Vec3,
    pub target: Option<TargetVitals>,
}

#[derive(Clone, Copy, Debug)]
pub struct PlacementPreview {
    pub center: Vec3,
    pub radius: f32,
    pub ready: bool,
}
