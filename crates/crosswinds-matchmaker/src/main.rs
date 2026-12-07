use std::{
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use clap::{Parser, Subcommand};
use crosswinds_matchmaker::{accounts, auth_api, pairing, storage};
use crosswinds_protocol::matchmaking::{QueueEntry, QueueRegion, QueueStatus, ReadyAnswer};
use serde::Deserialize;
use sqlx::{PgPool, postgres::PgPoolOptions};
use uuid::Uuid;

#[cfg(test)]
mod queue_auth_tests;
mod room_process;
#[cfg(test)]
#[path = "../tests/support/postgres.rs"]
mod test_database;

#[derive(Parser)]
#[command(about = "Crosswinds Campaign matchmaking")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Serve {
        #[arg(long, env = "DATABASE_URL", hide_env_values = true)]
        database_url: String,
        #[arg(long, default_value = "127.0.0.1:5808")]
        bind: SocketAddr,
        #[arg(long)]
        regions: PathBuf,
        #[arg(long)]
        server: PathBuf,
        #[arg(long)]
        room_dir: PathBuf,
        #[arg(long, env = "CROSSWINDS_PLAYFAB_TITLE_ID")]
        playfab_title_id: Option<String>,
        /// Temporary compatibility for legacy installation bearers during rollout.
        #[arg(long, env = "CROSSWINDS_ALLOW_LEGACY_CREDENTIALS")]
        allow_legacy_credentials: bool,
    },
    /// Replay timestamped tickets from a JSON array and print one JSON record per match.
    Replay { input: PathBuf },
}

#[derive(Clone, Deserialize)]
struct Region {
    name: String,
    probe: String,
    bind_ip: IpAddr,
    public_ip: IpAddr,
    first_port: u16,
    last_port: u16,
}

struct Service {
    pool: PgPool,
    regions: Vec<Region>,
    server: PathBuf,
    room_dir: PathBuf,
    allow_legacy_credentials: bool,
}

type ApiResult<T> = Result<Json<T>, (StatusCode, &'static str)>;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    match Cli::parse().command {
        Command::Replay { input } => replay(serde_json::from_slice(&std::fs::read(input)?)?)?,
        Command::Serve {
            database_url,
            bind,
            regions,
            server,
            room_dir,
            playfab_title_id,
            allow_legacy_credentials,
        } => {
            let playfab_secret_key = match std::env::var("CROSSWINDS_PLAYFAB_SECRET_KEY") {
                Ok(secret) => Some(secret),
                Err(std::env::VarError::NotPresent) => None,
                Err(std::env::VarError::NotUnicode(_)) => {
                    return Err("CROSSWINDS_PLAYFAB_SECRET_KEY must be valid Unicode".into());
                }
            };
            if playfab_title_id.is_none() && playfab_secret_key.is_none() {
                if !cfg!(debug_assertions) {
                    return Err("Set CROSSWINDS_PLAYFAB_TITLE_ID and CROSSWINDS_PLAYFAB_SECRET_KEY. Running without PlayFab requires a debug build.".into());
                }
                if !allow_legacy_credentials {
                    return Err("Set CROSSWINDS_PLAYFAB_TITLE_ID and CROSSWINDS_PLAYFAB_SECRET_KEY, or pass --allow-legacy-credentials for local development".into());
                }
            }
            let playfab = auth_api::PlayFabVerifier::new(playfab_title_id, playfab_secret_key)?;
            let regions: Vec<Region> = serde_json::from_slice(&std::fs::read(regions)?)?;
            validate_regions(&regions)?;
            let pool = PgPoolOptions::new()
                .max_connections(12)
                .connect(&database_url)
                .await?;
            storage::migrate(&pool).await?;
            let mut lock = pool.acquire().await?;
            let owns_worker: bool =
                sqlx::query_scalar("SELECT pg_try_advisory_lock(43524401760412)")
                    .fetch_one(&mut *lock)
                    .await?;
            if !owns_worker {
                return Err("Another matchmaker is already running against this database".into());
            }
            std::fs::create_dir_all(&room_dir)?;
            let state = Arc::new(Service {
                pool,
                regions,
                server: server.canonicalize()?,
                room_dir: room_dir.canonicalize()?,
                allow_legacy_credentials,
            });
            let app = campaign_router(state.clone(), playfab);
            let socket = tokio::net::TcpListener::bind(bind).await?;
            eprintln!("Campaign matchmaking listening on {}", socket.local_addr()?);
            tokio::select! {
                result = axum::serve(socket, app) => result?,
                result = worker(state, lock) => result?,
            }
        }
    }
    Ok(())
}

