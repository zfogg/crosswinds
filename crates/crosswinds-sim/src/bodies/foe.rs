use super::{Team, friend::Friend};

/// A participant is a foe from a team's perspective when it is not friendly to that team
/// (including opposing teams and [`super::Allegiance::Neutral`] actors).
pub trait Foe: Friend {
    fn is_foe_of(&self, team: Team) -> bool {
        !self.is_friend_of(team)
    }
}

impl<T: Friend + ?Sized> Foe for T {}
