// This file was generated with `cornucopia`. Do not modify.

#[derive(Clone, Copy, Debug)]
pub struct TouchPlayerSocialPresenceParams {
    pub now: i64,
    pub player_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct TouchSocialMemberPresenceParams {
    pub now: i64,
    pub player_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct CanPromotePartyLeaderParams {
    pub player_id: uuid::Uuid,
    pub stale_before: i64,
}
#[derive(Clone, Copy, Debug)]
pub struct PromoteExpiredPartyLeaderParams {
    pub player_id: uuid::Uuid,
    pub stale_before: i64,
}
#[derive(Clone, Copy, Debug)]
pub struct ListFriendsParams {
    pub player_id: uuid::Uuid,
    pub online_after: i64,
}
#[derive(Clone, Copy, Debug)]
pub struct ListFriendActiveMatchesParams {
    pub player_id: uuid::Uuid,
    pub now: i64,
}
#[derive(Clone, Copy, Debug)]
pub struct ListPartyMembersParams {
    pub leader_id: uuid::Uuid,
    pub queue_ticket: Option<uuid::Uuid>,
    pub party_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct GetSpectatableReservationParams {
    pub reservation_id: uuid::Uuid,
    pub viewer_id: uuid::Uuid,
    pub now: i64,
}
#[derive(Clone, Copy, Debug)]
pub struct ListPartyChatHistoryParams {
    pub viewer_id: uuid::Uuid,
    pub party_id: uuid::Uuid,
}
#[derive(Debug)]
pub struct InsertPartyChatMessageParams<T1: crate::StringSql> {
    pub party_id: uuid::Uuid,
    pub sender_id: uuid::Uuid,
    pub body: T1,
}
#[derive(Clone, Copy, Debug)]
pub struct InsertPartyChatReportParams {
    pub reporter_id: uuid::Uuid,
    pub party_id: uuid::Uuid,
    pub message_id: i64,
}
#[derive(Debug)]
pub struct PlayerDisplayNameMatchesParams<T1: crate::StringSql> {
    pub display_name: T1,
    pub player_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct InsertFriendRequestParams {
    pub requester_id: uuid::Uuid,
    pub target_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct IsEitherPlayerAtFriendLimitParams {
    pub first_id: uuid::Uuid,
    pub second_id: uuid::Uuid,
    pub friend_limit: i64,
}
#[derive(Clone, Copy, Debug)]
pub struct GetFriendshipAcceptedStatusParams {
    pub player_id: uuid::Uuid,
    pub other_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct AcceptFriendshipParams {
    pub player_id: uuid::Uuid,
    pub other_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct DeleteFriendshipParams {
    pub player_id: uuid::Uuid,
    pub other_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct DeleteInvitesBetweenPlayersParams {
    pub player_id: uuid::Uuid,
    pub other_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct InsertPartyMemberParams {
    pub party_id: uuid::Uuid,
    pub player_id: uuid::Uuid,
    pub slot: i16,
}
#[derive(Clone, Copy, Debug)]
pub struct ListOtherPartyMembersParams {
    pub party_id: uuid::Uuid,
    pub player_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct DeletePartyMemberParams {
    pub party_id: uuid::Uuid,
    pub player_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct DeleteInvitesByInviterParams {
    pub party_id: uuid::Uuid,
    pub inviter_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct SetPartyLeaderParams {
    pub leader_id: uuid::Uuid,
    pub party_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct ListBenchSwapOccupantsParams {
    pub party_id: uuid::Uuid,
    pub role: i32,
}
#[derive(Clone, Copy, Debug)]
pub struct SwapPartyBenchSlotsParams {
    pub role: i32,
    pub party_id: uuid::Uuid,
}
#[derive(Debug)]
pub struct CreateCoopReservationParams<T1: crate::StringSql> {
    pub id: uuid::Uuid,
    pub region: T1,
    pub deadline: i64,
    pub expires_at: Option<i64>,
}
#[derive(Clone, Copy, Debug)]
pub struct CreateSocialTicketParams {
    pub id: uuid::Uuid,
    pub expected_size: i16,
    pub queued_at: i64,
}
#[derive(Debug)]
pub struct InsertSocialQueuePlayerParams<T1: crate::JsonSql, T2: crate::StringSql> {
    pub player_id: uuid::Uuid,
    pub ticket_id: uuid::Uuid,
    pub preferences: T1,
    pub flushed_at: i64,
    pub locked_role: Option<i16>,
    pub admission_traceparent: Option<T2>,
    pub reservation_id: Option<uuid::Uuid>,
    pub seat: Option<i16>,
    pub accepted: bool,
}
#[derive(Clone, Copy, Debug)]
pub struct MarkPartyLaunchedParams {
    pub ticket_id: Option<uuid::Uuid>,
    pub party_id: uuid::Uuid,
}
#[derive(Debug)]
pub struct InsertPlayerReportParams<T1: crate::StringSql> {
    pub player_id: uuid::Uuid,
    pub target_id: uuid::Uuid,
    pub reason: T1,
}
#[derive(Clone, Copy, Debug)]
pub struct UpsertPlayerMuteParams {
    pub player_id: uuid::Uuid,
    pub target_id: uuid::Uuid,
    pub text_muted: Option<bool>,
    pub voice_muted: Option<bool>,
}
#[derive(Clone, Copy, Debug)]
pub struct DeleteEmptyPlayerMuteParams {
    pub player_id: uuid::Uuid,
    pub target_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct InsertChatBlockParams {
    pub player_id: uuid::Uuid,
    pub blocked_player: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct DeleteChatBlockParams {
    pub player_id: uuid::Uuid,
    pub blocked_player: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct CreateSocialPartyParams {
    pub id: uuid::Uuid,
    pub leader_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct ConsumeSocialInviteParams {
    pub player_id: uuid::Uuid,
    pub inviter_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct PromotePartyMemberIfInPartyParams {
    pub new_leader_id: uuid::Uuid,
    pub party_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct ArePlayersAcceptedFriendsParams {
    pub player_id: uuid::Uuid,
    pub other_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct UpsertSocialInviteParams {
    pub party_id: uuid::Uuid,
    pub player_id: uuid::Uuid,
    pub inviter_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct IsPartySlotAvailableParams {
    pub party_id: uuid::Uuid,
    pub slot: i16,
}
#[derive(Clone, Copy, Debug)]
pub struct SetSocialMemberSlotParams {
    pub slot: i16,
    pub player_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct StartPartyReadyCheckParams {
    pub active_check: Option<uuid::Uuid>,
    pub check_expires: Option<i64>,
    pub coop_check: bool,
    pub party_id: uuid::Uuid,
}
#[derive(Debug)]
pub struct SetSocialMemberReadyPreferencesParams<T1: crate::JsonSql> {
    pub preferences: Option<T1>,
    pub player_id: uuid::Uuid,
}
#[derive(Debug, Clone, PartialEq, Copy)]
pub struct GetSocialLobbyForPlayer {
    pub id: uuid::Uuid,
    pub leader: uuid::Uuid,
    pub active_check: Option<uuid::Uuid>,
    pub check_expires: Option<i64>,
    pub last_launch: Option<uuid::Uuid>,
    pub queue_ticket: Option<uuid::Uuid>,
    pub coop_check: bool,
}
#[derive(Debug, Clone, PartialEq, Copy)]
pub struct ListPlayerMutes {
    pub public_tag: Option<i64>,
    pub text_muted: bool,
    pub voice_muted: bool,
}
#[derive(Debug, Clone, PartialEq)]
pub struct ListFriends {
    pub display_name: Option<String>,
    pub public_tag: Option<i64>,
    pub accepted: bool,
    pub outgoing: bool,
    pub online: bool,
}
pub struct ListFriendsBorrowed<'a> {
    pub display_name: Option<&'a str>,
    pub public_tag: Option<i64>,
    pub accepted: bool,
    pub outgoing: bool,
    pub online: bool,
}
impl<'a> From<ListFriendsBorrowed<'a>> for ListFriends {
    fn from(
        ListFriendsBorrowed {
            display_name,
            public_tag,
            accepted,
            outgoing,
            online,
        }: ListFriendsBorrowed<'a>,
    ) -> Self {
        Self {
            display_name: display_name.map(|v| v.into()),
            public_tag,
            accepted,
            outgoing,
            online,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct ListFriendActiveMatches {
    pub public_tag: Option<i64>,
    pub reservation_id: uuid::Uuid,
    pub started_at: i64,
    pub mode: Option<String>,
    pub hero: Option<String>,
}
pub struct ListFriendActiveMatchesBorrowed<'a> {
    pub public_tag: Option<i64>,
    pub reservation_id: uuid::Uuid,
    pub started_at: i64,
    pub mode: Option<&'a str>,
    pub hero: Option<&'a str>,
}
impl<'a> From<ListFriendActiveMatchesBorrowed<'a>> for ListFriendActiveMatches {
    fn from(
        ListFriendActiveMatchesBorrowed {
            public_tag,
            reservation_id,
            started_at,
            mode,
            hero,
        }: ListFriendActiveMatchesBorrowed<'a>,
    ) -> Self {
        Self {
            public_tag,
            reservation_id,
            started_at,
            mode: mode.map(|v| v.into()),
            hero: hero.map(|v| v.into()),
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct ListSocialInvites {
    pub display_name: Option<String>,
    pub public_tag: Option<i64>,
}
pub struct ListSocialInvitesBorrowed<'a> {
    pub display_name: Option<&'a str>,
    pub public_tag: Option<i64>,
}
impl<'a> From<ListSocialInvitesBorrowed<'a>> for ListSocialInvites {
    fn from(
        ListSocialInvitesBorrowed {
            display_name,
            public_tag,
        }: ListSocialInvitesBorrowed<'a>,
    ) -> Self {
        Self {
            display_name: display_name.map(|v| v.into()),
            public_tag,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct ListPartyMembers {
    pub display_name: Option<String>,
    pub public_tag: Option<i64>,
    pub slot: i16,
    pub is_leader: bool,
    pub is_ready: bool,
    pub is_queued: bool,
}
pub struct ListPartyMembersBorrowed<'a> {
    pub display_name: Option<&'a str>,
    pub public_tag: Option<i64>,
    pub slot: i16,
    pub is_leader: bool,
    pub is_ready: bool,
    pub is_queued: bool,
}
impl<'a> From<ListPartyMembersBorrowed<'a>> for ListPartyMembers {
    fn from(
        ListPartyMembersBorrowed {
            display_name,
            public_tag,
            slot,
            is_leader,
            is_ready,
            is_queued,
        }: ListPartyMembersBorrowed<'a>,
    ) -> Self {
        Self {
            display_name: display_name.map(|v| v.into()),
            public_tag,
            slot,
            is_leader,
            is_ready,
            is_queued,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct GetSpectatableReservation {
    pub region: String,
    pub port: i32,
}
pub struct GetSpectatableReservationBorrowed<'a> {
    pub region: &'a str,
    pub port: i32,
}
impl<'a> From<GetSpectatableReservationBorrowed<'a>> for GetSpectatableReservation {
    fn from(
        GetSpectatableReservationBorrowed { region, port }: GetSpectatableReservationBorrowed<'a>,
    ) -> Self {
        Self {
            region: region.into(),
            port,
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct ListPartyChatHistory {
    pub id: i64,
    pub display_name: Option<String>,
    pub public_tag: Option<i64>,
    pub body: String,
}
pub struct ListPartyChatHistoryBorrowed<'a> {
    pub id: i64,
    pub display_name: Option<&'a str>,
    pub public_tag: Option<i64>,
    pub body: &'a str,
}
impl<'a> From<ListPartyChatHistoryBorrowed<'a>> for ListPartyChatHistory {
    fn from(
        ListPartyChatHistoryBorrowed {
            id,
            display_name,
            public_tag,
            body,
        }: ListPartyChatHistoryBorrowed<'a>,
    ) -> Self {
        Self {
            id,
            display_name: display_name.map(|v| v.into()),
            public_tag,
            body: body.into(),
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct ListActivePartyMembersForLaunch {
    pub player_id: uuid::Uuid,
    pub slot: i16,
    pub preferences: Option<serde_json::Value>,
}
pub struct ListActivePartyMembersForLaunchBorrowed<'a> {
    pub player_id: uuid::Uuid,
    pub slot: i16,
    pub preferences: Option<postgres_types::Json<&'a serde_json::value::RawValue>>,
}
impl<'a> From<ListActivePartyMembersForLaunchBorrowed<'a>> for ListActivePartyMembersForLaunch {
    fn from(
        ListActivePartyMembersForLaunchBorrowed {
            player_id,
            slot,
            preferences,
        }: ListActivePartyMembersForLaunchBorrowed<'a>,
    ) -> Self {
        Self {
            player_id,
            slot,
            preferences: preferences.map(|v| serde_json::from_str(v.0.get()).unwrap()),
        }
    }
}
use crate::client::async_::GenericClient;
use futures::{self, StreamExt, TryStreamExt};
pub struct GetSocialLobbyForPlayerQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<GetSocialLobbyForPlayer, tokio_postgres::Error>,
    mapper: fn(GetSocialLobbyForPlayer) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> GetSocialLobbyForPlayerQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(GetSocialLobbyForPlayer) -> R,
    ) -> GetSocialLobbyForPlayerQuery<'c, 'a, 's, C, R, N> {
        GetSocialLobbyForPlayerQuery {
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
pub struct ListPlayerMutesQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<ListPlayerMutes, tokio_postgres::Error>,
    mapper: fn(ListPlayerMutes) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListPlayerMutesQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListPlayerMutes) -> R,
    ) -> ListPlayerMutesQuery<'c, 'a, 's, C, R, N> {
        ListPlayerMutesQuery {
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
pub struct ListFriendsQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<ListFriendsBorrowed, tokio_postgres::Error>,
    mapper: fn(ListFriendsBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListFriendsQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListFriendsBorrowed) -> R,
    ) -> ListFriendsQuery<'c, 'a, 's, C, R, N> {
        ListFriendsQuery {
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
pub struct ListFriendActiveMatchesQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<ListFriendActiveMatchesBorrowed, tokio_postgres::Error>,
    mapper: fn(ListFriendActiveMatchesBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListFriendActiveMatchesQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListFriendActiveMatchesBorrowed) -> R,
    ) -> ListFriendActiveMatchesQuery<'c, 'a, 's, C, R, N> {
        ListFriendActiveMatchesQuery {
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
pub struct ListSocialInvitesQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<ListSocialInvitesBorrowed, tokio_postgres::Error>,
    mapper: fn(ListSocialInvitesBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListSocialInvitesQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListSocialInvitesBorrowed) -> R,
    ) -> ListSocialInvitesQuery<'c, 'a, 's, C, R, N> {
        ListSocialInvitesQuery {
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
pub struct Optioni64Query<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<Option<i64>, tokio_postgres::Error>,
    mapper: fn(Option<i64>) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> Optioni64Query<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(Option<i64>) -> R) -> Optioni64Query<'c, 'a, 's, C, R, N> {
        Optioni64Query {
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
pub struct ListPartyMembersQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<ListPartyMembersBorrowed, tokio_postgres::Error>,
    mapper: fn(ListPartyMembersBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListPartyMembersQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListPartyMembersBorrowed) -> R,
    ) -> ListPartyMembersQuery<'c, 'a, 's, C, R, N> {
        ListPartyMembersQuery {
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
pub struct GetSpectatableReservationQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(
        &tokio_postgres::Row,
    ) -> Result<GetSpectatableReservationBorrowed, tokio_postgres::Error>,
    mapper: fn(GetSpectatableReservationBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> GetSpectatableReservationQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(GetSpectatableReservationBorrowed) -> R,
    ) -> GetSpectatableReservationQuery<'c, 'a, 's, C, R, N> {
        GetSpectatableReservationQuery {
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
pub struct ListPartyChatHistoryQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor:
        fn(&tokio_postgres::Row) -> Result<ListPartyChatHistoryBorrowed, tokio_postgres::Error>,
    mapper: fn(ListPartyChatHistoryBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListPartyChatHistoryQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListPartyChatHistoryBorrowed) -> R,
    ) -> ListPartyChatHistoryQuery<'c, 'a, 's, C, R, N> {
        ListPartyChatHistoryQuery {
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
pub struct ListActivePartyMembersForLaunchQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(
        &tokio_postgres::Row,
    ) -> Result<ListActivePartyMembersForLaunchBorrowed, tokio_postgres::Error>,
    mapper: fn(ListActivePartyMembersForLaunchBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListActivePartyMembersForLaunchQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListActivePartyMembersForLaunchBorrowed) -> R,
    ) -> ListActivePartyMembersForLaunchQuery<'c, 'a, 's, C, R, N> {
        ListActivePartyMembersForLaunchQuery {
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
pub struct GetSocialLobbyForPlayerStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_social_lobby_for_player() -> GetSocialLobbyForPlayerStmt {
    GetSocialLobbyForPlayerStmt(
        "SELECT p.* FROM social_parties p JOIN social_members m ON m.party_id = p.id WHERE m.player_id = $1",
        None,
    )
}
impl GetSocialLobbyForPlayerStmt {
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
    ) -> GetSocialLobbyForPlayerQuery<'c, 'a, 's, C, GetSocialLobbyForPlayer, 1> {
        GetSocialLobbyForPlayerQuery {
            client,
            params: [player_id],
            typed_params: Some([(player_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<GetSocialLobbyForPlayer, tokio_postgres::Error> {
                Ok(GetSocialLobbyForPlayer {
                    id: row.try_get(0)?,
                    leader: row.try_get(1)?,
                    active_check: row.try_get(2)?,
                    check_expires: row.try_get(3)?,
                    last_launch: row.try_get(4)?,
                    queue_ticket: row.try_get(5)?,
                    coop_check: row.try_get(6)?,
                })
            },
            mapper: |it| GetSocialLobbyForPlayer::from(it),
        }
    }
}
pub struct TouchPlayerSocialPresenceStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn touch_player_social_presence() -> TouchPlayerSocialPresenceStmt {
    TouchPlayerSocialPresenceStmt(
        "UPDATE players SET social_seen_at = $1::bigint WHERE id = $2 AND social_seen_at < $1::bigint - 8",
        None,
    )
}
impl TouchPlayerSocialPresenceStmt {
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
        now: &'a i64,
        player_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (now, postgres_types::Type::INT8),
                (player_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[now, player_id],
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
        TouchPlayerSocialPresenceParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for TouchPlayerSocialPresenceStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a TouchPlayerSocialPresenceParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.now, &params.player_id))
    }
}
pub struct TouchSocialMemberPresenceStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn touch_social_member_presence() -> TouchSocialMemberPresenceStmt {
    TouchSocialMemberPresenceStmt(
        "UPDATE social_members SET seen_at = $1::bigint WHERE player_id = $2 AND seen_at < $1::bigint - 8",
        None,
    )
}
impl TouchSocialMemberPresenceStmt {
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
        now: &'a i64,
        player_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (now, postgres_types::Type::INT8),
                (player_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[now, player_id],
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
        TouchSocialMemberPresenceParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for TouchSocialMemberPresenceStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a TouchSocialMemberPresenceParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.now, &params.player_id))
    }
}
pub struct CanPromotePartyLeaderStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn can_promote_party_leader() -> CanPromotePartyLeaderStmt {
    CanPromotePartyLeaderStmt(
        "SELECT EXISTS ( SELECT 1 FROM social_members me JOIN social_parties p ON p.id = me.party_id JOIN social_members owner ON owner.player_id = p.leader WHERE me.player_id = $1 AND me.slot > 0 AND p.queue_ticket IS NULL AND owner.seen_at < $2 )::bool AS candidate",
        None,
    )
}
impl CanPromotePartyLeaderStmt {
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
        stale_before: &'a i64,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 2> {
        BoolQuery {
            client,
            params: [player_id, stale_before],
            typed_params: Some([
                (player_id, postgres_types::Type::UUID),
                (stale_before, postgres_types::Type::INT8),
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
        CanPromotePartyLeaderParams,
        BoolQuery<'c, 'a, 's, C, bool, 2>,
        C,
    > for CanPromotePartyLeaderStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a CanPromotePartyLeaderParams,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 2> {
        self.bind(client, &params.player_id, &params.stale_before)
    }
}
pub struct PromoteExpiredPartyLeaderStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn promote_expired_party_leader() -> PromoteExpiredPartyLeaderStmt {
    PromoteExpiredPartyLeaderStmt(
        "UPDATE social_parties p SET leader = $1 FROM social_members me, social_members owner WHERE me.party_id = p.id AND me.player_id = $1 AND me.slot > 0 AND p.queue_ticket IS NULL AND owner.player_id = p.leader AND owner.seen_at < $2 RETURNING p.id",
        None,
    )
}
impl PromoteExpiredPartyLeaderStmt {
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
        stale_before: &'a i64,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2> {
        UuidUuidQuery {
            client,
            params: [player_id, stale_before],
            typed_params: Some([
                (player_id, postgres_types::Type::UUID),
                (stale_before, postgres_types::Type::INT8),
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
        PromoteExpiredPartyLeaderParams,
        UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2>,
        C,
    > for PromoteExpiredPartyLeaderStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a PromoteExpiredPartyLeaderParams,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2> {
        self.bind(client, &params.player_id, &params.stale_before)
    }
}
pub struct ListPlayerMutesStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_player_mutes() -> ListPlayerMutesStmt {
    ListPlayerMutesStmt(
        "SELECT p.public_tag, m.text_muted, m.voice_muted FROM player_mutes m JOIN players p ON p.id = m.target_id WHERE m.player_id = $1 AND (m.text_muted OR m.voice_muted) ORDER BY p.public_tag",
        None,
    )
}
impl ListPlayerMutesStmt {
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
    ) -> ListPlayerMutesQuery<'c, 'a, 's, C, ListPlayerMutes, 1> {
        ListPlayerMutesQuery {
            client,
            params: [player_id],
            typed_params: Some([(player_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<ListPlayerMutes, tokio_postgres::Error> {
                    Ok(ListPlayerMutes {
                        public_tag: row.try_get(0)?,
                        text_muted: row.try_get(1)?,
                        voice_muted: row.try_get(2)?,
                    })
                },
            mapper: |it| ListPlayerMutes::from(it),
        }
    }
}
pub struct ListFriendsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_friends() -> ListFriendsStmt {
    ListFriendsStmt(
        "SELECT p.display_name, p.public_tag, f.accepted, (f.requester = $1::uuid)::bool AS outgoing, (p.social_seen_at > $2::bigint)::bool AS online FROM friendships f JOIN players p ON p.id = CASE WHEN f.low_player = $1::uuid THEN f.high_player ELSE f.low_player END WHERE $1::uuid IN (f.low_player, f.high_player) ORDER BY lower(p.display_name), p.public_tag",
        None,
    )
}
impl ListFriendsStmt {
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
        online_after: &'a i64,
    ) -> ListFriendsQuery<'c, 'a, 's, C, ListFriends, 2> {
        ListFriendsQuery {
            client,
            params: [player_id, online_after],
            typed_params: Some([
                (player_id, postgres_types::Type::UUID),
                (online_after, postgres_types::Type::INT8),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor:
                |row: &tokio_postgres::Row| -> Result<ListFriendsBorrowed, tokio_postgres::Error> {
                    Ok(ListFriendsBorrowed {
                        display_name: row.try_get(0)?,
                        public_tag: row.try_get(1)?,
                        accepted: row.try_get(2)?,
                        outgoing: row.try_get(3)?,
                        online: row.try_get(4)?,
                    })
                },
            mapper: |it| ListFriends::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ListFriendsParams,
        ListFriendsQuery<'c, 'a, 's, C, ListFriends, 2>,
        C,
    > for ListFriendsStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListFriendsParams,
    ) -> ListFriendsQuery<'c, 'a, 's, C, ListFriends, 2> {
        self.bind(client, &params.player_id, &params.online_after)
    }
}
pub struct ListFriendActiveMatchesStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_friend_active_matches() -> ListFriendActiveMatchesStmt {
    ListFriendActiveMatchesStmt(
        "SELECT p.public_tag, r.id AS reservation_id, coalesce(q.flushed_at, r.deadline)::bigint AS started_at, (q.preferences ->> 'mode')::text AS mode, (q.preferences ->> 'hero')::text AS hero FROM friendships f JOIN players p ON p.id = CASE WHEN f.low_player = $1::uuid THEN f.high_player ELSE f.low_player END JOIN queue_players q ON q.player_id = p.id JOIN reservations r ON r.id = q.reservation_id WHERE $1::uuid IN (f.low_player, f.high_player) AND f.accepted AND r.state = 'assigned' AND (r.expires_at IS NULL OR r.expires_at > $2) AND NOT EXISTS ( SELECT 1 FROM match_results mr WHERE mr.match_id = r.id ) ORDER BY coalesce(q.flushed_at, r.deadline) DESC, p.public_tag",
        None,
    )
}
impl ListFriendActiveMatchesStmt {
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
        now: &'a i64,
    ) -> ListFriendActiveMatchesQuery<'c, 'a, 's, C, ListFriendActiveMatches, 2> {
        ListFriendActiveMatchesQuery {
            client,
            params: [player_id, now],
            typed_params: Some([
                (player_id, postgres_types::Type::UUID),
                (now, postgres_types::Type::INT8),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<ListFriendActiveMatchesBorrowed, tokio_postgres::Error> {
                Ok(ListFriendActiveMatchesBorrowed {
                    public_tag: row.try_get(0)?,
                    reservation_id: row.try_get(1)?,
                    started_at: row.try_get(2)?,
                    mode: row.try_get(3)?,
                    hero: row.try_get(4)?,
                })
            },
            mapper: |it| ListFriendActiveMatches::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ListFriendActiveMatchesParams,
        ListFriendActiveMatchesQuery<'c, 'a, 's, C, ListFriendActiveMatches, 2>,
        C,
    > for ListFriendActiveMatchesStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListFriendActiveMatchesParams,
    ) -> ListFriendActiveMatchesQuery<'c, 'a, 's, C, ListFriendActiveMatches, 2> {
        self.bind(client, &params.player_id, &params.now)
    }
}
pub struct ListSocialInvitesStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_social_invites() -> ListSocialInvitesStmt {
    ListSocialInvitesStmt(
        "SELECT p.display_name, p.public_tag FROM social_invites i JOIN players p ON p.id = i.inviter WHERE i.player_id = $1 ORDER BY lower(p.display_name), p.public_tag",
        None,
    )
}
impl ListSocialInvitesStmt {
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
    ) -> ListSocialInvitesQuery<'c, 'a, 's, C, ListSocialInvites, 1> {
        ListSocialInvitesQuery {
            client,
            params: [player_id],
            typed_params: Some([(player_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<ListSocialInvitesBorrowed, tokio_postgres::Error> {
                Ok(ListSocialInvitesBorrowed {
                    display_name: row.try_get(0)?,
                    public_tag: row.try_get(1)?,
                })
            },
            mapper: |it| ListSocialInvites::from(it),
        }
    }
}
pub struct ListChatBlockedTagsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_chat_blocked_tags() -> ListChatBlockedTagsStmt {
    ListChatBlockedTagsStmt(
        "SELECT p.public_tag FROM party_chat_blocks b JOIN players p ON p.id = b.blocked_player WHERE b.player_id = $1",
        None,
    )
}
impl ListChatBlockedTagsStmt {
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
    ) -> Optioni64Query<'c, 'a, 's, C, Option<i64>, 1> {
        Optioni64Query {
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
pub struct ListPartyMembersStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_party_members() -> ListPartyMembersStmt {
    ListPartyMembersStmt(
        "SELECT p.display_name, p.public_tag, m.slot, (m.player_id = $1::uuid)::bool AS is_leader, (m.preferences IS NOT NULL)::bool AS is_ready, EXISTS ( SELECT 1 FROM queue_players q WHERE q.ticket_id = $2::uuid AND q.player_id = m.player_id )::bool AS is_queued FROM social_members m JOIN players p ON p.id = m.player_id WHERE m.party_id = $3 ORDER BY m.slot = 0, m.slot",
        None,
    )
}
impl ListPartyMembersStmt {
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
        leader_id: &'a uuid::Uuid,
        queue_ticket: &'a Option<uuid::Uuid>,
        party_id: &'a uuid::Uuid,
    ) -> ListPartyMembersQuery<'c, 'a, 's, C, ListPartyMembers, 3> {
        ListPartyMembersQuery {
            client,
            params: [leader_id, queue_ticket, party_id],
            typed_params: Some([
                (leader_id, postgres_types::Type::UUID),
                (queue_ticket, postgres_types::Type::UUID),
                (party_id, postgres_types::Type::UUID),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<ListPartyMembersBorrowed, tokio_postgres::Error> {
                Ok(ListPartyMembersBorrowed {
                    display_name: row.try_get(0)?,
                    public_tag: row.try_get(1)?,
                    slot: row.try_get(2)?,
                    is_leader: row.try_get(3)?,
                    is_ready: row.try_get(4)?,
                    is_queued: row.try_get(5)?,
                })
            },
            mapper: |it| ListPartyMembers::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ListPartyMembersParams,
        ListPartyMembersQuery<'c, 'a, 's, C, ListPartyMembers, 3>,
        C,
    > for ListPartyMembersStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListPartyMembersParams,
    ) -> ListPartyMembersQuery<'c, 'a, 's, C, ListPartyMembers, 3> {
        self.bind(
            client,
            &params.leader_id,
            &params.queue_ticket,
            &params.party_id,
        )
    }
}
pub struct GetSpectatableReservationStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_spectatable_reservation() -> GetSpectatableReservationStmt {
    GetSpectatableReservationStmt(
        "SELECT r.region, r.port FROM reservations r WHERE r.id = $1 AND r.state = 'assigned' AND r.port IS NOT NULL AND EXISTS ( SELECT 1 FROM queue_players q JOIN friendships f ON f.accepted AND ((f.low_player = $2::uuid AND f.high_player = q.player_id) OR (f.high_player = $2::uuid AND f.low_player = q.player_id)) WHERE q.reservation_id = r.id ) AND (r.expires_at IS NULL OR r.expires_at > $3) AND NOT EXISTS ( SELECT 1 FROM match_results mr WHERE mr.match_id = r.id )",
        None,
    )
}
impl GetSpectatableReservationStmt {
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
        viewer_id: &'a uuid::Uuid,
        now: &'a i64,
    ) -> GetSpectatableReservationQuery<'c, 'a, 's, C, GetSpectatableReservation, 3> {
        GetSpectatableReservationQuery {
            client,
            params: [reservation_id, viewer_id, now],
            typed_params: Some([
                (reservation_id, postgres_types::Type::UUID),
                (viewer_id, postgres_types::Type::UUID),
                (now, postgres_types::Type::INT8),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<GetSpectatableReservationBorrowed, tokio_postgres::Error> {
                Ok(GetSpectatableReservationBorrowed {
                    region: row.try_get(0)?,
                    port: row.try_get(1)?,
                })
            },
            mapper: |it| GetSpectatableReservation::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        GetSpectatableReservationParams,
        GetSpectatableReservationQuery<'c, 'a, 's, C, GetSpectatableReservation, 3>,
        C,
    > for GetSpectatableReservationStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a GetSpectatableReservationParams,
    ) -> GetSpectatableReservationQuery<'c, 'a, 's, C, GetSpectatableReservation, 3> {
        self.bind(
            client,
            &params.reservation_id,
            &params.viewer_id,
            &params.now,
        )
    }
}
pub struct ListPartyChatHistoryStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_party_chat_history() -> ListPartyChatHistoryStmt {
    ListPartyChatHistoryStmt(
        "SELECT c.id, p.display_name, p.public_tag, c.body FROM party_messages c JOIN players p ON p.id = c.sender JOIN social_members me ON me.player_id = $1 WHERE c.party_id = $2 AND c.id > me.chat_after AND NOT EXISTS ( SELECT 1 FROM party_chat_blocks b WHERE (b.player_id = $1 AND b.blocked_player = c.sender) OR (b.player_id = c.sender AND b.blocked_player = $1) ) ORDER BY c.id DESC LIMIT 24",
        None,
    )
}
impl ListPartyChatHistoryStmt {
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
        viewer_id: &'a uuid::Uuid,
        party_id: &'a uuid::Uuid,
    ) -> ListPartyChatHistoryQuery<'c, 'a, 's, C, ListPartyChatHistory, 2> {
        ListPartyChatHistoryQuery {
            client,
            params: [viewer_id, party_id],
            typed_params: Some([
                (viewer_id, postgres_types::Type::UUID),
                (party_id, postgres_types::Type::UUID),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |
                row: &tokio_postgres::Row,
            | -> Result<ListPartyChatHistoryBorrowed, tokio_postgres::Error> {
                Ok(ListPartyChatHistoryBorrowed {
                    id: row.try_get(0)?,
                    display_name: row.try_get(1)?,
                    public_tag: row.try_get(2)?,
                    body: row.try_get(3)?,
                })
            },
            mapper: |it| ListPartyChatHistory::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ListPartyChatHistoryParams,
        ListPartyChatHistoryQuery<'c, 'a, 's, C, ListPartyChatHistory, 2>,
        C,
    > for ListPartyChatHistoryStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListPartyChatHistoryParams,
    ) -> ListPartyChatHistoryQuery<'c, 'a, 's, C, ListPartyChatHistory, 2> {
        self.bind(client, &params.viewer_id, &params.party_id)
    }
}
pub struct InsertPartyChatMessageStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn insert_party_chat_message() -> InsertPartyChatMessageStmt {
    InsertPartyChatMessageStmt(
        "INSERT INTO party_messages ( party_id, sender, body ) SELECT $1, $2, $3 WHERE NOT EXISTS ( SELECT 1 FROM party_messages WHERE party_id = $1 AND sender = $2 AND sent_at > now() - interval '500 milliseconds' )",
        None,
    )
}
impl InsertPartyChatMessageStmt {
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
        party_id: &'a uuid::Uuid,
        sender_id: &'a uuid::Uuid,
        body: &'a T1,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 3]> =
            Some([
                (party_id, postgres_types::Type::UUID),
                (sender_id, postgres_types::Type::UUID),
                (body, postgres_types::Type::TEXT),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[party_id, sender_id, body],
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
        InsertPartyChatMessageParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for InsertPartyChatMessageStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a InsertPartyChatMessageParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.party_id, &params.sender_id, &params.body))
    }
}
pub struct PrunePartyChatMessagesStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn prune_party_chat_messages() -> PrunePartyChatMessagesStmt {
    PrunePartyChatMessagesStmt(
        "DELETE FROM party_messages pm WHERE pm.party_id = $1 AND pm.id < ( SELECT pm2.id FROM party_messages pm2 WHERE pm2.party_id = $1 ORDER BY pm2.id DESC OFFSET 63 LIMIT 1 )",
        None,
    )
}
impl PrunePartyChatMessagesStmt {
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
        party_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(party_id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[party_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct InsertPartyChatReportStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn insert_party_chat_report() -> InsertPartyChatReportStmt {
    InsertPartyChatReportStmt(
        "INSERT INTO party_chat_reports ( reporter, message_id, sender, body ) SELECT $1, c.id, c.sender, c.body FROM party_messages c JOIN social_members me ON me.player_id = $1 WHERE c.party_id = $2 AND c.id = $3 AND c.id > me.chat_after AND c.sender <> $1 ON CONFLICT DO NOTHING",
        None,
    )
}
impl InsertPartyChatReportStmt {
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
        reporter_id: &'a uuid::Uuid,
        party_id: &'a uuid::Uuid,
        message_id: &'a i64,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 3]> =
            Some([
                (reporter_id, postgres_types::Type::UUID),
                (party_id, postgres_types::Type::UUID),
                (message_id, postgres_types::Type::INT8),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[reporter_id, party_id, message_id],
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
        InsertPartyChatReportParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for InsertPartyChatReportStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a InsertPartyChatReportParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.reporter_id,
            &params.party_id,
            &params.message_id,
        ))
    }
}
pub struct GetPlayerIdByPublicTagStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_player_id_by_public_tag() -> GetPlayerIdByPublicTagStmt {
    GetPlayerIdByPublicTagStmt("SELECT id FROM players WHERE public_tag = $1", None)
}
impl GetPlayerIdByPublicTagStmt {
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
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 1> {
        UuidUuidQuery {
            client,
            params: [public_tag],
            typed_params: Some([(public_tag, postgres_types::Type::INT8)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct PlayerDisplayNameMatchesStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn player_display_name_matches() -> PlayerDisplayNameMatchesStmt {
    PlayerDisplayNameMatchesStmt(
        "SELECT (lower(display_name) = lower($1::text))::bool AS matches FROM players WHERE id = $2",
        None,
    )
}
impl PlayerDisplayNameMatchesStmt {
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
        display_name: &'a T1,
        player_id: &'a uuid::Uuid,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 2> {
        BoolQuery {
            client,
            params: [display_name, player_id],
            typed_params: Some([
                (display_name, postgres_types::Type::TEXT),
                (player_id, postgres_types::Type::UUID),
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
        PlayerDisplayNameMatchesParams<T1>,
        BoolQuery<'c, 'a, 's, C, bool, 2>,
        C,
    > for PlayerDisplayNameMatchesStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a PlayerDisplayNameMatchesParams<T1>,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 2> {
        self.bind(client, &params.display_name, &params.player_id)
    }
}
pub struct InsertFriendRequestStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn insert_friend_request() -> InsertFriendRequestStmt {
    InsertFriendRequestStmt(
        "INSERT INTO friendships ( low_player, high_player, requester ) VALUES ( least($1::uuid, $2::uuid), greatest($1::uuid, $2::uuid), $1::uuid ) ON CONFLICT DO NOTHING",
        None,
    )
}
impl InsertFriendRequestStmt {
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
        requester_id: &'a uuid::Uuid,
        target_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (requester_id, postgres_types::Type::UUID),
                (target_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[requester_id, target_id],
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
        InsertFriendRequestParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for InsertFriendRequestStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a InsertFriendRequestParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.requester_id, &params.target_id))
    }
}
pub struct IsEitherPlayerAtFriendLimitStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn is_either_player_at_friend_limit() -> IsEitherPlayerAtFriendLimitStmt {
    IsEitherPlayerAtFriendLimitStmt(
        "SELECT EXISTS ( SELECT 1 FROM unnest(ARRAY[$1::uuid, $2::uuid]::uuid[]) AS each(id) WHERE ( SELECT count(*) FROM friendships WHERE accepted AND (low_player = each.id OR high_player = each.id) ) >= $3::bigint )::bool AS full",
        None,
    )
}
impl IsEitherPlayerAtFriendLimitStmt {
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
        first_id: &'a uuid::Uuid,
        second_id: &'a uuid::Uuid,
        friend_limit: &'a i64,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 3> {
        BoolQuery {
            client,
            params: [first_id, second_id, friend_limit],
            typed_params: Some([
                (first_id, postgres_types::Type::UUID),
                (second_id, postgres_types::Type::UUID),
                (friend_limit, postgres_types::Type::INT8),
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
        IsEitherPlayerAtFriendLimitParams,
        BoolQuery<'c, 'a, 's, C, bool, 3>,
        C,
    > for IsEitherPlayerAtFriendLimitStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a IsEitherPlayerAtFriendLimitParams,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 3> {
        self.bind(
            client,
            &params.first_id,
            &params.second_id,
            &params.friend_limit,
        )
    }
}
pub struct GetFriendshipAcceptedStatusStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_friendship_accepted_status() -> GetFriendshipAcceptedStatusStmt {
    GetFriendshipAcceptedStatusStmt(
        "SELECT accepted FROM friendships WHERE low_player = least($1::uuid, $2::uuid) AND high_player = greatest($1::uuid, $2::uuid) AND requester = $2::uuid",
        None,
    )
}
impl GetFriendshipAcceptedStatusStmt {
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
        other_id: &'a uuid::Uuid,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 2> {
        BoolQuery {
            client,
            params: [player_id, other_id],
            typed_params: Some([
                (player_id, postgres_types::Type::UUID),
                (other_id, postgres_types::Type::UUID),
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
        GetFriendshipAcceptedStatusParams,
        BoolQuery<'c, 'a, 's, C, bool, 2>,
        C,
    > for GetFriendshipAcceptedStatusStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a GetFriendshipAcceptedStatusParams,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 2> {
        self.bind(client, &params.player_id, &params.other_id)
    }
}
pub struct AcceptFriendshipStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn accept_friendship() -> AcceptFriendshipStmt {
    AcceptFriendshipStmt(
        "UPDATE friendships SET accepted = true WHERE low_player = least($1::uuid, $2::uuid) AND high_player = greatest($1::uuid, $2::uuid) AND requester = $2::uuid",
        None,
    )
}
impl AcceptFriendshipStmt {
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
        other_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (player_id, postgres_types::Type::UUID),
                (other_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[player_id, other_id],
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
        AcceptFriendshipParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for AcceptFriendshipStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a AcceptFriendshipParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.player_id, &params.other_id))
    }
}
pub struct DeleteFriendshipStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn delete_friendship() -> DeleteFriendshipStmt {
    DeleteFriendshipStmt(
        "DELETE FROM friendships WHERE low_player = least($1::uuid, $2::uuid) AND high_player = greatest($1::uuid, $2::uuid)",
        None,
    )
}
impl DeleteFriendshipStmt {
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
        other_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (player_id, postgres_types::Type::UUID),
                (other_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[player_id, other_id],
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
        DeleteFriendshipParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for DeleteFriendshipStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a DeleteFriendshipParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.player_id, &params.other_id))
    }
}
pub struct DeleteInvitesBetweenPlayersStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn delete_invites_between_players() -> DeleteInvitesBetweenPlayersStmt {
    DeleteInvitesBetweenPlayersStmt(
        "DELETE FROM social_invites WHERE (inviter = $1 AND player_id = $2) OR (inviter = $2 AND player_id = $1)",
        None,
    )
}
impl DeleteInvitesBetweenPlayersStmt {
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
        other_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (player_id, postgres_types::Type::UUID),
                (other_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[player_id, other_id],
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
        DeleteInvitesBetweenPlayersParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for DeleteInvitesBetweenPlayersStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a DeleteInvitesBetweenPlayersParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.player_id, &params.other_id))
    }
}
pub struct ClearPartyCheckStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn clear_party_check() -> ClearPartyCheckStmt {
    ClearPartyCheckStmt(
        "UPDATE social_parties SET active_check = NULL, check_expires = NULL WHERE id = $1",
        None,
    )
}
impl ClearPartyCheckStmt {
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
        party_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(party_id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[party_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct ClearPartyMemberPreferencesStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn clear_party_member_preferences() -> ClearPartyMemberPreferencesStmt {
    ClearPartyMemberPreferencesStmt(
        "UPDATE social_members SET preferences = NULL WHERE party_id = $1",
        None,
    )
}
impl ClearPartyMemberPreferencesStmt {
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
        party_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(party_id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[party_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct FindAvailablePartySlotStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn find_available_party_slot() -> FindAvailablePartySlotStmt {
    FindAvailablePartySlotStmt(
        "SELECT slot::smallint AS slot FROM unnest(ARRAY[1, 2, 3, 4, 5, 0]) WITH ORDINALITY AS available(slot, position) WHERE NOT EXISTS ( SELECT 1 FROM social_members WHERE party_id = $1 AND social_members.slot = available.slot ) ORDER BY position LIMIT 1",
        None,
    )
}
impl FindAvailablePartySlotStmt {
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
        party_id: &'a uuid::Uuid,
    ) -> I16Query<'c, 'a, 's, C, i16, 1> {
        I16Query {
            client,
            params: [party_id],
            typed_params: Some([(party_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct InsertPartyMemberStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn insert_party_member() -> InsertPartyMemberStmt {
    InsertPartyMemberStmt(
        "INSERT INTO social_members ( party_id, player_id, slot ) VALUES ( $1, $2, $3 )",
        None,
    )
}
impl InsertPartyMemberStmt {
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
        party_id: &'a uuid::Uuid,
        player_id: &'a uuid::Uuid,
        slot: &'a i16,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 3]> =
            Some([
                (party_id, postgres_types::Type::UUID),
                (player_id, postgres_types::Type::UUID),
                (slot, postgres_types::Type::INT2),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[party_id, player_id, slot],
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
        InsertPartyMemberParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for InsertPartyMemberStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a InsertPartyMemberParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.party_id, &params.player_id, &params.slot))
    }
}
pub struct ListOtherPartyMembersStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_other_party_members() -> ListOtherPartyMembersStmt {
    ListOtherPartyMembersStmt(
        "SELECT player_id FROM social_members WHERE party_id = $1 AND player_id <> $2",
        None,
    )
}
impl ListOtherPartyMembersStmt {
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
        party_id: &'a uuid::Uuid,
        player_id: &'a uuid::Uuid,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2> {
        UuidUuidQuery {
            client,
            params: [party_id, player_id],
            typed_params: Some([
                (party_id, postgres_types::Type::UUID),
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
        ListOtherPartyMembersParams,
        UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2>,
        C,
    > for ListOtherPartyMembersStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListOtherPartyMembersParams,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2> {
        self.bind(client, &params.party_id, &params.player_id)
    }
}
pub struct DeleteInvitesForPlayerStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn delete_invites_for_player() -> DeleteInvitesForPlayerStmt {
    DeleteInvitesForPlayerStmt("DELETE FROM social_invites WHERE player_id = $1", None)
}
impl DeleteInvitesForPlayerStmt {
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
pub struct DeletePartyMemberStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn delete_party_member() -> DeletePartyMemberStmt {
    DeletePartyMemberStmt(
        "DELETE FROM social_members WHERE party_id = $1 AND player_id = $2",
        None,
    )
}
impl DeletePartyMemberStmt {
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
        party_id: &'a uuid::Uuid,
        player_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (party_id, postgres_types::Type::UUID),
                (player_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[party_id, player_id],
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
        DeletePartyMemberParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for DeletePartyMemberStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a DeletePartyMemberParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.party_id, &params.player_id))
    }
}
pub struct DeleteInvitesByInviterStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn delete_invites_by_inviter() -> DeleteInvitesByInviterStmt {
    DeleteInvitesByInviterStmt(
        "DELETE FROM social_invites WHERE party_id = $1 AND inviter = $2",
        None,
    )
}
impl DeleteInvitesByInviterStmt {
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
        party_id: &'a uuid::Uuid,
        inviter_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (party_id, postgres_types::Type::UUID),
                (inviter_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[party_id, inviter_id],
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
        DeleteInvitesByInviterParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for DeleteInvitesByInviterStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a DeleteInvitesByInviterParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.party_id, &params.inviter_id))
    }
}
pub struct GetNextPartyLeaderStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_next_party_leader() -> GetNextPartyLeaderStmt {
    GetNextPartyLeaderStmt(
        "SELECT player_id FROM social_members WHERE party_id = $1 ORDER BY slot = 0, slot LIMIT 1",
        None,
    )
}
impl GetNextPartyLeaderStmt {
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
        party_id: &'a uuid::Uuid,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 1> {
        UuidUuidQuery {
            client,
            params: [party_id],
            typed_params: Some([(party_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct SetPartyLeaderStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn set_party_leader() -> SetPartyLeaderStmt {
    SetPartyLeaderStmt("UPDATE social_parties SET leader = $1 WHERE id = $2", None)
}
impl SetPartyLeaderStmt {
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
        leader_id: &'a uuid::Uuid,
        party_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (leader_id, postgres_types::Type::UUID),
                (party_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[leader_id, party_id],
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
        SetPartyLeaderParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for SetPartyLeaderStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a SetPartyLeaderParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.leader_id, &params.party_id))
    }
}
pub struct DeletePartyStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn delete_party() -> DeletePartyStmt {
    DeletePartyStmt("DELETE FROM social_parties WHERE id = $1", None)
}
impl DeletePartyStmt {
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
        party_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 1]> =
            Some([(party_id, postgres_types::Type::UUID)]);
        crate::client::async_::execute(
            client,
            self.0,
            &[party_id],
            typed_params.as_ref().map(|params| params.as_slice()),
            self.1.as_ref(),
        )
        .await
    }
}
pub struct ListBenchSwapOccupantsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_bench_swap_occupants() -> ListBenchSwapOccupantsStmt {
    ListBenchSwapOccupantsStmt(
        "SELECT player_id FROM social_members WHERE party_id = $1 AND slot IN (0, $2) ORDER BY slot",
        None,
    )
}
impl ListBenchSwapOccupantsStmt {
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
        party_id: &'a uuid::Uuid,
        role: &'a i32,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2> {
        UuidUuidQuery {
            client,
            params: [party_id, role],
            typed_params: Some([
                (party_id, postgres_types::Type::UUID),
                (role, postgres_types::Type::INT4),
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
        ListBenchSwapOccupantsParams,
        UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2>,
        C,
    > for ListBenchSwapOccupantsStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListBenchSwapOccupantsParams,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2> {
        self.bind(client, &params.party_id, &params.role)
    }
}
pub struct SwapPartyBenchSlotsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn swap_party_bench_slots() -> SwapPartyBenchSlotsStmt {
    SwapPartyBenchSlotsStmt(
        "UPDATE social_members SET slot = $1 - slot WHERE party_id = $2 AND slot IN (0, $1)",
        None,
    )
}
impl SwapPartyBenchSlotsStmt {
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
        role: &'a i32,
        party_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (role, postgres_types::Type::INT4),
                (party_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[role, party_id],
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
        SwapPartyBenchSlotsParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for SwapPartyBenchSlotsStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a SwapPartyBenchSlotsParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.role, &params.party_id))
    }
}
pub struct ListActivePartyMembersForLaunchStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_active_party_members_for_launch() -> ListActivePartyMembersForLaunchStmt {
    ListActivePartyMembersForLaunchStmt(
        "SELECT player_id, slot, preferences FROM social_members WHERE party_id = $1 AND slot > 0 ORDER BY slot",
        None,
    )
}
impl ListActivePartyMembersForLaunchStmt {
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
        party_id: &'a uuid::Uuid,
    ) -> ListActivePartyMembersForLaunchQuery<'c, 'a, 's, C, ListActivePartyMembersForLaunch, 1>
    {
        ListActivePartyMembersForLaunchQuery {
            client,
            params: [party_id],
            typed_params: Some([(party_id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row: &tokio_postgres::Row| -> Result<
                ListActivePartyMembersForLaunchBorrowed,
                tokio_postgres::Error,
            > {
                Ok(ListActivePartyMembersForLaunchBorrowed {
                    player_id: row.try_get(0)?,
                    slot: row.try_get(1)?,
                    preferences: row.try_get(2)?,
                })
            },
            mapper: |it| ListActivePartyMembersForLaunch::from(it),
        }
    }
}
pub struct AnyPlayerInQueueStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn any_player_in_queue() -> AnyPlayerInQueueStmt {
    AnyPlayerInQueueStmt(
        "SELECT EXISTS ( SELECT 1 FROM queue_players WHERE player_id = ANY($1::uuid[]) )::bool AS unavailable",
        None,
    )
}
impl AnyPlayerInQueueStmt {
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
    ) -> BoolQuery<'c, 'a, 's, C, bool, 1> {
        BoolQuery {
            client,
            params: [player_ids],
            typed_params: Some([(player_ids, postgres_types::Type::UUID_ARRAY)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct CreateCoopReservationStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn create_coop_reservation() -> CreateCoopReservationStmt {
    CreateCoopReservationStmt(
        "INSERT INTO reservations ( id, region, deadline, state, expires_at, coop ) VALUES ( $1, $2, $3, 'starting', $4, true )",
        None,
    )
}
impl CreateCoopReservationStmt {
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
        expires_at: &'a Option<i64>,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 4]> =
            Some([
                (id, postgres_types::Type::UUID),
                (region, postgres_types::Type::TEXT),
                (deadline, postgres_types::Type::INT8),
                (expires_at, postgres_types::Type::INT8),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[id, region, deadline, expires_at],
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
        CreateCoopReservationParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for CreateCoopReservationStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a CreateCoopReservationParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.id,
            &params.region,
            &params.deadline,
            &params.expires_at,
        ))
    }
}
pub struct CreateSocialTicketStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn create_social_ticket() -> CreateSocialTicketStmt {
    CreateSocialTicketStmt(
        "INSERT INTO tickets ( id, expected_size, queued_at ) VALUES ( $1, $2, $3 )",
        None,
    )
}
impl CreateSocialTicketStmt {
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
        id: &'a uuid::Uuid,
        expected_size: &'a i16,
        queued_at: &'a i64,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 3]> =
            Some([
                (id, postgres_types::Type::UUID),
                (expected_size, postgres_types::Type::INT2),
                (queued_at, postgres_types::Type::INT8),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[id, expected_size, queued_at],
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
        CreateSocialTicketParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for CreateSocialTicketStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a CreateSocialTicketParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.id, &params.expected_size, &params.queued_at))
    }
}
pub struct InsertSocialQueuePlayerStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn insert_social_queue_player() -> InsertSocialQueuePlayerStmt {
    InsertSocialQueuePlayerStmt(
        "INSERT INTO queue_players ( player_id, ticket_id, preferences, flushed_at, locked_role, admission_traceparent, reservation_id, seat, accepted ) VALUES ( $1, $2, $3, $4, $5, $6, $7, $8, $9 )",
        None,
    )
}
impl InsertSocialQueuePlayerStmt {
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
        locked_role: &'a Option<i16>,
        admission_traceparent: &'a Option<T2>,
        reservation_id: &'a Option<uuid::Uuid>,
        seat: &'a Option<i16>,
        accepted: &'a bool,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 9]> =
            Some([
                (player_id, postgres_types::Type::UUID),
                (ticket_id, postgres_types::Type::UUID),
                (preferences, postgres_types::Type::JSONB),
                (flushed_at, postgres_types::Type::INT8),
                (locked_role, postgres_types::Type::INT2),
                (admission_traceparent, postgres_types::Type::TEXT),
                (reservation_id, postgres_types::Type::UUID),
                (seat, postgres_types::Type::INT2),
                (accepted, postgres_types::Type::BOOL),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[
                player_id,
                ticket_id,
                preferences,
                flushed_at,
                locked_role,
                admission_traceparent,
                reservation_id,
                seat,
                accepted,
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
        InsertSocialQueuePlayerParams<T1, T2>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for InsertSocialQueuePlayerStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a InsertSocialQueuePlayerParams<T1, T2>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.player_id,
            &params.ticket_id,
            &params.preferences,
            &params.flushed_at,
            &params.locked_role,
            &params.admission_traceparent,
            &params.reservation_id,
            &params.seat,
            &params.accepted,
        ))
    }
}
pub struct MarkPartyLaunchedStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn mark_party_launched() -> MarkPartyLaunchedStmt {
    MarkPartyLaunchedStmt(
        "UPDATE social_parties SET last_launch = $1, queue_ticket = $1 WHERE id = $2",
        None,
    )
}
impl MarkPartyLaunchedStmt {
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
        ticket_id: &'a Option<uuid::Uuid>,
        party_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (ticket_id, postgres_types::Type::UUID),
                (party_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[ticket_id, party_id],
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
        MarkPartyLaunchedParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for MarkPartyLaunchedStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a MarkPartyLaunchedParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.ticket_id, &params.party_id))
    }
}
pub struct InsertPlayerReportStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn insert_player_report() -> InsertPlayerReportStmt {
    InsertPlayerReportStmt(
        "INSERT INTO player_reports ( player_id, target_id, reason ) VALUES ( $1, $2, $3 ) ON CONFLICT DO NOTHING",
        None,
    )
}
impl InsertPlayerReportStmt {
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
        player_id: &'a uuid::Uuid,
        target_id: &'a uuid::Uuid,
        reason: &'a T1,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 3]> =
            Some([
                (player_id, postgres_types::Type::UUID),
                (target_id, postgres_types::Type::UUID),
                (reason, postgres_types::Type::TEXT),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[player_id, target_id, reason],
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
        InsertPlayerReportParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for InsertPlayerReportStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a InsertPlayerReportParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.player_id, &params.target_id, &params.reason))
    }
}
pub struct UpsertPlayerMuteStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn upsert_player_mute() -> UpsertPlayerMuteStmt {
    UpsertPlayerMuteStmt(
        "INSERT INTO player_mutes ( player_id, target_id, text_muted, voice_muted ) VALUES ( $1, $2, coalesce($3::boolean, false), coalesce($4::boolean, false) ) ON CONFLICT (player_id, target_id) DO UPDATE SET text_muted = coalesce($3::boolean, player_mutes.text_muted), voice_muted = coalesce($4::boolean, player_mutes.voice_muted)",
        None,
    )
}
impl UpsertPlayerMuteStmt {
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
        target_id: &'a uuid::Uuid,
        text_muted: &'a Option<bool>,
        voice_muted: &'a Option<bool>,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 4]> =
            Some([
                (player_id, postgres_types::Type::UUID),
                (target_id, postgres_types::Type::UUID),
                (text_muted, postgres_types::Type::BOOL),
                (voice_muted, postgres_types::Type::BOOL),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[player_id, target_id, text_muted, voice_muted],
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
        UpsertPlayerMuteParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for UpsertPlayerMuteStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a UpsertPlayerMuteParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.player_id,
            &params.target_id,
            &params.text_muted,
            &params.voice_muted,
        ))
    }
}
pub struct DeleteEmptyPlayerMuteStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn delete_empty_player_mute() -> DeleteEmptyPlayerMuteStmt {
    DeleteEmptyPlayerMuteStmt(
        "DELETE FROM player_mutes WHERE player_id = $1 AND target_id = $2 AND NOT text_muted AND NOT voice_muted",
        None,
    )
}
impl DeleteEmptyPlayerMuteStmt {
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
        target_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (player_id, postgres_types::Type::UUID),
                (target_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[player_id, target_id],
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
        DeleteEmptyPlayerMuteParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for DeleteEmptyPlayerMuteStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a DeleteEmptyPlayerMuteParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.player_id, &params.target_id))
    }
}
pub struct InsertChatBlockStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn insert_chat_block() -> InsertChatBlockStmt {
    InsertChatBlockStmt(
        "INSERT INTO party_chat_blocks ( player_id, blocked_player ) VALUES ( $1, $2 ) ON CONFLICT DO NOTHING",
        None,
    )
}
impl InsertChatBlockStmt {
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
        blocked_player: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (player_id, postgres_types::Type::UUID),
                (blocked_player, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[player_id, blocked_player],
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
        InsertChatBlockParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for InsertChatBlockStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a InsertChatBlockParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.player_id, &params.blocked_player))
    }
}
pub struct DeleteChatBlockStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn delete_chat_block() -> DeleteChatBlockStmt {
    DeleteChatBlockStmt(
        "DELETE FROM party_chat_blocks WHERE player_id = $1 AND blocked_player = $2",
        None,
    )
}
impl DeleteChatBlockStmt {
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
        blocked_player: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (player_id, postgres_types::Type::UUID),
                (blocked_player, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[player_id, blocked_player],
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
        DeleteChatBlockParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for DeleteChatBlockStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a DeleteChatBlockParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.player_id, &params.blocked_player))
    }
}
pub struct CreateSocialPartyStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn create_social_party() -> CreateSocialPartyStmt {
    CreateSocialPartyStmt(
        "INSERT INTO social_parties ( id, leader ) VALUES ( $1, $2 )",
        None,
    )
}
impl CreateSocialPartyStmt {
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
        id: &'a uuid::Uuid,
        leader_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (id, postgres_types::Type::UUID),
                (leader_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[id, leader_id],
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
        CreateSocialPartyParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for CreateSocialPartyStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a CreateSocialPartyParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.id, &params.leader_id))
    }
}
pub struct ConsumeSocialInviteStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn consume_social_invite() -> ConsumeSocialInviteStmt {
    ConsumeSocialInviteStmt(
        "DELETE FROM social_invites WHERE player_id = $1 AND inviter = $2 RETURNING party_id",
        None,
    )
}
impl ConsumeSocialInviteStmt {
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
        inviter_id: &'a uuid::Uuid,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2> {
        UuidUuidQuery {
            client,
            params: [player_id, inviter_id],
            typed_params: Some([
                (player_id, postgres_types::Type::UUID),
                (inviter_id, postgres_types::Type::UUID),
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
        ConsumeSocialInviteParams,
        UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2>,
        C,
    > for ConsumeSocialInviteStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ConsumeSocialInviteParams,
    ) -> UuidUuidQuery<'c, 'a, 's, C, uuid::Uuid, 2> {
        self.bind(client, &params.player_id, &params.inviter_id)
    }
}
pub struct PromotePartyMemberIfInPartyStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn promote_party_member_if_in_party() -> PromotePartyMemberIfInPartyStmt {
    PromotePartyMemberIfInPartyStmt(
        "UPDATE social_parties SET leader = $1 WHERE id = $2 AND EXISTS ( SELECT 1 FROM social_members WHERE party_id = $2 AND player_id = $1 )",
        None,
    )
}
impl PromotePartyMemberIfInPartyStmt {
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
        new_leader_id: &'a uuid::Uuid,
        party_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (new_leader_id, postgres_types::Type::UUID),
                (party_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[new_leader_id, party_id],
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
        PromotePartyMemberIfInPartyParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for PromotePartyMemberIfInPartyStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a PromotePartyMemberIfInPartyParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.new_leader_id, &params.party_id))
    }
}
pub struct ArePlayersAcceptedFriendsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn are_players_accepted_friends() -> ArePlayersAcceptedFriendsStmt {
    ArePlayersAcceptedFriendsStmt(
        "SELECT EXISTS ( SELECT 1 FROM friendships WHERE low_player = least($1::uuid, $2::uuid) AND high_player = greatest($1::uuid, $2::uuid) AND accepted )::bool AS accepted",
        None,
    )
}
impl ArePlayersAcceptedFriendsStmt {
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
        other_id: &'a uuid::Uuid,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 2> {
        BoolQuery {
            client,
            params: [player_id, other_id],
            typed_params: Some([
                (player_id, postgres_types::Type::UUID),
                (other_id, postgres_types::Type::UUID),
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
        ArePlayersAcceptedFriendsParams,
        BoolQuery<'c, 'a, 's, C, bool, 2>,
        C,
    > for ArePlayersAcceptedFriendsStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ArePlayersAcceptedFriendsParams,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 2> {
        self.bind(client, &params.player_id, &params.other_id)
    }
}
pub struct UpsertSocialInviteStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn upsert_social_invite() -> UpsertSocialInviteStmt {
    UpsertSocialInviteStmt(
        "INSERT INTO social_invites ( party_id, player_id, inviter ) VALUES ( $1, $2, $3 ) ON CONFLICT (party_id, player_id) DO UPDATE SET inviter = excluded.inviter",
        None,
    )
}
impl UpsertSocialInviteStmt {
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
        party_id: &'a uuid::Uuid,
        player_id: &'a uuid::Uuid,
        inviter_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 3]> =
            Some([
                (party_id, postgres_types::Type::UUID),
                (player_id, postgres_types::Type::UUID),
                (inviter_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[party_id, player_id, inviter_id],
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
        UpsertSocialInviteParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for UpsertSocialInviteStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a UpsertSocialInviteParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.party_id,
            &params.player_id,
            &params.inviter_id,
        ))
    }
}
pub struct GetSocialMemberSlotStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_social_member_slot() -> GetSocialMemberSlotStmt {
    GetSocialMemberSlotStmt("SELECT slot FROM social_members WHERE player_id = $1", None)
}
impl GetSocialMemberSlotStmt {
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
    ) -> I16Query<'c, 'a, 's, C, i16, 1> {
        I16Query {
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
pub struct IsPartySlotAvailableStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn is_party_slot_available() -> IsPartySlotAvailableStmt {
    IsPartySlotAvailableStmt(
        "SELECT (NOT EXISTS ( SELECT 1 FROM social_members WHERE party_id = $1 AND slot = $2 ))::bool AS available",
        None,
    )
}
impl IsPartySlotAvailableStmt {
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
        party_id: &'a uuid::Uuid,
        slot: &'a i16,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 2> {
        BoolQuery {
            client,
            params: [party_id, slot],
            typed_params: Some([
                (party_id, postgres_types::Type::UUID),
                (slot, postgres_types::Type::INT2),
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
        IsPartySlotAvailableParams,
        BoolQuery<'c, 'a, 's, C, bool, 2>,
        C,
    > for IsPartySlotAvailableStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a IsPartySlotAvailableParams,
    ) -> BoolQuery<'c, 'a, 's, C, bool, 2> {
        self.bind(client, &params.party_id, &params.slot)
    }
}
pub struct SetSocialMemberSlotStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn set_social_member_slot() -> SetSocialMemberSlotStmt {
    SetSocialMemberSlotStmt(
        "UPDATE social_members SET slot = $1 WHERE player_id = $2",
        None,
    )
}
impl SetSocialMemberSlotStmt {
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
        slot: &'a i16,
        player_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (slot, postgres_types::Type::INT2),
                (player_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[slot, player_id],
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
        SetSocialMemberSlotParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for SetSocialMemberSlotStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a SetSocialMemberSlotParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.slot, &params.player_id))
    }
}
pub struct StartPartyReadyCheckStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn start_party_ready_check() -> StartPartyReadyCheckStmt {
    StartPartyReadyCheckStmt(
        "UPDATE social_parties SET active_check = $1, check_expires = $2, coop_check = $3 WHERE id = $4",
        None,
    )
}
impl StartPartyReadyCheckStmt {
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
        active_check: &'a Option<uuid::Uuid>,
        check_expires: &'a Option<i64>,
        coop_check: &'a bool,
        party_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 4]> =
            Some([
                (active_check, postgres_types::Type::UUID),
                (check_expires, postgres_types::Type::INT8),
                (coop_check, postgres_types::Type::BOOL),
                (party_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[active_check, check_expires, coop_check, party_id],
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
        StartPartyReadyCheckParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for StartPartyReadyCheckStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a StartPartyReadyCheckParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.active_check,
            &params.check_expires,
            &params.coop_check,
            &params.party_id,
        ))
    }
}
pub struct SetSocialMemberReadyPreferencesStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn set_social_member_ready_preferences() -> SetSocialMemberReadyPreferencesStmt {
    SetSocialMemberReadyPreferencesStmt(
        "UPDATE social_members SET preferences = $1 WHERE player_id = $2 AND slot > 0",
        None,
    )
}
impl SetSocialMemberReadyPreferencesStmt {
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
        preferences: &'a Option<T1>,
        player_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (preferences, postgres_types::Type::JSONB),
                (player_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[preferences, player_id],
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
        SetSocialMemberReadyPreferencesParams<T1>,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for SetSocialMemberReadyPreferencesStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a SetSocialMemberReadyPreferencesParams<T1>,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.preferences, &params.player_id))
    }
}
pub struct IsSocialMemberActiveSlotStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn is_social_member_active_slot() -> IsSocialMemberActiveSlotStmt {
    IsSocialMemberActiveSlotStmt(
        "SELECT (slot > 0)::bool AS active FROM social_members WHERE player_id = $1",
        None,
    )
}
impl IsSocialMemberActiveSlotStmt {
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
