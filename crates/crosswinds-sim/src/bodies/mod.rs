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
    HERO_RESPAWN_SECONDS, HeroDefinition, HeroId, HeroInstanceId, HeroState, HeroStats, Player,
    StatusEffect,
};
pub use relationships::*;
pub use towers::{TOWER_RADIUS, Tower, TowerLine};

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