fn campaign_router(
    state: Arc<Service>,
    verifier: impl auth_api::TicketVerifier + 'static,
) -> Router {
    let accounts = auth_api::router(state.pool.clone(), verifier);
    Router::new()
        .route("/v1/ping", get(|| async { StatusCode::NO_CONTENT }))
        .route("/v1/regions", get(regions_list))
        .route("/v1/queue", get(status).post(join).delete(cancel))
        .route("/v1/ready", post(ready))
        .route("/v1/queue/{match_id}/leave", post(leave_assignment))
        .with_state(state)
        .merge(accounts)
}

fn validate_regions(regions: &[Region]) -> Result<(), &'static str> {
    if regions.is_empty() {
        return Err("Configure at least one region");
    }
    for (index, region) in regions.iter().enumerate() {
        if region.name.trim().is_empty()
            || !(region.probe.starts_with("https://") || region.probe.starts_with("http://"))
            || region.public_ip.is_unspecified()
            || region.first_port == 0
            || region.last_port < region.first_port
            || regions[..index].iter().any(|other| {
                other.name == region.name
                    || (other.first_port <= region.last_port
                        && region.first_port <= other.last_port
                        && (other.bind_ip == region.bind_ip
                            || other.bind_ip.is_unspecified()
                            || region.bind_ip.is_unspecified()
                            || other.public_ip == region.public_ip))
            })
        {
            return Err("Invalid region, duplicate name, or overlapping Campaign ports");
        }
    }
    Ok(())
}

fn replay(mut arrivals: Vec<pairing::Ticket>) -> Result<(), serde_json::Error> {
    arrivals.sort_by_key(|ticket| (ticket.queued_at, ticket.id));
    let mut waiting = Vec::new();
    let mut time = 0;
    for arrival in arrivals {
        time = arrival.queued_at;
        waiting.push(arrival);
        replay_matches(&mut waiting, time)?;
    }
    for widen in 1..=4 {
        replay_matches(&mut waiting, time + widen * 60)?;
    }
    println!(
        "{}",
        serde_json::json!({"unmatched_players": waiting.iter().map(|ticket| ticket.players.len()).sum::<usize>()})
    );
    Ok(())
}

fn replay_matches(waiting: &mut Vec<pairing::Ticket>, time: i64) -> Result<(), serde_json::Error> {
    while let Some(pair) = pairing::find(waiting, time) {
        waiting.retain(|ticket| !pair.tickets.contains(&ticket.id));
        println!("{}", serde_json::to_string(&pair)?);
    }
    Ok(())
}

async fn regions_list(State(service): State<Arc<Service>>) -> Json<Vec<QueueRegion>> {
    Json(
        service
            .regions
            .iter()
            .map(|region| QueueRegion {
                name: region.name.clone(),
                probe: region.probe.clone(),
            })
            .collect(),
    )
}

async fn identify(
    service: &Service,
    headers: &HeaderMap,
) -> Result<Uuid, (StatusCode, &'static str)> {
    let unauthorized = (
        StatusCode::UNAUTHORIZED,
        "Campaign sign-in is missing or expired",
    );
    let token = auth_api::bearer(headers).ok_or(unauthorized)?;
    if let Some(account) = accounts::authenticate(&service.pool, token, storage::now())
        .await
        .map_err(database_error)?
    {
        return Ok(account.id);
    }
    if service.allow_legacy_credentials
        && let Ok(credential) = Uuid::parse_str(token)
        && credential.get_version_num() == 4
    {
        return storage::identify(&service.pool, credential)
            .await
            .map_err(database_error);
    }
    Err(unauthorized)
}

