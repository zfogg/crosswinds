//! Match bodies and their team relationships.

use serde::{Deserialize, Serialize};

pub mod foe;
pub mod friend;
pub mod minions;
pub mod neutral;
pub mod player;
mod relationships;
pub mod towers;

pub use foe::Foe;
pub use friend::Friend;
pub use minions::geometry as minion_geometry;
pub use minions::{CORE_RADIUS, MINION_RADIUS, Minion, MinionKind};
pub use neutral::{
    BossTelegraph, BossTelegraphKind, CampLifecycle, CampState, CampTimerStatus, CampTimerView,
    CampaignBarge, NeutralProfile, NeutralUnit,
};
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

#[derive(Clone, Copy, Debug, Deserialize, Hash, Serialize, PartialEq, Eq)]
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

/// Faction membership for combatants, hurtboxes, and ground areas.
///
/// `Neutral` actors (such as jungle camps or unowned scenery) are hostile to both
/// `Team::Tide` and `Team::Gale`.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum Allegiance {
    Team(Team),
    Neutral,
}

impl From<Team> for Allegiance {
    fn from(team: Team) -> Self {
        Self::Team(team)
    }
}

impl Allegiance {
    pub const fn team(self) -> Option<Team> {
        match self {
            Self::Team(team) => Some(team),
            Self::Neutral => None,
        }
    }

    pub const fn is_friend_of(self, viewer: Team) -> bool {
        match self {
            Self::Team(team) => matches!(
                (team, viewer),
                (Team::Tide, Team::Tide) | (Team::Gale, Team::Gale)
            ),
            Self::Neutral => false,
        }
    }

    pub const fn is_hostile_to(self, viewer: Team) -> bool {
        !self.is_friend_of(viewer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allegiance_treats_neutral_as_hostile_to_both_teams() {
        assert!(Allegiance::Team(Team::Tide).is_friend_of(Team::Tide));
        assert!(!Allegiance::Team(Team::Tide).is_friend_of(Team::Gale));
        assert!(Allegiance::Team(Team::Tide).is_hostile_to(Team::Gale));
        assert_eq!(Allegiance::Team(Team::Gale).team(), Some(Team::Gale));

        assert_eq!(Allegiance::Neutral.team(), None);
        assert!(!Allegiance::Neutral.is_friend_of(Team::Tide));
        assert!(!Allegiance::Neutral.is_friend_of(Team::Gale));
        assert!(Allegiance::Neutral.is_hostile_to(Team::Tide));
        assert!(Allegiance::Neutral.is_hostile_to(Team::Gale));
        assert!(Allegiance::Neutral.is_foe_of(Team::Tide));
        assert!(Allegiance::Neutral.is_foe_of(Team::Gale));
    }
}
