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
use crosswinds_protocol::{
    RoomMode,
    matchmaking::{QueueEntry, QueueRegion, QueueStatus, ReadyAnswer},
};
use gotel::{
    metrics::WindowGauge,
    opentelemetry::{Context, trace::SpanKind},
    process::Span as Operation,
    propagation::TraceHeaders,
    tracers::axum as otel_axum,
};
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
    voice: voice::VoiceHub,
}

type ApiResult<T> = Result<Json<T>, (StatusCode, &'static str)>;

#[path = "../../logging.rs"]
mod logging;
#[path = "../../telemetry_config.rs"]
mod telemetry_config;

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let command = Cli::parse().command;
    match command {
        Command::Replay { input } => {
            replay(serde_json::from_slice(&std::fs::read(input)?)?)?;
            Ok(())
        }
        serve => {
            let _telemetry = telemetry_config::Telemetry::start("crosswinds-matchmaker");
            logging::init();
            serve_async(serve)
        }
    }
}

#[tokio::main]
async fn serve_async(command: Command) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    match command {
        Command::Replay { .. } => unreachable!("replay runs without a runtime"),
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
                voice: voice::VoiceHub::default(),
            });
            let mut app = campaign_router(state.clone(), playfab);
            if let Some(otel) = gotel::process::application() {
                let tracer = otel_axum::Tracer::new(otel)?;
                app = app.layer(axum::middleware::from_fn_with_state(
                    tracer,
                    otel_axum::trace,
                ));
            }
            let socket = tokio::net::TcpListener::bind(bind).await?;
            bevy_log::info!(name: "matchmaker.listening", "Campaign matchmaking listening");
            bevy_log::debug!(address = %socket.local_addr()?, "Campaign matchmaking bound");
            tokio::select! {
                result = axum::serve(socket, app).with_graceful_shutdown(shutdown_signal()) => result?,
                result = worker(state, lock) => result?,
            }
        }
    }
    Ok(())
}

mod social_api;
mod voice;

fn campaign_router(
    state: Arc<Service>,
    verifier: impl auth_api::TicketVerifier + 'static,
) -> Router {
    let accounts = auth_api::router(state.pool.clone(), verifier);
    let ladder = crosswinds_matchmaker::ladder_api::router(state.pool.clone());
    Router::new()
        .route("/v1/ping", get(|| async { StatusCode::NO_CONTENT }))
        .route("/v1/regions", get(regions_list))
        .route(
            "/v1/social",
            get(social_api::status).post(social_api::update),
        )
        .route("/v1/social/voice", get(voice::upgrade))
        .route("/v1/queue", get(status).post(join).delete(cancel))
        .route("/v1/ready", post(ready))
        .route("/v1/queue/{match_id}/leave", post(leave_assignment))
        .with_state(state)
        .merge(accounts)
        .merge(ladder)
}

async fn shutdown_signal() {
    #[cfg(unix)]
    if let Ok(mut terminate) =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {},
            _ = terminate.recv() => {},
        }
        return;
    }
    if tokio::signal::ctrl_c().await.is_err() {
        std::future::pending::<()>().await;
    }
}

pub(crate) async fn db<T>(
    name: &'static str,
    query: impl std::future::Future<Output = sqlx::Result<T>>,
) -> sqlx::Result<T> {
    let operation = Operation::at(
        name,
        SpanKind::Client,
        &Context::current(),
        std::time::SystemTime::now(),
    );
    operation.attribute("db.system.name", "postgresql");
    operation.attribute("db.operation.name", name);
    let result = query.await;
    let error = result.as_ref().err().map(|error| match error {
        sqlx::Error::PoolTimedOut => "db.pool_timeout",
        sqlx::Error::PoolClosed => "db.pool_closed",
        sqlx::Error::Io(_) => "db.io",
        _ => "db.query",
    });
    logging::finish_span!(
        operation,
        "db.query_failed",
        if error.is_some() { "failed" } else { "ok" },
        error,
    );
    result
}

fn queue_wait(queued_at: i64, outcome: &'static str, parent: &Context) {
    let started = std::time::UNIX_EPOCH + Duration::from_secs(queued_at.max(0) as u64);
    Operation::at("queue.wait", SpanKind::Internal, parent, started).finish(outcome, None);
}

fn queue_decision(action: &'static str, outcome: &'static str, reason: Option<&'static str>) {
    let operation = Operation::start("queue.decision");
    operation.attribute("queue.action", action);
    if let Some(reason) = reason {
        operation.attribute("queue.reason", reason);
    }
    operation.finish(outcome, None);
}

fn cycle_failure(error: &'static str) {
    logging::finish_span!(
        Operation::start("queue.cycle_failure"),
        "queue.cycle_failure",
        "failed",
        Some(error),
    );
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
    identify_queue_player(service, headers, RoomMode::Campaign).await
}

