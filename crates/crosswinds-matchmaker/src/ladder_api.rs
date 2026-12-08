use axum::{
    Json, Router,
    extract::{MatchedPath, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
};
use crosswinds_protocol::{
    RoomMode, Team,
    campaign_result::{
        BridgeOpening, MatchKda, MatchSeat, MatchSummary, PublicMatch, PublicPlayer,
        RecentCampaign, Season, Standing, StandingsPage,
    },
};
use gotel::{
    opentelemetry::{KeyValue, metrics::Counter, trace::FutureExt},
    process::Span as Operation,
};
use serde::Deserialize;
use sqlx::{AssertSqlSafe, PgPool, types::Json as PgJson};
use uuid::Uuid;

use crate::{accounts, auth_api, ladder, storage};

mod relationships;

const PAGE_SIZE: i64 = 25;

const RANKED: &str = "WITH ranked AS (
    SELECT p.id, p.public_tag, p.display_name,
        coalesce(s.score,0) AS score, coalesce(s.wins,0) AS wins, coalesce(s.losses,0) AS losses,
        CASE WHEN s.wins + s.losses >= $2 THEN
            row_number() OVER (
                ORDER BY coalesce(s.wins + s.losses >= $2, false) DESC, s.score DESC NULLS LAST, p.id
            )
        END AS rank
    FROM players p LEFT JOIN campaign_standings s ON s.player_id=p.id AND s.season_id=$1
    WHERE p.public_tag IS NOT NULL
) ";

pub fn router(pool: PgPool) -> Router {
    let requests = gotel::process::meter("crosswinds")
        .map(|meter| meter.u64_counter("ladder.requests").build());
    let api = Router::new()
        .route("/v1/seasons", get(seasons))
        .route("/v1/standings", get(standings))
        .route("/v1/players/{tag}", get(player))
        .route("/v1/matches/{match_id}", get(match_result))
        .route_layer(middleware::from_fn_with_state(requests, observe_request));
    Router::new()
        .route("/standings", get(web_page))
        .route("/players/{tag}", get(web_page))
        .route("/matches/{match_id}", get(web_match))
        .route(
            "/standings/assets/ladder.css",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
                    include_str!("../web/ladder.css"),
                )
            }),
        )
        .route(
            "/standings/assets/ladder.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
                    include_str!("../web/ladder.js"),
                )
            }),
        )
        .route(
            "/standings/assets/bricolage.ttf",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "font/ttf")],
                    include_bytes!("../../../assets/fonts/bricolage-grotesque.ttf").as_slice(),
                )
            }),
        )
        .route(
            "/standings/assets/icon/v1/{tag}/{size}",
            get(|Path((tag, size)): Path<(i64, u32)>| async move {
                Redirect::temporary(&format!("/standings/assets/icon/v2/{tag}/{size}"))
            }),
        )
        .route(
            "/standings/assets/icon/v2/{tag}/{size}",
            get(legacy_player_icon),
        )
        .route(
            "/standings/assets/icon/v3/{handle}/{size}",
            get(player_icon),
        )
        .merge(api)
        .with_state(pool)
}

async fn legacy_player_icon(Path((tag, size)): Path<(i64, u32)>) -> Result<Response, StatusCode> {
    if tag <= 0 {
        return Err(StatusCode::NOT_FOUND);
    }
    render_player_icon(&format!("{tag:06}"), size)
}

async fn player_icon(Path((handle, size)): Path<(String, u32)>) -> Result<Response, StatusCode> {
    let valid_handle = handle.rsplit_once('#').is_some_and(|(name, tag)| {
        accounts::valid_display_name(name) == Some(name)
            && tag
                .parse::<i64>()
                .is_ok_and(|number| number > 0 && format!("{number:06}") == tag)
    });
    if !valid_handle {
        return Err(StatusCode::NOT_FOUND);
    }
    render_player_icon(&handle, size)
}

fn render_player_icon(seed: &str, size: u32) -> Result<Response, StatusCode> {
    if !matches!(size, 128 | 256) {
        return Err(StatusCode::NOT_FOUND);
    }
    let pixels = crosswinds_protocol::player_icon::generated_rgba(seed, size, size)
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, size, size);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&pixels))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
        ],
        bytes,
    )
        .into_response())
}

