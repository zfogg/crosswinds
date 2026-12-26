use axum::{
    Json, Router,
    extract::{MatchedPath, Path, Query, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
};
use crosswinds_db::queries::ladder as q;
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
use uuid::Uuid;

use crate::{
    accounts, auth_api,
    db_exec::{DbPool, DbResult, get_client, traced, traced_opt},
    ladder, storage,
};

mod relationships;

const PAGE_SIZE: i64 = 25;

pub fn router(pool: DbPool) -> Router {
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

async fn web_match(State(pool): State<DbPool>, Path(id): Path<Uuid>) -> Result<Response, ApiError> {
    let client = get_client(&pool).await?;
    let published = traced(
        "match_result_exists",
        "SELECT EXISTS (SELECT 1 FROM match_results WHERE match_id = $1)::bool AS exists",
        1,
        || async {
            let stmt = q::match_result_exists();
            stmt.bind(&client, &id).one().await
        },
    )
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

struct Ranked {
    public_tag: i64,
    display_name: String,
    rank: Option<i64>,
    score: i32,
    wins: i32,
    losses: i32,
}

impl Ranked {
    fn from_parts(
        public_tag: i64,
        display_name: String,
        rank: Option<i64>,
        score: i32,
        wins: i32,
        losses: i32,
    ) -> Self {
        Self {
            public_tag,
            display_name,
            rank,
            score,
            wins,
            losses,
        }
    }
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

async fn current_season(pool: &DbPool, season: Option<i32>) -> DbResult<i32> {
    match season {
        Some(season) => Ok(season),
        None => {
            let mut client = get_client(pool).await?;
            let mut tx = client.transaction().await?;
            let season = ladder::current_season(&mut tx).await?;
            tx.commit().await?;
            Ok(season)
        }
    }
}

async fn viewer(pool: &DbPool, headers: &HeaderMap) -> DbResult<Option<Uuid>> {
    match auth_api::bearer(headers) {
        Some(token) => Ok(accounts::authenticate(pool, token, storage::now())
            .await?
            .map(|account| account.id)),
        None => Ok(None),
    }
}

async fn seasons(State(pool): State<DbPool>) -> Result<Json<Vec<Season>>, ApiError> {
    current_season(&pool, None).await?;
    let client = get_client(&pool).await?;
    let seasons = traced(
        "list_campaign_seasons",
        "SELECT id, (finalized_at IS NOT NULL)::bool AS finalized FROM campaign_seasons ORDER BY starts_at DESC",
        0,
        || async {
            let stmt = q::list_campaign_seasons();
            stmt.bind(&client).all().await
        },
    )
    .await?;
    Ok(Json(
        seasons
            .into_iter()
            .map(|row| Season {
                id: row.id,
                finalized: row.finalized,
            })
            .collect(),
    ))
}

async fn standings(
    State(pool): State<DbPool>,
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
    let client = get_client(&pool).await?;
    let mut me = None;
    if query.around_me == Some(true) {
        let id = viewer(&pool, &headers)
            .await?
            .ok_or(ApiError(StatusCode::UNAUTHORIZED))?;
        me = traced_opt(
            "get_player_standing_in_season",
            "WITH ranked AS (...) SELECT public_tag, display_name, rank, score, wins, losses FROM ranked WHERE id = $3",
            3,
            || async {
                let stmt = q::get_player_standing_in_season();
                stmt.bind(&client, &placement, &season, &id).opt().await
            },
        )
        .await?
        .map(|row| {
            Ranked::from_parts(
                row.public_tag,
                row.display_name,
                row.rank,
                row.score,
                row.wins,
                row.losses,
            )
        });
        offset = me
            .as_ref()
            .and_then(|row| row.rank)
            .map_or(0, |rank| (rank - 1 - PAGE_SIZE / 2).max(0));
    }
    let limit = PAGE_SIZE + 1;
    let mut rows = traced(
        "list_season_standings",
        "WITH ranked AS (...) SELECT public_tag, display_name, rank, score, wins, losses FROM ranked WHERE ... ORDER BY rank NULLS LAST, public_tag LIMIT $4 OFFSET $5",
        5,
        || async {
            let stmt = q::list_season_standings();
            stmt.bind(&client, &placement, &season, &search, &limit, &offset)
                .all()
                .await
        },
    )
    .await?
    .into_iter()
    .map(|row| {
        Ranked::from_parts(
            row.public_tag,
            row.display_name,
            row.rank,
            row.score,
            row.wins,
            row.losses,
        )
    })
    .collect::<Vec<_>>();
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
    State(pool): State<DbPool>,
    Path(tag): Path<i64>,
    Query(query): Query<SeasonQuery>,
) -> Result<Json<PublicPlayer>, ApiError> {
    let client = get_client(&pool).await?;
    let player_row = traced_opt(
        "get_player_by_public_tag",
        "SELECT id, display_name FROM players WHERE public_tag = $1",
        1,
        || async {
            let stmt = q::get_player_by_public_tag();
            stmt.bind(&client, &Some(tag)).opt().await
        },
    )
    .await?
    .ok_or(ApiError(StatusCode::NOT_FOUND))?;
    let id = player_row.id;
    let name = player_row.display_name;
    let season = current_season(&pool, query.season).await?;
    let placement = ladder::PLACEMENT_MATCHES;
    let standing = traced_opt(
        "get_player_standing_in_season",
        "WITH ranked AS (...) SELECT public_tag, display_name, rank, score, wins, losses FROM ranked WHERE id = $3",
        3,
        || async {
            let stmt = q::get_player_standing_in_season();
            stmt.bind(&client, &placement, &season, &id).opt().await
        },
    )
    .await?
    .map(|row| {
        Ranked::from_parts(
            row.public_tag,
            row.display_name,
            row.rank,
            row.score,
            row.wins,
            row.losses,
        )
    });
    let record = traced(
        "get_player_campaign_record",
        "SELECT count(*) FILTER (...) AS wins, count(*) FILTER (...) AS losses FROM match_results m JOIN reservations r ON r.id = m.match_id WHERE seats @> ARRAY[$1::uuid]::uuid[] AND NOT r.arena",
        1,
        || async {
            let stmt = q::get_player_campaign_record();
            stmt.bind(&client, &id).one().await
        },
    )
    .await?;
    let (wins, losses) = (record.wins, record.losses);
    let recent = traced(
        "get_player_recent_campaign_stats",
        "SELECT ... FROM match_results m JOIN reservations r ON r.id = m.match_id LEFT JOIN campaign_combat c ON c.player_id = $1::uuid AND c.match_id = m.match_id WHERE ...",
        1,
        || async {
            let stmt = q::get_player_recent_campaign_stats();
            stmt.bind(&client, &id).one().await
        },
    )
    .await?;
    let matches = traced(
        "list_player_match_history",
        "SELECT m.match_id, m.winning_team, r.season_id, ..., m.map_name, c.hero_name, r.arena FROM match_results m JOIN reservations r ON r.id = m.match_id LEFT JOIN campaign_combat c ... ORDER BY m.recorded_at DESC, m.match_id DESC LIMIT 20",
        1,
        || async {
            let stmt = q::list_player_match_history();
            stmt.bind(&client, &id).all().await
        },
    )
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
            wins: recent.recent_wins,
            losses: recent.recent_losses,
            tracked_matches: recent.tracked_matches,
            kills: recent.kills,
            deaths: recent.deaths,
            assists: recent.assists,
            playtime_seconds: recent.playtime_seconds,
        },
        matches: matches
            .into_iter()
            .map(|row| {
                let mode = if row.arena {
                    RoomMode::Arena
                } else {
                    RoomMode::Campaign
                };
                MatchSummary {
                    player_won: Some(row.player_won),
                    hero_name: row.hero_name,
                    ..summary(
                        row.match_id,
                        row.winning_team,
                        row.season_id,
                        row.recorded_at,
                        row.map_name,
                        mode,
                    )
                }
            })
            .collect(),
    }))
}

