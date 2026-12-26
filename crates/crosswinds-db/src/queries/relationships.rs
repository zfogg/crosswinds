// This file was generated with `cornucopia`. Do not modify.

#[derive(Clone, Copy, Debug)]
pub struct ListPlayerRelationshipEvidenceParams {
    pub player_id: uuid::Uuid,
    pub window_start: i64,
    pub arena: bool,
    pub recent_start: i64,
    pub streak_start: i64,
}
#[derive(Debug, Clone, PartialEq)]
pub struct ListPlayerRelationshipEvidence {
    pub tag: i64,
    pub name: String,
    pub day: i64,
    pub assists: i64,
    pub parties: i64,
    pub matches: i64,
    pub kills: i64,
    pub deaths: i64,
    pub recent_matches: i64,
    pub recent_besties: i64,
    pub recent_haters: i64,
    pub streak_besties: i64,
    pub streak_haters: i64,
}
pub struct ListPlayerRelationshipEvidenceBorrowed<'a> {
    pub tag: i64,
    pub name: &'a str,
    pub day: i64,
    pub assists: i64,
    pub parties: i64,
    pub matches: i64,
    pub kills: i64,
    pub deaths: i64,
    pub recent_matches: i64,
    pub recent_besties: i64,
    pub recent_haters: i64,
    pub streak_besties: i64,
    pub streak_haters: i64,
}
impl<'a> From<ListPlayerRelationshipEvidenceBorrowed<'a>> for ListPlayerRelationshipEvidence {
    fn from(
        ListPlayerRelationshipEvidenceBorrowed {
            tag,
            name,
            day,
            assists,
            parties,
            matches,
            kills,
            deaths,
            recent_matches,
            recent_besties,
            recent_haters,
            streak_besties,
            streak_haters,
        }: ListPlayerRelationshipEvidenceBorrowed<'a>,
    ) -> Self {
        Self {
            tag,
            name: name.into(),
            day,
            assists,
            parties,
            matches,
            kills,
            deaths,
            recent_matches,
            recent_besties,
            recent_haters,
            streak_besties,
            streak_haters,
        }
    }
}
use crate::client::async_::GenericClient;
use futures::{self, StreamExt, TryStreamExt};
pub struct ListPlayerRelationshipEvidenceQuery<'c, 'a, 's, C: GenericClient, T, const N: usize> {
    client: &'c C,
    params: [&'a (dyn postgres_types::ToSql + Sync); N],
    typed_params: Option<[(&'a (dyn postgres_types::ToSql + Sync), postgres_types::Type); N]>,
    query: &'static str,
    cached: Option<&'s tokio_postgres::Statement>,
    extractor: fn(
        &tokio_postgres::Row,
    ) -> Result<ListPlayerRelationshipEvidenceBorrowed, tokio_postgres::Error>,
    mapper: fn(ListPlayerRelationshipEvidenceBorrowed) -> T,
}
impl<'c, 'a, 's, C, T: 'c, const N: usize> ListPlayerRelationshipEvidenceQuery<'c, 'a, 's, C, T, N>
where
    C: GenericClient,
{
    pub fn map<R>(
        self,
        mapper: fn(ListPlayerRelationshipEvidenceBorrowed) -> R,
    ) -> ListPlayerRelationshipEvidenceQuery<'c, 'a, 's, C, R, N> {
        ListPlayerRelationshipEvidenceQuery {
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
pub struct ListPlayerRelationshipEvidenceStmt(&'static str, Option<tokio_postgres::Statement>);
pub fn list_player_relationship_evidence() -> ListPlayerRelationshipEvidenceStmt {
    ListPlayerRelationshipEvidenceStmt(
        "WITH played AS ( SELECT match_id, seats, array_position(seats, $1::uuid) AS own_position, extract(epoch FROM recorded_at)::bigint AS observed, row_number() OVER (ORDER BY recorded_at DESC, match_id DESC) AS ordinal FROM match_results JOIN reservations ON reservations.id = match_results.match_id WHERE seats @> ARRAY[$1::uuid]::uuid[] AND recorded_at >= to_timestamp($2::bigint) AND reservations.arena = $3 ), activity AS ( SELECT count(*) FILTER (WHERE observed >= $4::bigint) AS recent_matches FROM played ), evidence AS ( SELECT seat.player AS other, m.observed AS observed, m.ordinal AS ordinal, coalesce(pair.shared_assists, 0) AS shared_assists, 0 AS parties, (((m.own_position - 1) / 5) <> ((seat.position - 1) / 5))::int AS oppositions, CASE WHEN m.own_position < seat.position THEN coalesce(pair.first_kills, 0) ELSE coalesce(pair.second_kills, 0) END AS kills, CASE WHEN m.own_position < seat.position THEN coalesce(pair.second_kills, 0) ELSE coalesce(pair.first_kills, 0) END AS deaths FROM played m CROSS JOIN LATERAL unnest(m.seats) WITH ORDINALITY AS seat(player, position) LEFT JOIN campaign_relationships pair ON pair.match_id = m.match_id AND pair.first_player = CASE WHEN m.own_position < seat.position THEN $1::uuid ELSE seat.player END AND pair.second_player = CASE WHEN m.own_position < seat.position THEN seat.player ELSE $1::uuid END WHERE seat.position <> m.own_position AND (pair.shared_assists > 0 OR ((m.own_position - 1) / 5) <> ((seat.position - 1) / 5)) UNION ALL SELECT high_player, joined_at, NULL, 0, 1, 0, 0, 0 FROM party_occasions WHERE low_player = $1::uuid AND joined_at >= $2::bigint AND (shared OR arena = $3) UNION ALL SELECT low_player, joined_at, NULL, 0, 1, 0, 0, 0 FROM party_occasions WHERE high_player = $1::uuid AND joined_at >= $2::bigint AND (shared OR arena = $3) ), runs AS ( SELECT other, shared_assists > 0 AS allies, ordinal - row_number() OVER (PARTITION BY other, (shared_assists > 0) ORDER BY ordinal) AS run FROM evidence WHERE observed >= $5::bigint AND ordinal IS NOT NULL AND (shared_assists > 0 OR kills > 0 OR deaths > 0) ), streaks AS ( SELECT other, coalesce(max(length) FILTER (WHERE allies), 0) AS besties, coalesce(max(length) FILTER (WHERE NOT allies), 0) AS haters FROM ( SELECT other, allies, count(*) AS length FROM runs GROUP BY other, allies, run ) runs_by_pair GROUP BY other ) SELECT p.public_tag AS tag, p.display_name AS name, (e.observed / 86400)::bigint AS day, sum(e.shared_assists)::bigint AS assists, sum(e.parties)::bigint AS parties, sum(e.oppositions)::bigint AS matches, sum(e.kills)::bigint AS kills, sum(e.deaths)::bigint AS deaths, a.recent_matches, coalesce(sum(CASE WHEN e.observed >= $4::bigint AND (e.shared_assists > 0 OR e.parties > 0) THEN 1 ELSE 0 END), 0)::bigint AS recent_besties, coalesce(sum(CASE WHEN e.observed >= $4::bigint AND (e.kills > 0 OR e.deaths > 0) THEN 1 ELSE 0 END), 0)::bigint AS recent_haters, coalesce(s.besties, 0)::bigint AS streak_besties, coalesce(s.haters, 0)::bigint AS streak_haters FROM evidence e JOIN players p ON p.id = e.other CROSS JOIN activity a LEFT JOIN streaks s ON s.other = e.other WHERE p.public_tag IS NOT NULL GROUP BY p.public_tag, p.display_name, day, a.recent_matches, s.besties, s.haters ORDER BY p.public_tag, day",
        None,
    )
}
impl ListPlayerRelationshipEvidenceStmt {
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
        window_start: &'a i64,
        arena: &'a bool,
        recent_start: &'a i64,
        streak_start: &'a i64,
    ) -> ListPlayerRelationshipEvidenceQuery<'c, 'a, 's, C, ListPlayerRelationshipEvidence, 5> {
        ListPlayerRelationshipEvidenceQuery {
            client,
            params: [player_id, window_start, arena, recent_start, streak_start],
            typed_params: Some([
                (player_id, postgres_types::Type::UUID),
                (window_start, postgres_types::Type::INT8),
                (arena, postgres_types::Type::BOOL),
                (recent_start, postgres_types::Type::INT8),
                (streak_start, postgres_types::Type::INT8),
            ]),
            query: self.0,
            cached: self.1.as_ref(),
            extractor: |row: &tokio_postgres::Row| -> Result<
                ListPlayerRelationshipEvidenceBorrowed,
                tokio_postgres::Error,
            > {
                Ok(ListPlayerRelationshipEvidenceBorrowed {
                    tag: row.try_get(0)?,
                    name: row.try_get(1)?,
                    day: row.try_get(2)?,
                    assists: row.try_get(3)?,
                    parties: row.try_get(4)?,
                    matches: row.try_get(5)?,
                    kills: row.try_get(6)?,
                    deaths: row.try_get(7)?,
                    recent_matches: row.try_get(8)?,
                    recent_besties: row.try_get(9)?,
                    recent_haters: row.try_get(10)?,
                    streak_besties: row.try_get(11)?,
                    streak_haters: row.try_get(12)?,
                })
            },
            mapper: |it| ListPlayerRelationshipEvidence::from(it),
        }
    }
}
impl<'c, 'a, 's, C: GenericClient>
    crate::client::async_::Params<
        'c,
        'a,
        's,
        ListPlayerRelationshipEvidenceParams,
        ListPlayerRelationshipEvidenceQuery<'c, 'a, 's, C, ListPlayerRelationshipEvidence, 5>,
        C,
    > for ListPlayerRelationshipEvidenceStmt
{
    fn params(
        &'s self,
        client: &'c C,
        params: &'a ListPlayerRelationshipEvidenceParams,
    ) -> ListPlayerRelationshipEvidenceQuery<'c, 'a, 's, C, ListPlayerRelationshipEvidence, 5> {
        self.bind(
            client,
            &params.player_id,
            &params.window_start,
            &params.arena,
            &params.recent_start,
            &params.streak_start,
        )
    }
}
