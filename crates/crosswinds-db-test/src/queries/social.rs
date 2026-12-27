// This file was generated with `cornucopia`. Do not modify.

#[derive(Clone, Copy, Debug)]
pub struct SeedAcceptedFriendsParams {
    pub count: i32,
    pub player_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct SetPlayerSocialSeenAtParams {
    pub seen_at: i64,
    pub id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct CountPlayerReportsParams {
    pub player_id: uuid::Uuid,
    pub target_id: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct CountPartyOccasionsForPairParams {
    pub first_player: uuid::Uuid,
    pub second_player: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct InsertAcceptedFriendshipParams {
    pub low_player: uuid::Uuid,
    pub high_player: uuid::Uuid,
    pub requester: uuid::Uuid,
}
#[derive(Clone, Copy, Debug)]
pub struct InsertSoloTicketParams {
    pub id: uuid::Uuid,
    pub queued_at: i64,
}
#[derive(Clone, Copy, Debug)]
pub struct InsertAssignedTestReservationParams {
    pub id: uuid::Uuid,
    pub deadline: i64,
    pub expires_at: i64,
}
#[derive(Clone, Copy, Debug)]
pub struct InsertAssignedQueuePlayerParams {
    pub player_id: uuid::Uuid,
    pub ticket_id: uuid::Uuid,
    pub flushed_at: i64,
    pub reservation_id: uuid::Uuid,
}
use crate::client::async_::GenericClient;
use futures::{self, StreamExt, TryStreamExt};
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
pub struct F64Query<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(&tokio_postgres::Row) -> Result<f64, tokio_postgres::Error>,
    mapper: fn(f64) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> F64Query<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(self, mapper: fn(f64) -> R) -> F64Query<'c, 'a, 's, C, R, N> {
        F64Query {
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
pub struct SeedAcceptedFriendsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn seed_accepted_friends() -> SeedAcceptedFriendsStmt {
    SeedAcceptedFriendsStmt(
        "WITH seed AS ( INSERT INTO players ( id, playfab_id, display_name, public_tag ) SELECT gen_random_uuid(), 'seed-' || i, 'Sprite ' || i, nextval('player_public_tags') FROM generate_series(1, $1::int) AS i RETURNING id ) INSERT INTO friendships ( low_player, high_player, requester, accepted ) SELECT least($2::uuid, id), greatest($2::uuid, id), $2::uuid, true FROM seed",
        None,
    )
}
impl SeedAcceptedFriendsStmt {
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
        count: &'a i32,
        player_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (count, postgres_types::Type::INT4),
                (player_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[count, player_id],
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
        SeedAcceptedFriendsParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for SeedAcceptedFriendsStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a SeedAcceptedFriendsParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.count, &params.player_id))
    }
}
pub struct SetPlayerSocialSeenAtStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn set_player_social_seen_at() -> SetPlayerSocialSeenAtStmt {
    SetPlayerSocialSeenAtStmt("UPDATE players SET social_seen_at = $1 WHERE id = $2", None)
}
impl SetPlayerSocialSeenAtStmt {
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
        seen_at: &'a i64,
        id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (seen_at, postgres_types::Type::INT8),
                (id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[seen_at, id],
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
        SetPlayerSocialSeenAtParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for SetPlayerSocialSeenAtStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a SetPlayerSocialSeenAtParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.seen_at, &params.id))
    }
}
pub struct CountPlayerReportsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn count_player_reports() -> CountPlayerReportsStmt {
    CountPlayerReportsStmt(
        "SELECT count(*) FROM player_reports WHERE player_id = $1 AND target_id = $2",
        None,
    )
}
impl CountPlayerReportsStmt {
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
        target_id: &'a uuid::Uuid,
    ) -> I64Query<'c, 'a, 's, C, i64, 2> {
        I64Query {
            client,
            params: [player_id, target_id],
            typed_params: Some([
                (player_id, postgres_types::Type::UUID),
                (target_id, postgres_types::Type::UUID),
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
        CountPlayerReportsParams,
        I64Query<'c, 'a, 's, C, i64, 2>,
        C,
    > for CountPlayerReportsStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a CountPlayerReportsParams,
    ) -> I64Query<'c, 'a, 's, C, i64, 2> {
        self.bind(client, &params.player_id, &params.target_id)
    }
}
pub struct CountPartyOccasionsForPairStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn count_party_occasions_for_pair() -> CountPartyOccasionsForPairStmt {
    CountPartyOccasionsForPairStmt(
        "SELECT count(*) FROM party_occasions WHERE low_player = least($1::uuid, $2::uuid) AND high_player = greatest($1::uuid, $2::uuid)",
        None,
    )
}
impl CountPartyOccasionsForPairStmt {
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
        first_player: &'a uuid::Uuid,
        second_player: &'a uuid::Uuid,
    ) -> I64Query<'c, 'a, 's, C, i64, 2> {
        I64Query {
            client,
            params: [first_player, second_player],
            typed_params: Some([
                (first_player, postgres_types::Type::UUID),
                (second_player, postgres_types::Type::UUID),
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
        CountPartyOccasionsForPairParams,
        I64Query<'c, 'a, 's, C, i64, 2>,
        C,
    > for CountPartyOccasionsForPairStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a CountPartyOccasionsForPairParams,
    ) -> I64Query<'c, 'a, 's, C, i64, 2> {
        self.bind(client, &params.first_player, &params.second_player)
    }
}
pub struct ResetSocialMemberSeenAtStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn reset_social_member_seen_at() -> ResetSocialMemberSeenAtStmt {
    ResetSocialMemberSeenAtStmt(
        "UPDATE social_members SET seen_at = 0 WHERE player_id = $1",
        None,
    )
}
impl ResetSocialMemberSeenAtStmt {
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
pub struct CountMatchResultsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn count_match_results() -> CountMatchResultsStmt {
    CountMatchResultsStmt("SELECT count(*) FROM match_results", None)
}
impl CountMatchResultsStmt {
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
    ) -> I64Query<'c, 'a, 's, C, i64, 0> {
        I64Query {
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
pub struct CountCampaignStandingsStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn count_campaign_standings() -> CountCampaignStandingsStmt {
    CountCampaignStandingsStmt("SELECT count(*) FROM campaign_standings", None)
}
impl CountCampaignStandingsStmt {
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
    ) -> I64Query<'c, 'a, 's, C, i64, 0> {
        I64Query {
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
pub struct GetPlayerRatingStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn get_player_rating() -> GetPlayerRatingStmt {
    GetPlayerRatingStmt("SELECT rating FROM players WHERE id = $1", None)
}
impl GetPlayerRatingStmt {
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
    ) -> F64Query<'c, 'a, 's, C, f64, 1> {
        F64Query {
            client,
            params: [id],
            typed_params: Some([(id, postgres_types::Type::UUID)]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row| Ok(row.try_get(0)?),
            mapper: |it| it,
        }
    }
}
pub struct InsertAcceptedFriendshipStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn insert_accepted_friendship() -> InsertAcceptedFriendshipStmt {
    InsertAcceptedFriendshipStmt(
        "INSERT INTO friendships ( low_player, high_player, requester, accepted ) VALUES ( $1, $2, $3, true )",
        None,
    )
}
impl InsertAcceptedFriendshipStmt {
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
        low_player: &'a uuid::Uuid,
        high_player: &'a uuid::Uuid,
        requester: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 3]> =
            Some([
                (low_player, postgres_types::Type::UUID),
                (high_player, postgres_types::Type::UUID),
                (requester, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[low_player, high_player, requester],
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
        InsertAcceptedFriendshipParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for InsertAcceptedFriendshipStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a InsertAcceptedFriendshipParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.low_player,
            &params.high_player,
            &params.requester,
        ))
    }
}
pub struct InsertSoloTicketStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn insert_solo_ticket() -> InsertSoloTicketStmt {
    InsertSoloTicketStmt(
        "INSERT INTO tickets ( id, expected_size, queued_at ) VALUES ( $1, 1, $2 )",
        None,
    )
}
impl InsertSoloTicketStmt {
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
        queued_at: &'a i64,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 2]> =
            Some([
                (id, postgres_types::Type::UUID),
                (queued_at, postgres_types::Type::INT8),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[id, queued_at],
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
        InsertSoloTicketParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for InsertSoloTicketStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a InsertSoloTicketParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.id, &params.queued_at))
    }
}
pub struct InsertAssignedTestReservationStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn insert_assigned_test_reservation() -> InsertAssignedTestReservationStmt {
    InsertAssignedTestReservationStmt(
        "INSERT INTO reservations ( id, region, deadline, state, port, expires_at ) VALUES ( $1, 'us-east', $2, 'assigned', 7777, $3 )",
        None,
    )
}
impl InsertAssignedTestReservationStmt {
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
        deadline: &'a i64,
        expires_at: &'a i64,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 3]> =
            Some([
                (id, postgres_types::Type::UUID),
                (deadline, postgres_types::Type::INT8),
                (expires_at, postgres_types::Type::INT8),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[id, deadline, expires_at],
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
        InsertAssignedTestReservationParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for InsertAssignedTestReservationStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a InsertAssignedTestReservationParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(client, &params.id, &params.deadline, &params.expires_at))
    }
}
pub struct InsertAssignedQueuePlayerStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn insert_assigned_queue_player() -> InsertAssignedQueuePlayerStmt {
    InsertAssignedQueuePlayerStmt(
        "INSERT INTO queue_players ( player_id, ticket_id, preferences, flushed_at, reservation_id, seat, accepted ) VALUES ( $1, $2, '{}'::jsonb, $3, $4, 0, true )",
        None,
    )
}
impl InsertAssignedQueuePlayerStmt {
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
        ticket_id: &'a uuid::Uuid,
        flushed_at: &'a i64,
        reservation_id: &'a uuid::Uuid,
    ) -> Result<u64, tokio_postgres::Error> {
        let typed_params: Option<[(&(dyn postgres_types::ToSql + Sync), postgres_types::Type); 4]> =
            Some([
                (player_id, postgres_types::Type::UUID),
                (ticket_id, postgres_types::Type::UUID),
                (flushed_at, postgres_types::Type::INT8),
                (reservation_id, postgres_types::Type::UUID),
            ]);
        crate::client::async_::execute(
            client,
            self.0,
            &[player_id, ticket_id, flushed_at, reservation_id],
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
        InsertAssignedQueuePlayerParams,
        std::pin::Pin<
            Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
        >,
        C,
    > for InsertAssignedQueuePlayerStmt
{
    fn params(
        &'a self,
        client: &'a C,
        params: &'a InsertAssignedQueuePlayerParams,
    ) -> std::pin::Pin<
        Box<dyn futures::Future<Output = Result<u64, tokio_postgres::Error>> + Send + 'a>,
    > {
        Box::pin(self.bind(
            client,
            &params.player_id,
            &params.ticket_id,
            &params.flushed_at,
            &params.reservation_id,
        ))
    }
}
