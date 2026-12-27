use crosswinds_protocol::TEAM_SIZE;
use serde::{Deserialize, Serialize};
use skillratings::{
    Outcomes,
    weng_lin::{WengLinConfig, WengLinRating, weng_lin_two_teams},
};

use crate::teammates::TeamEffect;

pub const MATCH_SIZE: usize = TEAM_SIZE * 2;
const PRIOR_GAMES: f64 = 8.0;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct RoleRating {
    pub rating: f64,
    pub uncertainty: f64,
    pub games: i64,
}

pub fn effective(overall: WengLinRating, history: Option<RoleRating>) -> WengLinRating {
    let prior = prior(overall);
    let Some(history) = history else { return prior };
    let games = history.games.max(0) as f64;
    let weight = games / (games + PRIOR_GAMES);
    WengLinRating {
        rating: prior.rating + weight * (history.rating - prior.rating),
        uncertainty: ((1.0 - weight) * prior.uncertainty.powi(2)
            + weight * history.uncertainty.powi(2))
        .sqrt(),
    }
}

pub fn prior(overall: WengLinRating) -> WengLinRating {
    WengLinRating {
        rating: overall.rating,
        uncertainty: overall.uncertainty.max(WengLinRating::new().uncertainty),
    }
}

pub fn update(ratings: &[WengLinRating; MATCH_SIZE], winner: i16) -> [WengLinRating; MATCH_SIZE] {
    update_with_teammates(ratings, winner, [TeamEffect::default(); 2])
}

pub(crate) fn update_with_teammates(
    ratings: &[WengLinRating; MATCH_SIZE],
    winner: i16,
    teams: [TeamEffect; 2],
) -> [WengLinRating; MATCH_SIZE] {
    let outcome = if winner == 0 {
        Outcomes::WIN
    } else {
        Outcomes::LOSS
    };
    let adjusted = with_teammates(ratings, teams);
    let (tide, gale) = weng_lin_two_teams(
        &adjusted[..TEAM_SIZE],
        &adjusted[TEAM_SIZE..],
        &outcome,
        &WengLinConfig::default(),
    );
    std::array::from_fn(|seat| {
        let role = seat % TEAM_SIZE;
        let team = seat / TEAM_SIZE;
        let post = if team == 0 { tide[role] } else { gale[role] };
        let weight = teams[team].weights[role];
        let before = ratings[seat];
        WengLinRating {
            rating: before.rating + weight * (post.rating - adjusted[seat].rating),
            uncertainty: (before.uncertainty.powi(2) * (1.0 - weight)
                + post.uncertainty.powi(2) * weight)
                .sqrt(),
        }
    })
}

pub(crate) fn with_teammates(
    ratings: &[WengLinRating; MATCH_SIZE],
    teams: [TeamEffect; 2],
) -> [WengLinRating; MATCH_SIZE] {
    let mut adjusted = *ratings;
    for (team, seats) in adjusted
        .as_chunks_mut::<TEAM_SIZE>()
        .0
        .iter_mut()
        .enumerate()
    {
        let team_ratings = *seats;
        *seats = teams[team].adjust(team_ratings);
    }
    adjusted
}

pub fn update_roles(
    overall: &[WengLinRating; MATCH_SIZE],
    history: &[Option<RoleRating>; MATCH_SIZE],
    winner: i16,
) -> [RoleRating; MATCH_SIZE] {
    update_roles_with_teammates(overall, history, winner, [TeamEffect::default(); 2])
}

pub(crate) fn update_roles_with_teammates(
    overall: &[WengLinRating; MATCH_SIZE],
    history: &[Option<RoleRating>; MATCH_SIZE],
    winner: i16,
    teams: [TeamEffect; 2],
) -> [RoleRating; MATCH_SIZE] {
    let ratings = std::array::from_fn(|i| {
        history[i].map_or_else(
            || prior(overall[i]),
            |role| WengLinRating {
                rating: role.rating,
                uncertainty: role.uncertainty,
            },
        )
    });
    let updated = update_with_teammates(&ratings, winner, teams);
    std::array::from_fn(|i| RoleRating {
        rating: updated[i].rating,
        uncertainty: updated[i].uncertainty,
        games: history[i].map_or(1, |role| role.games + 1),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfamiliar_roles_inherit_overall_skill_with_more_uncertainty() {
        let overall = WengLinRating {
            rating: 40.0,
            uncertainty: 2.0,
        };
        let cold = effective(overall, None);
        assert_eq!(cold.rating, overall.rating);
        assert!(cold.uncertainty > overall.uncertainty);

        let early = RoleRating {
            rating: 20.0,
            uncertainty: 4.0,
            games: 1,
        };
        let veteran = RoleRating { games: 80, ..early };
        let early = effective(overall, Some(early));
        let veteran = effective(overall, Some(veteran));
        assert!(20.0 < veteran.rating && veteran.rating < early.rating && early.rating < 40.0);
        assert!(4.0 < veteran.uncertainty && veteran.uncertainty < early.uncertainty);
    }

    #[test]
    fn updating_roles_uses_existing_history_or_the_pre_match_prior() {
        let overall = [WengLinRating::new(); MATCH_SIZE];
        let mut history = [None; MATCH_SIZE];
        history[1] = Some(RoleRating {
            rating: 30.0,
            uncertainty: 3.0,
            games: 12,
        });
        let updated = update_roles(&overall, &history, 1);
        assert_eq!(updated[0].games, 1);
        assert_eq!(updated[1].games, 13);
        assert!(updated[0].rating < 25.0);
        assert!(updated[1].rating < 30.0);
        assert!(updated[TEAM_SIZE].rating > 25.0);
    }
}
