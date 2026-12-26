use crosswinds_db::queries::ladder as q;
use skillratings::{
    Outcomes,
    weng_lin::{WengLinConfig, WengLinRating, weng_lin_two_teams},
};
use uuid::Uuid;

use crate::db_exec::{DbResult, DbTx, traced, traced_opt};

pub const PLACEMENT_MATCHES: i32 = 10;

pub(crate) async fn current_season(tx: &mut DbTx<'_>) -> DbResult<i32> {
    Ok(traced(
        "ensure_current_campaign_season",
        "INSERT INTO campaign_seasons (id, starts_at, ends_at) ... ON CONFLICT (id) DO UPDATE SET id = EXCLUDED.id RETURNING id",
        0,
        || async {
            let stmt = q::ensure_current_campaign_season();
            stmt.bind(&**tx).one().await
        },
    )
    .await?)
}

pub(crate) async fn finalize_seasons(tx: &mut DbTx<'_>) -> DbResult<()> {
    traced(
        "finalize_expired_campaign_seasons",
        "UPDATE campaign_seasons s SET finalized_at = now() WHERE s.finalized_at IS NULL AND s.ends_at <= now() AND NOT EXISTS (...)",
        0,
        || async {
            let stmt = q::finalize_expired_campaign_seasons();
            stmt.bind(&**tx).await
        },
    )
    .await?;
    Ok(())
}

pub(crate) async fn record_scores(
    tx: &mut DbTx<'_>,
    match_id: Uuid,
    seats: &[Uuid],
    winner: i16,
) -> DbResult<()> {
    let season: Option<i32> = traced_opt(
        "get_reservation_season",
        "SELECT season_id FROM reservations WHERE id = $1",
        1,
        || async {
            let stmt = q::get_reservation_season();
            stmt.bind(&**tx, &match_id).opt().await
        },
    )
    .await?
    .flatten();
    let Some(season) = season else {
        return Ok(());
    };
    let initial = WengLinRating::new();
    let rows = traced(
        "list_season_ratings_for_seats",
        "SELECT coalesce(s.rating, $1)::float8, coalesce(s.uncertainty, $2)::float8, coalesce(s.score, 0)::integer FROM unnest($3::uuid[]) WITH ORDINALITY AS seat(player_id, position) LEFT JOIN campaign_standings s ON s.season_id = $4 AND s.player_id = seat.player_id ORDER BY seat.position",
        4,
        || async {
            let stmt = q::list_season_ratings_for_seats();
            stmt.bind(&**tx, &initial.rating, &initial.uncertainty, &seats, &season)
                .all()
                .await
        },
    )
    .await?;
    let previous: Vec<_> = rows
        .iter()
        .map(|row| WengLinRating {
            rating: row.rating,
            uncertainty: row.uncertainty,
        })
        .collect();
    let (tide, gale) = weng_lin_two_teams(
        &previous[..5],
        &previous[5..],
        if winner == 0 {
            &Outcomes::WIN
        } else {
            &Outcomes::LOSS
        },
        &WengLinConfig::default(),
    );
    for (index, (&player, rating)) in seats.iter().zip(tide.into_iter().chain(gale)).enumerate() {
        let won = i32::from((index < 5) == (winner == 0));
        let losses = 1 - won;
        let score = ((rating.rating - 3.0 * rating.uncertainty) * 100.0).round() as i32;
        traced(
            "upsert_campaign_standing",
            "INSERT INTO campaign_standings (season_id, player_id, rating, uncertainty, score, wins, losses) VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (season_id, player_id) DO UPDATE SET ...",
            7,
            || async {
                let stmt = q::upsert_campaign_standing();
                stmt.bind(
                    &**tx,
                    &season,
                    &player,
                    &rating.rating,
                    &rating.uncertainty,
                    &score,
                    &won,
                    &losses,
                )
                .await
            },
        )
        .await?;
        traced(
            "insert_campaign_score_change",
            "INSERT INTO campaign_score_changes (match_id, player_id, score_before, score_after) VALUES ($1, $2, $3, $4)",
            4,
            || async {
                let stmt = q::insert_campaign_score_change();
                stmt.bind(&**tx, &match_id, &player, &rows[index].score, &score)
                    .await
            },
        )
        .await?;
    }
    Ok(())
}