async fn observe_request(
    State(requests): State<Option<Counter<u64>>>,
    request: Request,
    next: Next,
) -> Response {
    let view = match request
        .extensions()
        .get::<MatchedPath>()
        .map(MatchedPath::as_str)
    {
        Some("/v1/seasons") => "seasons",
        Some("/v1/standings") => "standings",
        Some("/v1/players/{tag}") => "player",
        Some("/v1/matches/{match_id}") => "match",
        _ => "other",
    };
    let span = Operation::start("ladder.read");
    span.attribute("ladder.view", view);
    let response = next.run(request).with_context(span.context()).await;
    let status = response.status();
    let (outcome, error) = match status {
        StatusCode::OK if view == "match" => ("published", None),
        StatusCode::OK => ("loaded", None),
        StatusCode::ACCEPTED => ("pending", None),
        StatusCode::NOT_FOUND => ("unavailable", None),
        status if status.is_client_error() => ("rejected", None),
        status if status.is_server_error() => ("failed", Some("ladder.read_failed")),
        _ => ("other", None),
    };
    if let Some(requests) = requests {
        requests.add(
            1,
            &[
                KeyValue::new("ladder.view", view),
                KeyValue::new("outcome", outcome),
            ],
        );
    }
    span.attribute("http.response.status_code", i64::from(status.as_u16()));
    span.finish(outcome, error);
    response
}

async fn web_page() -> Html<&'static str> {
    Html(include_str!("../web/ladder.html"))
}

async fn web_match(State(pool): State<PgPool>, Path(id): Path<Uuid>) -> Result<Response, ApiError> {
    let published: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM match_results WHERE match_id=$1)")
            .bind(id)
            .fetch_one(&pool)
            .await?;
    let status = if published {
        StatusCode::OK
    } else {
        StatusCode::NOT_FOUND
    };
    Ok((
        status,
        [(header::CACHE_CONTROL, "no-store")],
        web_page().await,
    )
        .into_response())
}

#[derive(Deserialize)]
struct StandingQuery {
    season: Option<i32>,
    offset: Option<i64>,
    search: Option<String>,
    around_me: Option<bool>,
}

#[derive(Deserialize)]
struct SeasonQuery {
    season: Option<i32>,
}

#[derive(sqlx::FromRow)]
struct Ranked {
    public_tag: i64,
    display_name: String,
    rank: Option<i64>,
    score: i32,
    wins: i32,
    losses: i32,
}

impl From<Ranked> for Standing {
    fn from(row: Ranked) -> Self {
        let public_tag = format!("{:06}", row.public_tag);
        Self {
            handle: format!("{}#{public_tag}", row.display_name),
            public_tag,
            rank: row.rank,
            score: row.score,
            wins: row.wins,
            losses: row.losses,
        }
    }
}

async fn current_season(pool: &PgPool, season: Option<i32>) -> sqlx::Result<i32> {
    match season {
        Some(season) => Ok(season),
        None => ladder::current_season(&mut *pool.acquire().await?).await,
    }
}

async fn viewer(pool: &PgPool, headers: &HeaderMap) -> sqlx::Result<Option<Uuid>> {
    match auth_api::bearer(headers) {
        Some(token) => Ok(accounts::authenticate(pool, token, storage::now())
            .await?
            .map(|account| account.id)),
        None => Ok(None),
    }
}

async fn seasons(State(pool): State<PgPool>) -> Result<Json<Vec<Season>>, ApiError> {
    current_season(&pool, None).await?;
    let seasons: Vec<(i32, bool)> = sqlx::query_as(
        "SELECT id, finalized_at IS NOT NULL FROM campaign_seasons ORDER BY starts_at DESC",
    )
    .fetch_all(&pool)
    .await?;
    Ok(Json(
        seasons
            .into_iter()
            .map(|(id, finalized)| Season { id, finalized })
            .collect(),
    ))
}