async fn identify_queue_player(
    service: &Service,
    headers: &HeaderMap,
    mode: RoomMode,
) -> Result<Uuid, (StatusCode, &'static str)> {
    let unauthorized = (
        StatusCode::UNAUTHORIZED,
        "Crosswinds sign-in is missing or expired",
    );
    let token = auth_api::bearer(headers).ok_or(unauthorized)?;
    if let Some(account) = accounts::authenticate(&service.pool, token, storage::now())
        .await
        .map_err(database_error)?
    {
        return Ok(account.id);
    }
    if mode == RoomMode::Campaign
        && service.allow_legacy_credentials
        && let Ok(credential) = Uuid::parse_str(token)
        && credential.get_version_num() == 4
    {
        return storage::identify(&service.pool, credential)
            .await
            .map_err(database_error);
    }
    Err(unauthorized)
}

fn valid_regions(service: &Service, entry: &mut QueueEntry) -> bool {
    entry.region_ping_ms.retain(|name, ping| {
        *ping != 0 && service.regions.iter().any(|region| region.name == *name)
    });
    (20..=500).contains(&entry.max_ping_ms)
        && entry
            .region_ping_ms
            .values()
            .any(|&ping| ping <= entry.max_ping_ms)
}

async fn join(
    State(service): State<Arc<Service>>,
    headers: HeaderMap,
    Json(mut entry): Json<QueueEntry>,
) -> ApiResult<QueueStatus> {
    let player = identify_queue_player(&service, &headers, entry.mode).await?;
    let valid_role = |role| (1..=5).contains(&role);
    let valid_regions = valid_regions(&service, &mut entry);
    if entry.primary.is_some_and(|role| !valid_role(role))
        || entry.secondary.is_some_and(|role| !valid_role(role))
        || (entry.primary.is_some() && entry.primary == entry.secondary)
        || !valid_regions
        || entry
            .party
            .as_deref()
            .is_some_and(|code| storage::party_code(code).is_none())
    {
        queue_decision("join", "rejected", Some("invalid_preferences"));
        return Err((
            StatusCode::BAD_REQUEST,
            "Check your roles, party code and ping limit",
        ));
    }
    let admission = TraceHeaders::from_context(&Context::current());
    if !db(
        "join",
        storage::join_with_trace(&service.pool, player, entry, admission.traceparent()),
    )
    .await
    .map_err(database_error)?
    {
        queue_decision("join", "rejected", Some("party_unavailable"));
        return Err((
            StatusCode::CONFLICT,
            "This party is full or its code is invalid",
        ));
    }
    queue_decision("join", "joined", None);
    queue_status(&service, player).await
}

async fn status(State(service): State<Arc<Service>>, headers: HeaderMap) -> ApiResult<QueueStatus> {
    let player = identify(&service, &headers).await?;
    queue_status(&service, player).await
}

async fn queue_status(service: &Service, player: Uuid) -> ApiResult<QueueStatus> {
    db("status", storage::status(&service.pool, player))
        .await
        .map(Json)
        .map_err(database_error)
}

async fn cancel(State(service): State<Arc<Service>>, headers: HeaderMap) -> ApiResult<QueueStatus> {
    let player = identify(&service, &headers).await?;
    let (can_cancel, queued_at) = db("cancel", storage::cancel_with_wait(&service.pool, player))
        .await
        .map_err(database_error)?;
    if let Some(queued_at) = queued_at {
        queue_wait(queued_at, "cancelled", &Context::current());
        queue_decision("cancel", "cancelled", None);
    } else if can_cancel {
        queue_decision("cancel", "unchanged", Some("no_active_ticket"));
    } else {
        queue_decision("cancel", "rejected", Some("reservation_starting"));
    }
    queue_status(&service, player).await
}