async fn match_result(
    State(pool): State<DbPool>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let participant = viewer(&pool, &headers).await?;
    let mut client = get_client(&pool).await?;
    let tx = client.transaction().await?;
    traced(
        "begin_repeatable_read_only_transaction",
        "SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY",
        0,
        || async {
            let stmt = q::begin_repeatable_read_only_transaction();
            stmt.bind(&tx).await
        },
    )
    .await?;
    let row = traced_opt(
        "get_public_match_result",
        "SELECT m.winning_team, r.season_id, ..., m.bridge_story, m.map_name, r.arena FROM match_results m JOIN reservations r ON r.id = m.match_id WHERE m.match_id = $1",
        1,
        || async {
            let stmt = q::get_public_match_result();
            stmt.bind(&tx, &id).opt().await
        },
    )
    .await?;
    if let Some(row) = row {
        let mode = if row.arena {
            RoomMode::Arena
        } else {
            RoomMode::Campaign
        };
        let seats = traced(
            "list_public_match_seats",
            "SELECT seat.position, p.public_tag, p.display_name, s.score_before, s.score_after, c.hero_name, c.kills, c.deaths, c.assists FROM match_results m ... ORDER BY seat.position",
            1,
            || async {
                let stmt = q::list_public_match_seats();
                stmt.bind(&tx, &id).all().await
            },
        )
        .await?;
        let bridge_story = row
            .bridge_story
            .and_then(|value| serde_json::from_value::<Vec<BridgeOpening>>(value).ok());
        return Ok(Json(PublicMatch {
            summary: summary(
                id,
                row.winning_team,
                row.season_id,
                row.recorded_at,
                row.map_name,
                mode,
            ),
            seats: seats
                .into_iter()
                .map(|seat| {
                    let player = seat.public_tag.map(|tag| format!("{tag:06}"));
                    let handle = seat
                        .display_name
                        .zip(player.as_ref())
                        .map(|(name, tag)| format!("{name}#{tag}"));
                    MatchSeat {
                        player,
                        handle,
                        team: team(i16::from(seat.position > 5)),
                        score_before: seat.score_before,
                        score_after: seat.score_after,
                        hero_name: seat.hero_name,
                        role: crosswinds_sim::TeamRole::from_number(
                            ((seat.position - 1) % 5 + 1) as u8,
                        )
                        .map(|role| role.label().to_owned()),
                        kda: seat.kills.zip(seat.deaths).zip(seat.assists).map(
                            |((kills, deaths), assists)| MatchKda {
                                kills,
                                deaths,
                                assists,
                            },
                        ),
                    }
                })
                .collect(),
            bridge_story,
        })
        .into_response());
    }
    if let Some(player) = participant {
        let pending = traced(
            "is_match_pending_for_player",
            "SELECT EXISTS (SELECT 1 FROM queue_players q JOIN reservations r ON r.id = q.reservation_id WHERE r.id = $1 AND q.player_id = $2 AND r.state = 'assigned' AND NOT r.coop)::bool AS pending",
            2,
            || async {
                let stmt = q::is_match_pending_for_player();
                stmt.bind(&tx, &id, &player).one().await
            },
        )
        .await?;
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

impl From<crate::db_exec::DbError> for ApiError {
    fn from(_: crate::db_exec::DbError) -> Self {
        Self(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

impl From<tokio_postgres::Error> for ApiError {
    fn from(_: tokio_postgres::Error) -> Self {
        Self(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, [(header::CACHE_CONTROL, "no-store")]).into_response()
    }
}
