use std::time::Duration;

use crosswinds_matchmaker::pairing::{Pairing, Ticket};
use gotel::opentelemetry::{
    KeyValue,
    metrics::{Counter, Gauge, Histogram, Meter},
};
use sqlx::PgPool;

pub(crate) struct QueueStatistics {
    tickets: Gauge<u64>,
    rating_span: Gauge<f64>,
    reservations: Counter<u64>,
    win_odds_gap: Histogram<f64>,
    max_ping: Histogram<u64>,
    max_wait: Histogram<u64>,
    roles: Counter<u64>,
    parties: Histogram<u64>,
}

impl QueueStatistics {
    pub(crate) fn new(meter: &Meter) -> Self {
        Self {
            tickets: meter.u64_gauge("queue.waiting.tickets_by_size").build(),
            rating_span: meter.f64_gauge("queue.waiting.rating_span").build(),
            reservations: meter.u64_counter("queue.reservation.attempts").build(),
            win_odds_gap: meter
                .f64_histogram("queue.reservation.win_odds_gap")
                .with_boundaries(vec![0.01, 0.025, 0.05, 0.075, 0.1, 0.15, 0.25, 0.5])
                .build(),
            max_ping: meter
                .u64_histogram("queue.reservation.max_ping")
                .with_unit("ms")
                .build(),
            max_wait: meter
                .u64_histogram("queue.reservation.max_wait")
                .with_unit("s")
                .build(),
            roles: meter
                .u64_counter("queue.reservation.role_assignments")
                .build(),
            parties: meter
                .u64_histogram("queue.reservation.tickets_per_match")
                .build(),
        }
    }

    pub(crate) fn waiting(&self, tickets: &[Ticket]) {
        let (sizes, spread) = population(tickets);
        for (index, count) in sizes.into_iter().enumerate() {
            self.tickets
                .record(count, &[KeyValue::new("ticket.size", (index + 1) as i64)]);
        }
        self.rating_span.record(spread, &[]);
    }

    pub(crate) fn reservation(&self, pair: &Pairing, outcome: &'static str, policy: &'static str) {
        let policy = KeyValue::new("policy", policy);
        self.reservations
            .add(1, &[policy.clone(), KeyValue::new("outcome", outcome)]);
        if outcome != "reserved" {
            return;
        }
        let attrs = [policy.clone()];
        self.win_odds_gap
            .record((pair.tide_win_odds - 0.5).abs(), &attrs);
        self.max_ping.record(u64::from(pair.max_ping_ms), &attrs);
        self.max_wait.record(
            pair.waits_secs.into_iter().max().unwrap_or(0).max(0) as u64,
            &attrs,
        );
        self.parties.record(pair.tickets.len() as u64, &attrs);

        let primary = pair.primary_roles;
        let secondary = pair.secondary_roles;
        let other = pair.seats.len().saturating_sub(primary + secondary);
        for (preference, count) in [
            ("primary", primary),
            ("secondary", secondary),
            ("other", other),
        ] {
            if count > 0 {
                self.roles.add(
                    count as u64,
                    &[policy.clone(), KeyValue::new("role.preference", preference)],
                );
            }
        }
    }
}

fn population(tickets: &[Ticket]) -> ([u64; 5], f64) {
    let mut sizes = [0; 5];
    let mut bounds: Option<(f64, f64)> = None;
    for ticket in tickets {
        if let Some(size) = ticket
            .players
            .len()
            .checked_sub(1)
            .and_then(|index| sizes.get_mut(index))
        {
            *size += 1;
        }
        for player in &ticket.players {
            if player.rating.is_finite() {
                let (min, max) = bounds.unwrap_or((player.rating, player.rating));
                bounds = Some((min.min(player.rating), max.max(player.rating)));
            }
        }
    }
    (sizes, bounds.map_or(0.0, |(min, max)| max - min))
}

#[derive(sqlx::FromRow)]
struct Standings {
    rated_players: i64,
    active_players: i64,
    matches_today: i64,
    median_rating: Option<f64>,
    central_spread: Option<f64>,
    tide_win_fraction: Option<f64>,
}