async fn leave_assignment(
    State(service): State<Arc<Service>>,
    Path(room): Path<Uuid>,
    headers: HeaderMap,
) -> ApiResult<QueueStatus> {
    let player = identify(&service, &headers).await?;
    if let Some(seat) = db(
        "assigned_seat",
        storage::assigned_seat(&service.pool, room, player),
    )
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
    let action = if answer.accept { "accept" } else { "decline" };
    let id = Uuid::parse_str(&answer.match_id).map_err(|_| {
        queue_decision(action, "rejected", Some("invalid_ready_check"));
        (StatusCode::BAD_REQUEST, "Invalid ready check identifier")
    })?;
    let changed = db(
        "answer",
        storage::answer(&service.pool, player, id, answer.accept),
    )
    .await
    .map_err(database_error)?;
    if changed {
        queue_decision(
            action,
            if answer.accept {
                "accepted"
            } else {
                "declined"
            },
            None,
        );
    } else {
        queue_decision(action, "unchanged", Some("ready_check_inactive"));
    }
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
    let queue = QueueMetrics::new();
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut next_session_cleanup = tokio::time::Instant::now();
    loop {
        let scheduled = interval.tick().await;
        let started = tokio::time::Instant::now();
        if let Some(queue) = &queue {
            queue.lag.record(
                started.saturating_duration_since(scheduled).as_secs_f64(),
                &[],
            );
            queue.pool_size.record(u64::from(service.pool.size()), &[]);
            queue.pool_idle.record(service.pool.num_idle() as u64, &[]);
        }
        if let Err(error) = sqlx::query("SELECT 1").execute(&mut *lock).await {
            cycle_failure("db.worker_lock");
            return Err(error.into());
        }
        if scheduled >= next_session_cleanup {
            next_session_cleanup = scheduled + Duration::from_secs(60);
            if let Err(error) = accounts::expire_sessions(&service.pool, storage::now()).await {
                eprintln!("Campaign session cleanup failed: {error}");
            }
        }
        if let Err(error) = match_waiting(&service, queue.as_ref()).await {
            cycle_failure("queue.update");
            eprintln!("Campaign queue update failed: {error}");
        }
        rooms.update(&service).await;
        if let Some(queue) = &queue {
            queue.cycle.record(started.elapsed().as_secs_f64(), &[]);
        }
    }
}

struct QueueMetrics {
    players: gotel::opentelemetry::metrics::Gauge<u64>,
    oldest: WindowGauge,
    search: gotel::opentelemetry::metrics::Histogram<f64>,
    lag: gotel::opentelemetry::metrics::Histogram<f64>,
    cycle: gotel::opentelemetry::metrics::Histogram<f64>,
    pool_size: gotel::opentelemetry::metrics::Gauge<u64>,
    pool_idle: gotel::opentelemetry::metrics::Gauge<u64>,
    conflicts: gotel::opentelemetry::metrics::Counter<u64>,
}

impl QueueMetrics {
    fn new() -> Option<Self> {
        let meter = gotel::process::meter("crosswinds")?;
        Some(Self {
            players: meter
                .u64_gauge("queue.players")
                .with_unit("{player}")
                .build(),
            oldest: WindowGauge::new(&meter, "queue.oldest_wait", "s"),
            lag: meter
                .f64_histogram("queue.worker.lag")
                .with_unit("s")
                .build(),
            cycle: meter
                .f64_histogram("queue.worker.duration")
                .with_unit("s")
                .build(),
            pool_size: meter
                .u64_gauge("db.pool.connections")
                .with_unit("{connection}")
                .build(),
            pool_idle: meter
                .u64_gauge("db.pool.idle")
                .with_unit("{connection}")
                .build(),
            conflicts: meter.u64_counter("queue.reserve_conflicts").build(),
            search: meter
                .f64_histogram("queue.pairing.duration")
                .with_unit("s")
                .build(),
        })
    }

    fn record(&self, waiting: &[pairing::Ticket]) {
        self.players.record(
            waiting
                .iter()
                .map(|ticket| ticket.players.len() as u64)
                .sum(),
            &[],
        );
        if let Some(oldest) = waiting.iter().map(|ticket| ticket.queued_at).min() {
            self.oldest
                .record(storage::now().saturating_sub(oldest).max(0) as f64, &[]);
        } else {
            self.oldest.clear();
        }
    }
}

async fn match_waiting(
    service: &Service,
    metrics: Option<&QueueMetrics>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let expired = db(
        "expire",
        storage::expire_with_wait(&service.pool, metrics.is_some()),
    )
    .await?;
    for queued_at in expired {
        queue_wait(queued_at, "expired", &Context::current());
    }
    for iteration in 0..4 {
        let waiting = db("waiting", storage::waiting(&service.pool)).await?;
        if iteration == 0
            && let Some(metrics) = metrics
        {
            metrics.record(&waiting);
        }
        let candidate_count = waiting
            .iter()
            .map(|ticket| ticket.players.len())
            .sum::<usize>();
        let started = std::time::Instant::now();
        let pair =
            tokio::task::spawn_blocking(move || pairing::find(&waiting, storage::now())).await?;
        if let Some(metrics) = metrics {
            let outcome = if pair.is_some() {
                "matched"
            } else if candidate_count < crosswinds_protocol::TEAM_SIZE * 2 {
                "candidate_shortage"
            } else {
                "incompatible"
            };
            metrics.search.record(
                started.elapsed().as_secs_f64(),
                &[gotel::opentelemetry::KeyValue::new("outcome", outcome)],
            );
        }
        let Some(pair) = pair else { break };
        let reservation = db("reserve", storage::reserve(&service.pool, &pair)).await?;
        queue_decision(
            "reserve",
            if reservation.is_some() {
                "ready_check_started"
            } else {
                "conflict"
            },
            None,
        );
        if reservation.is_none()
            && let Some(metrics) = metrics
        {
            metrics.conflicts.add(1, &[]);
        }
    }
    Ok(())
}
