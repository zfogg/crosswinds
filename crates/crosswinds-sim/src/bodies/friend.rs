use crate::{CombatBody, Combatant, Hurtbox};

use super::{Allegiance, Team};

/// A participant with an allegiance that can be checked against a viewer or actor's team.
pub trait Friend {
    fn allegiance(&self) -> Allegiance;

    fn team_opt(&self) -> Option<Team> {
        self.allegiance().team()
    }

    /// Backwards-compatible team accessor for team-aligned callers.
    ///
    /// Panics if called on a [`Allegiance::Neutral`] participant; prefer [`Friend::team_opt`]
    /// or [`Friend::allegiance`].
    fn team(&self) -> Team {
        self.allegiance()
            .team()
            .expect("neutral participant has no team")
    }

    fn is_friend_of(&self, team: Team) -> bool {
        self.allegiance().is_friend_of(team)
    }
}

impl<T: CombatBody + ?Sized> Friend for T {
    fn allegiance(&self) -> Allegiance {
        self.combatant().allegiance()
    }
}

impl Friend for Combatant {
    fn allegiance(&self) -> Allegiance {
        (*self).allegiance()
    }
}

impl Friend for Hurtbox {
    fn allegiance(&self) -> Allegiance {
        self.allegiance
    }
}

impl Friend for Allegiance {
    fn allegiance(&self) -> Allegiance {
        *self
    }
}

impl Friend for Team {
    fn allegiance(&self) -> Allegiance {
        Allegiance::Team(*self)
    }
}
