//! Match bodies and their team relationships.

use serde::{Deserialize, Serialize};

pub mod foe;
pub mod friend;
pub mod minions;
pub mod player;
mod relationships;
pub mod towers;

pub use foe::Foe;
pub use friend::Friend;
pub use minions::geometry as minion_geometry;
pub use minions::{CORE_RADIUS, MINION_RADIUS, Minion, MinionKind};
pub use player::{
    AbilityDefinition, AbilityId, AbilityRank, AbilityState, BasicWindupView, CORE_HEAL_RADIUS,
    HERO_RESPAWN_SECONDS, HeroDefinition, HeroId, HeroInstanceId, HeroState, HeroStats,
    MAX_HERO_LEVEL, Player, StatusEffect,
};
pub use relationships::*;
pub use towers::{TOWER_RADIUS, Tower, TowerLine};

/// A body whose movement speed can be temporarily reduced.
pub trait Slowable {
    /// Apply a slow (`multiplier` in `(0.0, 1.0)`) for `duration` seconds.
    /// Returns `true` if a new or stronger slow was applied.
    fn apply_slow(&mut self, multiplier: f32, duration: f32) -> bool;
    fn is_slowed(&self) -> bool;
    fn slow_multiplier(&self) -> f32;
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum Team {
    Tide,
    Gale,
}

impl Team {
    pub fn opponent(self) -> Self {
        match self {
            Self::Tide => Self::Gale,
            Self::Gale => Self::Tide,
        }
    }
}
