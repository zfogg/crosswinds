//! Shared hero kit descriptors and ability metadata across sim, client, and server.

use serde::{Deserialize, Serialize};

use super::{AbilityReach, SkillShape};
use crate::{AbilityId, HERO_CAPSULE_RADIUS, HeroId};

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
    VesperResonantChime,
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
    VesperTollingBolt,
    VesperDampeningSquall,
    VesperGaleRepulse,
    VesperEyeOfTheBell,
}

impl SkillId {
    pub const ALL: [SkillId; 30] = [
        Self::BrannDeadweightMomentum,
        Self::SableRiggingRhythm,
        Self::IoneStaticCharge,
        Self::PipPriorityParcel,
        Self::KestralAmbushLash,
        Self::VesperResonantChime,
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
        Self::VesperTollingBolt,
        Self::VesperDampeningSquall,
        Self::VesperGaleRepulse,
        Self::VesperEyeOfTheBell,
    ];

    pub fn skill_type(self) -> SkillType {
        match self {
            Self::BrannDeadweightMomentum
            | Self::SableRiggingRhythm
            | Self::IoneStaticCharge
            | Self::PipPriorityParcel
            | Self::KestralAmbushLash
            | Self::VesperResonantChime => SkillType::SkillPassive,
            Self::BrannShoulderCharge
            | Self::SablePiercingShot
            | Self::IoneArcingOrb
            | Self::PipFoldaway
            | Self::KestralBelayLine
            | Self::VesperTollingBolt => SkillType::SkillPrimary,
            Self::BrannGuardStance
            | Self::SableSidestep
            | Self::IoneGroundSlow
            | Self::PipExpressRoute
            | Self::KestralCrossCut
            | Self::VesperDampeningSquall => SkillType::SkillSecondary,
            Self::BrannAnchorSweep
            | Self::SableSnaringLine
            | Self::IoneShield
            | Self::PipParcelPost
            | Self::KestralLeewardVault
            | Self::VesperGaleRepulse => SkillType::SkillTertiary,
            Self::BrannShockwave
            | Self::SableVolley
            | Self::IoneStormZone
            | Self::PipGrandOpening
            | Self::KestralTempestMooring
            | Self::VesperEyeOfTheBell => SkillType::SkillUlt,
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
            Self::VesperResonantChime
            | Self::VesperTollingBolt
            | Self::VesperDampeningSquall
            | Self::VesperGaleRepulse
            | Self::VesperEyeOfTheBell => HeroId::Vesper,
        }
    }

