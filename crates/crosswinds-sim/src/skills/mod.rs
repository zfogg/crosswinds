//! Shared hero skill metadata, kits, and typed 3D delivery / damage shapes.

use std::fmt;

use serde::{Deserialize, Serialize};

pub mod hero_kit;

pub use hero_kit::{
    ABILITY_META, AbilityMeta, AttackStyle, HeroKit, PassiveMeta, SkillId, SkillType,
};

/// 3D spatial delivery / damage shape of a hero skill.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum SkillShape {
    /// Forward or lateral body dash.
    Dash,
    /// Self-targeted defensive buff or shield.
    SelfShield,
    /// Sweeping melee crescent arc in front of the hero.
    ArcSlash,
    /// Radial shockwave ring expanding around the hero.
    RingArea,
    /// Straight-line projectile shot.
    LineShot,
    /// Multi-projectile cone/fan spread.
    FanArea,
    /// High-arcing lobbed projectile to a ground point.
    ArcShot,
    /// Ground-targeted slowing area zone.
    SlowZone,
    /// Ground-targeted damage-over-time area zone.
    DamageZone,
    /// Ground-targeted allied buff aura zone.
    BuffZone,
    /// Ground-targeted enemy debuff area zone.
    DebuffZone,
    /// Ground-targeted zone that simultaneously buffs allies and debuffs enemies.
    BuffDebuffZone,
    /// Deployed physical terrain / movable cover placed in 3D space.
    DeployTerrain,
    /// Taut grapple / tether line shot.
    GrappleLine,
    /// Airborne leap / vault clearing low cover.
    VaultLeap,
    /// Ground-targeted perimeter ring trap.
    RingTrap,
}

impl SkillShape {
    /// Every defined 3D skill shape variant, for exhaustive UI and test checks.
    pub const ALL: [Self; 16] = [
        Self::Dash,
        Self::SelfShield,
        Self::ArcSlash,
        Self::RingArea,
        Self::LineShot,
        Self::FanArea,
        Self::ArcShot,
        Self::SlowZone,
        Self::DamageZone,
        Self::BuffZone,
        Self::DebuffZone,
        Self::BuffDebuffZone,
        Self::DeployTerrain,
        Self::GrappleLine,
        Self::VaultLeap,
        Self::RingTrap,
    ];

    /// Plain-English 3D shape label rendered in UI cards and tooltips.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dash => "dash",
            Self::SelfShield => "self",
            Self::ArcSlash => "arc slash",
            Self::RingArea => "ring area",
            Self::LineShot => "line shot",
            Self::FanArea => "fan area",
            Self::ArcShot => "arc shot",
            Self::SlowZone => "slow zone",
            Self::DamageZone => "damage zone",
            Self::BuffZone => "buff zone",
            Self::DebuffZone => "debuff zone",
            Self::BuffDebuffZone => "buff+debuff zone",
            Self::DeployTerrain => "deploy terrain",
            Self::GrappleLine => "grapple line",
            Self::VaultLeap => "vault leap",
            Self::RingTrap => "ring trap",
        }
    }
}

impl AsRef<str> for SkillShape {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for SkillShape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Typed 3D delivery shape paired with its range or extra detail for UI display.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum AbilityReach {
    /// Fixed 3D shape with a static parenthesized detail (e.g. `"3 m"`, `"16.5 m"`, `"shield"`).
    Fixed {
        shape: SkillShape,
        detail: &'static str,
    },
    /// 3D shape whose range tracks the hero's `attack_range` (e.g. `line shot (18 m)`).
    AttackRange(SkillShape),
}

impl AbilityReach {
    pub const fn fixed(shape: SkillShape, detail: &'static str) -> Self {
        Self::Fixed { shape, detail }
    }

    pub const fn shape(self) -> SkillShape {
        match self {
            Self::Fixed { shape, .. } | Self::AttackRange(shape) => shape,
        }
    }

    /// Formats the reach as `<shape> (<detail>)`, e.g. `line shot (18 m)`.
    pub fn label(self, attack_range: f32) -> String {
        match self {
            Self::Fixed { shape, detail } => format!("{shape} ({detail})"),
            Self::AttackRange(shape) => format!("{shape} ({attack_range} m)"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_skill_shape_has_a_non_empty_ui_label_and_ability_reach_formats_in_parens() {
        for shape in SkillShape::ALL {
            let label = shape.as_str();
            assert!(!label.is_empty());
            assert_eq!(shape.to_string(), label);
            assert_eq!(shape.as_ref(), label);
            assert_eq!(
                AbilityReach::fixed(shape, "12 m").label(18.0),
                format!("{label} (12 m)")
            );
            assert_eq!(
                AbilityReach::AttackRange(shape).label(18.0),
                format!("{label} (18 m)")
            );
        }

        for meta in ABILITY_META {
            let formatted = meta.reach.label(18.0);
            assert!(
                formatted.starts_with(meta.reach.shape().as_str()),
                "unexpected prefix for {:?}: {formatted}",
                meta.id
            );
            assert!(
                formatted.contains(" (") && formatted.ends_with(')'),
                "expected '<shape> (<detail>)' for {:?}: {formatted}",
                meta.id
            );
        }
    }
}