async fn standings(
    State(pool): State<PgPool>,
    Query(query): Query<StandingQuery>,
    headers: HeaderMap,
) -> Result<Json<StandingsPage>, ApiError> {
    let season = current_season(&pool, query.season).await?;
    let mut offset = query.offset.unwrap_or(0).clamp(0, 1_000_000);
    let search = query.search.as_deref().unwrap_or("").trim();
    if search.chars().count() > 64 {
        return Err(ApiError(StatusCode::BAD_REQUEST));
    }
    let placement = ladder::PLACEMENT_MATCHES;
    let mut me = None;
    if query.around_me == Some(true) {
        let id = viewer(&pool, &headers)
            .await?
            .ok_or(ApiError(StatusCode::UNAUTHORIZED))?;
        me = sqlx::query_as::<_, Ranked>(AssertSqlSafe(format!(
            "{RANKED}
            SELECT public_tag,display_name,rank,score,wins,losses FROM ranked WHERE id=$3"
        )))
        .bind(season)
        .bind(placement)
        .bind(id)
        .fetch_optional(&pool)
        .await?;
        offset = me
            .as_ref()
            .and_then(|row| row.rank)
            .map_or(0, |rank| (rank - 1 - PAGE_SIZE / 2).max(0));
    }
    let query = format!("{RANKED}
        SELECT public_tag,display_name,rank,score,wins,losses FROM ranked
        WHERE ($3 = '' AND rank IS NOT NULL)
            OR ($3 <> '' AND (
                (position('#' IN $3) = 0 AND strpos(lower(display_name), lower($3)) > 0)
                OR lower(display_name || '#' || lpad(public_tag::text, greatest(6, length(public_tag::text)), '0')) = lower($3)
            ))
        ORDER BY rank NULLS LAST, public_tag
        LIMIT $4 OFFSET $5");
    let mut rows = sqlx::query_as::<_, Ranked>(AssertSqlSafe(query))
        .bind(season)
        .bind(placement)
        .bind(search)
        .bind(PAGE_SIZE + 1)
        .bind(offset)
        .fetch_all(&pool)
        .await?;
    let has_more = rows.len() as i64 > PAGE_SIZE;
    rows.truncate(PAGE_SIZE as usize);
    if let Some(row) = me.filter(|row| row.rank.is_none()) {
        rows.insert(0, row);
    }
    Ok(Json(StandingsPage {
        season,
        offset,
        placement_matches: placement,
        has_more,
        rows: rows.into_iter().map(Standing::from).collect(),
    }))
}

async fn player(
    State(pool): State<PgPool>,
    Path(tag): Path<i64>,
    Query(query): Query<SeasonQuery>,
) -> Result<Json<PublicPlayer>, ApiError> {
    let (id, name): (Uuid, String) =
        sqlx::query_as("SELECT id,display_name FROM players WHERE public_tag=$1")
            .bind(tag)
            .fetch_optional(&pool)
            .await?
            .ok_or(ApiError(StatusCode::NOT_FOUND))?;
    let season = current_season(&pool, query.season).await?;
    let standing = sqlx::query_as::<_, Ranked>(AssertSqlSafe(format!(
        "{RANKED}
            SELECT public_tag,display_name,rank,score,wins,losses FROM ranked WHERE id=$3"
    )))
    .bind(season)
    .bind(ladder::PLACEMENT_MATCHES)
    .bind(id)
    .fetch_optional(&pool)
    .await?;
    let (wins, losses): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE (array_position(seats,$1) <= 5) = (winning_team=0)),
                count(*) FILTER (WHERE (array_position(seats,$1) <= 5) <> (winning_team=0))
         FROM match_results m JOIN reservations r ON r.id=m.match_id
         WHERE seats @> ARRAY[$1]::uuid[] AND NOT r.arena",
    )
    .bind(id)
    .fetch_one(&pool)
    .await?;
    let (recent_wins, recent_losses, tracked_matches, kills, deaths, assists, playtime_seconds) =
        sqlx::query_as(
            "SELECT count(*) FILTER (WHERE (array_position(m.seats,$1) <= 5) = (m.winning_team=0)),
                    count(*) FILTER (WHERE (array_position(m.seats,$1) <= 5) <> (m.winning_team=0)),
                    count(c.match_id), coalesce(sum(c.kills),0)::bigint,
                    coalesce(sum(c.deaths),0)::bigint, coalesce(sum(c.assists),0)::bigint,
                    coalesce(sum(c.playtime_seconds),0)::bigint
             FROM match_results m JOIN reservations r ON r.id=m.match_id LEFT JOIN campaign_combat c
               ON c.player_id=$1 AND c.match_id=m.match_id
             WHERE m.seats @> ARRAY[$1]::uuid[] AND NOT r.arena
               AND m.recorded_at >= now() - interval '720 hours'",
        )
        .bind(id)
        .fetch_one(&pool)
        .await?;
    type HistoryRow = (
        Uuid,
        i16,
        Option<i32>,
        String,
        bool,
        Option<String>,
        Option<String>,
        bool,
    );
    let matches: Vec<HistoryRow> = sqlx::query_as(
        "SELECT m.match_id,m.winning_team,r.season_id,
                to_char(m.recorded_at AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'),
                (array_position(m.seats,$1) <= 5) = (m.winning_team=0), m.map_name, c.hero_name, r.arena
         FROM match_results m JOIN reservations r ON r.id=m.match_id
         LEFT JOIN campaign_combat c ON c.match_id=m.match_id AND c.player_id=$1
         WHERE m.seats @> ARRAY[$1]::uuid[]
         ORDER BY m.recorded_at DESC,m.match_id DESC LIMIT 20",
    )
    .bind(id)
    .fetch_all(&pool)
    .await?;
    let public_tag = format!("{tag:06}");
    let relationships = relationships::for_player(&pool, id, RoomMode::Campaign).await?;
    let arena_relationships = relationships::for_player(&pool, id, RoomMode::Arena).await?;
    Ok(Json(PublicPlayer {
        handle: format!("{name}#{public_tag}"),
        public_tag,
        standing: standing.map(Standing::from),
        wins,
        losses,
        relationships,
        arena_relationships: Some(arena_relationships),
        recent: RecentCampaign {
            wins: recent_wins,
            losses: recent_losses,
            tracked_matches,
            kills,
            deaths,
            assists,
            playtime_seconds,
        },
        matches: matches
            .into_iter()
            .map(
                |(id, winner, season, recorded, won, map, hero_name, arena)| {
                    let mode = if arena {
                        RoomMode::Arena
                    } else {
                        RoomMode::Campaign
                    };
                    MatchSummary {
                        player_won: Some(won),
                        hero_name,
                        ..summary(id, winner, season, recorded, map, mode)
                    }
                },
            )
            .collect(),
    }))
}