    pub fn ability(self) -> Option<AbilityId> {
        match self {
            Self::BrannDeadweightMomentum
            | Self::SableRiggingRhythm
            | Self::IoneStaticCharge
            | Self::PipPriorityParcel
            | Self::KestralAmbushLash
            | Self::VesperResonantChime => None,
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
            Self::VesperTollingBolt => Some(AbilityId::VesperTollingBolt),
            Self::VesperDampeningSquall => Some(AbilityId::VesperDampeningSquall),
            Self::VesperGaleRepulse => Some(AbilityId::VesperGaleRepulse),
            Self::VesperEyeOfTheBell => Some(AbilityId::VesperEyeOfTheBell),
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
            AbilityId::VesperTollingBolt => Self::VesperTollingBolt,
            AbilityId::VesperDampeningSquall => Self::VesperDampeningSquall,
            AbilityId::VesperGaleRepulse => Self::VesperGaleRepulse,
            AbilityId::VesperEyeOfTheBell => Self::VesperEyeOfTheBell,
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

pub struct BrannKit;
pub struct SableKit;
pub struct IoneKit;
pub struct PipKit;
pub struct KestralKit;

static BRANN_PASSIVE: PassiveMeta = PassiveMeta {
    name: "Deadweight Momentum",
    description: "Iron weighs the tide: 3 hits arm Anchor Slam (+20 dmg, 35% slow 1s, -1s Guard CD). Steadfast halves knockback while shielded.",
    icon_slug: "brann-passive",
};

static SABLE_PASSIVE: PassiveMeta = PassiveMeta {
    name: "Rigging Rhythm",
    description: "Every cast tunes the bowstring: next basic fires a 45% twin bolt within 3s. Hitting slowed foes grants 20% Tailwind haste for 0.8s.",
    icon_slug: "sable-passive",
};

static IONE_PASSIVE: PassiveMeta = PassiveMeta {
    name: "Static Charge",
    description: "Storms remember every spark: 3 hits trigger Arc Flash (+35 dmg, 20 chain dmg within 4.5m, +15 mana). Own zones speed bolts 1.35x.",
    icon_slug: "ione-passive",
};

static PIP_PASSIVE: PassiveMeta = PassiveMeta {
    name: "Priority Parcel",
    description: "Every route leaves a stamp: after 2 hero hits, your next shot ricochets off your screen and briefly reveals the target.",
    icon_slug: "pip-passive",
};

static KESTRAL_PASSIVE: PassiveMeta = PassiveMeta {
    name: "Ambush Lash",
    description: "Out of sight, first to strike: entering bush, dropping height, or vaulting primes your next melee hit (+25 dmg, 35% slow 1.25s).",
    icon_slug: "kestral-passive",
};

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
        &BRANN_PASSIVE
    }
    fn shoulder_armor_width(&self) -> f32 {
        0.39
    }
}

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
        &SABLE_PASSIVE
    }
}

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
        &IONE_PASSIVE
    }
}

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
        &PIP_PASSIVE
    }
    fn capsule_top(&self) -> f32 {
        0.75
    }
    fn hit_geometry_verticals(&self) -> (f32, f32, f32, f32) {
        (0.29, 0.22, 0.08, 0.55)
    }
}

impl HeroKit for KestralKit {
    fn id(&self) -> HeroId {
        HeroId::Kestral
    }
    fn slug(&self) -> &'static str {
        "kestral"
    }
    fn attack_style(&self) -> AttackStyle {
        AttackStyle::Melee
    }
    fn collision_radii(&self) -> (f32, f32) {
        (0.50, 0.24)
    }
    fn passive_skill(&self) -> SkillId {
        SkillId::KestralAmbushLash
    }
    fn passive(&self) -> &'static PassiveMeta {
        &KESTRAL_PASSIVE
    }
}

static BRANN_KIT: BrannKit = BrannKit;
static SABLE_KIT: SableKit = SableKit;
static IONE_KIT: IoneKit = IoneKit;
static PIP_KIT: PipKit = PipKit;
static KESTRAL_KIT: KestralKit = KestralKit;
static VESPER_KIT: crate::heroes::vesper::VesperKit = crate::heroes::vesper::VesperKit;

