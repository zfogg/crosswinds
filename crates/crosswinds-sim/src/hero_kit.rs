//! Shared hero kit descriptors and ability metadata across sim, client, and server.

use crate::{AbilityId, HERO_CAPSULE_RADIUS, HeroId};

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
pub enum AbilityReach {
    Fixed(&'static str),
    AttackRange(&'static str),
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
    AbilityMeta {
        id: AbilityId::BrannShoulderCharge,
        telemetry_name: "brann_charge",
        metric_name: "brann_shoulder_charge",
        metric_index: 0,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("3 m dash"),
        tooltip: "Charge forward, damaging enemies in your path.",
        sound_cue: 0,
    },
    AbilityMeta {
        id: AbilityId::BrannGuardStance,
        telemetry_name: "brann_guard",
        metric_name: "brann_guard_stance",
        metric_index: 1,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("Self"),
        tooltip: "Gain a temporary shield that absorbs damage.",
        sound_cue: 1,
    },
    AbilityMeta {
        id: AbilityId::BrannAnchorSweep,
        telemetry_name: "brann_sweep",
        metric_name: "brann_anchor_sweep",
        metric_index: 2,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("3.4 m arc"),
        tooltip: "Strike enemies in an arc in front of you.",
        sound_cue: 2,
    },
    AbilityMeta {
        id: AbilityId::BrannShockwave,
        telemetry_name: "brann_shockwave",
        metric_name: "brann_shockwave",
        metric_index: 3,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("7.25 m radius"),
        tooltip: "Send a damaging shockwave outward from your position.",
        sound_cue: 3,
    },
    AbilityMeta {
        id: AbilityId::SablePiercingShot,
        telemetry_name: "sable_shot",
        metric_name: "sable_piercing_shot",
        metric_index: 4,
        uses_ground_target: false,
        reach: AbilityReach::AttackRange("shot"),
        tooltip: "Fire a bolt that pierces enemies in its path.",
        sound_cue: 4,
    },
    AbilityMeta {
        id: AbilityId::SableSidestep,
        telemetry_name: "sable_step",
        metric_name: "sable_sidestep",
        metric_index: 5,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("3 m dash"),
        tooltip: "Dash sideways to your right.",
        sound_cue: 5,
    },
    AbilityMeta {
        id: AbilityId::SableSnaringLine,
        telemetry_name: "sable_snare",
        metric_name: "sable_snaring_line",
        metric_index: 6,
        uses_ground_target: false,
        reach: AbilityReach::AttackRange("shot"),
        tooltip: "Fire a bolt that damages and slows the enemy it hits.",
        sound_cue: 6,
    },
    AbilityMeta {
        id: AbilityId::SableVolley,
        telemetry_name: "sable_volley",
        metric_name: "sable_volley",
        metric_index: 7,
        uses_ground_target: false,
        reach: AbilityReach::AttackRange("fan"),
        tooltip: "Fire five bolts in a spread.",
        sound_cue: 7,
    },
    AbilityMeta {
        id: AbilityId::IoneArcingOrb,
        telemetry_name: "ione_orb",
        metric_name: "ione_arcing_orb",
        metric_index: 8,
        uses_ground_target: true,
        reach: AbilityReach::Fixed("16.5 m lob"),
        tooltip: "Lob a damaging orb at a ground target.",
        sound_cue: 8,
    },
    AbilityMeta {
        id: AbilityId::IoneGroundSlow,
        telemetry_name: "ione_slow",
        metric_name: "ione_ground_slow",
        metric_index: 9,
        uses_ground_target: true,
        reach: AbilityReach::Fixed("16.5 m placement"),
        tooltip: "Place a zone that slows enemies on the ground.",
        sound_cue: 9,
    },
    AbilityMeta {
        id: AbilityId::IoneShield,
        telemetry_name: "ione_shield",
        metric_name: "ione_shield",
        metric_index: 10,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("Self"),
        tooltip: "Gain a temporary shield that absorbs damage.",
        sound_cue: 10,
    },
    AbilityMeta {
        id: AbilityId::IoneStormZone,
        telemetry_name: "ione_storm",
        metric_name: "ione_storm_zone",
        metric_index: 11,
        uses_ground_target: true,
        reach: AbilityReach::Fixed("16.5 m placement"),
        tooltip: "Place a damaging storm at a ground target.",
        sound_cue: 11,
    },
    AbilityMeta {
        id: AbilityId::PipFoldaway,
        telemetry_name: "pip_foldaway",
        metric_name: "pip_foldaway",
        metric_index: 12,
        uses_ground_target: true,
        reach: AbilityReach::Fixed("12 m placement"),
        tooltip: "Unfold a movable screen; aim at it and cast again to recall it.",
        sound_cue: 1,
    },
    AbilityMeta {
        id: AbilityId::PipExpressRoute,
        telemetry_name: "pip_express_route",
        metric_name: "pip_express_route",
        metric_index: 13,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("4.5 m dash"),
        tooltip: "Dash through your screen or shove scenery, leaving a route for an ally.",
        sound_cue: 12,
    },
    AbilityMeta {
        id: AbilityId::PipParcelPost,
        telemetry_name: "pip_parcel_post",
        metric_name: "pip_parcel_post",
        metric_index: 14,
        uses_ground_target: false,
        reach: AbilityReach::AttackRange("shot"),
        tooltip: "Throw a parcel to shield an ally, slow a foe or shove scenery.",
        sound_cue: 13,
    },
    AbilityMeta {
        id: AbilityId::PipGrandOpening,
        telemetry_name: "pip_grand_opening",
        metric_name: "pip_grand_opening",
        metric_index: 15,
        uses_ground_target: true,
        reach: AbilityReach::Fixed("16.5 m placement"),
        tooltip: "Plant a banner to empower your team's pushes.",
        sound_cue: 11,
    },
    AbilityMeta {
        id: AbilityId::KestralBelayLine,
        telemetry_name: "kestral_belay_line",
        metric_name: "kestral_belay_line",
        metric_index: 16,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("16 m line"),
        tooltip: "Fire a belay line to zip off walls, yank cover, or clash with a foe.",
        sound_cue: 6,
    },
    AbilityMeta {
        id: AbilityId::KestralCrossCut,
        telemetry_name: "kestral_cross_cut",
        metric_name: "kestral_cross_cut",
        metric_index: 17,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("3.8 m arc"),
        tooltip: "Reset your melee attack and slash; rebounds off walls and cover.",
        sound_cue: 2,
    },
    AbilityMeta {
        id: AbilityId::KestralLeewardVault,
        telemetry_name: "kestral_leeward_vault",
        metric_name: "kestral_leeward_vault",
        metric_index: 18,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("7.5 m vault"),
        tooltip: "Tumble forward, vaulting over low cover or slipping into bushes.",
        sound_cue: 5,
    },
    AbilityMeta {
        id: AbilityId::KestralTempestMooring,
        telemetry_name: "kestral_tempest_mooring",
        metric_name: "kestral_tempest_mooring",
        metric_index: 19,
        uses_ground_target: true,
        reach: AbilityReach::Fixed("16.5 m placement"),
        tooltip: "Plant a capstan ring whose taut lines snap on crossing.",
        sound_cue: 11,
    },
];

impl AbilityId {
    pub fn meta(self) -> &'static AbilityMeta {
        let index = match self {
            Self::BrannShoulderCharge => 0,
            Self::BrannGuardStance => 1,
            Self::BrannAnchorSweep => 2,
            Self::BrannShockwave => 3,
            Self::SablePiercingShot => 4,
            Self::SableSidestep => 5,
            Self::SableSnaringLine => 6,
            Self::SableVolley => 7,
            Self::IoneArcingOrb => 8,
            Self::IoneGroundSlow => 9,
            Self::IoneShield => 10,
            Self::IoneStormZone => 11,
            Self::PipFoldaway => 12,
            Self::PipExpressRoute => 13,
            Self::PipParcelPost => 14,
            Self::PipGrandOpening => 15,
            Self::KestralBelayLine => 16,
            Self::KestralCrossCut => 17,
            Self::KestralLeewardVault => 18,
            Self::KestralTempestMooring => 19,
        };
        &ABILITY_META[index]
    }
}
