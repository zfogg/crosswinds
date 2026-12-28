//! Pip, the Express Courier: kit descriptor, passive, and active skill implementations.

pub mod express_route;
pub mod foldaway;
pub mod grand_opening;
pub mod parcel_post;
pub mod priority_parcel;

use crate::{AttackStyle, HeroId, HeroKit, PassiveMeta, SkillId};

pub use express_route::{WindRibbon, WindRibbonFrame};
pub use foldaway::{FoldingScreen, ScreenPhase, ScreenRecall, ScreenTransition};
pub use grand_opening::{
    DELIVERY_BANNER_RADIUS, DeliveryGustFrame, DeliveryZone, DeliveryZoneFrame,
    DeliveryZoneTransition,
};
pub use priority_parcel::DeliveryTransition;

pub struct PipKit;

impl HeroKit for PipKit {
    fn id(&self) -> HeroId {
        HeroId::Pip
    }
    fn slug(&self) -> &'static str {
        "pip"
    }
    fn attack_style(&self) -> AttackStyle {
        AttackStyle::Ranged
    }
    fn collision_radii(&self) -> (f32, f32) {
        (0.43, 0.20)
    }
    fn passive_skill(&self) -> SkillId {
        SkillId::PipPriorityParcel
    }
    fn passive(&self) -> &'static PassiveMeta {
        &priority_parcel::PASSIVE
    }
    fn capsule_top(&self) -> f32 {
        0.75
    }
    fn hit_geometry_verticals(&self) -> (f32, f32, f32, f32) {
        (0.29, 0.22, 0.08, 0.55)
    }
}
