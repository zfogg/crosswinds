//! Shared hero kit descriptors and ability metadata across sim, client, and server.

use serde::{Deserialize, Serialize};

use super::AbilityReach;
use crate::{AbilityId, HeroId};

pub use crate::heroes::{
    brann::BrannKit, ione::IoneKit, kestral::KestralKit, pip::PipKit, sable::SableKit,
};

#[allow(dead_code)]
pub const MAX_DESCRIPTION_CHARS: usize = 150;

/// Skill slot arity / category shared across passives and active abilities.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum SkillType {
    SkillPrimary,
    SkillSecondary,
    SkillTertiary,
    SkillUlt,
    SkillPassive,
}

impl SkillType {
    pub fn ability_slot_index(self) -> Option<usize> {
        match self {
            Self::SkillPrimary => Some(0),
            Self::SkillSecondary => Some(1),
            Self::SkillTertiary => Some(2),
            Self::SkillUlt => Some(3),
            Self::SkillPassive => None,
        }
    }

    pub fn from_ability_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::SkillPrimary),
            1 => Some(Self::SkillSecondary),
            2 => Some(Self::SkillTertiary),
            3 => Some(Self::SkillUlt),
            _ => None,
        }
    }
}

/// Unified identifier for every hero skill (all passives and active abilities).
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum SkillId {
    BrannDeadweightMomentum,
    SableRiggingRhythm,
    IoneStaticCharge,
    PipPriorityParcel,
    KestralAmbushLash,
    BrannShoulderCharge,
    BrannGuardStance,
    BrannAnchorSweep,
    BrannShockwave,
    SablePiercingShot,
    SableSidestep,
    SableSnaringLine,
    SableVolley,
    IoneArcingOrb,
    IoneGroundSlow,
    IoneShield,
    IoneStormZone,
    PipFoldaway,
    PipExpressRoute,
    PipParcelPost,
    PipGrandOpening,
    KestralBelayLine,
    KestralCrossCut,
    KestralLeewardVault,
    KestralTempestMooring,
}

impl SkillId {
    pub const ALL: [SkillId; 25] = [
        Self::BrannDeadweightMomentum,
        Self::SableRiggingRhythm,
        Self::IoneStaticCharge,
        Self::PipPriorityParcel,
        Self::KestralAmbushLash,
        Self::BrannShoulderCharge,
        Self::BrannGuardStance,
        Self::BrannAnchorSweep,
        Self::BrannShockwave,
        Self::SablePiercingShot,
        Self::SableSidestep,
        Self::SableSnaringLine,
        Self::SableVolley,
        Self::IoneArcingOrb,
        Self::IoneGroundSlow,
        Self::IoneShield,
        Self::IoneStormZone,
        Self::PipFoldaway,
        Self::PipExpressRoute,
        Self::PipParcelPost,
        Self::PipGrandOpening,
        Self::KestralBelayLine,
        Self::KestralCrossCut,
        Self::KestralLeewardVault,
        Self::KestralTempestMooring,
    ];

    pub fn skill_type(self) -> SkillType {
        match self {
            Self::BrannDeadweightMomentum
            | Self::SableRiggingRhythm
            | Self::IoneStaticCharge
            | Self::PipPriorityParcel
            | Self::KestralAmbushLash => SkillType::SkillPassive,
            Self::BrannShoulderCharge
            | Self::SablePiercingShot
            | Self::IoneArcingOrb
            | Self::PipFoldaway
            | Self::KestralBelayLine => SkillType::SkillPrimary,
            Self::BrannGuardStance
            | Self::SableSidestep
            | Self::IoneGroundSlow
            | Self::PipExpressRoute
            | Self::KestralCrossCut => SkillType::SkillSecondary,
            Self::BrannAnchorSweep
            | Self::SableSnaringLine
            | Self::IoneShield
            | Self::PipParcelPost
            | Self::KestralLeewardVault => SkillType::SkillTertiary,
            Self::BrannShockwave
            | Self::SableVolley
            | Self::IoneStormZone
            | Self::PipGrandOpening
            | Self::KestralTempestMooring => SkillType::SkillUlt,
        }
    }

