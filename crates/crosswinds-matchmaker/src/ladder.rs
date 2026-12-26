use skillratings::{
    Outcomes,
    weng_lin::{WengLinConfig, WengLinRating, weng_lin_two_teams},
};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::db::ladder as q;

pub const PLACEMENT_MATCHES: i32 = 10;

pub(crate) async fn current_season(conn: &mut PgConnection) -> sqlx::Result<i32> {
    q::ensure_current_campaign_season(conn).await
}

pub(crate) async fn finalize_seasons(conn: &mut PgConnection) -> sqlx::Result<()> {
    q::finalize_expired_campaign_seasons(conn).await
}

pub(crate) async fn record_scores(
    conn: &mut PgConnection,
    match_id: Uuid,
    seats: &[Uuid],
    winner: i16,
) -> sqlx::Result<()> {
    let season: Option<i32> = q::get_reservation_season(&mut *conn, match_id).await?;
    let Some(season) = season else {
        return Ok(());
    };
    let initial = WengLinRating::new();
    let rows = q::list_season_ratings_for_seats(
        &mut *conn,
        season,
        seats,
        initial.rating,
        initial.uncertainty,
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
        let score = ((rating.rating - 3.0 * rating.uncertainty) * 100.0).round() as i32;
        q::upsert_campaign_standing(
            &mut *conn,
            season,
            player,
            rating.rating,
            rating.uncertainty,
            score,
            won,
            1 - won,
        )
        .await?;
        q::insert_campaign_score_change(&mut *conn, match_id, player, rows[index].score, score)
            .await?;
    }
    Ok(())
}