type ResultRow = (
    i16,
    Option<i32>,
    String,
    Option<PgJson<Vec<BridgeOpening>>>,
    Option<String>,
    bool,
);
type SeatRow = (
    i64,
    Option<i64>,
    Option<String>,
    Option<i32>,
    Option<i32>,
    Option<String>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
);

async fn match_result(
    State(pool): State<PgPool>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let participant = viewer(&pool, &headers).await?;
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    let row: Option<ResultRow> = sqlx::query_as(
        "SELECT m.winning_team,r.season_id,
                to_char(m.recorded_at AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'),
                m.bridge_story,m.map_name,r.arena
         FROM match_results m JOIN reservations r ON r.id=m.match_id WHERE m.match_id=$1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((winner, season, recorded, story, map, arena)) = row {
        let mode = if arena {
            RoomMode::Arena
        } else {
            RoomMode::Campaign
        };
        let seats: Vec<SeatRow> =
            sqlx::query_as(
                "SELECT seat.position, p.public_tag,p.display_name,s.score_before,s.score_after,c.hero_name,
                        c.kills,c.deaths,c.assists
             FROM match_results m
             CROSS JOIN LATERAL unnest(m.seats) WITH ORDINALITY AS seat(player_id, position)
             JOIN players p ON p.id=seat.player_id
             LEFT JOIN campaign_score_changes s ON s.match_id=m.match_id AND s.player_id=p.id
             LEFT JOIN campaign_combat c ON c.match_id=m.match_id AND c.player_id=p.id
             WHERE m.match_id=$1 ORDER BY seat.position",
            )
            .bind(id)
            .fetch_all(&mut *tx)
            .await?;
        return Ok(Json(PublicMatch {
            summary: summary(id, winner, season, recorded, map, mode),
            seats: seats
                .into_iter()
                .map(
                    |(position, tag, name, before, after, hero_name, kills, deaths, assists)| {
                        let player = tag.map(|tag| format!("{tag:06}"));
                        let handle = name
                            .zip(player.as_ref())
                            .map(|(name, tag)| format!("{name}#{tag}"));
                        MatchSeat {
                            player,
                            handle,
                            team: team(i16::from(position > 5)),
                            score_before: before,
                            score_after: after,
                            hero_name,
                            role: crosswinds_sim::TeamRole::from_number(
                                ((position - 1) % 5 + 1) as u8,
                            )
                            .map(|role| role.label().to_owned()),
                            kda: kills.zip(deaths).zip(assists).map(
                                |((kills, deaths), assists)| MatchKda {
                                    kills,
                                    deaths,
                                    assists,
                                },
                            ),
                        }
                    },
                )
                .collect(),
            bridge_story: story.map(|story| story.0),
        })
        .into_response());
    }
    if let Some(player) = participant {
        let pending: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM queue_players q JOIN reservations r ON r.id=q.reservation_id
             WHERE r.id=$1 AND q.player_id=$2 AND r.state='assigned' AND NOT r.coop)",
        ).bind(id).bind(player).fetch_one(&mut *tx).await?;
        if pending {
            return Ok((
                StatusCode::ACCEPTED,
                [
                    (header::CACHE_CONTROL, "private, no-store"),
                    (header::RETRY_AFTER, "2"),
                ],
            )
                .into_response());
        }
    }
    Err(ApiError(StatusCode::NOT_FOUND))
}

fn team(winner: i16) -> Team {
    if winner == 0 { Team::Tide } else { Team::Gale }
}

fn summary(
    id: Uuid,
    winner: i16,
    season: Option<i32>,
    recorded_at: String,
    map_name: Option<String>,
    mode: RoomMode,
) -> MatchSummary {
    MatchSummary {
        match_id: id.to_string(),
        mode,
        winner: team(winner),
        season,
        recorded_at,
        player_won: None,
        map_name: map_name.or_else(|| {
            Some(
                crosswinds_protocol::RoomRules::for_mode(mode)
                    .map
                    .name()
                    .to_owned(),
            )
        }),
        hero_name: None,
    }
}

struct ApiError(StatusCode);

impl From<sqlx::Error> for ApiError {
    fn from(_: sqlx::Error) -> Self {
        Self(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, [(header::CACHE_CONTROL, "no-store")]).into_response()
    }
}
