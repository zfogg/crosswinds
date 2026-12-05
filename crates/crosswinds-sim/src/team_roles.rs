use crate::{HeroInstanceId, Team};

/// The stable order of five seats on each team.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TeamRole {
    Top,
    Jungler,
    Mid,
    Support,
    Adc,
}

impl TeamRole {
    pub const ALL: [Self; 5] = [
        Self::Top,
        Self::Jungler,
        Self::Mid,
        Self::Support,
        Self::Adc,
    ];

    pub fn from_number(number: u8) -> Option<Self> {
        Self::ALL.get(usize::from(number.checked_sub(1)?)).copied()
    }

    pub const fn number(self) -> u8 {
        self as u8 + 1
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Top => "Top",
            Self::Jungler => "Jungler",
            Self::Mid => "Mid",
            Self::Support => "Support",
            Self::Adc => "ADC",
        }
    }

    pub const fn hero(self, team: Team) -> HeroInstanceId {
        let offset = match team {
            Team::Tide => 0,
            Team::Gale => CAMPAIGN_TEAM_SIZE as u8,
        };
        HeroInstanceId(offset + self as u8)
    }
}

pub const CAMPAIGN_TEAM_SIZE: usize = TeamRole::ALL.len();

impl HeroInstanceId {
    pub fn team_role(self) -> Option<(Team, TeamRole)> {
        let index = usize::from(self.0);
        let team = *[Team::Tide, Team::Gale].get(index / CAMPAIGN_TEAM_SIZE)?;
        Some((team, TeamRole::ALL[index % CAMPAIGN_TEAM_SIZE]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_numbers_are_team_local_and_have_stable_seats() {
        for team in [Team::Tide, Team::Gale] {
            for (index, role) in TeamRole::ALL.into_iter().enumerate() {
                let number = index as u8 + 1;
                assert_eq!(role.number(), number);
                assert_eq!(TeamRole::from_number(number), Some(role));
                assert_eq!(role.hero(team).team_role(), Some((team, role)));
            }
        }
        assert_eq!(TeamRole::from_number(0), None);
        assert_eq!(TeamRole::from_number(6), None);
        assert_eq!(HeroInstanceId(10).team_role(), None);
    }
}
