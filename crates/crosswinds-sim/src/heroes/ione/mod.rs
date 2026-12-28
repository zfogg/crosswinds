//! Ione, the Stormcaller: kit descriptor, passive, and active skill implementations.

pub mod arcing_orb;
pub mod ground_slow;
pub mod shield;
pub mod static_charge;
pub mod storm_zone;

use crate::{AttackStyle, HeroId, HeroKit, PassiveMeta, SkillId};

pub use static_charge::IonePassiveState;

pub struct IoneKit;

impl HeroKit for IoneKit {
    fn id(&self) -> HeroId {
        HeroId::Ione
    }
    fn slug(&self) -> &'static str {
        "ione"
    }
    fn attack_style(&self) -> AttackStyle {
        AttackStyle::Ranged
    }
    fn collision_radii(&self) -> (f32, f32) {
        (0.50, 0.24)
    }
    fn passive_skill(&self) -> SkillId {
        SkillId::IoneStaticCharge
    }
    fn passive(&self) -> &'static PassiveMeta {
        &static_charge::PASSIVE
    }
}
