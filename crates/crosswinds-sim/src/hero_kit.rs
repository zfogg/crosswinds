//! Shared hero kit descriptors and ability metadata across sim, client, and server.

use crate::{AbilityId, HERO_CAPSULE_RADIUS, HeroId};

#[allow(dead_code)]
pub const MAX_DESCRIPTION_CHARS: usize = 150;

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
    description: "Every route leaves a stamp: every 4th basic or dashed attack deals +30% bonus damage and briefly reveals the struck target.",
    icon_slug: "pip-passive",
};

static KESTRAL_PASSIVE: PassiveMeta = PassiveMeta {
    name: "Ambush Lash",
    description: "Out of sight, first to strike: leaving bush or vaulting primes your next melee hit for +25 bonus damage and a 25% slow for 1.2s.",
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
    fn passive(&self) -> &'static PassiveMeta {
        &KESTRAL_PASSIVE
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
        tooltip: "Surge like a breaking prow, dashing 3m forward to slam enemies in your lane for heavy physical impact.",
        sound_cue: 0,
    },
    AbilityMeta {
        id: AbilityId::BrannGuardStance,
        telemetry_name: "brann_guard",
        metric_name: "brann_guard_stance",
        metric_index: 1,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("Self"),
        tooltip: "Brace behind hull-plate resolve, raising a temporary shield that absorbs incoming strikes.",
        sound_cue: 1,
    },
    AbilityMeta {
        id: AbilityId::BrannAnchorSweep,
        telemetry_name: "brann_sweep",
        metric_name: "brann_anchor_sweep",
        metric_index: 2,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("3.4 m arc"),
        tooltip: "Swing your heavy iron in a 3.4m arc, cleaving nearby foes and driving back the frontline.",
        sound_cue: 2,
    },
    AbilityMeta {
        id: AbilityId::BrannShockwave,
        telemetry_name: "brann_shockwave",
        metric_name: "brann_shockwave",
        metric_index: 3,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("7.25 m radius"),
        tooltip: "Drive the anchor into stone, unleashing a 7.25m seismic ring that batters every foe in reach.",
        sound_cue: 3,
    },
    AbilityMeta {
        id: AbilityId::SablePiercingShot,
        telemetry_name: "sable_shot",
        metric_name: "sable_piercing_shot",
        metric_index: 4,
        uses_ground_target: false,
        reach: AbilityReach::AttackRange("shot"),
        tooltip: "Loose a high-tension bolt that punches straight through every enemy lined in its path.",
        sound_cue: 4,
    },
    AbilityMeta {
        id: AbilityId::SableSidestep,
        telemetry_name: "sable_step",
        metric_name: "sable_sidestep",
        metric_index: 5,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("3 m dash"),
        tooltip: "Vault lightly off the leeward rail, dashing 3m to your right to slip incoming fire.",
        sound_cue: 5,
    },
    AbilityMeta {
        id: AbilityId::SableSnaringLine,
        telemetry_name: "sable_snare",
        metric_name: "sable_snaring_line",
        metric_index: 6,
        uses_ground_target: false,
        reach: AbilityReach::AttackRange("shot"),
        tooltip: "Thread a weighted line downrange, dealing damage and slowing the first enemy it binds.",
        sound_cue: 6,
    },
    AbilityMeta {
        id: AbilityId::SableVolley,
        telemetry_name: "sable_volley",
        metric_name: "sable_volley",
        metric_index: 7,
        uses_ground_target: false,
        reach: AbilityReach::AttackRange("fan"),
        tooltip: "Fan five feathered bolts across the wind, raking a wide cone with rapid piercing fire.",
        sound_cue: 7,
    },
    AbilityMeta {
        id: AbilityId::IoneArcingOrb,
        telemetry_name: "ione_orb",
        metric_name: "ione_arcing_orb",
        metric_index: 8,
        uses_ground_target: true,
        reach: AbilityReach::Fixed("16.5 m lob"),
        tooltip: "Arc a condensed thunderhead 16.5m to a target point, detonating in crackling lightning on impact.",
        sound_cue: 8,
    },
    AbilityMeta {
        id: AbilityId::IoneGroundSlow,
        telemetry_name: "ione_slow",
        metric_name: "ione_ground_slow",
        metric_index: 9,
        uses_ground_target: true,
        reach: AbilityReach::Fixed("16.5 m placement"),
        tooltip: "Call down a slick squall at 16.5m range, dragging at enemy footing while accelerating your bolts.",
        sound_cue: 9,
    },
    AbilityMeta {
        id: AbilityId::IoneShield,
        telemetry_name: "ione_shield",
        metric_name: "ione_shield",
        metric_index: 10,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("Self"),
        tooltip: "Wrap yourself in a humming gale-ward, absorbing incoming damage behind crackling air.",
        sound_cue: 10,
    },
    AbilityMeta {
        id: AbilityId::IoneStormZone,
        telemetry_name: "ione_storm",
        metric_name: "ione_storm_zone",
        metric_index: 11,
        uses_ground_target: true,
        reach: AbilityReach::Fixed("16.5 m placement"),
        tooltip: "Anchor a raging tempest within 16.5m, shocking enemies over time and supercharging your attacks.",
        sound_cue: 11,
    },
    AbilityMeta {
        id: AbilityId::PipFoldaway,
        telemetry_name: "pip_foldaway",
        metric_name: "pip_foldaway",
        metric_index: 12,
        uses_ground_target: true,
        reach: AbilityReach::Fixed("12 m placement"),
        tooltip: "Unfold a portable mail screen up to 12m away; aim at the frame and cast again to snap it home.",
        sound_cue: 1,
    },
    AbilityMeta {
        id: AbilityId::PipExpressRoute,
        telemetry_name: "pip_express_route",
        metric_name: "pip_express_route",
        metric_index: 13,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("4.5 m dash"),
        tooltip: "Jet 4.5m forward, threading your screen or shoving scenery to leave a haste-lined courier path.",
        sound_cue: 12,
    },
    AbilityMeta {
        id: AbilityId::PipParcelPost,
        telemetry_name: "pip_parcel_post",
        metric_name: "pip_parcel_post",
        metric_index: 14,
        uses_ground_target: false,
        reach: AbilityReach::AttackRange("shot"),
        tooltip: "Hurl a sealed parcel downrange to shield an ally, slow a foe, or shove heavy cover aside.",
        sound_cue: 13,
    },
    AbilityMeta {
        id: AbilityId::PipGrandOpening,
        telemetry_name: "pip_grand_opening",
        metric_name: "pip_grand_opening",
        metric_index: 15,
        uses_ground_target: true,
        reach: AbilityReach::Fixed("16.5 m placement"),
        tooltip: "Plant a bright guild banner up to 16.5m away, empowering allied pushes with steady windward vigor.",
        sound_cue: 11,
    },
    AbilityMeta {
        id: AbilityId::KestralBelayLine,
        telemetry_name: "kestral_belay_line",
        metric_name: "kestral_belay_line",
        metric_index: 16,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("16 m line"),
        tooltip: "Snap a taut 16m line to zip off walls, yank loose cover, or clash blades-first into a foe.",
        sound_cue: 6,
    },
    AbilityMeta {
        id: AbilityId::KestralCrossCut,
        telemetry_name: "kestral_cross_cut",
        metric_name: "kestral_cross_cut",
        metric_index: 17,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("3.8 m arc"),
        tooltip: "Reset your swing and carve a 3.8m crescent; blade sparks rebound cleanly off walls and cover.",
        sound_cue: 2,
    },
    AbilityMeta {
        id: AbilityId::KestralLeewardVault,
        telemetry_name: "kestral_leeward_vault",
        metric_name: "kestral_leeward_vault",
        metric_index: 18,
        uses_ground_target: false,
        reach: AbilityReach::Fixed("7.5 m vault"),
        tooltip: "Tumble 7.5m through the gale, vaulting low cover or slipping unseen into coastal brush.",
        sound_cue: 5,
    },
    AbilityMeta {
        id: AbilityId::KestralTempestMooring,
        telemetry_name: "kestral_tempest_mooring",
        metric_name: "kestral_tempest_mooring",
        metric_index: 19,
        uses_ground_target: true,
        reach: AbilityReach::Fixed("16.5 m placement"),
        tooltip: "Plant a capstan ring within 16.5m; foes crossing its taut mooring lines snap them for burst damage.",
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