// Measure recently completed ranked matches and ratings for players with
// recorded role history. Player IDs stay inside the SQL query.
async fn standings(pool: &PgPool) -> sqlx::Result<Standings> {
    sqlx::query_as(
        r"
        WITH recent AS MATERIALIZED (
            SELECT seats, winning_team, recorded_at
            FROM match_results
            WHERE recorded_at >= now() - interval '7 days'
        ), today AS (
            SELECT count(*) AS matches, avg((winning_team = 0)::int)::float8 AS tide_win_fraction
            FROM recent
            WHERE recorded_at >= now() - interval '24 hours'
        ), ratings AS (
            SELECT count(*) AS rated_players,
                   percentile_cont(0.5) WITHIN GROUP (ORDER BY p.rating) AS median_rating,
                   percentile_cont(0.9) WITHIN GROUP (ORDER BY p.rating) -
                       percentile_cont(0.1) WITHIN GROUP (ORDER BY p.rating) AS central_spread
            FROM players p
            WHERE EXISTS (SELECT 1 FROM player_role_ratings r WHERE r.player_id = p.id)
        )
        SELECT ratings.rated_players, today.matches AS matches_today, ratings.median_rating,
               ratings.central_spread, today.tide_win_fraction,
               (SELECT count(DISTINCT player_id)
                FROM recent CROSS JOIN LATERAL unnest(recent.seats) AS entrant(player_id)) AS active_players
        FROM today CROSS JOIN ratings
        ",
    )
    .fetch_one(pool)
    .await
}

pub(crate) async fn observe_leaderboard(pool: &PgPool) {
    let Some(meter) = gotel::process::meter("crosswinds") else {
        return std::future::pending::<()>().await;
    };
    let population = meter.u64_gauge("leaderboard.rated_players").build();
    let active = meter.u64_gauge("leaderboard.active_players_7d").build();
    let matches = meter.u64_gauge("leaderboard.matches_24h").build();
    let median = meter.f64_gauge("leaderboard.rating.median").build();
    let spread = meter.f64_gauge("leaderboard.rating.central_spread").build();
    let win_fraction = meter.f64_gauge("leaderboard.tide_win_fraction_24h").build();
    let mut interval = tokio::time::interval(Duration::from_secs(300));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        let survey = gotel::process::Span::start("leaderboard.sample");
        let row = match tokio::time::timeout(Duration::from_secs(3), standings(pool)).await {
            Ok(Ok(row)) => row,
            Ok(Err(_)) => {
                crosswinds_matchmaker::finish_span!(
                    survey,
                    "leaderboard.sample",
                    "failed",
                    Some("db.leaderboard_query")
                );
                continue;
            }
            Err(_) => {
                crosswinds_matchmaker::finish_span!(
                    survey,
                    "leaderboard.sample",
                    "failed",
                    Some("db.leaderboard_timeout")
                );
                continue;
            }
        };
        survey.finish("sampled", None);
        population.record(row.rated_players as u64, &[]);
        active.record(row.active_players as u64, &[]);
        matches.record(row.matches_today as u64, &[]);
        if let Some(value) = row.median_rating {
            median.record(value, &[]);
        }
        if let Some(value) = row.central_spread {
            spread.record(value, &[]);
        }
        if let Some(value) = row.tide_win_fraction {
            win_fraction.record(value, &[]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn postgres_leaderboard_distinguishes_ranked_population_and_recent_activity()
    -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        crate::test_database::run(|pool| async move {
            sqlx::query(
                "INSERT INTO players (id, credential, rating)
                 SELECT ('00000000-0000-0000-0000-' || lpad(n::text, 12, '0'))::uuid,
                        convert_to(n::text, 'UTF8'), 10 + n * 10
                 FROM generate_series(1, 11) AS n",
            ).execute(&pool).await?;
            sqlx::query(
                "INSERT INTO player_role_ratings (player_id, role, rating, uncertainty, games)
                 SELECT id, 1, rating, 5, 1 FROM players WHERE rating IN (20, 30)",
            ).execute(&pool).await?;
            sqlx::query(
                "INSERT INTO reservations (id, region, deadline, state)
                 VALUES ('00000000-0000-0000-0001-000000000001', 'local', 0, 'finished'),
                        ('00000000-0000-0000-0001-000000000002', 'local', 0, 'finished')",
            ).execute(&pool).await?;
            sqlx::query(
                "INSERT INTO match_results (match_id, winning_team, recorded_at, seats)
                 SELECT id, CASE WHEN id::text LIKE '%001' THEN 0 ELSE 1 END,
                        CASE WHEN id::text LIKE '%001' THEN now() ELSE now() - interval '2 days' END,
                        (SELECT array_agg(id ORDER BY id) FROM players WHERE rating <= 110)
                 FROM reservations",
            ).execute(&pool).await?;
            let row = standings(&pool).await?;
            assert_eq!((row.rated_players, row.active_players, row.matches_today), (2, 10, 1));
            assert_eq!((row.median_rating, row.central_spread, row.tide_win_fraction), (Some(25.0), Some(8.0), Some(1.0)));
            Ok(())
        }).await
    }
}
