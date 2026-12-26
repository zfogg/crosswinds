// This file was generated with `cornucopia`. Do not modify.

#[derive(Debug)]
pub struct UpsertPlayerByCredentialParams<T1: crate::BytesSql> {
    pub id: uuid::Uuid,
    pub credential: Option<T1>,
}
#[derive(Debug)]
pub struct RecordPartyOccasionsParams<T1: crate::ArraySql<Item = uuid::Uuid>> {
    pub party_id: uuid::Uuid,
    pub player_id: uuid::Uuid,
    pub joined_at: i64,
    pub arena: bool,
    pub shared: bool,
    pub peers: T1,
}
#[derive(Clone, Copy, Debug)]
pub struct UpsertTicketForPartyParams {
    pub id: uuid::Uuid,
    pub party_code: Option<uuid::Uuid>,
    pub expected_size: i16,
    pub queued_at: i64,
}
#[derive(Debug)]
pub struct GetTicketMembershipStatsParams<T1: crate::StringSql> {
    pub mode: T1,
    pub ticket_id: uuid::Uuid,
}
#[derive(Debug)]
pub struct InsertQueuePlayerParams<T1: crate::JsonSql, T2: crate::StringSql> {
    pub player_id: uuid::Uuid,
    pub ticket_id: uuid::Uuid,
    pub preferences: T1,
    pub flushed_at: i64,
    pub admission_traceparent: Option<T2>,
}
#[derive(Clone, Copy, Debug)]
pub struct TouchQueuePlayerFlushedAtParams {
    pub flushed_at: i64,
    pub player_id: uuid::Uuid,
}
#[derive(Debug)]
pub struct DeleteDeclinedReservationPlayersParams<T1: crate::ArraySql<Item = uuid::Uuid>> {
    pub reservation_id: uuid::Uuid,
    pub player_ids: T1,
}
#[derive(Clone, Copy, Debug)]
pub struct ReleaseReservationQueuePlayersParams {
    pub flushed_at: i64,
    pub reservation_id: Option<uuid::Uuid>,
}
#[derive(Clone, Copy, Debug)]
pub struct FindActiveReadyPlayerParams {
    pub player_id: uuid::Uuid,
    pub reservation_id: uuid::Uuid,
    pub now: i64,
}
#[derive(Clone, Copy, Debug)]
pub struct StartReservationIfAllAcceptedParams {
    pub expires_at: Option<i64>,
    pub reservation_id: uuid::Uuid,
}
#[derive(Debug)]
pub struct ListEligiblePlayersForReservationParams<
    T1: crate::ArraySql<Item = uuid::Uuid>,
    T2: crate::ArraySql<Item = uuid::Uuid>,
    T3: crate::StringSql,
