use skillratings::{
    Outcomes,
    weng_lin::{WengLinConfig, WengLinRating, weng_lin_two_teams},
};
use sqlx::PgConnection;
use uuid::Uuid;

pub const PLACEMENT_MATCHES: i32 = 10;

pub(crate) async fn current_season(conn: &mut PgConnection) -> sqlx::Result<i32> {
    sqlx::query_scalar(
        "WITH season AS (
            SELECT date_trunc('quarter', statement_timestamp() AT TIME ZONE 'UTC') AS starts
         )
         INSERT INTO campaign_seasons (id, starts_at, ends_at)
         SELECT (extract(year FROM starts) * 10 + extract(quarter FROM starts))::integer,
                starts AT TIME ZONE 'UTC',
                (starts + interval '3 months') AT TIME ZONE 'UTC'
         FROM season
         ON CONFLICT (id) DO UPDATE SET id = EXCLUDED.id
         RETURNING id",
    )
    .fetch_one(conn)
    .await
}

pub(crate) async fn finalize_seasons(conn: &mut PgConnection) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE campaign_seasons s SET finalized_at=now()
         WHERE s.finalized_at IS NULL AND s.ends_at <= now()
           AND NOT EXISTS (
               SELECT 1 FROM reservations r WHERE r.season_id=s.id
                 AND r.state IN ('ready', 'starting', 'assigned')
           )",
    )
    .execute(conn)
    .await?;
    Ok(())
}

pub(crate) async fn record_scores(
    conn: &mut PgConnection,
    match_id: Uuid,
    seats: &[Uuid],
    winner: i16,
) -> sqlx::Result<()> {
    let season: Option<i32> = sqlx::query_scalar("SELECT season_id FROM reservations WHERE id=$1")
        .bind(match_id)
        .fetch_one(&mut *conn)
        .await?;
    let Some(season) = season else {
        return Ok(());
    };
    let initial = WengLinRating::new();
    let ratings: Vec<(f64, f64, i32)> = sqlx::query_as(
        "SELECT coalesce(s.rating,$3), coalesce(s.uncertainty,$4), coalesce(s.score,0)
         FROM unnest($2::uuid[]) WITH ORDINALITY AS seat(player_id, position)
         LEFT JOIN campaign_standings s ON s.season_id=$1 AND s.player_id=seat.player_id
         ORDER BY seat.position",
    )
    .bind(season)
    .bind(seats)
    .bind(initial.rating)
    .bind(initial.uncertainty)
    .fetch_all(&mut *conn)
    .await?;
    let previous: Vec<_> = ratings
        .iter()
        .map(|&(rating, uncertainty, _)| WengLinRating {
            rating,
            uncertainty,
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
        sqlx::query(
            "INSERT INTO campaign_standings
                 (season_id,player_id,rating,uncertainty,score,wins,losses)
             VALUES ($1,$2,$3,$4,$5,$6,$7)
             ON CONFLICT (season_id,player_id) DO UPDATE SET
                 rating=EXCLUDED.rating, uncertainty=EXCLUDED.uncertainty, score=EXCLUDED.score,
                 wins=campaign_standings.wins+EXCLUDED.wins,
                 losses=campaign_standings.losses+EXCLUDED.losses",
        )
        .bind(season)
        .bind(player)
        .bind(rating.rating)
        .bind(rating.uncertainty)
        .bind(score)
        .bind(won)
        .bind(1 - won)
        .execute(&mut *conn)
        .await?;
        sqlx::query(
            "INSERT INTO campaign_score_changes (match_id,player_id,score_before,score_after)
             VALUES ($1,$2,$3,$4)",
        )
        .bind(match_id)
        .bind(player)
        .bind(ratings[index].2)
        .bind(score)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}
