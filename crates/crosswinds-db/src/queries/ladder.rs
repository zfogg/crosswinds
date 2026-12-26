// This file was generated with `cornucopia`. Do not modify.

#[derive(Debug)]
pub struct ListSeasonRatingsForSeatsParams<T1: crate::ArraySql<Item = uuid::Uuid>> {
    pub default_rating: f64,
    pub default_uncertainty: f64,
    pub seats: T1,
    pub season_id: i32,
}
#[derive(Clone, Copy, Debug)]
pub struct UpsertCampaignStandingParams {
    pub season_id: i32,
    pub player_id: uuid::Uuid,
    pub rating: f64,
    pub uncertainty: f64,
    pub score: i32,
    pub wins: i32,
    pub losses: i32,
}
#[derive(Clone, Copy, Debug)]
pub struct InsertCampaignScoreChangeParams {
    pub match_id: uuid::Uuid,
    pub player_id: uuid::Uuid,
    pub score_before: i32,
    pub score_after: i32,
}
#[derive(Clone, Copy, Debug)]
pub struct GetPlayerStandingInSeasonParams {
    pub placement_matches: i32,
    pub season_id: i32,
    pub player_id: uuid::Uuid,
}
#[derive(Debug)]
pub struct ListSeasonStandingsParams<T1: crate::StringSql> {
    pub placement_matches: i32,
    pub season_id: i32,
    pub search: T1,
    pub limit: i64,
    pub offset: i64,
}
#[derive(Clone, Copy, Debug)]
pub struct IsMatchPendingForPlayerParams {
    pub match_id: uuid::Uuid,
    pub player_id: uuid::Uuid,
}
#[derive(Debug, Clone, PartialEq, Copy)]
pub struct ListSeasonRatingsForSeats {
    pub rating: f64,
    pub uncertainty: f64,
    pub score: i32,
}
#[derive(Debug, Clone, PartialEq, Copy)]
pub struct ListCampaignSeasons {
    pub id: i32,
    pub finalized: bool,
}
#[derive(Debug, Clone, PartialEq)]
pub struct GetPlayerStandingInSeason {
    pub public_tag: i64,
    pub display_name: String,
    pub rank: Option<i64>,
    pub score: i32,
    pub wins: i32,
    pub losses: i32,
}
pub struct GetPlayerStandingInSeasonBorrowed<'a> {
    pub public_tag: i64,
    pub display_name: &'a str,
    pub rank: Option<i64>,
    pub score: i32,
    pub wins: i32,
    pub losses: i32,
}
impl<'a> From<GetPlayerStandingInSeasonBorrowed<'a>> for GetPlayerStandingInSeason {
    fn from(
        GetPlayerStandingInSeasonBorrowed {
            public_tag,
            display_name,
            rank,
            score,
            wins,
            losses,
        }: GetPlayerStandingInSeasonBorrowed<'a>,
    ) -> Self {
        Self {
            public_tag,
            display_name: display_name.into(),
            rank,
            score,
            wins,
            losses,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct ListSeasonStandings {
    pub public_tag: i64,
    pub display_name: String,
    pub rank: Option<i64>,
    pub score: i32,
    pub wins: i32,
    pub losses: i32,
}
pub struct ListSeasonStandingsBorrowed<'a> {
    pub public_tag: i64,
    pub display_name: &'a str,
    pub rank: Option<i64>,
    pub score: i32,
    pub wins: i32,
    pub losses: i32,
}
impl<'a> From<ListSeasonStandingsBorrowed<'a>> for ListSeasonStandings {
    fn from(
        ListSeasonStandingsBorrowed {
            public_tag,
            display_name,
            rank,
            score,
            wins,
            losses,
        }: ListSeasonStandingsBorrowed<'a>,
    ) -> Self {
        Self {
            public_tag,
            display_name: display_name.into(),
            rank,
            score,
            wins,
            losses,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct GetPlayerByPublicTag {
    pub id: uuid::Uuid,
    pub display_name: String,
}
pub struct GetPlayerByPublicTagBorrowed<'a> {
    pub id: uuid::Uuid,
    pub display_name: &'a str,
}
impl<'a> From<GetPlayerByPublicTagBorrowed<'a>> for GetPlayerByPublicTag {
    fn from(
        GetPlayerByPublicTagBorrowed { id, display_name }: GetPlayerByPublicTagBorrowed<'a>,
    ) -> Self {
        Self {
            id,
            display_name: display_name.into(),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Copy)]
pub struct GetPlayerCampaignRecord {
    pub wins: i64,
    pub losses: i64,
}
#[derive(Debug, Clone, PartialEq, Copy)]
pub struct GetPlayerRecentCampaignStats {
    pub recent_wins: i64,
    pub recent_losses: i64,
    pub tracked_matches: i64,
    pub kills: i64,
    pub deaths: i64,
    pub assists: i64,
    pub playtime_seconds: i64,
}
#[derive(Debug, Clone, PartialEq)]
pub struct ListPlayerMatchHistory {
    pub match_id: uuid::Uuid,
    pub winning_team: i16,
    pub season_id: Option<i32>,
    pub recorded_at: String,
    pub player_won: bool,
    pub map_name: Option<String>,
    pub hero_name: Option<String>,
    pub arena: bool,
}
pub struct ListPlayerMatchHistoryBorrowed<'a> {
    pub match_id: uuid::Uuid,
    pub winning_team: i16,
    pub season_id: Option<i32>,
    pub recorded_at: &'a str,
    pub player_won: bool,
    pub map_name: Option<&'a str>,
    pub hero_name: Option<&'a str>,
    pub arena: bool,
}
impl<'a> From<ListPlayerMatchHistoryBorrowed<'a>> for ListPlayerMatchHistory {
    fn from(
        ListPlayerMatchHistoryBorrowed {
            match_id,
            winning_team,
            season_id,
            recorded_at,
            player_won,
            map_name,
            hero_name,
            arena,
        }: ListPlayerMatchHistoryBorrowed<'a>,
    ) -> Self {
        Self {
            match_id,
            winning_team,
            season_id,
            recorded_at: recorded_at.into(),
            player_won,
            map_name: map_name.map(|v| v.into()),
            hero_name: hero_name.map(|v| v.into()),
            arena,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct GetPublicMatchResult {
    pub winning_team: i16,
    pub season_id: Option<i32>,
    pub recorded_at: String,
    pub bridge_story: Option<serde_json::Value>,
    pub map_name: Option<String>,
    pub arena: bool,
}
pub struct GetPublicMatchResultBorrowed<'a> {
    pub winning_team: i16,
    pub season_id: Option<i32>,
    pub recorded_at: &'a str,
    pub bridge_story: Option<postgres_types::Json<&'a serde_json::value::RawValue>>,
    pub map_name: Option<&'a str>,
    pub arena: bool,
}
impl<'a> From<GetPublicMatchResultBorrowed<'a>> for GetPublicMatchResult {
    fn from(
        GetPublicMatchResultBorrowed {
            winning_team,
            season_id,
            recorded_at,
            bridge_story,
            map_name,
            arena,
        }: GetPublicMatchResultBorrowed<'a>,
    ) -> Self {
        Self {
            winning_team,
            season_id,
            recorded_at: recorded_at.into(),
            bridge_story: bridge_story.map(|v| serde_json::from_str(v.0.get()).unwrap()),
            map_name: map_name.map(|v| v.into()),
            arena,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct ListPublicMatchSeats {
    pub position: i64,
    pub public_tag: Option<i64>,
    pub display_name: Option<String>,
    pub score_before: Option<i32>,
    pub score_after: Option<i32>,
    pub hero_name: Option<String>,
    pub kills: Option<i64>,
    pub deaths: Option<i64>,
    pub assists: Option<i64>,
}
pub struct ListPublicMatchSeatsBorrowed<'a> {
    pub position: i64,
    pub public_tag: Option<i64>,
    pub display_name: Option<&'a str>,
    pub score_before: Option<i32>,
    pub score_after: Option<i32>,
    pub hero_name: Option<&'a str>,
    pub kills: Option<i64>,
    pub deaths: Option<i64>,
    pub assists: Option<i64>,
}
impl<'a> From<ListPublicMatchSeatsBorrowed<'a>> for ListPublicMatchSeats {
    fn from(
        ListPublicMatchSeatsBorrowed {
            position,
            public_tag,
            display_name,
            score_before,
            score_after,
            hero_name,
            kills,
            deaths,
            assists,
        }: ListPublicMatchSeatsBorrowed<'a>,
    ) -> Self {
        Self {
            position,
            public_tag,
            display_name: display_name.map(|v| v.into()),
            score_before,
            score_after,
            hero_name: hero_name.map(|v| v.into()),
            kills,
            deaths,
            assists,
        }
    }
}
use crate::client::async_::GenericClient;
use futures::{self, StreamExt, TryStreamExt};
pub struct I32Query<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<i32, tokio_postgres::Error>,
    mapper: fn(i32) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> I32Query<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(i32) -> R) -> I32Query<'c, 'a, 's, C, R, N> {
        I32Query {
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
pub struct Optioni32Query<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<Option<i32>, tokio_postgres::Error>,
    mapper: fn(Option<i32>) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> Optioni32Query<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(Option<i32>) -> R) -> Optioni32Query<'c, 'a, 's, C, R, N> {
        Optioni32Query {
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
pub struct ListSeasonRatingsForSeatsQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<ListSeasonRatingsForSeats, tokio_postgres::Error>,
    mapper: fn(ListSeasonRatingsForSeats) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListSeasonRatingsForSeatsQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListSeasonRatingsForSeats) -> R,
    ) -> ListSeasonRatingsForSeatsQuery<'c, 'a, 's, C, R, N> {
        ListSeasonRatingsForSeatsQuery {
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
pub struct BoolQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<bool, tokio_postgres::Error>,
    mapper: fn(bool) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> BoolQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(bool) -> R) -> BoolQuery<'c, 'a, 's, C, R, N> {
        BoolQuery {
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
pub struct ListCampaignSeasonsQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<ListCampaignSeasons, tokio_postgres::Error>,
    mapper: fn(ListCampaignSeasons) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListCampaignSeasonsQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListCampaignSeasons) -> R,
    ) -> ListCampaignSeasonsQuery<'c, 'a, 's, C, R, N> {
        ListCampaignSeasonsQuery {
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
pub struct GetPlayerStandingInSeasonQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(
        &tokio_postgres::Row,
    ) -> Result<GetPlayerStandingInSeasonBorrowed, tokio_postgres::Error>,
    mapper: fn(GetPlayerStandingInSeasonBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> GetPlayerStandingInSeasonQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(GetPlayerStandingInSeasonBorrowed) -> R,
    ) -> GetPlayerStandingInSeasonQuery<'c, 'a, 's, C, R, N> {
        GetPlayerStandingInSeasonQuery {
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
pub struct ListSeasonStandingsQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<ListSeasonStandingsBorrowed, tokio_postgres::Error>,
    mapper: fn(ListSeasonStandingsBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListSeasonStandingsQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListSeasonStandingsBorrowed) -> R,
    ) -> ListSeasonStandingsQuery<'c, 'a, 's, C, R, N> {
        ListSeasonStandingsQuery {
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
pub struct GetPlayerByPublicTagQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<GetPlayerByPublicTagBorrowed, tokio_postgres::Error>,
    mapper: fn(GetPlayerByPublicTagBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> GetPlayerByPublicTagQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(GetPlayerByPublicTagBorrowed) -> R,
    ) -> GetPlayerByPublicTagQuery<'c, 'a, 's, C, R, N> {
        GetPlayerByPublicTagQuery {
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
pub struct GetPlayerCampaignRecordQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<GetPlayerCampaignRecord, tokio_postgres::Error>,
    mapper: fn(GetPlayerCampaignRecord) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> GetPlayerCampaignRecordQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(GetPlayerCampaignRecord) -> R,
    ) -> GetPlayerCampaignRecordQuery<'c, 'a, 's, C, R, N> {
        GetPlayerCampaignRecordQuery {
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
pub struct GetPlayerRecentCampaignStatsQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<GetPlayerRecentCampaignStats, tokio_postgres::Error>,
    mapper: fn(GetPlayerRecentCampaignStats) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> GetPlayerRecentCampaignStatsQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(GetPlayerRecentCampaignStats) -> R,
    ) -> GetPlayerRecentCampaignStatsQuery<'c, 'a, 's, C, R, N> {
        GetPlayerRecentCampaignStatsQuery {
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
pub struct ListPlayerMatchHistoryQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<ListPlayerMatchHistoryBorrowed, tokio_postgres::Error>,
    mapper: fn(ListPlayerMatchHistoryBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListPlayerMatchHistoryQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListPlayerMatchHistoryBorrowed) -> R,
    ) -> ListPlayerMatchHistoryQuery<'c, 'a, 's, C, R, N> {
        ListPlayerMatchHistoryQuery {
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
pub struct GetPublicMatchResultQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<GetPublicMatchResultBorrowed, tokio_postgres::Error>,
    mapper: fn(GetPublicMatchResultBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> GetPublicMatchResultQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(GetPublicMatchResultBorrowed) -> R,
    ) -> GetPublicMatchResultQuery<'c, 'a, 's, C, R, N> {
        GetPublicMatchResultQuery {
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
pub struct ListPublicMatchSeatsQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<ListPublicMatchSeatsBorrowed, tokio_postgres::Error>,
    mapper: fn(ListPublicMatchSeatsBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListPublicMatchSeatsQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListPublicMatchSeatsBorrowed) -> R,
    ) -> ListPublicMatchSeatsQuery<'c, 'a, 's, C, R, N> {
        ListPublicMatchSeatsQuery {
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
pub struct EnsureCurrentCampaignSeasonStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn ensure_current_campaign_season() -> EnsureCurrentCampaignSeasonStmt {
    EnsureCurrentCampaignSeasonStmt(
        "WITH season AS ( SELECT date_trunc('quarter', statement_timestamp() AT TIME ZONE 'UTC') AS starts ) INSERT INTO campaign_seasons ( id, starts_at, ends_at ) SELECT (extract(year FROM starts) * 10 + extract(quarter FROM starts))::integer, starts AT TIME ZONE 'UTC', (starts + interval '3 months') AT TIME ZONE 'UTC' FROM season ON CONFLICT (id) DO UPDATE SET id = EXCLUDED.id RETURNING id",
        None,
    )
}
impl EnsureCurrentCampaignSeasonStmt {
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
    ) -> I32Query<'c, 'a, 's, C, i32, 0> {
        I32Query {
            client,
            params: [],
            typed_params: Some([]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct FinalizeExpiredCampaignSeasonsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn finalize_expired_campaign_seasons() -> FinalizeExpiredCampaignSeasonsStmt {
    FinalizeExpiredCampaignSeasonsStmt(
        "UPDATE campaign_seasons s SET finalized_at = now() WHERE s.finalized_at IS NULL AND s.ends_at <= now() AND NOT EXISTS ( SELECT 1 FROM reservations r WHERE r.season_id = s.id AND r.state IN ('ready', 'starting', 'assigned') )",
        None,
    )
}
impl FinalizeExpiredCampaignSeasonsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 0]> =
            Some([]);
        crate::client::async_::execute(
            client,
            self.0,
            &[],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct GetReservationSeasonStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_reservation_season() -> GetReservationSeasonStmt {
    GetReservationSeasonStmt("SELECT season_id FROM reservations WHERE id = $1", None)
}
impl GetReservationSeasonStmt {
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
        match_id: &'a uuid::Uuid,
    ) -> Optioni32Query<'c, 'a, 's, C, Option<i32>, 1> {
        Optioni32Query {
            client,
            params: [match_id],
            typed_params: Some([(match_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct ListSeasonRatingsForSeatsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_season_ratings_for_seats() -> ListSeasonRatingsForSeatsStmt {
    ListSeasonRatingsForSeatsStmt(
        "SELECT coalesce(s.rating, $1)::float8 AS rating, coalesce(s.uncertainty, $2)::float8 AS uncertainty, coalesce(s.score, 0)::integer AS score FROM unnest($3::uuid[]) WITH ORDINALITY AS seat(player_id, position) LEFT JOIN campaign_standings s ON s.season_id = $4 AND s.player_id = seat.player_id ORDER BY seat.position",
        None,
    )
}
impl ListSeasonRatingsForSeatsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = uuid::Uuid>>(
        &'s self,
        client: &'c C,
        default_rating: &'a f64,
        default_uncertainty: &'a f64,
        seats: &'a T1,
        season_id: &'a i32,
    ) -> ListSeasonRatingsForSeatsQuery<'c, 'a, 's, C, ListSeasonRatingsForSeats, 4> {
        ListSeasonRatingsForSeatsQuery {
            client,
            params: [default_rating, default_uncertainty, seats, season_id],
            typed_params: Some([
                (default_rating, postgres_types::Type::FLOAT8),
                (default_uncertainty, postgres_types::Type::FLOAT8),
                (seats, postgres_types::Type::UUID_ARRAY),
                (season_id, postgres_types::Type::INT4),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<ListSeasonRatingsForSeats, tokio_postgres::Error> {
                Ok(ListSeasonRatingsForSeats {
                    rating: row.try_get(0)?,
                    uncertainty: row.try_get(1)?,
                    score: row.try_get(2)?,
                })
            },
            mapper: |it| ListSeasonRatingsForSeats::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = uuid::Uuid>>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ListSeasonRatingsForSeatsParams<T1>,
        ListSeasonRatingsForSeatsQuery<'c, 'a, 's, C, ListSeasonRatingsForSeats, 4>,
        C,
    > for ListSeasonRatingsForSeatsStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListSeasonRatingsForSeatsParams<T1>,
    ) -> ListSeasonRatingsForSeatsQuery<'c, 'a, 's, C, ListSeasonRatingsForSeats, 4> {
        self.bind(
            client,
            &params.default_rating,
            &params.default_uncertainty,
            &params.seats,
            &params.season_id,
        )
    }
}
pub struct UpsertCampaignStandingStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn upsert_campaign_standing() -> UpsertCampaignStandingStmt {
    UpsertCampaignStandingStmt(
        "INSERT INTO campaign_standings ( season_id, player_id, rating, uncertainty, score, wins, losses ) VALUES ( $1, $2, $3, $4, $5, $6, $7 ) ON CONFLICT (season_id, player_id) DO UPDATE SET rating = EXCLUDED.rating, uncertainty = EXCLUDED.uncertainty, score = EXCLUDED.score, wins = campaign_standings.wins + EXCLUDED.wins, losses = campaign_standings.losses + EXCLUDED.losses",
        None,
    )
}
impl UpsertCampaignStandingStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        season_id: &'a i32,
        player_id: &'a uuid::Uuid,
        rating: &'a f64,
        uncertainty: &'a f64,
        score: &'a i32,
        wins: &'a i32,
        losses: &'a i32,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 7]> =
            Some([
                (season_id, postgres_types::Type::INT4),
                (player_id, postgres_types::Type::UUID),
                (rating, postgres_types::Type::FLOAT8),
                (uncertainty, postgres_types::Type::FLOAT8),
                (score, postgres_types::Type::INT4),
                (wins, postgres_types::Type::INT4),
                (losses, postgres_types::Type::INT4),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[
                season_id,
                player_id,
                rating,
                uncertainty,
                score,
                wins,
                losses,
            ],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        UpsertCampaignStandingParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for UpsertCampaignStandingStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a UpsertCampaignStandingParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.season_id,
            &params.player_id,
            &params.rating,
            &params.uncertainty,
            &params.score,
            &params.wins,
            &params.losses,
        ))
    }
}
pub struct InsertCampaignScoreChangeStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn insert_campaign_score_change() -> InsertCampaignScoreChangeStmt {
    InsertCampaignScoreChangeStmt(
        "INSERT INTO campaign_score_changes ( match_id, player_id, score_before, score_after ) VALUES ( $1, $2, $3, $4 )",
        None,
    )
}
impl InsertCampaignScoreChangeStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
        match_id: &'a uuid::Uuid,
        player_id: &'a uuid::Uuid,
        score_before: &'a i32,
        score_after: &'a i32,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 4]> =
            Some([
                (match_id, postgres_types::Type::UUID),
                (player_id, postgres_types::Type::UUID),
                (score_before, postgres_types::Type::INT4),
                (score_after, postgres_types::Type::INT4),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[match_id, player_id, score_before, score_after],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        InsertCampaignScoreChangeParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for InsertCampaignScoreChangeStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a InsertCampaignScoreChangeParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.match_id,
            &params.player_id,
            &params.score_before,
            &params.score_after,
        ))
    }
}
pub struct MatchResultExistsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn match_result_exists() -> MatchResultExistsStmt {
    MatchResultExistsStmt(
        "SELECT EXISTS ( SELECT 1 FROM match_results WHERE match_id = $1 )::bool AS exists",
        None,
    )
}
impl MatchResultExistsStmt {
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
        match_id: &'a uuid::Uuid,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 1> {
        BoolQuery {
            client,
            params: [match_id],
            typed_params: Some([(match_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct ListCampaignSeasonsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_campaign_seasons() -> ListCampaignSeasonsStmt {
    ListCampaignSeasonsStmt(
        "SELECT id, (finalized_at IS NOT NULL)::bool AS finalized FROM campaign_seasons ORDER BY starts_at DESC",
        None,
    )
}
impl ListCampaignSeasonsStmt {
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
    ) -> ListCampaignSeasonsQuery<'c, 'a, 's, C, ListCampaignSeasons, 0> {
        ListCampaignSeasonsQuery {
            client,
            params: [],
            typed_params: Some([]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<ListCampaignSeasons, tokio_postgres::Error> {
                    Ok(ListCampaignSeasons {
                        id: row.try_get(0)?,
                        finalized: row.try_get(1)?,
                    })
                },
            mapper: |it| ListCampaignSeasons::from(it),
        }
    }
}
pub struct GetPlayerStandingInSeasonStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_player_standing_in_season() -> GetPlayerStandingInSeasonStmt {
    GetPlayerStandingInSeasonStmt(
        "WITH ranked AS ( SELECT p.id, p.public_tag, p.display_name, coalesce(s.score, 0)::integer AS score, coalesce(s.wins, 0)::integer AS wins, coalesce(s.losses, 0)::integer AS losses, CASE WHEN s.wins + s.losses >= $1 THEN row_number() OVER ( ORDER BY coalesce(s.wins + s.losses >= $1, false) DESC, s.score DESC NULLS LAST, p.id ) ELSE NULL::bigint END AS rank FROM players p LEFT JOIN campaign_standings s ON s.player_id = p.id AND s.season_id = $2 WHERE p.public_tag IS NOT NULL ) SELECT public_tag, display_name, rank, score, wins, losses FROM ranked WHERE id = $3",
        None,
    )
}
impl GetPlayerStandingInSeasonStmt {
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
        placement_matches: &'a i32,
        season_id: &'a i32,
        player_id: &'a uuid::Uuid,
    ) -> GetPlayerStandingInSeasonQuery<'c, 'a, 's, C, GetPlayerStandingInSeason, 3> {
        GetPlayerStandingInSeasonQuery {
            client,
            params: [placement_matches, season_id, player_id],
            typed_params: Some([
                (placement_matches, postgres_types::Type::INT4),
                (season_id, postgres_types::Type::INT4),
                (player_id, postgres_types::Type::UUID),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<GetPlayerStandingInSeasonBorrowed, tokio_postgres::Error> {
                Ok(GetPlayerStandingInSeasonBorrowed {
                    public_tag: row.try_get(0)?,
                    display_name: row.try_get(1)?,
                    rank: row.try_get(2)?,
                    score: row.try_get(3)?,
                    wins: row.try_get(4)?,
                    losses: row.try_get(5)?,
                })
            },
            mapper: |it| GetPlayerStandingInSeason::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        GetPlayerStandingInSeasonParams,
        GetPlayerStandingInSeasonQuery<'c, 'a, 's, C, GetPlayerStandingInSeason, 3>,
        C,
    > for GetPlayerStandingInSeasonStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a GetPlayerStandingInSeasonParams,
    ) -> GetPlayerStandingInSeasonQuery<'c, 'a, 's, C, GetPlayerStandingInSeason, 3> {
        self.bind(
            client,
            &params.placement_matches,
            &params.season_id,
            &params.player_id,
        )
    }
}
pub struct ListSeasonStandingsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_season_standings() -> ListSeasonStandingsStmt {
    ListSeasonStandingsStmt(
        "WITH ranked AS ( SELECT p.id, p.public_tag, p.display_name, coalesce(s.score, 0)::integer AS score, coalesce(s.wins, 0)::integer AS wins, coalesce(s.losses, 0)::integer AS losses, CASE WHEN s.wins + s.losses >= $1 THEN row_number() OVER ( ORDER BY coalesce(s.wins + s.losses >= $1, false) DESC, s.score DESC NULLS LAST, p.id ) ELSE NULL::bigint END AS rank FROM players p LEFT JOIN campaign_standings s ON s.player_id = p.id AND s.season_id = $2 WHERE p.public_tag IS NOT NULL ) SELECT public_tag, display_name, rank, score, wins, losses FROM ranked WHERE ($3::text = '' AND rank IS NOT NULL) OR ( $3::text <> '' AND ( ( position('#' IN $3::text) = 0 AND strpos(lower(display_name), lower($3::text)) > 0 ) OR lower( display_name || '#' || lpad(public_tag::text, greatest(6, length(public_tag::text)), '0') ) = lower($3::text) ) ) ORDER BY rank NULLS LAST, public_tag LIMIT $4::bigint OFFSET $5::bigint",
        None,
    )
}
impl ListSeasonStandingsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>(
        &'s self,
        client: &'c C,
        placement_matches: &'a i32,
        season_id: &'a i32,
        search: &'a T1,
        limit: &'a i64,
        offset: &'a i64,
    ) -> ListSeasonStandingsQuery<'c, 'a, 's, C, ListSeasonStandings, 5> {
        ListSeasonStandingsQuery {
            client,
            params: [placement_matches, season_id, search, limit, offset],
            typed_params: Some([
                (placement_matches, postgres_types::Type::INT4),
                (season_id, postgres_types::Type::INT4),
                (search, postgres_types::Type::TEXT),
                (limit, postgres_types::Type::INT8),
                (offset, postgres_types::Type::INT8),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<ListSeasonStandingsBorrowed, tokio_postgres::Error> {
                Ok(ListSeasonStandingsBorrowed {
                    public_tag: row.try_get(0)?,
                    display_name: row.try_get(1)?,
                    rank: row.try_get(2)?,
                    score: row.try_get(3)?,
                    wins: row.try_get(4)?,
                    losses: row.try_get(5)?,
                })
            },
            mapper: |it| ListSeasonStandings::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ListSeasonStandingsParams<T1>,
        ListSeasonStandingsQuery<'c, 'a, 's, C, ListSeasonStandings, 5>,
        C,
    > for ListSeasonStandingsStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListSeasonStandingsParams<T1>,
    ) -> ListSeasonStandingsQuery<'c, 'a, 's, C, ListSeasonStandings, 5> {
        self.bind(
            client,
            &params.placement_matches,
            &params.season_id,
            &params.search,
            &params.limit,
            &params.offset,
        )
    }
}
pub struct GetPlayerByPublicTagStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_player_by_public_tag() -> GetPlayerByPublicTagStmt {
    GetPlayerByPublicTagStmt(
        "SELECT id, display_name FROM players WHERE public_tag = $1",
        None,
    )
}
impl GetPlayerByPublicTagStmt {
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
        public_tag: &'a Option<i64>,
    ) -> GetPlayerByPublicTagQuery<'c, 'a, 's, C, GetPlayerByPublicTag, 1> {
        GetPlayerByPublicTagQuery {
            client,
            params: [public_tag],
            typed_params: Some([(public_tag, postgres_types::Type::INT8)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<GetPlayerByPublicTagBorrowed, tokio_postgres::Error> {
                Ok(GetPlayerByPublicTagBorrowed {
                    id: row.try_get(0)?,
                    display_name: row.try_get(1)?,
                })
            },
            mapper: |it| GetPlayerByPublicTag::from(it),
        }
    }
}
pub struct GetPlayerCampaignRecordStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_player_campaign_record() -> GetPlayerCampaignRecordStmt {
    GetPlayerCampaignRecordStmt(
        "SELECT count(*) FILTER (WHERE (array_position(seats, $1::uuid) <= 5) = (winning_team = 0)) AS wins, count(*) FILTER (WHERE (array_position(seats, $1::uuid) <= 5) <> (winning_team = 0)) AS losses FROM match_results m JOIN reservations r ON r.id = m.match_id WHERE seats @> ARRAY[$1::uuid]::uuid[] AND NOT r.arena",
        None,
    )
}
impl GetPlayerCampaignRecordStmt {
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
        player_id: &'a uuid::Uuid,
    ) -> GetPlayerCampaignRecordQuery<'c, 'a, 's, C, GetPlayerCampaignRecord, 1> {
        GetPlayerCampaignRecordQuery {
            client,
            params: [player_id],
            typed_params: Some([(player_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<GetPlayerCampaignRecord, tokio_postgres::Error> {
                Ok(GetPlayerCampaignRecord {
                    wins: row.try_get(0)?,
                    losses: row.try_get(1)?,
                })
            },
            mapper: |it| GetPlayerCampaignRecord::from(it),
        }
    }
}
pub struct GetPlayerRecentCampaignStatsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_player_recent_campaign_stats() -> GetPlayerRecentCampaignStatsStmt {
    GetPlayerRecentCampaignStatsStmt(
        "SELECT count(*) FILTER (WHERE (array_position(m.seats, $1::uuid) <= 5) = (m.winning_team = 0)) AS recent_wins, count(*) FILTER (WHERE (array_position(m.seats, $1::uuid) <= 5) <> (m.winning_team = 0)) AS recent_losses, count(c.match_id) AS tracked_matches, coalesce(sum(c.kills), 0)::bigint AS kills, coalesce(sum(c.deaths), 0)::bigint AS deaths, coalesce(sum(c.assists), 0)::bigint AS assists, coalesce(sum(c.playtime_seconds), 0)::bigint AS playtime_seconds FROM match_results m JOIN reservations r ON r.id = m.match_id LEFT JOIN campaign_combat c ON c.player_id = $1::uuid AND c.match_id = m.match_id WHERE m.seats @> ARRAY[$1::uuid]::uuid[] AND NOT r.arena AND m.recorded_at >= now() - interval '720 hours'",
        None,
    )
}
impl GetPlayerRecentCampaignStatsStmt {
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
        player_id: &'a uuid::Uuid,
    ) -> GetPlayerRecentCampaignStatsQuery<'c, 'a, 's, C, GetPlayerRecentCampaignStats, 1> {
        GetPlayerRecentCampaignStatsQuery {
            client,
            params: [player_id],
            typed_params: Some([(player_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<GetPlayerRecentCampaignStats, tokio_postgres::Error> {
                Ok(GetPlayerRecentCampaignStats {
                    recent_wins: row.try_get(0)?,
                    recent_losses: row.try_get(1)?,
                    tracked_matches: row.try_get(2)?,
                    kills: row.try_get(3)?,
                    deaths: row.try_get(4)?,
                    assists: row.try_get(5)?,
                    playtime_seconds: row.try_get(6)?,
                })
            },
            mapper: |it| GetPlayerRecentCampaignStats::from(it),
        }
    }
}
pub struct ListPlayerMatchHistoryStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_player_match_history() -> ListPlayerMatchHistoryStmt {
    ListPlayerMatchHistoryStmt(
        "SELECT m.match_id, m.winning_team, r.season_id, to_char(m.recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')::text AS recorded_at, ((array_position(m.seats, $1::uuid) <= 5) = (m.winning_team = 0))::bool AS player_won, m.map_name, c.hero_name, r.arena FROM match_results m JOIN reservations r ON r.id = m.match_id LEFT JOIN campaign_combat c ON c.match_id = m.match_id AND c.player_id = $1::uuid WHERE m.seats @> ARRAY[$1::uuid]::uuid[] ORDER BY m.recorded_at DESC, m.match_id DESC LIMIT 20",
        None,
    )
}
impl ListPlayerMatchHistoryStmt {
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
        player_id: &'a uuid::Uuid,
    ) -> ListPlayerMatchHistoryQuery<'c, 'a, 's, C, ListPlayerMatchHistory, 1> {
        ListPlayerMatchHistoryQuery {
            client,
            params: [player_id],
            typed_params: Some([(player_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<ListPlayerMatchHistoryBorrowed, tokio_postgres::Error> {
                Ok(ListPlayerMatchHistoryBorrowed {
                    match_id: row.try_get(0)?,
                    winning_team: row.try_get(1)?,
                    season_id: row.try_get(2)?,
                    recorded_at: row.try_get(3)?,
                    player_won: row.try_get(4)?,
                    map_name: row.try_get(5)?,
                    hero_name: row.try_get(6)?,
                    arena: row.try_get(7)?,
                })
            },
            mapper: |it| ListPlayerMatchHistory::from(it),
        }
    }
}
pub struct BeginRepeatableReadOnlyTransactionStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn begin_repeatable_read_only_transaction() -> BeginRepeatableReadOnlyTransactionStmt {
    BeginRepeatableReadOnlyTransactionStmt(
        "SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY",
        None,
    )
}
impl BeginRepeatableReadOnlyTransactionStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient>(
        &'s self,
        client: &'c C,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 0]> =
            Some([]);
        crate::client::async_::execute(
            client,
            self.0,
            &[],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct GetPublicMatchResultStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_public_match_result() -> GetPublicMatchResultStmt {
    GetPublicMatchResultStmt(
        "SELECT m.winning_team, r.season_id, to_char(m.recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')::text AS recorded_at, m.bridge_story, m.map_name, r.arena FROM match_results m JOIN reservations r ON r.id = m.match_id WHERE m.match_id = $1",
        None,
    )
}
impl GetPublicMatchResultStmt {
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
        match_id: &'a uuid::Uuid,
    ) -> GetPublicMatchResultQuery<'c, 'a, 's, C, GetPublicMatchResult, 1> {
        GetPublicMatchResultQuery {
            client,
            params: [match_id],
            typed_params: Some([(match_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<GetPublicMatchResultBorrowed, tokio_postgres::Error> {
                Ok(GetPublicMatchResultBorrowed {
                    winning_team: row.try_get(0)?,
                    season_id: row.try_get(1)?,
                    recorded_at: row.try_get(2)?,
                    bridge_story: row.try_get(3)?,
                    map_name: row.try_get(4)?,
                    arena: row.try_get(5)?,
                })
            },
            mapper: |it| GetPublicMatchResult::from(it),
        }
    }
}
pub struct ListPublicMatchSeatsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_public_match_seats() -> ListPublicMatchSeatsStmt {
    ListPublicMatchSeatsStmt(
        "SELECT seat.position::bigint AS position, p.public_tag, p.display_name, s.score_before, s.score_after, c.hero_name, c.kills, c.deaths, c.assists FROM match_results m CROSS JOIN LATERAL unnest(m.seats) WITH ORDINALITY AS seat(player_id, position) JOIN players p ON p.id = seat.player_id LEFT JOIN campaign_score_changes s ON s.match_id = m.match_id AND s.player_id = p.id LEFT JOIN campaign_combat c ON c.match_id = m.match_id AND c.player_id = p.id WHERE m.match_id = $1 ORDER BY seat.position",
        None,
    )
}
impl ListPublicMatchSeatsStmt {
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
        match_id: &'a uuid::Uuid,
    ) -> ListPublicMatchSeatsQuery<'c, 'a, 's, C, ListPublicMatchSeats, 1> {
        ListPublicMatchSeatsQuery {
            client,
            params: [match_id],
            typed_params: Some([(match_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<ListPublicMatchSeatsBorrowed, tokio_postgres::Error> {
                Ok(ListPublicMatchSeatsBorrowed {
                    position: row.try_get(0)?,
                    public_tag: row.try_get(1)?,
                    display_name: row.try_get(2)?,
                    score_before: row.try_get(3)?,
                    score_after: row.try_get(4)?,
                    hero_name: row.try_get(5)?,
                    kills: row.try_get(6)?,
                    deaths: row.try_get(7)?,
                    assists: row.try_get(8)?,
                })
            },
            mapper: |it| ListPublicMatchSeats::from(it),
        }
    }
}
pub struct IsMatchPendingForPlayerStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn is_match_pending_for_player() -> IsMatchPendingForPlayerStmt {
    IsMatchPendingForPlayerStmt(
        "SELECT EXISTS ( SELECT 1 FROM queue_players q JOIN reservations r ON r.id = q.reservation_id WHERE r.id = $1 AND q.player_id = $2 AND r.state = 'assigned' AND NOT r.coop )::bool AS pending",
        None,
    )
}
impl IsMatchPendingForPlayerStmt {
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
        match_id: &'a uuid::Uuid,
        player_id: &'a uuid::Uuid,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 2> {
        BoolQuery {
            client,
            params: [match_id, player_id],
            typed_params: Some([
                (match_id, postgres_types::Type::UUID),
                (player_id, postgres_types::Type::UUID),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
impl<'c, 'a, 's, C: GenericClient>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        IsMatchPendingForPlayerParams,
        BoolQuery<'c, 'a, 's, C, bool, 2>,
        C,
    > for IsMatchPendingForPlayerStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a IsMatchPendingForPlayerParams,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 2> {
        self.bind(client, &params.match_id, &params.player_id)
    }
}