> {
    pub player_ids: T1,
    pub ticket_ids: T2,
    pub fresh_after: i64,
    pub mode: T3,
}
#[derive(Debug)]
pub struct CreateReadyReservationParams<T1: crate::StringSql> {
    pub id: uuid::Uuid,
    pub region: T1,
    pub deadline: i64,
    pub season_id: Option<i32>,
    pub arena: bool,
}
#[derive(Debug)]
pub struct AssignSeatsToReservationParams<T1: crate::ArraySql<Item = uuid::Uuid>> {
    pub reservation_id: Option<uuid::Uuid>,
    pub seats: T1,
}
#[derive(Debug)]
pub struct ListOccupiedPortsInRegionParams<T1: crate::StringSql> {
    pub region: T1,
    pub now: Option<i64>,
}
#[derive(Clone, Copy, Debug)]
pub struct AssignPortToReservationParams {
    pub port: Option<i32>,
    pub reservation_id: uuid::Uuid,
}
#[derive(Debug)]
pub struct SetPlayerInvitationParams<T1: crate::BytesSql> {
    pub invitation: Option<T1>,
    pub reservation_id: Option<uuid::Uuid>,
    pub seat: Option<i16>,
}
#[derive(Clone, Copy, Debug)]
pub struct MarkReservationAssignedParams {
    pub expires_at: Option<i64>,
    pub reservation_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct TouchReservationPlayersFlushedAtParams {
    pub flushed_at: i64,
    pub reservation_id: Option<uuid::Uuid>,
}
#[derive(Clone, Copy, Debug)]
pub struct GetAssignedPlayerSeatParams {
    pub reservation_id: uuid::Uuid,
    pub player_id: uuid::Uuid,
}
#[derive(Debug)]
pub struct ListAssignedPlayersBySeatsParams<T1: crate::ArraySql<Item = i16>> {
    pub reservation_id: uuid::Uuid,
    pub seats: T1,
}
#[derive(Clone, Copy, Debug)]
pub struct FinishCoopReservationParams {
    pub expires_at: Option<i64>,
    pub reservation_id: uuid::Uuid,
}
#[derive(Debug)]
pub struct UpsertQualitySampleParams<T1: crate::ArraySql<Item = uuid::Uuid>> {
    pub match_id: uuid::Uuid,
    pub win_odds_gap: f64,
    pub role_gap: f64,
    pub players: T1,
}
#[derive(Debug)]
pub struct InsertMatchResultParams<
    T1: crate::ArraySql<Item = uuid::Uuid>,
    T2: crate::JsonSql,
    T3: crate::StringSql,
> {
    pub match_id: uuid::Uuid,
    pub winning_team: i16,
    pub seats: T1,
    pub bridge_story: Option<T2>,
    pub map_name: Option<T3>,
    pub recorded: bool,
}
#[derive(Debug)]
pub struct InsertCampaignCombatRowsParams<T1: crate::JsonSql> {
    pub match_id: uuid::Uuid,
    pub playtime_seconds: i64,
    pub seats: T1,
}
#[derive(Debug)]
pub struct InsertCampaignRelationshipsParams<
    T1: crate::ArraySql<Item = uuid::Uuid>,
    T2: crate::JsonSql,
> {
    pub match_id: uuid::Uuid,
    pub seats: T1,
    pub pairs: T2,
}
#[derive(Clone, Copy, Debug)]
pub struct UpdatePlayerRatingAndProtectionParams {
    pub rating: f64,
    pub uncertainty: f64,
    pub autofill_protected: Option<bool>,
    pub player_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct MarkReservationFinishedParams {
    pub expires_at: Option<i64>,
    pub reservation_id: uuid::Uuid,
}
#[derive(Debug, Clone, PartialEq, Copy)]
pub struct UpsertTicketForParty {
    pub id: uuid::Uuid,
    pub expected_size: i16,
}
#[derive(Debug, Clone, PartialEq, Copy)]
pub struct GetTicketMembershipStats {
    pub count: i64,
    pub incompatible: bool,
}
#[derive(Debug, Clone, PartialEq)]
pub struct GetQueueEntryStatus {
    pub queued_at: i64,
    pub expected_size: i16,
    pub joined: i64,
    pub reservation_id: Option<uuid::Uuid>,
    pub state: Option<String>,
    pub deadline: Option<i64>,
    pub seat: Option<i16>,
    pub accepted: bool,
    pub invitation: Option<Vec<u8>>,
    pub arena: bool,
    pub accepted_count: i64,
}
pub struct GetQueueEntryStatusBorrowed<'a> {
    pub queued_at: i64,
    pub expected_size: i16,
    pub joined: i64,
    pub reservation_id: Option<uuid::Uuid>,
    pub state: Option<&'a str>,
    pub deadline: Option<i64>,
    pub seat: Option<i16>,
    pub accepted: bool,
    pub invitation: Option<&'a [u8]>,
    pub arena: bool,
    pub accepted_count: i64,
}
impl<'a> From<GetQueueEntryStatusBorrowed<'a>> for GetQueueEntryStatus {
    fn from(
        GetQueueEntryStatusBorrowed {
            queued_at,
            expected_size,
            joined,
            reservation_id,
            state,
            deadline,
            seat,
            accepted,
            invitation,
            arena,
            accepted_count,
        }: GetQueueEntryStatusBorrowed<'a>,
    ) -> Self {
        Self {
            queued_at,
            expected_size,
            joined,
            reservation_id,
            state: state.map(|v| v.into()),
            deadline,
            seat,
            accepted,
            invitation: invitation.map(|v| v.into()),
            arena,
            accepted_count,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct GetTicketReservationState {
    pub reservation_id: Option<uuid::Uuid>,
    pub state: Option<String>,
}
pub struct GetTicketReservationStateBorrowed<'a> {
    pub reservation_id: Option<uuid::Uuid>,
    pub state: Option<&'a str>,
}
impl<'a> From<GetTicketReservationStateBorrowed<'a>> for GetTicketReservationState {
    fn from(
        GetTicketReservationStateBorrowed {
            reservation_id,
            state,
        }: GetTicketReservationStateBorrowed<'a>,
    ) -> Self {
        Self {
            reservation_id,
            state: state.map(|v| v.into()),
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct GetQueueCancellationInfo {
    pub ticket_id: uuid::Uuid,
    pub reservation_id: Option<uuid::Uuid>,
    pub state: Option<String>,
    pub queued_at: i64,
}
pub struct GetQueueCancellationInfoBorrowed<'a> {
    pub ticket_id: uuid::Uuid,
    pub reservation_id: Option<uuid::Uuid>,
    pub state: Option<&'a str>,
    pub queued_at: i64,
}
impl<'a> From<GetQueueCancellationInfoBorrowed<'a>> for GetQueueCancellationInfo {
    fn from(
        GetQueueCancellationInfoBorrowed {
            ticket_id,
            reservation_id,
            state,
            queued_at,
        }: GetQueueCancellationInfoBorrowed<'a>,
    ) -> Self {
        Self {
            ticket_id,
            reservation_id,
            state: state.map(|v| v.into()),
            queued_at,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct ListWaitingQueueRows {
    pub ticket_id: uuid::Uuid,
    pub queued_at: i64,
    pub player_id: uuid::Uuid,
    pub rating: f64,
    pub uncertainty: f64,
    pub preferences: serde_json::Value,
    pub locked_role: Option<i16>,
    pub autofill_protected: bool,
    pub role_ratings: serde_json::Value,
}
pub struct ListWaitingQueueRowsBorrowed<'a> {
    pub ticket_id: uuid::Uuid,
    pub queued_at: i64,
    pub player_id: uuid::Uuid,
    pub rating: f64,
    pub uncertainty: f64,
    pub preferences: postgres_types::Json<&'a serde_json::value::RawValue>,
    pub locked_role: Option<i16>,
    pub autofill_protected: bool,
    pub role_ratings: postgres_types::Json<&'a serde_json::value::RawValue>,
}
impl<'a> From<ListWaitingQueueRowsBorrowed<'a>> for ListWaitingQueueRows {
    fn from(
        ListWaitingQueueRowsBorrowed {
            ticket_id,
            queued_at,
            player_id,
            rating,
            uncertainty,
            preferences,
            locked_role,
            autofill_protected,
            role_ratings,
        }: ListWaitingQueueRowsBorrowed<'a>,
    ) -> Self {
        Self {
            ticket_id,
            queued_at,
            player_id,
            rating,
            uncertainty,
            preferences: serde_json::from_str(preferences.0.get()).unwrap(),
            locked_role,
            autofill_protected,
            role_ratings: serde_json::from_str(role_ratings.0.get()).unwrap(),
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct ListActiveRooms {
    pub id: uuid::Uuid,
    pub region: String,
    pub state: String,
    pub port: Option<i32>,
    pub expires_at: Option<i64>,
    pub arena: bool,
    pub coop: bool,
}
pub struct ListActiveRoomsBorrowed<'a> {
    pub id: uuid::Uuid,
    pub region: &'a str,
    pub state: &'a str,
    pub port: Option<i32>,
    pub expires_at: Option<i64>,
    pub arena: bool,
    pub coop: bool,
}
impl<'a> From<ListActiveRoomsBorrowed<'a>> for ListActiveRooms {
    fn from(
        ListActiveRoomsBorrowed {
            id,
            region,
            state,
            port,
            expires_at,
            arena,
            coop,
        }: ListActiveRoomsBorrowed<'a>,
    ) -> Self {
        Self {
            id,
            region: region.into(),
            state: state.into(),
            port,
            expires_at,
            arena,
            coop,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct ListTeammateRatingsForPlayers {
    pub members: Vec<uuid::Uuid>,
    pub effect: f64,
    pub games: i64,
}
pub struct ListTeammateRatingsForPlayersBorrowed<'a> {
    pub members: crate::ArrayIterator<'a, uuid::Uuid>,
    pub effect: f64,
    pub games: i64,
}
impl<'a> From<ListTeammateRatingsForPlayersBorrowed<'a>> for ListTeammateRatingsForPlayers {
    fn from(
        ListTeammateRatingsForPlayersBorrowed {
            members,
            effect,
            games,
        }: ListTeammateRatingsForPlayersBorrowed<'a>,
    ) -> Self {
        Self {
            members: members.map(|v| v).collect(),
            effect,
            games,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct ListRecentQualitySamples {
    pub win_odds_gap: f64,
    pub role_gap: f64,
    pub players: Vec<uuid::Uuid>,
}
pub struct ListRecentQualitySamplesBorrowed<'a> {
    pub win_odds_gap: f64,
    pub role_gap: f64,
    pub players: crate::ArrayIterator<'a, uuid::Uuid>,
}
impl<'a> From<ListRecentQualitySamplesBorrowed<'a>> for ListRecentQualitySamples {
    fn from(
        ListRecentQualitySamplesBorrowed {
            win_odds_gap,
            role_gap,
            players,
        }: ListRecentQualitySamplesBorrowed<'a>,
    ) -> Self {
        Self {
            win_odds_gap,
            role_gap,
            players: players.map(|v| v).collect(),
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct ListCampaignResultsForBackfill {
    pub match_id: uuid::Uuid,
    pub winning_team: i16,
    pub seats: Vec<uuid::Uuid>,
}
pub struct ListCampaignResultsForBackfillBorrowed<'a> {
    pub match_id: uuid::Uuid,
    pub winning_team: i16,
    pub seats: crate::ArrayIterator<'a, uuid::Uuid>,
}
impl<'a> From<ListCampaignResultsForBackfillBorrowed<'a>> for ListCampaignResultsForBackfill {
    fn from(
        ListCampaignResultsForBackfillBorrowed {
            match_id,
            winning_team,
            seats,
        }: ListCampaignResultsForBackfillBorrowed<'a>,
    ) -> Self {
        Self {
            match_id,
            winning_team,
            seats: seats.map(|v| v).collect(),
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct ListResultPlayersForReservation {
    pub id: uuid::Uuid,
    pub seat: i16,
    pub rating: f64,
    pub uncertainty: f64,
    pub preferences: serde_json::Value,
    pub role_rating: Option<f64>,
    pub role_uncertainty: Option<f64>,
    pub role_games: Option<i64>,
}
pub struct ListResultPlayersForReservationBorrowed<'a> {
    pub id: uuid::Uuid,
    pub seat: i16,
    pub rating: f64,
    pub uncertainty: f64,
    pub preferences: postgres_types::Json<&'a serde_json::value::RawValue>,
    pub role_rating: Option<f64>,
    pub role_uncertainty: Option<f64>,
    pub role_games: Option<i64>,
}
impl<'a> From<ListResultPlayersForReservationBorrowed<'a>> for ListResultPlayersForReservation {
    fn from(
        ListResultPlayersForReservationBorrowed {
            id,
            seat,
            rating,
            uncertainty,
            preferences,
            role_rating,
            role_uncertainty,
            role_games,
        }: ListResultPlayersForReservationBorrowed<'a>,
    ) -> Self {
        Self {
            id,
            seat,
            rating,
            uncertainty,
            preferences: serde_json::from_str(preferences.0.get()).unwrap(),
            role_rating,
            role_uncertainty,
            role_games,
        }
    }
}
use crate::client::async_::GenericClient;
use futures::{self, StreamExt, TryStreamExt};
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
pub struct UuidUuidQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<uuid::Uuid, tokio_postgres::Error>,
    mapper: fn(uuid::Uuid) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> UuidUuidQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(uuid::Uuid) -> R) -> UuidUuidQuery<'c, 'a, 's, C, R, N> {
        UuidUuidQuery {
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
pub struct UpsertTicketForPartyQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<UpsertTicketForParty, tokio_postgres::Error>,
    mapper: fn(UpsertTicketForParty) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> UpsertTicketForPartyQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(UpsertTicketForParty) -> R,
    ) -> UpsertTicketForPartyQuery<'c, 'a, 's, C, R, N> {
        UpsertTicketForPartyQuery {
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
pub struct GetTicketMembershipStatsQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<GetTicketMembershipStats, tokio_postgres::Error>,
    mapper: fn(GetTicketMembershipStats) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> GetTicketMembershipStatsQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(GetTicketMembershipStats) -> R,
    ) -> GetTicketMembershipStatsQuery<'c, 'a, 's, C, R, N> {
        GetTicketMembershipStatsQuery {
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
pub struct GetQueueEntryStatusQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<GetQueueEntryStatusBorrowed, tokio_postgres::Error>,
    mapper: fn(GetQueueEntryStatusBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> GetQueueEntryStatusQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(GetQueueEntryStatusBorrowed) -> R,
    ) -> GetQueueEntryStatusQuery<'c, 'a, 's, C, R, N> {
        GetQueueEntryStatusQuery {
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
pub struct GetTicketReservationStateQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(
        &tokio_postgres::Row,
    ) -> Result<GetTicketReservationStateBorrowed, tokio_postgres::Error>,
    mapper: fn(GetTicketReservationStateBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> GetTicketReservationStateQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(GetTicketReservationStateBorrowed) -> R,
    ) -> GetTicketReservationStateQuery<'c, 'a, 's, C, R, N> {
        GetTicketReservationStateQuery {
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
pub struct GetQueueCancellationInfoQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<GetQueueCancellationInfoBorrowed, tokio_postgres::Error>,
    mapper: fn(GetQueueCancellationInfoBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> GetQueueCancellationInfoQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(GetQueueCancellationInfoBorrowed) -> R,
    ) -> GetQueueCancellationInfoQuery<'c, 'a, 's, C, R, N> {
        GetQueueCancellationInfoQuery {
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
pub struct I64Query<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<i64, tokio_postgres::Error>,
    mapper: fn(i64) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> I64Query<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(i64) -> R) -> I64Query<'c, 'a, 's, C, R, N> {
        I64Query {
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
pub struct ListWaitingQueueRowsQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<ListWaitingQueueRowsBorrowed, tokio_postgres::Error>,
    mapper: fn(ListWaitingQueueRowsBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListWaitingQueueRowsQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListWaitingQueueRowsBorrowed) -> R,
    ) -> ListWaitingQueueRowsQuery<'c, 'a, 's, C, R, N> {
        ListWaitingQueueRowsQuery {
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
pub struct ListActiveRoomsQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<ListActiveRoomsBorrowed, tokio_postgres::Error>,
    mapper: fn(ListActiveRoomsBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListActiveRoomsQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListActiveRoomsBorrowed) -> R,
    ) -> ListActiveRoomsQuery<'c, 'a, 's, C, R, N> {
        ListActiveRoomsQuery {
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
pub struct StringQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<&str, tokio_postgres::Error>,
    mapper: fn(&str) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> StringQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(&str) -> R) -> StringQuery<'c, 'a, 's, C, R, N> {
        StringQuery {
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
pub struct I16Query<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<i16, tokio_postgres::Error>,
    mapper: fn(i16) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> I16Query<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(i16) -> R) -> I16Query<'c, 'a, 's, C, R, N> {
        I16Query {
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
pub struct ListTeammateRatingsForPlayersQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(
        &tokio_postgres::Row,
    ) -> Result<ListTeammateRatingsForPlayersBorrowed, tokio_postgres::Error>,
    mapper: fn(ListTeammateRatingsForPlayersBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListTeammateRatingsForPlayersQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListTeammateRatingsForPlayersBorrowed) -> R,
    ) -> ListTeammateRatingsForPlayersQuery<'c, 'a, 's, C, R, N> {
        ListTeammateRatingsForPlayersQuery {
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
pub struct ListRecentQualitySamplesQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<ListRecentQualitySamplesBorrowed, tokio_postgres::Error>,
    mapper: fn(ListRecentQualitySamplesBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListRecentQualitySamplesQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListRecentQualitySamplesBorrowed) -> R,
    ) -> ListRecentQualitySamplesQuery<'c, 'a, 's, C, R, N> {
        ListRecentQualitySamplesQuery {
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
pub struct ListCampaignResultsForBackfillQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(
        &tokio_postgres::Row,
    ) -> Result<ListCampaignResultsForBackfillBorrowed, tokio_postgres::Error>,
    mapper: fn(ListCampaignResultsForBackfillBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListCampaignResultsForBackfillQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListCampaignResultsForBackfillBorrowed) -> R,
    ) -> ListCampaignResultsForBackfillQuery<'c, 'a, 's, C, R, N> {
        ListCampaignResultsForBackfillQuery {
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
pub struct ListResultPlayersForReservationQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(
        &tokio_postgres::Row,
    ) -> Result<ListResultPlayersForReservationBorrowed, tokio_postgres::Error>,
    mapper: fn(ListResultPlayersForReservationBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListResultPlayersForReservationQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListResultPlayersForReservationBorrowed) -> R,
    ) -> ListResultPlayersForReservationQuery<'c, 'a, 's, C, R, N> {
        ListResultPlayersForReservationQuery {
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
pub struct AcquireQueueWriteLockStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn acquire_queue_write_lock() -> AcquireQueueWriteLockStmt {
    AcquireQueueWriteLockStmt(
        "WITH lock AS ( SELECT pg_advisory_xact_lock(43524401760411) ) SELECT true AS locked FROM lock",
        None,
    )
}
impl AcquireQueueWriteLockStmt {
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
    ) -> BoolQuery<'c, 'a, 's, C, bool, 0> {
        BoolQuery {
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
pub struct FindPlayerByCredentialStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn find_player_by_credential() -> FindPlayerByCredentialStmt {
    FindPlayerByCredentialStmt("SELECT id FROM players WHERE credential = $1", None)
}
impl FindPlayerByCredentialStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::BytesSql>(
        &'s self,
        client: &'c C,
        credential: &'a Option<T1>,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 1> {
        UuidUuidQuery {
            client,
            params: [credential],
            typed_params: Some([(credential, postgres_types::Type::BYTEA)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct UpsertPlayerByCredentialStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn upsert_player_by_credential() -> UpsertPlayerByCredentialStmt {
    UpsertPlayerByCredentialStmt(
        "INSERT INTO players ( id, credential ) VALUES ( $1, $2 ) ON CONFLICT (credential) DO UPDATE SET credential = excluded.credential RETURNING id",
        None,
    )
}
impl UpsertPlayerByCredentialStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::BytesSql>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
        credential: &'a Option<T1>,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2> {
        UuidUuidQuery {
            client,
            params: [id, credential],
            typed_params: Some([
                (id, postgres_types::Type::UUID),
                (credential, postgres_types::Type::BYTEA),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::BytesSql>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        UpsertPlayerByCredentialParams<T1>,
        UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2>,
        C,
    > for UpsertPlayerByCredentialStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a UpsertPlayerByCredentialParams<T1>,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2> {
        self.bind(client, &params.id, &params.credential)
    }
}
pub struct RecordPartyOccasionsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn record_party_occasions() -> RecordPartyOccasionsStmt {
    RecordPartyOccasionsStmt(
        "INSERT INTO party_occasions ( party_id, low_player, high_player, joined_at, arena, shared ) SELECT $1, least($2::uuid, members.peer), greatest($2::uuid, members.peer), $3, $4, $5 FROM unnest($6::uuid[]) AS members(peer) WHERE members.peer <> $2::uuid ON CONFLICT DO NOTHING",
        None,
    )
}
impl RecordPartyOccasionsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = uuid::Uuid>>(
        &'s self,
        client: &'c C,
        party_id: &'a uuid::Uuid,
        player_id: &'a uuid::Uuid,
        joined_at: &'a i64,
        arena: &'a bool,
        shared: &'a bool,
        peers: &'a T1,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 6]> =
            Some([
                (party_id, postgres_types::Type::UUID),
                (player_id, postgres_types::Type::UUID),
                (joined_at, postgres_types::Type::INT8),
                (arena, postgres_types::Type::BOOL),
                (shared, postgres_types::Type::BOOL),
                (peers, postgres_types::Type::UUID_ARRAY),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[party_id, player_id, joined_at, arena, shared, peers],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync, T1: crate::ArraySql<Item = uuid::Uuid>>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        RecordPartyOccasionsParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for RecordPartyOccasionsStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a RecordPartyOccasionsParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.party_id,
            &params.player_id,
            &params.joined_at,
            &params.arena,
            &params.shared,
            &params.peers,
        ))
    }
}
pub struct PlayerExistsInQueueStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn player_exists_in_queue() -> PlayerExistsInQueueStmt {
    PlayerExistsInQueueStmt(
        "SELECT EXISTS ( SELECT 1 FROM queue_players WHERE player_id = $1 )::bool AS exists",
        None,
    )
}
impl PlayerExistsInQueueStmt {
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
    ) -> BoolQuery<'c, 'a, 's, C, bool, 1> {
        BoolQuery {
            client,
            params: [player_id],
            typed_params: Some([(player_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct UpsertTicketForPartyStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn upsert_ticket_for_party() -> UpsertTicketForPartyStmt {
    UpsertTicketForPartyStmt(
        "INSERT INTO tickets ( id, party_code, expected_size, queued_at ) VALUES ( $1, $2, $3, $4 ) ON CONFLICT (party_code) DO UPDATE SET party_code = excluded.party_code RETURNING id, expected_size",
        None,
    )
}
impl UpsertTicketForPartyStmt {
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
        id: &'a uuid::Uuid,
        party_code: &'a Option<uuid::Uuid>,
        expected_size: &'a i16,
        queued_at: &'a i64,
    ) -> UpsertTicketForPartyQuery<'c, 'a, 's, C, UpsertTicketForParty, 4> {
        UpsertTicketForPartyQuery {
            client,
            params: [id, party_code, expected_size, queued_at],
            typed_params: Some([
                (id, postgres_types::Type::UUID),
                (party_code, postgres_types::Type::UUID),
                (expected_size, postgres_types::Type::INT2),
                (queued_at, postgres_types::Type::INT8),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<UpsertTicketForParty, tokio_postgres::Error> {
                    Ok(UpsertTicketForParty {
                        id: row.try_get(0)?,
                        expected_size: row.try_get(1)?,
                    })
                },
            mapper: |it| UpsertTicketForParty::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        UpsertTicketForPartyParams,
        UpsertTicketForPartyQuery<'c, 'a, 's, C, UpsertTicketForParty, 4>,
        C,
    > for UpsertTicketForPartyStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a UpsertTicketForPartyParams,
    ) -> UpsertTicketForPartyQuery<'c, 'a, 's, C, UpsertTicketForParty, 4> {
        self.bind(
            client,
            &params.id,
            &params.party_code,
            &params.expected_size,
            &params.queued_at,
        )
    }
}
pub struct GetTicketMembershipStatsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_ticket_membership_stats() -> GetTicketMembershipStatsStmt {
    GetTicketMembershipStatsStmt(
        "SELECT count(*)::bigint AS count, coalesce(bool_or(coalesce(preferences ->> 'mode', 'Campaign') <> $1::text), false)::bool AS incompatible FROM queue_players WHERE ticket_id = $2",
        None,
    )
}
impl GetTicketMembershipStatsStmt {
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
        mode: &'a T1,
        ticket_id: &'a uuid::Uuid,
    ) -> GetTicketMembershipStatsQuery<'c, 'a, 's, C, GetTicketMembershipStats, 2> {
        GetTicketMembershipStatsQuery {
            client,
            params: [mode, ticket_id],
            typed_params: Some([
                (mode, postgres_types::Type::TEXT),
                (ticket_id, postgres_types::Type::UUID),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<GetTicketMembershipStats, tokio_postgres::Error> {
                Ok(GetTicketMembershipStats {
                    count: row.try_get(0)?,
                    incompatible: row.try_get(1)?,
                })
            },
            mapper: |it| GetTicketMembershipStats::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        GetTicketMembershipStatsParams<T1>,
        GetTicketMembershipStatsQuery<'c, 'a, 's, C, GetTicketMembershipStats, 2>,
        C,
    > for GetTicketMembershipStatsStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a GetTicketMembershipStatsParams<T1>,
    ) -> GetTicketMembershipStatsQuery<'c, 'a, 's, C, GetTicketMembershipStats, 2> {
        self.bind(client, &params.mode, &params.ticket_id)
    }
}
pub struct ListTicketPlayerIdsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_ticket_player_ids() -> ListTicketPlayerIdsStmt {
    ListTicketPlayerIdsStmt(
        "SELECT player_id FROM queue_players WHERE ticket_id = $1",
        None,
    )
}
impl ListTicketPlayerIdsStmt {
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
        ticket_id: &'a uuid::Uuid,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 1> {
        UuidUuidQuery {
            client,
            params: [ticket_id],
            typed_params: Some([(ticket_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct InsertQueuePlayerStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn insert_queue_player() -> InsertQueuePlayerStmt {
    InsertQueuePlayerStmt(
        "INSERT INTO queue_players ( player_id, ticket_id, preferences, flushed_at, admission_traceparent ) VALUES ( $1, $2, $3, $4, $5 )",
        None,
    )
}
impl InsertQueuePlayerStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::JsonSql, T2: crate::StringSql>(
        &'s self,
        client: &'c C,
        player_id: &'a uuid::Uuid,
        ticket_id: &'a uuid::Uuid,
        preferences: &'a T1,
        flushed_at: &'a i64,
        admission_traceparent: &'a Option<T2>,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 5]> =
            Some([
                (player_id, postgres_types::Type::UUID),
                (ticket_id, postgres_types::Type::UUID),
                (preferences, postgres_types::Type::JSONB),
                (flushed_at, postgres_types::Type::INT8),
                (admission_traceparent, postgres_types::Type::TEXT),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[
                player_id,
                ticket_id,
                preferences,
                flushed_at,
                admission_traceparent,
            ],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync, T1: crate::JsonSql, T2: crate::StringSql>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        InsertQueuePlayerParams<T1, T2>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for InsertQueuePlayerStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a InsertQueuePlayerParams<T1, T2>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.player_id,
            &params.ticket_id,
            &params.preferences,
            &params.flushed_at,
            &params.admission_traceparent,
        ))
    }
}
pub struct TouchQueuePlayerFlushedAtStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn touch_queue_player_flushed_at() -> TouchQueuePlayerFlushedAtStmt {
    TouchQueuePlayerFlushedAtStmt(
        "UPDATE queue_players SET flushed_at = $1 WHERE player_id = $2",
        None,
    )
}
impl TouchQueuePlayerFlushedAtStmt {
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
        flushed_at: &'a i64,
        player_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (flushed_at, postgres_types::Type::INT8),
                (player_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[flushed_at, player_id],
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
        TouchQueuePlayerFlushedAtParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for TouchQueuePlayerFlushedAtStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a TouchQueuePlayerFlushedAtParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.flushed_at, &params.player_id))
    }
}
pub struct GetQueueEntryStatusStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_queue_entry_status() -> GetQueueEntryStatusStmt {
    GetQueueEntryStatusStmt(
        "SELECT t.queued_at, t.expected_size, ( SELECT count(*) FROM queue_players q2 WHERE q2.ticket_id = q.ticket_id )::bigint AS joined, q.reservation_id, r.state, r.deadline, q.seat, q.accepted, q.invitation, coalesce(r.arena, (q.preferences ->> 'mode') = 'Arena', false)::bool AS arena, ( SELECT count(*) FROM queue_players q3 WHERE q3.reservation_id = q.reservation_id AND q3.accepted )::bigint AS accepted_count FROM queue_players q JOIN tickets t ON t.id = q.ticket_id LEFT JOIN reservations r ON r.id = q.reservation_id WHERE q.player_id = $1",
        None,
    )
}
impl GetQueueEntryStatusStmt {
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
    ) -> GetQueueEntryStatusQuery<'c, 'a, 's, C, GetQueueEntryStatus, 1> {
        GetQueueEntryStatusQuery {
            client,
            params: [player_id],
            typed_params: Some([(player_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<GetQueueEntryStatusBorrowed, tokio_postgres::Error> {
                Ok(GetQueueEntryStatusBorrowed {
                    queued_at: row.try_get(0)?,
                    expected_size: row.try_get(1)?,
                    joined: row.try_get(2)?,
                    reservation_id: row.try_get(3)?,
                    state: row.try_get(4)?,
                    deadline: row.try_get(5)?,
                    seat: row.try_get(6)?,
                    accepted: row.try_get(7)?,
                    invitation: row.try_get(8)?,
                    arena: row.try_get(9)?,
                    accepted_count: row.try_get(10)?,
                })
            },
            mapper: |it| GetQueueEntryStatus::from(it),
        }
    }
}
pub struct DeleteDeclinedReservationPlayersStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn delete_declined_reservation_players() -> DeleteDeclinedReservationPlayersStmt {
    DeleteDeclinedReservationPlayersStmt(
        "DELETE FROM queue_players qp WHERE qp.reservation_id = $1::uuid AND ( qp.player_id = ANY($2::uuid[]) OR qp.ticket_id IN ( SELECT party.queue_ticket FROM social_parties party JOIN queue_players declined ON declined.ticket_id = party.queue_ticket WHERE declined.reservation_id = $1::uuid AND declined.player_id = ANY($2::uuid[]) ) ) RETURNING qp.ticket_id",
        None,
    )
}
impl DeleteDeclinedReservationPlayersStmt {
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
        reservation_id: &'a uuid::Uuid,
        player_ids: &'a T1,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2> {
        UuidUuidQuery {
            client,
            params: [reservation_id, player_ids],
            typed_params: Some([
                (reservation_id, postgres_types::Type::UUID),
                (player_ids, postgres_types::Type::UUID_ARRAY),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = uuid::Uuid>>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        DeleteDeclinedReservationPlayersParams<T1>,
        UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2>,
        C,
    > for DeleteDeclinedReservationPlayersStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a DeleteDeclinedReservationPlayersParams<T1>,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2> {
        self.bind(client, &params.reservation_id, &params.player_ids)
    }
}
pub struct DeleteEmptyTicketsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn delete_empty_tickets() -> DeleteEmptyTicketsStmt {
    DeleteEmptyTicketsStmt(
        "DELETE FROM tickets t WHERE t.id = ANY($1::uuid[]) AND NOT EXISTS ( SELECT 1 FROM queue_players q WHERE q.ticket_id = t.id )",
        None,
    )
}
impl DeleteEmptyTicketsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = uuid::Uuid>>(
        &'s self,
        client: &'c C,
        ticket_ids: &'a T1,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(ticket_ids, postgres_types::Type::UUID_ARRAY)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[ticket_ids],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct ShrinkPartialTicketsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn shrink_partial_tickets() -> ShrinkPartialTicketsStmt {
    ShrinkPartialTicketsStmt(
        "UPDATE tickets t SET expected_size = remaining.size, party_code = NULL FROM ( SELECT ticket_id, count(*)::smallint AS size FROM queue_players WHERE ticket_id = ANY($1::uuid[]) GROUP BY ticket_id ) remaining WHERE t.id = remaining.ticket_id",
        None,
    )
}
impl ShrinkPartialTicketsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = uuid::Uuid>>(
        &'s self,
        client: &'c C,
        ticket_ids: &'a T1,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(ticket_ids, postgres_types::Type::UUID_ARRAY)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[ticket_ids],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct ReleaseReservationQueuePlayersStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn release_reservation_queue_players() -> ReleaseReservationQueuePlayersStmt {
    ReleaseReservationQueuePlayersStmt(
        "UPDATE queue_players SET reservation_id = NULL, seat = NULL, accepted = false, invitation = NULL, flushed_at = $1 WHERE reservation_id = $2",
        None,
    )
}
impl ReleaseReservationQueuePlayersStmt {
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
        flushed_at: &'a i64,
        reservation_id: &'a Option<uuid::Uuid>,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (flushed_at, postgres_types::Type::INT8),
                (reservation_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[flushed_at, reservation_id],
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
        ReleaseReservationQueuePlayersParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for ReleaseReservationQueuePlayersStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a ReleaseReservationQueuePlayersParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.flushed_at, &params.reservation_id))
    }
}
pub struct CancelReservationStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn cancel_reservation() -> CancelReservationStmt {
    CancelReservationStmt(
        "UPDATE reservations SET state = 'canceled' WHERE id = $1",
        None,
    )
}
impl CancelReservationStmt {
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
        reservation_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(reservation_id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[reservation_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct GetTicketReservationStateStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_ticket_reservation_state() -> GetTicketReservationStateStmt {
    GetTicketReservationStateStmt(
        "SELECT q.reservation_id, r.state FROM queue_players q LEFT JOIN reservations r ON r.id = q.reservation_id WHERE q.ticket_id = $1 LIMIT 1",
        None,
    )
}
impl GetTicketReservationStateStmt {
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
        ticket_id: &'a uuid::Uuid,
    ) -> GetTicketReservationStateQuery<'c, 'a, 's, C, GetTicketReservationState, 1> {
        GetTicketReservationStateQuery {
            client,
            params: [ticket_id],
            typed_params: Some([(ticket_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<GetTicketReservationStateBorrowed, tokio_postgres::Error> {
                Ok(GetTicketReservationStateBorrowed {
                    reservation_id: row.try_get(0)?,
                    state: row.try_get(1)?,
                })
            },
            mapper: |it| GetTicketReservationState::from(it),
        }
    }
}
pub struct DeleteTicketByIdStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn delete_ticket_by_id() -> DeleteTicketByIdStmt {
    DeleteTicketByIdStmt("DELETE FROM tickets WHERE id = $1", None)
}
impl DeleteTicketByIdStmt {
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
        ticket_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(ticket_id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[ticket_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct GetQueueCancellationInfoStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_queue_cancellation_info() -> GetQueueCancellationInfoStmt {
    GetQueueCancellationInfoStmt(
        "SELECT q.ticket_id, q.reservation_id, r.state, t.queued_at FROM queue_players q JOIN tickets t ON t.id = q.ticket_id LEFT JOIN reservations r ON r.id = q.reservation_id WHERE q.player_id = $1",
        None,
    )
}
impl GetQueueCancellationInfoStmt {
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
    ) -> GetQueueCancellationInfoQuery<'c, 'a, 's, C, GetQueueCancellationInfo, 1> {
        GetQueueCancellationInfoQuery {
            client,
            params: [player_id],
            typed_params: Some([(player_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<GetQueueCancellationInfoBorrowed, tokio_postgres::Error> {
                Ok(GetQueueCancellationInfoBorrowed {
                    ticket_id: row.try_get(0)?,
                    reservation_id: row.try_get(1)?,
                    state: row.try_get(2)?,
                    queued_at: row.try_get(3)?,
                })
            },
            mapper: |it| GetQueueCancellationInfo::from(it),
        }
    }
}
pub struct DeleteQueuePlayerStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn delete_queue_player() -> DeleteQueuePlayerStmt {
    DeleteQueuePlayerStmt("DELETE FROM queue_players WHERE player_id = $1", None)
}
impl DeleteQueuePlayerStmt {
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
        player_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(player_id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[player_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct DeleteTicketIfEmptyStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn delete_ticket_if_empty() -> DeleteTicketIfEmptyStmt {
    DeleteTicketIfEmptyStmt(
        "DELETE FROM tickets t WHERE t.id = $1 AND NOT EXISTS ( SELECT 1 FROM queue_players q WHERE q.ticket_id = t.id )",
        None,
    )
}
impl DeleteTicketIfEmptyStmt {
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
        ticket_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(ticket_id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[ticket_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct FindActiveReadyPlayerStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn find_active_ready_player() -> FindActiveReadyPlayerStmt {
    FindActiveReadyPlayerStmt(
        "SELECT q.player_id FROM queue_players q JOIN reservations r ON r.id = q.reservation_id WHERE q.player_id = $1 AND r.id = $2 AND r.state = 'ready' AND r.deadline > $3",
        None,
    )
}
impl FindActiveReadyPlayerStmt {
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
        reservation_id: &'a uuid::Uuid,
        now: &'a i64,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 3> {
        UuidUuidQuery {
            client,
            params: [player_id, reservation_id, now],
            typed_params: Some([
                (player_id, postgres_types::Type::UUID),
                (reservation_id, postgres_types::Type::UUID),
                (now, postgres_types::Type::INT8),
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
        FindActiveReadyPlayerParams,
        UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 3>,
        C,
    > for FindActiveReadyPlayerStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a FindActiveReadyPlayerParams,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 3> {
        self.bind(
            client,
            &params.player_id,
            &params.reservation_id,
            &params.now,
        )
    }
}
pub struct AcceptReadyCheckPlayerStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn accept_ready_check_player() -> AcceptReadyCheckPlayerStmt {
    AcceptReadyCheckPlayerStmt(
        "UPDATE queue_players SET accepted = true WHERE player_id = $1",
        None,
    )
}
impl AcceptReadyCheckPlayerStmt {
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
        player_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(player_id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[player_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct StartReservationIfAllAcceptedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn start_reservation_if_all_accepted() -> StartReservationIfAllAcceptedStmt {
    StartReservationIfAllAcceptedStmt(
        "UPDATE reservations SET state = 'starting', expires_at = $1 WHERE id = $2 AND ( SELECT count(*) FROM queue_players WHERE reservation_id = $2 AND accepted ) = 10",
        None,
    )
}
impl StartReservationIfAllAcceptedStmt {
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
        expires_at: &'a Option<i64>,
        reservation_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (expires_at, postgres_types::Type::INT8),
                (reservation_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[expires_at, reservation_id],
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
        StartReservationIfAllAcceptedParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for StartReservationIfAllAcceptedStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a StartReservationIfAllAcceptedParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.expires_at, &params.reservation_id))
    }
}
pub struct ListExpiredReadyReservationsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_expired_ready_reservations() -> ListExpiredReadyReservationsStmt {
    ListExpiredReadyReservationsStmt(
        "SELECT id FROM reservations WHERE state = 'ready' AND deadline <= $1",
        None,
    )
}
impl ListExpiredReadyReservationsStmt {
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
        now: &'a i64,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 1> {
        UuidUuidQuery {
            client,
            params: [now],
            typed_params: Some([(now, postgres_types::Type::INT8)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct ListUnreadyReservationPlayersStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_unready_reservation_players() -> ListUnreadyReservationPlayersStmt {
    ListUnreadyReservationPlayersStmt(
        "SELECT player_id FROM queue_players WHERE reservation_id = $1 AND NOT accepted",
        None,
    )
}
impl ListUnreadyReservationPlayersStmt {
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
        reservation_id: &'a Option<uuid::Uuid>,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 1> {
        UuidUuidQuery {
            client,
            params: [reservation_id],
            typed_params: Some([(reservation_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct ExpireStaleTicketsWithWaitStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn expire_stale_tickets_with_wait() -> ExpireStaleTicketsWithWaitStmt {
    ExpireStaleTicketsWithWaitStmt(
        "WITH expired AS ( DELETE FROM tickets WHERE id IN ( SELECT ticket_id FROM queue_players WHERE reservation_id IS NULL AND flushed_at < $1 ) RETURNING queued_at ) SELECT queued_at FROM expired ORDER BY queued_at LIMIT 100",
        None,
    )
}
impl ExpireStaleTicketsWithWaitStmt {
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
        stale_before: &'a i64,
    ) -> I64Query<'c, 'a, 's, C, i64, 1> {
        I64Query {
            client,
            params: [stale_before],
            typed_params: Some([(stale_before, postgres_types::Type::INT8)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct ExpireStaleTicketsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn expire_stale_tickets() -> ExpireStaleTicketsStmt {
    ExpireStaleTicketsStmt(
        "DELETE FROM tickets WHERE id IN ( SELECT ticket_id FROM queue_players WHERE reservation_id IS NULL AND flushed_at < $1 )",
        None,
    )
}
impl ExpireStaleTicketsStmt {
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
        stale_before: &'a i64,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(stale_before, postgres_types::Type::INT8)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[stale_before],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct ListWaitingQueueRowsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_waiting_queue_rows() -> ListWaitingQueueRowsStmt {
    ListWaitingQueueRowsStmt(
        "WITH eligible AS ( SELECT t.id, t.queued_at FROM tickets t JOIN queue_players q ON q.ticket_id = t.id GROUP BY t.id HAVING count(*) = t.expected_size AND bool_and(q.reservation_id IS NULL) ) SELECT q.ticket_id, e.queued_at, q.player_id, CASE WHEN q.preferences ->> 'mode' = 'Arena' THEN 25.0 ELSE p.rating END::float8 AS rating, CASE WHEN q.preferences ->> 'mode' = 'Arena' THEN 25.0 / 3 ELSE p.uncertainty END::float8 AS uncertainty, q.preferences, q.locked_role, p.autofill_protected, coalesce( ( SELECT jsonb_object_agg( rr.role, jsonb_build_object( 'rating', rr.rating, 'uncertainty', rr.uncertainty, 'games', rr.games ) ) FROM player_role_ratings rr WHERE rr.player_id = p.id ), '{}'::jsonb )::jsonb AS role_ratings FROM eligible e JOIN queue_players q ON q.ticket_id = e.id JOIN players p ON p.id = q.player_id ORDER BY q.player_id",
        None,
    )
}
impl ListWaitingQueueRowsStmt {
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
    ) -> ListWaitingQueueRowsQuery<'c, 'a, 's, C, ListWaitingQueueRows, 0> {
        ListWaitingQueueRowsQuery {
            client,
            params: [],
            typed_params: Some([]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<ListWaitingQueueRowsBorrowed, tokio_postgres::Error> {
                Ok(ListWaitingQueueRowsBorrowed {
                    ticket_id: row.try_get(0)?,
                    queued_at: row.try_get(1)?,
                    player_id: row.try_get(2)?,
                    rating: row.try_get(3)?,
                    uncertainty: row.try_get(4)?,
                    preferences: row.try_get(5)?,
                    locked_role: row.try_get(6)?,
                    autofill_protected: row.try_get(7)?,
                    role_ratings: row.try_get(8)?,
                })
            },
            mapper: |it| ListWaitingQueueRows::from(it),
        }
    }
}
pub struct ListEligiblePlayersForReservationStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_eligible_players_for_reservation() -> ListEligiblePlayersForReservationStmt {
    ListEligiblePlayersForReservationStmt(
        "SELECT player_id FROM queue_players WHERE player_id = ANY($1::uuid[]) AND ticket_id = ANY($2::uuid[]) AND reservation_id IS NULL AND flushed_at >= $3 AND coalesce(preferences ->> 'mode', 'Campaign') = $4::text",
        None,
    )
}
impl ListEligiblePlayersForReservationStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<
        'c,
        'a,
        's,
        C: GenericClient,
        T1: crate::ArraySql<Item = uuid::Uuid>,
        T2: crate::ArraySql<Item = uuid::Uuid>,
        T3: crate::StringSql,
    >(
        &'s self,
        client: &'c C,
        player_ids: &'a T1,
        ticket_ids: &'a T2,
        fresh_after: &'a i64,
        mode: &'a T3,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 4> {
        UuidUuidQuery {
            client,
            params: [player_ids, ticket_ids, fresh_after, mode],
            typed_params: Some([
                (player_ids, postgres_types::Type::UUID_ARRAY),
                (ticket_ids, postgres_types::Type::UUID_ARRAY),
                (fresh_after, postgres_types::Type::INT8),
                (mode, postgres_types::Type::TEXT),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
impl<
    'c,
    'a,
    's,
    C: GenericClient,
    T1: crate::ArraySql<Item = uuid::Uuid>,
    T2: crate::ArraySql<Item = uuid::Uuid>,
    T3: crate::StringSql,
>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ListEligiblePlayersForReservationParams<T1, T2, T3>,
        UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 4>,
        C,
    > for ListEligiblePlayersForReservationStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListEligiblePlayersForReservationParams<T1, T2, T3>,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 4> {
        self.bind(
            client,
            &params.player_ids,
            &params.ticket_ids,
            &params.fresh_after,
            &params.mode,
        )
    }
}
pub struct CreateReadyReservationStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn create_ready_reservation() -> CreateReadyReservationStmt {
    CreateReadyReservationStmt(
        "INSERT INTO reservations ( id, region, deadline, state, season_id, arena ) VALUES ( $1, $2, $3, 'ready', $4, $5 )",
        None,
    )
}
impl CreateReadyReservationStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>(
        &'s self,
        client: &'c C,
        id: &'a uuid::Uuid,
        region: &'a T1,
        deadline: &'a i64,
        season_id: &'a Option<i32>,
        arena: &'a bool,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 5]> =
            Some([
                (id, postgres_types::Type::UUID),
                (region, postgres_types::Type::TEXT),
                (deadline, postgres_types::Type::INT8),
                (season_id, postgres_types::Type::INT4),
                (arena, postgres_types::Type::BOOL),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[id, region, deadline, season_id, arena],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync, T1: crate::StringSql>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        CreateReadyReservationParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for CreateReadyReservationStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a CreateReadyReservationParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.id,
            &params.region,
            &params.deadline,
            &params.season_id,
            &params.arena,
        ))
    }
}
pub struct AssignSeatsToReservationStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn assign_seats_to_reservation() -> AssignSeatsToReservationStmt {
    AssignSeatsToReservationStmt(
        "UPDATE queue_players AS q SET reservation_id = $1, seat = (assignment.seat - 1)::smallint FROM unnest($2::uuid[]) WITH ORDINALITY AS assignment(player, seat) WHERE q.player_id = assignment.player",
        None,
    )
}
impl AssignSeatsToReservationStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = uuid::Uuid>>(
        &'s self,
        client: &'c C,
        reservation_id: &'a Option<uuid::Uuid>,
        seats: &'a T1,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (reservation_id, postgres_types::Type::UUID),
                (seats, postgres_types::Type::UUID_ARRAY),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[reservation_id, seats],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync, T1: crate::ArraySql<Item = uuid::Uuid>>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        AssignSeatsToReservationParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for AssignSeatsToReservationStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a AssignSeatsToReservationParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.reservation_id, &params.seats))
    }
}
pub struct ListActiveRoomsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_active_rooms() -> ListActiveRoomsStmt {
    ListActiveRoomsStmt(
        "SELECT id, region, state, port, expires_at, arena, coop FROM reservations WHERE state IN ('starting', 'assigned') OR (state = 'canceled' AND port IS NOT NULL) ORDER BY deadline, id",
        None,
    )
}
impl ListActiveRoomsStmt {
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
    ) -> ListActiveRoomsQuery<'c, 'a, 's, C, ListActiveRooms, 0> {
        ListActiveRoomsQuery {
            client,
            params: [],
            typed_params: Some([]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<ListActiveRoomsBorrowed, tokio_postgres::Error> {
                Ok(ListActiveRoomsBorrowed {
                    id: row.try_get(0)?,
                    region: row.try_get(1)?,
                    state: row.try_get(2)?,
                    port: row.try_get(3)?,
                    expires_at: row.try_get(4)?,
                    arena: row.try_get(5)?,
                    coop: row.try_get(6)?,
                })
            },
            mapper: |it| ListActiveRooms::from(it),
        }
    }
}
pub struct ListAdmissionTraceparentsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_admission_traceparents() -> ListAdmissionTraceparentsStmt {
    ListAdmissionTraceparentsStmt(
        "SELECT admission_traceparent FROM queue_players WHERE reservation_id = $1 AND admission_traceparent IS NOT NULL ORDER BY seat LIMIT 10",
        None,
    )
}
impl ListAdmissionTraceparentsStmt {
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
        reservation_id: &'a Option<uuid::Uuid>,
    ) -> StringQuery<'c, 'a, 's, C, String, 1> {
        StringQuery {
            client,
            params: [reservation_id],
            typed_params: Some([(reservation_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it.into(),
        }
    }
}
pub struct ListOccupiedPortsInRegionStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_occupied_ports_in_region() -> ListOccupiedPortsInRegionStmt {
    ListOccupiedPortsInRegionStmt(
        "SELECT port FROM reservations WHERE region = $1 AND port IS NOT NULL AND (state IN ('starting', 'assigned', 'canceled') OR (state = 'finished' AND expires_at > $2))",
        None,
    )
}
impl ListOccupiedPortsInRegionStmt {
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
        region: &'a T1,
        now: &'a Option<i64>,
    ) -> I32Query<'c, 'a, 's, C, i32, 2> {
        I32Query {
            client,
            params: [region, now],
            typed_params: Some([
                (region, postgres_types::Type::TEXT),
                (now, postgres_types::Type::INT8),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::StringSql>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ListOccupiedPortsInRegionParams<T1>,
        I32Query<'c, 'a, 's, C, i32, 2>,
        C,
    > for ListOccupiedPortsInRegionStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListOccupiedPortsInRegionParams<T1>,
    ) -> I32Query<'c, 'a, 's, C, i32, 2> {
        self.bind(client, &params.region, &params.now)
    }
}
pub struct AssignPortToReservationStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn assign_port_to_reservation() -> AssignPortToReservationStmt {
    AssignPortToReservationStmt(
        "UPDATE reservations SET port = $1 WHERE id = $2 AND state = 'starting'",
        None,
    )
}
impl AssignPortToReservationStmt {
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
        port: &'a Option<i32>,
        reservation_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (port, postgres_types::Type::INT4),
                (reservation_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[port, reservation_id],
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
        AssignPortToReservationParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for AssignPortToReservationStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a AssignPortToReservationParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.port, &params.reservation_id))
    }
}
pub struct ClearCanceledReservationPortStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn clear_canceled_reservation_port() -> ClearCanceledReservationPortStmt {
    ClearCanceledReservationPortStmt(
        "UPDATE reservations SET port = NULL WHERE id = $1 AND state = 'canceled'",
        None,
    )
}
impl ClearCanceledReservationPortStmt {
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
        reservation_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(reservation_id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[reservation_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct SetPlayerInvitationStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn set_player_invitation() -> SetPlayerInvitationStmt {
    SetPlayerInvitationStmt(
        "UPDATE queue_players SET invitation = $1 WHERE reservation_id = $2 AND seat = $3",
        None,
    )
}
impl SetPlayerInvitationStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::BytesSql>(
        &'s self,
        client: &'c C,
        invitation: &'a Option<T1>,
        reservation_id: &'a Option<uuid::Uuid>,
        seat: &'a Option<i16>,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 3]> =
            Some([
                (invitation, postgres_types::Type::BYTEA),
                (reservation_id, postgres_types::Type::UUID),
                (seat, postgres_types::Type::INT2),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[invitation, reservation_id, seat],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync, T1: crate::BytesSql>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        SetPlayerInvitationParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for SetPlayerInvitationStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a SetPlayerInvitationParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.invitation,
            &params.reservation_id,
            &params.seat,
        ))
    }
}
pub struct MarkReservationAssignedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn mark_reservation_assigned() -> MarkReservationAssignedStmt {
    MarkReservationAssignedStmt(
        "UPDATE reservations SET state = 'assigned', expires_at = $1 WHERE id = $2 AND state = 'starting'",
        None,
    )
}
impl MarkReservationAssignedStmt {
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
        expires_at: &'a Option<i64>,
        reservation_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (expires_at, postgres_types::Type::INT8),
                (reservation_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[expires_at, reservation_id],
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
        MarkReservationAssignedParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for MarkReservationAssignedStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a MarkReservationAssignedParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.expires_at, &params.reservation_id))
    }
}
pub struct ListPublishedTicketTimesStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_published_ticket_times() -> ListPublishedTicketTimesStmt {
    ListPublishedTicketTimesStmt(
        "SELECT t.queued_at FROM tickets t WHERE EXISTS ( SELECT 1 FROM queue_players q WHERE q.ticket_id = t.id AND q.reservation_id = $1 )",
        None,
    )
}
impl ListPublishedTicketTimesStmt {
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
        reservation_id: &'a Option<uuid::Uuid>,
    ) -> I64Query<'c, 'a, 's, C, i64, 1> {
        I64Query {
            client,
            params: [reservation_id],
            typed_params: Some([(reservation_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct GetReservationCoopFlagStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_reservation_coop_flag() -> GetReservationCoopFlagStmt {
    GetReservationCoopFlagStmt("SELECT coop FROM reservations WHERE id = $1", None)
}
impl GetReservationCoopFlagStmt {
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
        reservation_id: &'a uuid::Uuid,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 1> {
        BoolQuery {
            client,
            params: [reservation_id],
            typed_params: Some([(reservation_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct ListReservationPlayerIdsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_reservation_player_ids() -> ListReservationPlayerIdsStmt {
    ListReservationPlayerIdsStmt(
        "SELECT player_id FROM queue_players WHERE reservation_id = $1",
        None,
    )
}
impl ListReservationPlayerIdsStmt {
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
        reservation_id: &'a Option<uuid::Uuid>,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 1> {
        UuidUuidQuery {
            client,
            params: [reservation_id],
            typed_params: Some([(reservation_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct TouchReservationPlayersFlushedAtStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn touch_reservation_players_flushed_at() -> TouchReservationPlayersFlushedAtStmt {
    TouchReservationPlayersFlushedAtStmt(
        "UPDATE queue_players SET flushed_at = $1 WHERE reservation_id = $2",
        None,
    )
}
impl TouchReservationPlayersFlushedAtStmt {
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
        flushed_at: &'a i64,
        reservation_id: &'a Option<uuid::Uuid>,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (flushed_at, postgres_types::Type::INT8),
                (reservation_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[flushed_at, reservation_id],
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
        TouchReservationPlayersFlushedAtParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for TouchReservationPlayersFlushedAtStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a TouchReservationPlayersFlushedAtParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.flushed_at, &params.reservation_id))
    }
}
pub struct GetAssignedPlayerSeatStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_assigned_player_seat() -> GetAssignedPlayerSeatStmt {
    GetAssignedPlayerSeatStmt(
        "SELECT q.seat FROM queue_players q JOIN reservations r ON r.id = q.reservation_id WHERE r.id = $1 AND q.player_id = $2 AND r.state = 'assigned'",
        None,
    )
}
impl GetAssignedPlayerSeatStmt {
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
        reservation_id: &'a uuid::Uuid,
        player_id: &'a uuid::Uuid,
    ) -> I16Query<'c, 'a, 's, C, i16, 2> {
        I16Query {
            client,
            params: [reservation_id, player_id],
            typed_params: Some([
                (reservation_id, postgres_types::Type::UUID),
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
        GetAssignedPlayerSeatParams,
        I16Query<'c, 'a, 's, C, i16, 2>,
        C,
    > for GetAssignedPlayerSeatStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a GetAssignedPlayerSeatParams,
    ) -> I16Query<'c, 'a, 's, C, i16, 2> {
        self.bind(client, &params.reservation_id, &params.player_id)
    }
}
pub struct ListAssignedPlayersBySeatsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_assigned_players_by_seats() -> ListAssignedPlayersBySeatsStmt {
    ListAssignedPlayersBySeatsStmt(
        "SELECT q.player_id FROM queue_players q JOIN reservations r ON r.id = q.reservation_id WHERE r.id = $1 AND q.seat = ANY($2::smallint[]) AND r.state = 'assigned'",
        None,
    )
}
impl ListAssignedPlayersBySeatsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub fn bind<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = i16>>(
        &'s self,
        client: &'c C,
        reservation_id: &'a uuid::Uuid,
        seats: &'a T1,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2> {
        UuidUuidQuery {
            client,
            params: [reservation_id, seats],
            typed_params: Some([
                (reservation_id, postgres_types::Type::UUID),
                (seats, postgres_types::Type::INT2_ARRAY),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
impl<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = i16>>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ListAssignedPlayersBySeatsParams<T1>,
        UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2>,
        C,
    > for ListAssignedPlayersBySeatsStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListAssignedPlayersBySeatsParams<T1>,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2> {
        self.bind(client, &params.reservation_id, &params.seats)
    }
}
pub struct FinishCoopReservationStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn finish_coop_reservation() -> FinishCoopReservationStmt {
    FinishCoopReservationStmt(
        "UPDATE reservations SET state = 'finished', expires_at = $1 WHERE id = $2 AND coop AND state = 'assigned'",
        None,
    )
}
impl FinishCoopReservationStmt {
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
        expires_at: &'a Option<i64>,
        reservation_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (expires_at, postgres_types::Type::INT8),
                (reservation_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[expires_at, reservation_id],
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
        FinishCoopReservationParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for FinishCoopReservationStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a FinishCoopReservationParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.expires_at, &params.reservation_id))
    }
}
pub struct DeleteTicketsForReservationStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn delete_tickets_for_reservation() -> DeleteTicketsForReservationStmt {
    DeleteTicketsForReservationStmt(
        "DELETE FROM tickets WHERE id IN ( SELECT ticket_id FROM queue_players WHERE reservation_id = $1 )",
        None,
    )
}
impl DeleteTicketsForReservationStmt {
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
        reservation_id: &'a Option<uuid::Uuid>,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(reservation_id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[reservation_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct UpsertPlayerRoleRatingsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn upsert_player_role_ratings() -> UpsertPlayerRoleRatingsStmt {
    UpsertPlayerRoleRatingsStmt(
        "INSERT INTO player_role_ratings ( player_id, role, rating, uncertainty, games ) SELECT rows.player_id, rows.role, rows.rating, rows.uncertainty, rows.games FROM jsonb_to_recordset($1::jsonb) AS rows(player_id uuid, role smallint, rating float8, uncertainty float8, games bigint) ON CONFLICT (player_id, role) DO UPDATE SET rating = EXCLUDED.rating, uncertainty = EXCLUDED.uncertainty, games = EXCLUDED.games",
        None,
    )
}
impl UpsertPlayerRoleRatingsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::JsonSql>(
        &'s self,
        client: &'c C,
        rows: &'a T1,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(rows, postgres_types::Type::JSONB)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[rows],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct ListTeammateRatingsForPlayersStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_teammate_ratings_for_players() -> ListTeammateRatingsForPlayersStmt {
    ListTeammateRatingsForPlayersStmt(
        "SELECT members, effect, games FROM teammate_ratings WHERE members <@ $1::uuid[]",
        None,
    )
}
impl ListTeammateRatingsForPlayersStmt {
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
        player_ids: &'a T1,
    ) -> ListTeammateRatingsForPlayersQuery<'c, 'a, 's, C, ListTeammateRatingsForPlayers, 1> {
        ListTeammateRatingsForPlayersQuery {
            client,
            params: [player_ids],
            typed_params: Some([(player_ids, postgres_types::Type::UUID_ARRAY)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<ListTeammateRatingsForPlayersBorrowed, tokio_postgres::Error> {
                Ok(ListTeammateRatingsForPlayersBorrowed {
                    members: row.try_get(0)?,
                    effect: row.try_get(1)?,
                    games: row.try_get(2)?,
                })
            },
            mapper: |it| ListTeammateRatingsForPlayers::from(it),
        }
    }
}
pub struct UpsertTeammateRatingsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn upsert_teammate_ratings() -> UpsertTeammateRatingsStmt {
    UpsertTeammateRatingsStmt(
        "INSERT INTO teammate_ratings ( members, effect, games ) SELECT members, effect, games FROM jsonb_to_recordset($1::jsonb) AS ratings(members uuid[], effect float8, games bigint) ON CONFLICT (members) DO UPDATE SET effect = EXCLUDED.effect, games = EXCLUDED.games",
        None,
    )
}
impl UpsertTeammateRatingsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::JsonSql>(
        &'s self,
        client: &'c C,
        rows: &'a T1,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(rows, postgres_types::Type::JSONB)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[rows],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct UpsertQualitySampleStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn upsert_quality_sample() -> UpsertQualitySampleStmt {
    UpsertQualitySampleStmt(
        "INSERT INTO matchmaking_quality_samples ( match_id, win_odds_gap, role_gap, players ) VALUES ( $1, $2, $3, $4 ) ON CONFLICT (match_id) DO UPDATE SET win_odds_gap = EXCLUDED.win_odds_gap, role_gap = EXCLUDED.role_gap, players = EXCLUDED.players",
        None,
    )
}
impl UpsertQualitySampleStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::ArraySql<Item = uuid::Uuid>>(
        &'s self,
        client: &'c C,
        match_id: &'a uuid::Uuid,
        win_odds_gap: &'a f64,
        role_gap: &'a f64,
        players: &'a T1,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 4]> =
            Some([
                (match_id, postgres_types::Type::UUID),
                (win_odds_gap, postgres_types::Type::FLOAT8),
                (role_gap, postgres_types::Type::FLOAT8),
                (players, postgres_types::Type::UUID_ARRAY),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[match_id, win_odds_gap, role_gap, players],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync, T1: crate::ArraySql<Item = uuid::Uuid>>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        UpsertQualitySampleParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for UpsertQualitySampleStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a UpsertQualitySampleParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.match_id,
            &params.win_odds_gap,
            &params.role_gap,
            &params.players,
        ))
    }
}
pub struct ListRecentQualitySamplesStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_recent_quality_samples() -> ListRecentQualitySamplesStmt {
    ListRecentQualitySamplesStmt(
        "SELECT s.win_odds_gap, s.role_gap, s.players FROM matchmaking_quality_samples s JOIN match_results r ON r.match_id = s.match_id ORDER BY r.recorded_at DESC, r.match_id DESC LIMIT $1::bigint",
        None,
    )
}
impl ListRecentQualitySamplesStmt {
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
        limit: &'a i64,
    ) -> ListRecentQualitySamplesQuery<'c, 'a, 's, C, ListRecentQualitySamples, 1> {
        ListRecentQualitySamplesQuery {
            client,
            params: [limit],
            typed_params: Some([(limit, postgres_types::Type::INT8)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<ListRecentQualitySamplesBorrowed, tokio_postgres::Error> {
                Ok(ListRecentQualitySamplesBorrowed {
                    win_odds_gap: row.try_get(0)?,
                    role_gap: row.try_get(1)?,
                    players: row.try_get(2)?,
                })
            },
            mapper: |it| ListRecentQualitySamples::from(it),
        }
    }
}
pub struct HasPendingRoleBackfillStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn has_pending_role_backfill() -> HasPendingRoleBackfillStmt {
    HasPendingRoleBackfillStmt(
        "SELECT EXISTS ( SELECT 1 FROM match_results m JOIN reservations r ON r.id = m.match_id WHERE NOT r.arena AND NOT r.coop AND (NOT role_ratings_recorded OR NOT teammate_ratings_recorded OR NOT quality_sample_recorded) )::bool AS pending",
        None,
    )
}
impl HasPendingRoleBackfillStmt {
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
    ) -> BoolQuery<'c, 'a, 's, C, bool, 0> {
        BoolQuery {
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
pub struct ListCampaignResultsForBackfillStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_campaign_results_for_backfill() -> ListCampaignResultsForBackfillStmt {
    ListCampaignResultsForBackfillStmt(
        "SELECT m.match_id, m.winning_team, m.seats FROM match_results m JOIN reservations r ON r.id = m.match_id WHERE NOT r.arena AND NOT r.coop ORDER BY m.recorded_at, m.match_id",
        None,
    )
}
impl ListCampaignResultsForBackfillStmt {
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
    ) -> ListCampaignResultsForBackfillQuery<'c, 'a, 's, C, ListCampaignResultsForBackfill, 0> {
        ListCampaignResultsForBackfillQuery {
            client,
            params: [],
            typed_params: Some([]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row: &tokio_postgres::Row| -> Result<
                ListCampaignResultsForBackfillBorrowed,
                tokio_postgres::Error,
            > {
                Ok(ListCampaignResultsForBackfillBorrowed {
                    match_id: row.try_get(0)?,
                    winning_team: row.try_get(1)?,
                    seats: row.try_get(2)?,
                })
            },
            mapper: |it| ListCampaignResultsForBackfill::from(it),
        }
    }
}
pub struct MarkResultsRatingsRecordedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn mark_results_ratings_recorded() -> MarkResultsRatingsRecordedStmt {
    MarkResultsRatingsRecordedStmt(
        "UPDATE match_results m SET role_ratings_recorded = true, teammate_ratings_recorded = true, quality_sample_recorded = true FROM reservations r WHERE r.id = m.match_id AND NOT r.arena AND NOT r.coop AND (NOT role_ratings_recorded OR NOT teammate_ratings_recorded OR NOT quality_sample_recorded)",
        None,
    )
}
impl MarkResultsRatingsRecordedStmt {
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
pub struct GetAssignedNonCoopReservationArenaStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_assigned_non_coop_reservation_arena() -> GetAssignedNonCoopReservationArenaStmt {
    GetAssignedNonCoopReservationArenaStmt(
        "SELECT arena FROM reservations WHERE id = $1 AND state = 'assigned' AND NOT coop",
        None,
    )
}
impl GetAssignedNonCoopReservationArenaStmt {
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
        reservation_id: &'a uuid::Uuid,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 1> {
        BoolQuery {
            client,
            params: [reservation_id],
            typed_params: Some([(reservation_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct ListResultPlayersForReservationStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_result_players_for_reservation() -> ListResultPlayersForReservationStmt {
    ListResultPlayersForReservationStmt(
        "SELECT p.id, q.seat, p.rating, p.uncertainty, q.preferences, rr.rating AS role_rating, rr.uncertainty AS role_uncertainty, rr.games AS role_games FROM queue_players q JOIN players p ON q.player_id = p.id JOIN reservations r ON r.id = q.reservation_id LEFT JOIN player_role_ratings rr ON rr.player_id = p.id AND rr.role = q.seat % 5 + 1 WHERE r.id = $1 AND r.state = 'assigned' AND q.seat IS NOT NULL ORDER BY q.seat",
        None,
    )
}
impl ListResultPlayersForReservationStmt {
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
        reservation_id: &'a uuid::Uuid,
    ) -> ListResultPlayersForReservationQuery<'c, 'a, 's, C, ListResultPlayersForReservation, 1>
    {
        ListResultPlayersForReservationQuery {
            client,
            params: [reservation_id],
            typed_params: Some([(reservation_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row: &tokio_postgres::Row| -> Result<
                ListResultPlayersForReservationBorrowed,
                tokio_postgres::Error,
            > {
                Ok(ListResultPlayersForReservationBorrowed {
                    id: row.try_get(0)?,
                    seat: row.try_get(1)?,
                    rating: row.try_get(2)?,
                    uncertainty: row.try_get(3)?,
                    preferences: row.try_get(4)?,
                    role_rating: row.try_get(5)?,
                    role_uncertainty: row.try_get(6)?,
                    role_games: row.try_get(7)?,
                })
            },
            mapper: |it| ListResultPlayersForReservation::from(it),
        }
    }
}
pub struct InsertMatchResultStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn insert_match_result() -> InsertMatchResultStmt {
    InsertMatchResultStmt(
        "INSERT INTO match_results ( match_id, winning_team, seats, bridge_story, map_name, role_ratings_recorded, teammate_ratings_recorded, quality_sample_recorded ) VALUES ( $1, $2, $3, $4, $5, $6::boolean, $6::boolean, $6::boolean )",
        None,
    )
}
impl InsertMatchResultStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<
        'c,
        'a,
        's,
        C: GenericClient,
        T1: crate::ArraySql<Item = uuid::Uuid>,
        T2: crate::JsonSql,
        T3: crate::StringSql,
    >(
        &'s self,
        client: &'c C,
        match_id: &'a uuid::Uuid,
        winning_team: &'a i16,
        seats: &'a T1,
        bridge_story: &'a Option<T2>,
        map_name: &'a Option<T3>,
        recorded: &'a bool,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 6]> =
            Some([
                (match_id, postgres_types::Type::UUID),
                (winning_team, postgres_types::Type::INT2),
                (seats, postgres_types::Type::UUID_ARRAY),
                (bridge_story, postgres_types::Type::JSONB),
                (map_name, postgres_types::Type::TEXT),
                (recorded, postgres_types::Type::BOOL),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[
                match_id,
                winning_team,
                seats,
                bridge_story,
                map_name,
                recorded,
            ],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<
    'a,
    C: GenericClient + Send + Sync,
    T1: crate::ArraySql<Item = uuid::Uuid>,
    T2: crate::JsonSql,
    T3: crate::StringSql,
>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        InsertMatchResultParams<T1, T2, T3>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for InsertMatchResultStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a InsertMatchResultParams<T1, T2, T3>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.match_id,
            &params.winning_team,
            &params.seats,
            &params.bridge_story,
            &params.map_name,
            &params.recorded,
        ))
    }
}
pub struct InsertCampaignCombatRowsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn insert_campaign_combat_rows() -> InsertCampaignCombatRowsStmt {
    InsertCampaignCombatRowsStmt(
        "INSERT INTO campaign_combat ( match_id, player_id, kills, deaths, assists, playtime_seconds, hero_name ) SELECT $1::uuid, seat.player_id, seat.kills, seat.deaths, seat.assists, $2::bigint, seat.hero_name FROM jsonb_to_recordset($3::jsonb) AS seat(player_id uuid, kills bigint, deaths bigint, assists bigint, hero_name text)",
        None,
    )
}
impl InsertCampaignCombatRowsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<'c, 'a, 's, C: GenericClient, T1: crate::JsonSql>(
        &'s self,
        client: &'c C,
        match_id: &'a uuid::Uuid,
        playtime_seconds: &'a i64,
        seats: &'a T1,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 3]> =
            Some([
                (match_id, postgres_types::Type::UUID),
                (playtime_seconds, postgres_types::Type::INT8),
                (seats, postgres_types::Type::JSONB),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[match_id, playtime_seconds, seats],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync, T1: crate::JsonSql>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        InsertCampaignCombatRowsParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for InsertCampaignCombatRowsStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a InsertCampaignCombatRowsParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.match_id,
            &params.playtime_seconds,
            &params.seats,
        ))
    }
}
pub struct InsertCampaignRelationshipsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn insert_campaign_relationships() -> InsertCampaignRelationshipsStmt {
    InsertCampaignRelationshipsStmt(
        "INSERT INTO campaign_relationships ( match_id, first_player, second_player, shared_assists, first_kills, second_kills ) SELECT $1, ($2::uuid[])[pair.first + 1], ($2::uuid[])[pair.second + 1], pair.shared_assists, pair.first_kills, pair.second_kills FROM jsonb_to_recordset($3::jsonb) AS pair(first int, second int, shared_assists bigint, first_kills bigint, second_kills bigint) WHERE pair.first >= 0 AND pair.first < pair.second AND pair.second < 10 AND ((pair.first / 5 = pair.second / 5 AND pair.first_kills = 0 AND pair.second_kills = 0) OR (pair.first / 5 <> pair.second / 5 AND pair.shared_assists = 0)) ON CONFLICT DO NOTHING",
        None,
    )
}
impl InsertCampaignRelationshipsStmt {
    pub async fn prepare<'a, C: GenericClient>(
        mut self,
        client: &'a C,
    ) -> Result<Self, tokio_postgres::Error> {
        self.1 = Some(client.prepare(self.0).await?);
        Ok(self)
    }
    pub async fn bind<
        'c,
        'a,
        's,
        C: GenericClient,
        T1: crate::ArraySql<Item = uuid::Uuid>,
        T2: crate::JsonSql,
    >(
        &'s self,
        client: &'c C,
        match_id: &'a uuid::Uuid,
        seats: &'a T1,
        pairs: &'a T2,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 3]> =
            Some([
                (match_id, postgres_types::Type::UUID),
                (seats, postgres_types::Type::UUID_ARRAY),
                (pairs, postgres_types::Type::JSONB),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[match_id, seats, pairs],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
impl<'a, C: GenericClient + Send + Sync, T1: crate::ArraySql<Item = uuid::Uuid>, T2: crate::JsonSql>
    crate::client::async_::Params<
        'a,
        'a,
        'a,
        InsertCampaignRelationshipsParams<T1, T2>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for InsertCampaignRelationshipsStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a InsertCampaignRelationshipsParams<T1, T2>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.match_id, &params.seats, &params.pairs))
    }
}
pub struct UpdatePlayerRatingAndProtectionStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn update_player_rating_and_protection() -> UpdatePlayerRatingAndProtectionStmt {
    UpdatePlayerRatingAndProtectionStmt(
        "UPDATE players SET rating = $1, uncertainty = $2, autofill_protected = coalesce($3::boolean, autofill_protected) WHERE id = $4",
        None,
    )
}
impl UpdatePlayerRatingAndProtectionStmt {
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
        rating: &'a f64,
        uncertainty: &'a f64,
        autofill_protected: &'a Option<bool>,
        player_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 4]> =
            Some([
                (rating, postgres_types::Type::FLOAT8),
                (uncertainty, postgres_types::Type::FLOAT8),
                (autofill_protected, postgres_types::Type::BOOL),
                (player_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[rating, uncertainty, autofill_protected, player_id],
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
        UpdatePlayerRatingAndProtectionParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for UpdatePlayerRatingAndProtectionStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a UpdatePlayerRatingAndProtectionParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.rating,
            &params.uncertainty,
            &params.autofill_protected,
            &params.player_id,
        ))
    }
}
pub struct MarkReservationFinishedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn mark_reservation_finished() -> MarkReservationFinishedStmt {
    MarkReservationFinishedStmt(
        "UPDATE reservations SET state = 'finished', expires_at = $1 WHERE id = $2",
        None,
    )
}
impl MarkReservationFinishedStmt {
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
        expires_at: &'a Option<i64>,
        reservation_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (expires_at, postgres_types::Type::INT8),
                (reservation_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[expires_at, reservation_id],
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
        MarkReservationFinishedParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for MarkReservationFinishedStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a MarkReservationFinishedParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.expires_at, &params.reservation_id))
    }
}