async fn join(
    State(service): State<Arc<Service>>,
    headers: HeaderMap,
    Json(mut entry): Json<QueueEntry>,
) -> ApiResult<QueueStatus> {
    let player = identify(&service, &headers).await?;
    let valid_role = |role| (1..=5).contains(&role);
    entry.region_ping_ms.retain(|name, ping| {
        *ping != 0 && service.regions.iter().any(|region| region.name == *name)
    });
    if entry.primary.is_some_and(|role| !valid_role(role))
        || entry.secondary.is_some_and(|role| !valid_role(role))
        || (entry.primary.is_some() && entry.primary == entry.secondary)
        || !(20..=500).contains(&entry.max_ping_ms)
        || !entry
            .region_ping_ms
            .values()
            .any(|&ping| ping <= entry.max_ping_ms)
        || entry
            .party
            .as_deref()
            .is_some_and(|code| storage::party_code(code).is_none())
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "Check your roles, party code and ping limit",
        ));
    }
    if !storage::join(&service.pool, player, entry)
        .await
        .map_err(database_error)?
    {
        return Err((
            StatusCode::CONFLICT,
            "This party is full or its code is invalid",
        ));
    }
    queue_status(&service, player).await
}

async fn status(State(service): State<Arc<Service>>, headers: HeaderMap) -> ApiResult<QueueStatus> {
    let player = identify(&service, &headers).await?;
    queue_status(&service, player).await
}

async fn queue_status(service: &Service, player: Uuid) -> ApiResult<QueueStatus> {
    storage::status(&service.pool, player)
        .await
        .map(Json)
        .map_err(database_error)
}

async fn cancel(State(service): State<Arc<Service>>, headers: HeaderMap) -> ApiResult<QueueStatus> {
    let player = identify(&service, &headers).await?;
    storage::cancel(&service.pool, player)
        .await
        .map_err(database_error)?;
    queue_status(&service, player).await
}

async fn leave_assignment(
    State(service): State<Arc<Service>>,
    Path(room): Path<Uuid>,
    headers: HeaderMap,
) -> ApiResult<QueueStatus> {
    let player = identify(&service, &headers).await?;
    if let Some(seat) = storage::assigned_seat(&service.pool, room, player)
        .await
        .map_err(database_error)?
    {
        let path = service
            .room_dir
            .join(room.to_string())
            .join(format!("leave-{seat}"));
        tokio::fs::write(path, b"").await.map_err(|error| {
            eprintln!("Could not request Campaign room leave: {error}");
            (StatusCode::SERVICE_UNAVAILABLE, "Campaign room unavailable")
        })?;
    }
    queue_status(&service, player).await
}

async fn ready(
    State(service): State<Arc<Service>>,
    headers: HeaderMap,
    Json(answer): Json<ReadyAnswer>,
) -> ApiResult<QueueStatus> {
    let player = identify(&service, &headers).await?;
    let id = Uuid::parse_str(&answer.match_id)
        .map_err(|_| (StatusCode::BAD_REQUEST, "Invalid ready check identifier"))?;
    storage::answer(&service.pool, player, id, answer.accept)
        .await
        .map_err(database_error)?;
    queue_status(&service, player).await
}

fn database_error(error: sqlx::Error) -> (StatusCode, &'static str) {
    eprintln!("Campaign database request failed: {error}");
    (
        StatusCode::SERVICE_UNAVAILABLE,
        "Campaign queue is temporarily unavailable",
    )
}

async fn worker(
    service: Arc<Service>,
    mut lock: sqlx::pool::PoolConnection<sqlx::Postgres>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut rooms = room_process::Rooms::default();
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut next_session_cleanup = tokio::time::Instant::now();
    loop {
        let tick = interval.tick().await;
        sqlx::query("SELECT 1").execute(&mut *lock).await?;
        if tick >= next_session_cleanup {
            next_session_cleanup = tick + Duration::from_secs(60);
            if let Err(error) = accounts::expire_sessions(&service.pool, storage::now()).await {
                eprintln!("Campaign session cleanup failed: {error}");
            }
        }
        if let Err(error) = match_waiting(&service).await {
            eprintln!("Campaign queue update failed: {error}");
        }
        rooms.update(&service).await;
    }
}

async fn match_waiting(service: &Service) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    storage::expire(&service.pool).await?;
    for _ in 0..4 {
        let waiting = storage::waiting(&service.pool).await?;
        let pair =
            tokio::task::spawn_blocking(move || pairing::find(&waiting, storage::now())).await?;
        let Some(pair) = pair else { break };
        storage::reserve(&service.pool, &pair).await?;
    }
    Ok(())
}
