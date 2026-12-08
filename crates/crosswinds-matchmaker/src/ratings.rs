use crosswinds_protocol::TEAM_SIZE;
use serde::{Deserialize, Serialize};
use skillratings::{
    Outcomes,
    weng_lin::{WengLinConfig, WengLinRating, weng_lin_two_teams},
};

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
    let outcome = if winner == 0 {
        Outcomes::WIN
    } else {
        Outcomes::LOSS
    };
    let (tide, gale) = weng_lin_two_teams(
        &ratings[..TEAM_SIZE],
        &ratings[TEAM_SIZE..],
        &outcome,
        &WengLinConfig::default(),
    );
    std::array::from_fn(|seat| {
        if seat < TEAM_SIZE {
            tide[seat]
        } else {
            gale[seat - TEAM_SIZE]
        }
    })
}

pub fn update_roles(
    overall: &[WengLinRating; MATCH_SIZE],
    history: &[Option<RoleRating>; MATCH_SIZE],
    winner: i16,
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
    let updated = update(&ratings, winner);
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
