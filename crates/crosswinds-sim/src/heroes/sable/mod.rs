//! Sable, the Sharpshooter: kit descriptor, passive, and active skill implementations.

pub mod piercing_shot;
pub mod rigging_rhythm;
pub mod sidestep;
pub mod snaring_line;
pub mod volley;

use crate::{AttackStyle, HeroId, HeroKit, PassiveMeta, SkillId};

pub use rigging_rhythm::SablePassiveState;

pub struct SableKit;

impl HeroKit for SableKit {
    fn id(&self) -> HeroId {
        HeroId::Sable
    }
    fn slug(&self) -> &'static str {
        "sable"
    }
    fn attack_style(&self) -> AttackStyle {
        AttackStyle::Ranged
    }
    fn collision_radii(&self) -> (f32, f32) {
        (0.49, 0.23)
    }
    fn passive_skill(&self) -> SkillId {
        SkillId::SableRiggingRhythm
    }
    fn passive(&self) -> &'static PassiveMeta {
        &rigging_rhythm::PASSIVE
    }
}