    pub fn hero(self) -> HeroId {
        match self {
            Self::BrannDeadweightMomentum
            | Self::BrannShoulderCharge
            | Self::BrannGuardStance
            | Self::BrannAnchorSweep
            | Self::BrannShockwave => HeroId::Brann,
            Self::SableRiggingRhythm
            | Self::SablePiercingShot
            | Self::SableSidestep
            | Self::SableSnaringLine
            | Self::SableVolley => HeroId::Sable,
            Self::IoneStaticCharge
            | Self::IoneArcingOrb
            | Self::IoneGroundSlow
            | Self::IoneShield
            | Self::IoneStormZone => HeroId::Ione,
            Self::PipPriorityParcel
            | Self::PipFoldaway
            | Self::PipExpressRoute
            | Self::PipParcelPost
            | Self::PipGrandOpening => HeroId::Pip,
            Self::KestralAmbushLash
            | Self::KestralBelayLine
            | Self::KestralCrossCut
            | Self::KestralLeewardVault
            | Self::KestralTempestMooring => HeroId::Kestral,
        }
    }

    pub fn ability(self) -> Option<AbilityId> {
        match self {
            Self::BrannDeadweightMomentum
            | Self::SableRiggingRhythm
            | Self::IoneStaticCharge
            | Self::PipPriorityParcel
            | Self::KestralAmbushLash => None,
            Self::BrannShoulderCharge => Some(AbilityId::BrannShoulderCharge),
            Self::BrannGuardStance => Some(AbilityId::BrannGuardStance),
            Self::BrannAnchorSweep => Some(AbilityId::BrannAnchorSweep),
            Self::BrannShockwave => Some(AbilityId::BrannShockwave),
            Self::SablePiercingShot => Some(AbilityId::SablePiercingShot),
            Self::SableSidestep => Some(AbilityId::SableSidestep),
            Self::SableSnaringLine => Some(AbilityId::SableSnaringLine),
            Self::SableVolley => Some(AbilityId::SableVolley),
            Self::IoneArcingOrb => Some(AbilityId::IoneArcingOrb),
            Self::IoneGroundSlow => Some(AbilityId::IoneGroundSlow),
            Self::IoneShield => Some(AbilityId::IoneShield),
            Self::IoneStormZone => Some(AbilityId::IoneStormZone),
            Self::PipFoldaway => Some(AbilityId::PipFoldaway),
            Self::PipExpressRoute => Some(AbilityId::PipExpressRoute),
            Self::PipParcelPost => Some(AbilityId::PipParcelPost),
            Self::PipGrandOpening => Some(AbilityId::PipGrandOpening),
            Self::KestralBelayLine => Some(AbilityId::KestralBelayLine),
            Self::KestralCrossCut => Some(AbilityId::KestralCrossCut),
            Self::KestralLeewardVault => Some(AbilityId::KestralLeewardVault),
            Self::KestralTempestMooring => Some(AbilityId::KestralTempestMooring),
        }
    }
}