impl HeroId {
    pub fn kit(self) -> &'static dyn HeroKit {
        match self {
            Self::Brann => &BRANN_KIT,
            Self::Sable => &SABLE_KIT,
            Self::Ione => &IONE_KIT,
            Self::Pip => &PIP_KIT,
            Self::Kestral => &KESTRAL_KIT,
            Self::Vesper => &VESPER_KIT,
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

pub const ABILITY_META: [AbilityMeta; 24] = [
    AbilityMeta {
        id: AbilityId::BrannShoulderCharge,
        telemetry_name: "brann_charge",
        metric_name: "brann_shoulder_charge",
        metric_index: 0,
        uses_ground_target: false,
        reach: AbilityReach::fixed(SkillShape::Dash, "3 m"),
        tooltip: "Surge like a breaking prow, dashing 3m forward to slam enemies in your lane for heavy physical impact.",
        sound_cue: 0,
    },
    AbilityMeta {
        id: AbilityId::BrannGuardStance,
        telemetry_name: "brann_guard",
        metric_name: "brann_guard_stance",
        metric_index: 1,
        uses_ground_target: false,
        reach: AbilityReach::fixed(SkillShape::SelfShield, "shield"),
        tooltip: "Brace behind hull-plate resolve, raising a temporary shield that absorbs incoming strikes.",
        sound_cue: 1,
    },
    AbilityMeta {
        id: AbilityId::BrannAnchorSweep,
        telemetry_name: "brann_sweep",
        metric_name: "brann_anchor_sweep",
        metric_index: 2,
        uses_ground_target: false,
        reach: AbilityReach::fixed(SkillShape::ArcSlash, "3.4 m"),
        tooltip: "Swing your heavy iron in a 3.4m arc, cleaving nearby foes and driving back the frontline.",
        sound_cue: 2,
    },
    AbilityMeta {
        id: AbilityId::BrannShockwave,
        telemetry_name: "brann_shockwave",
        metric_name: "brann_shockwave",
        metric_index: 3,
        uses_ground_target: false,
        reach: AbilityReach::fixed(SkillShape::RingArea, "7.25 m"),
        tooltip: "Drive the anchor into stone, unleashing a 7.25m seismic ring that batters every foe in reach.",
        sound_cue: 3,
    },
    AbilityMeta {
        id: AbilityId::SablePiercingShot,
        telemetry_name: "sable_shot",
        metric_name: "sable_piercing_shot",
        metric_index: 4,
        uses_ground_target: false,
        reach: AbilityReach::AttackRange(SkillShape::LineShot),
        tooltip: "Loose a high-tension bolt that punches straight through every enemy lined in its path.",
        sound_cue: 4,
    },
    AbilityMeta {
        id: AbilityId::SableSidestep,
        telemetry_name: "sable_step",
        metric_name: "sable_sidestep",
        metric_index: 5,
        uses_ground_target: false,
        reach: AbilityReach::fixed(SkillShape::Dash, "3 m"),
        tooltip: "Vault lightly off the leeward rail, dashing 3m to your right to slip incoming fire.",
        sound_cue: 5,
    },
    AbilityMeta {
        id: AbilityId::SableSnaringLine,
        telemetry_name: "sable_snare",
        metric_name: "sable_snaring_line",
        metric_index: 6,
        uses_ground_target: false,
        reach: AbilityReach::AttackRange(SkillShape::LineShot),
        tooltip: "Thread a weighted line downrange, dealing damage and slowing the first enemy it binds.",
        sound_cue: 6,
    },
    AbilityMeta {
        id: AbilityId::SableVolley,
        telemetry_name: "sable_volley",
        metric_name: "sable_volley",
        metric_index: 7,
        uses_ground_target: false,
        reach: AbilityReach::AttackRange(SkillShape::FanArea),
        tooltip: "Fan five feathered bolts across the wind, raking a wide cone with rapid piercing fire.",
        sound_cue: 7,
    },
    AbilityMeta {
        id: AbilityId::IoneArcingOrb,
        telemetry_name: "ione_orb",
        metric_name: "ione_arcing_orb",
        metric_index: 8,
        uses_ground_target: true,
        reach: AbilityReach::fixed(SkillShape::ArcShot, "16.5 m"),
        tooltip: "Arc a condensed thunderhead 16.5m to a target point, detonating in crackling lightning on impact.",
        sound_cue: 8,
    },
    AbilityMeta {
        id: AbilityId::IoneGroundSlow,
        telemetry_name: "ione_slow",
        metric_name: "ione_ground_slow",
        metric_index: 9,
        uses_ground_target: true,
        reach: AbilityReach::fixed(SkillShape::SlowZone, "16.5 m"),
        tooltip: "Call down a slick squall at 16.5m range, dragging at enemy footing while accelerating your bolts.",
        sound_cue: 9,
    },
    AbilityMeta {
        id: AbilityId::IoneShield,
        telemetry_name: "ione_shield",
        metric_name: "ione_shield",
        metric_index: 10,
        uses_ground_target: false,
        reach: AbilityReach::fixed(SkillShape::SelfShield, "shield"),
        tooltip: "Wrap yourself in a humming gale-ward, absorbing incoming damage behind crackling air.",
        sound_cue: 10,
    },
    AbilityMeta {
        id: AbilityId::IoneStormZone,
        telemetry_name: "ione_storm",
        metric_name: "ione_storm_zone",
        metric_index: 11,
        uses_ground_target: true,
        reach: AbilityReach::fixed(SkillShape::DamageZone, "16.5 m"),
        tooltip: "Anchor a raging tempest within 16.5m, shocking enemies over time and supercharging your attacks.",
        sound_cue: 11,
    },
    AbilityMeta {
        id: AbilityId::PipFoldaway,
        telemetry_name: "pip_foldaway",
        metric_name: "pip_foldaway",
        metric_index: 12,
        uses_ground_target: true,
        reach: AbilityReach::fixed(SkillShape::DeployTerrain, "12 m"),
        tooltip: "Unfold a portable mail screen up to 12m away; aim at the frame and cast again to snap it home.",
        sound_cue: 1,
    },
    AbilityMeta {
        id: AbilityId::PipExpressRoute,
        telemetry_name: "pip_express_route",
        metric_name: "pip_express_route",
        metric_index: 13,
        uses_ground_target: false,
        reach: AbilityReach::fixed(SkillShape::Dash, "4.5 m"),
        tooltip: "Jet 4.5m forward, threading your screen or shoving scenery to leave a haste-lined courier path.",
        sound_cue: 12,
    },
    AbilityMeta {
        id: AbilityId::PipParcelPost,
        telemetry_name: "pip_parcel_post",
        metric_name: "pip_parcel_post",
        metric_index: 14,
        uses_ground_target: false,
        reach: AbilityReach::AttackRange(SkillShape::LineShot),
        tooltip: "Hurl a sealed parcel downrange to shield an ally, slow a foe, or shove heavy cover aside.",
        sound_cue: 13,
    },
    AbilityMeta {
        id: AbilityId::PipGrandOpening,
        telemetry_name: "pip_grand_opening",
        metric_name: "pip_grand_opening",
        metric_index: 15,
        uses_ground_target: true,
        reach: AbilityReach::fixed(SkillShape::BuffZone, "16.5 m"),
        tooltip: "Plant a bright guild banner up to 16.5m away, empowering allied pushes with steady windward vigor.",
        sound_cue: 11,
    },
    AbilityMeta {
        id: AbilityId::KestralBelayLine,
        telemetry_name: "kestral_belay_line",
        metric_name: "kestral_belay_line",
        metric_index: 16,
        uses_ground_target: false,
        reach: AbilityReach::fixed(SkillShape::GrappleLine, "16 m"),
        tooltip: "Snap a taut 16m line to zip off walls, yank loose cover, or clash blades-first into a foe.",
        sound_cue: 16,
    },
    AbilityMeta {
        id: AbilityId::KestralCrossCut,
        telemetry_name: "kestral_cross_cut",
        metric_name: "kestral_cross_cut",
        metric_index: 17,
        uses_ground_target: false,
        reach: AbilityReach::fixed(SkillShape::ArcSlash, "3.8 m"),
        tooltip: "Reset your swing and carve a 3.8m crescent; blade sparks rebound cleanly off walls and cover.",
        sound_cue: 17,
    },
    AbilityMeta {
        id: AbilityId::KestralLeewardVault,
        telemetry_name: "kestral_leeward_vault",
        metric_name: "kestral_leeward_vault",
        metric_index: 18,
        uses_ground_target: false,
        reach: AbilityReach::fixed(SkillShape::VaultLeap, "7.5 m"),
        tooltip: "Tumble 7.5m through the gale, vaulting low cover or slipping unseen into coastal brush.",
        sound_cue: 18,
    },
    AbilityMeta {
        id: AbilityId::KestralTempestMooring,
        telemetry_name: "kestral_tempest_mooring",
        metric_name: "kestral_tempest_mooring",
        metric_index: 19,
        uses_ground_target: true,
        reach: AbilityReach::fixed(SkillShape::RingTrap, "16.5 m"),
        tooltip: "Plant a capstan ring within 16.5m; foes crossing its taut mooring lines snap them for burst damage.",
        sound_cue: 19,
    },
    crate::heroes::vesper::TOLLING_BOLT_META,
    crate::heroes::vesper::DAMPENING_SQUALL_META,
    crate::heroes::vesper::GALE_REPULSE_META,
    crate::heroes::vesper::EYE_OF_THE_BELL_META,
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
