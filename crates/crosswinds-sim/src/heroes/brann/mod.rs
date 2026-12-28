//! Brann, the Bulwark: kit descriptor, passive, and active skill implementations.

pub mod anchor_sweep;
pub mod deadweight_momentum;
pub mod guard_stance;
pub mod shockwave;
pub mod shoulder_charge;

use glam::Vec3;

use crate::{AttackStyle, HERO_CAPSULE_RADIUS, HeroId, HeroKit, PassiveMeta, SkillId, Terrain};

pub use deadweight_momentum::BrannPassiveState;
pub use shockwave::Shockwave;

pub struct BrannKit;

impl HeroKit for BrannKit {
    fn id(&self) -> HeroId {
        HeroId::Brann
    }
    fn slug(&self) -> &'static str {
        "brann"
    }
    fn attack_style(&self) -> AttackStyle {
        AttackStyle::Melee
    }
    fn collision_radii(&self) -> (f32, f32) {
        (HERO_CAPSULE_RADIUS, 0.31)
    }
    fn passive_skill(&self) -> SkillId {
        SkillId::BrannDeadweightMomentum
    }
    fn passive(&self) -> &'static PassiveMeta {
        &deadweight_momentum::PASSIVE
    }
    fn shoulder_armor_width(&self) -> f32 {
        0.39
    }
}

pub(crate) fn clear(map: &Terrain, from: Vec3, to: Vec3) -> bool {
    map.sphere_cast(from.to_array(), to.to_array(), 0.04)
        .is_none()
}
