use super::{Team, friend::Friend};

/// A participant is a foe from the opposing team's perspective.
pub trait Foe: Friend {
    fn is_foe_of(&self, team: Team) -> bool {
        !self.is_friend_of(team)
    }
}

impl<T: Friend + ?Sized> Foe for T {}
