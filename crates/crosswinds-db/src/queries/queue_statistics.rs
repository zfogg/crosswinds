// This file was generated with `cornucopia`. Do not modify.

#[derive(Debug, Clone, PartialEq, Copy)]
pub struct GetQueueLeaderboardStandings {
    pub rated_players: i64,
    pub matches_today: i64,
    pub median_rating: Option<f64>,
    pub central_spread: Option<f64>,
    pub tide_win_fraction: Option<f64>,
    pub active_players: i64,
}
use crate::client::async_::GenericClient;
use futures::{self, StreamExt, TryStreamExt};
pub struct GetQueueLeaderboardStandingsQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<GetQueueLeaderboardStandings, tokio_postgres::Error>,
    mapper: fn(GetQueueLeaderboardStandings) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> GetQueueLeaderboardStandingsQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(GetQueueLeaderboardStandings) -> R,
    ) -> GetQueueLeaderboardStandingsQuery<'c, 'a, 's, C, R, N> {
        GetQueueLeaderboardStandingsQuery {
            client: self.client,
            params: self.params,
            typed_params: self.typed_params,
            query: self.query,
            cached: self.cached,
            extractor: self.extractor,
            mapper,
        }
    }
    pub async fn one(self) -> Result<T, tokio_postgres::Error> {
        let row = crate::client::async_::one(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok((self.mapper)((self.extractor)(&row)?))
    }
    pub async fn all(self) -> Result<Vec<T>, tokio_postgres::Error> {
        self.iter().await?.try_collect().await
    }
    pub async fn opt(self) -> Result<Option<T>, tokio_postgres::Error> {
        let opt_row = crate::client::async_::opt(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        Ok(opt_row
            .map(|row| {
                let extracted = (self.extractor)(&row)?;
                Ok((self.mapper)(extracted))
            })
            .transpose()?)
    }
    pub async fn iter(
        self,
    ) -> Result<
        impl futures::Stream<Item = Result<T, tokio_postgres::Error>> + 'c,
        tokio_postgres::Error,
    > {
        let stream = crate::client::async_::raw(
            self.client,
            self.query,
            &self.params,
            self.typed_params.as_ref().map(|p| p.as_slice()),
            self.cached,
        )
        .await?;
        let mapped = stream
            .map(move |res| {
                res.and_then(|row| {
                    let extracted = (self.extractor)(&row)?;
                    Ok((self.mapper)(extracted))
                })
            })
            .into_stream();
        Ok(mapped)
    }
}
pub struct GetQueueLeaderboardStandingsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_queue_leaderboard_standings() -> GetQueueLeaderboardStandingsStmt {
    GetQueueLeaderboardStandingsStmt(
        "WITH recent AS MATERIALIZED ( SELECT seats, winning_team, recorded_at FROM match_results WHERE recorded_at >= now() - interval '7 days' ), today AS ( SELECT count(*) AS matches, avg((winning_team = 0)::int)::float8 AS tide_win_fraction FROM recent WHERE recorded_at >= now() - interval '24 hours' ), ratings AS ( SELECT count(*) AS rated_players, percentile_cont(0.5) WITHIN GROUP (ORDER BY p.rating)::float8 AS median_rating, (percentile_cont(0.9) WITHIN GROUP (ORDER BY p.rating) - percentile_cont(0.1) WITHIN GROUP (ORDER BY p.rating))::float8 AS central_spread FROM players p WHERE EXISTS ( SELECT 1 FROM player_role_ratings r WHERE r.player_id = p.id ) ) SELECT ratings.rated_players, today.matches AS matches_today, ratings.median_rating, ratings.central_spread, today.tide_win_fraction, ( SELECT count(DISTINCT player_id) FROM recent CROSS JOIN LATERAL unnest(recent.seats) AS entrant(player_id) ) AS active_players FROM today CROSS JOIN ratings",
        None,
    )
}
impl GetQueueLeaderboardStandingsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
    ) -> GetQueueLeaderboardStandingsQuery<'c, 'a, 's, C, GetQueueLeaderboardStandings, 0> {
        GetQueueLeaderboardStandingsQuery {
            client,
            params: [],
            typed_params: Some([]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<GetQueueLeaderboardStandings, tokio_postgres::Error> {
                Ok(GetQueueLeaderboardStandings {
                    rated_players: row.try_get(0)?,
                    matches_today: row.try_get(1)?,
                    median_rating: row.try_get(2)?,
                    central_spread: row.try_get(3)?,
                    tide_win_fraction: row.try_get(4)?,
                    active_players: row.try_get(5)?,
                })
            },
            mapper: |it| GetQueueLeaderboardStandings::from(it),
        }
    }
}