impl From<AbilityId> for SkillId {
    fn from(ability: AbilityId) -> Self {
        match ability {
            AbilityId::BrannShoulderCharge => Self::BrannShoulderCharge,
            AbilityId::BrannGuardStance => Self::BrannGuardStance,
            AbilityId::BrannAnchorSweep => Self::BrannAnchorSweep,
            AbilityId::BrannShockwave => Self::BrannShockwave,
            AbilityId::SablePiercingShot => Self::SablePiercingShot,
            AbilityId::SableSidestep => Self::SableSidestep,
            AbilityId::SableSnaringLine => Self::SableSnaringLine,
            AbilityId::SableVolley => Self::SableVolley,
            AbilityId::IoneArcingOrb => Self::IoneArcingOrb,
            AbilityId::IoneGroundSlow => Self::IoneGroundSlow,
            AbilityId::IoneShield => Self::IoneShield,
            AbilityId::IoneStormZone => Self::IoneStormZone,
            AbilityId::PipFoldaway => Self::PipFoldaway,
            AbilityId::PipExpressRoute => Self::PipExpressRoute,
            AbilityId::PipParcelPost => Self::PipParcelPost,
            AbilityId::PipGrandOpening => Self::PipGrandOpening,
            AbilityId::KestralBelayLine => Self::KestralBelayLine,
            AbilityId::KestralCrossCut => Self::KestralCrossCut,
            AbilityId::KestralLeewardVault => Self::KestralLeewardVault,
            AbilityId::KestralTempestMooring => Self::KestralTempestMooring,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PassiveMeta {
    pub name: &'static str,
    pub description: &'static str,
    pub icon_slug: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AttackStyle {
    Melee,
    Ranged,
}

/// Static per-hero gameplay and geometry contract.
pub trait HeroKit: Sync {
    fn id(&self) -> HeroId;
    fn slug(&self) -> &'static str;
    fn attack_style(&self) -> AttackStyle;
    fn collision_radii(&self) -> (f32, f32);
    fn passive_skill(&self) -> SkillId;
    fn passive(&self) -> &'static PassiveMeta;

    fn capsule_top(&self) -> f32 {
        1.22
    }

    fn shoulder_armor_width(&self) -> f32 {
        0.24
    }

    fn hit_geometry_verticals(&self) -> (f32, f32, f32, f32) {
        (0.56, 0.28, 0.29, 0.59)
    }
}

static BRANN_KIT: BrannKit = BrannKit;
static SABLE_KIT: SableKit = SableKit;
static IONE_KIT: IoneKit = IoneKit;
static PIP_KIT: PipKit = PipKit;
static KESTRAL_KIT: KestralKit = KestralKit;

impl HeroId {
    pub fn kit(self) -> &'static dyn HeroKit {
        match self {
            Self::Brann => &BRANN_KIT,
            Self::Sable => &SABLE_KIT,
            Self::Ione => &IONE_KIT,
            Self::Pip => &PIP_KIT,
            Self::Kestral => &KESTRAL_KIT,
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|hero| hero.kit().slug() == slug)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct AbilityMeta {
    pub id: AbilityId,
    pub telemetry_name: &'static str,
    pub metric_name: &'static str,
    pub metric_index: usize,
    pub uses_ground_target: bool,
    pub reach: AbilityReach,
    pub tooltip: &'static str,
    pub sound_cue: usize,
}

pub const ABILITY_META: [AbilityMeta; 20] = [
    crate::heroes::brann::shoulder_charge::META,
    crate::heroes::brann::guard_stance::META,
    crate::heroes::brann::anchor_sweep::META,
    crate::heroes::brann::shockwave::META,
    crate::heroes::sable::piercing_shot::META,
    crate::heroes::sable::sidestep::META,
    crate::heroes::sable::snaring_line::META,
    crate::heroes::sable::volley::META,
    crate::heroes::ione::arcing_orb::META,
    crate::heroes::ione::ground_slow::META,
    crate::heroes::ione::shield::META,
    crate::heroes::ione::storm_zone::META,
    crate::heroes::pip::foldaway::META,
    crate::heroes::pip::express_route::META,
    crate::heroes::pip::parcel_post::META,
    crate::heroes::pip::grand_opening::META,
    crate::heroes::kestral::belay_line::META,
    crate::heroes::kestral::cross_cut::META,
    crate::heroes::kestral::leeward_vault::META,
    crate::heroes::kestral::tempest_mooring::META,
];

const _: () = {
    assert!(ABILITY_META.len() == AbilityId::ALL.len());
    let mut i = 0;
    while i < ABILITY_META.len() {
        assert!(ABILITY_META[i].id as usize == i);
        assert!(ABILITY_META[i].metric_index == i);
        assert!(AbilityId::ALL[i] as usize == i);
        i += 1;
    }
};

impl AbilityId {
    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn meta(self) -> &'static AbilityMeta {
        &ABILITY_META[self.index()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ability_meta_order_matches_ability_id_meta() {
        assert_eq!(ABILITY_META.len(), AbilityId::ALL.len());
        for (i, id) in AbilityId::ALL.into_iter().enumerate() {
            let meta = id.meta();
            assert_eq!(id.index(), i);
            assert_eq!(meta.id, id);
            assert_eq!(meta.metric_index, i);
            assert_eq!(ABILITY_META[i].id, id);
        }
    }

    #[test]
    fn all_descriptions_fit_within_character_limit() {
        for hero in HeroId::ALL {
            let passive = hero.kit().passive();
            let len = passive.description.chars().count();
            assert!(
                len <= MAX_DESCRIPTION_CHARS,
                "Passive '{}' for {:?} is {} chars (limit {})",
                passive.name,
                hero,
                len,
                MAX_DESCRIPTION_CHARS
            );
        }
        for meta in ABILITY_META {
            let len = meta.tooltip.chars().count();
            assert!(
                len <= MAX_DESCRIPTION_CHARS,
                "Ability '{:?}' tooltip is {} chars (limit {})",
                meta.id,
                len,
                MAX_DESCRIPTION_CHARS
            );
        }
    }

    #[test]
    fn skill_id_and_skill_type_cover_all_hero_kits_and_ready_queries() {
        let mut game = crate::MatchState::on_map(HeroId::Kestral, crate::test_arena());
        assert_eq!(SkillId::ALL.len(), HeroId::ALL.len() * 5);

        for hero in HeroId::ALL {
            let passive = hero.kit().passive_skill();
            assert_eq!(passive.hero(), hero);
            assert_eq!(passive.skill_type(), SkillType::SkillPassive);
            assert!(passive.ability().is_none());
        }
        for meta in ABILITY_META {
            let skill = SkillId::from(meta.id);
            assert_eq!(skill.ability(), Some(meta.id));
            assert_ne!(skill.skill_type(), SkillType::SkillPassive);
            assert!(skill.skill_type().ability_slot_index().is_some());
        }

        // Unranked active ability is not ready; ranking it up makes it ready for its exact SkillType.
        game.hero.ability_states[0].rank = 0;
        assert!(
            !game
                .hero
                .skill_is_ready(SkillId::KestralBelayLine, SkillType::SkillPrimary)
        );
        game.hero.ability_states[0].rank = 1;
        game.hero.ability_states[0].cooldown = 0.0;
        game.hero.mana = 200.0;
        assert!(
            game.hero
                .skill_is_ready(SkillId::KestralBelayLine, SkillType::SkillPrimary)
        );
        game.hero.ability_states[0].cooldown = 1.5;
        assert!(
            !game
                .hero
                .skill_is_ready(SkillId::KestralBelayLine, SkillType::SkillPrimary)
        );
        game.hero.ability_states[0].cooldown = 0.0;
        // Mismatched SkillType or wrong hero returns false.
        assert!(
            !game
                .hero
                .skill_is_ready(SkillId::KestralBelayLine, SkillType::SkillSecondary)
        );
        assert!(
            !game
                .hero
                .skill_is_ready(SkillId::BrannShoulderCharge, SkillType::SkillPrimary)
        );

        // Kestral Tempest Mooring zone query via hero.is_in_own_zone(game, skill).
        assert!(
            !game
                .hero
                .is_in_own_zone(&game, SkillId::KestralTempestMooring)
        );
        let center = game.hero.position;
        assert!(game.plant_tempest_mooring(game.hero.instance, center, 1.0));
        assert!(
            game.hero
                .is_in_own_zone(&game, SkillId::KestralTempestMooring)
        );
        assert!(!game.hero.is_in_own_zone(&game, SkillId::PipGrandOpening));
    }
}
