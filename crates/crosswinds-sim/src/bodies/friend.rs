use crate::{CombatBody, Combatant, Hurtbox};

use super::Team;

/// A participant with a team that can be checked against a viewer or actor's team.
pub trait Friend {
    fn team(&self) -> Team;

    fn is_friend_of(&self, team: Team) -> bool {
        self.team() == team
    }
}

impl<T: CombatBody + ?Sized> Friend for T {
    fn team(&self) -> Team {
        self.combatant().team()
    }
}

impl Friend for Combatant {
    fn team(&self) -> Team {
        (*self).team()
    }
}

impl Friend for Hurtbox {
    fn team(&self) -> Team {
        self.team
    }
}
