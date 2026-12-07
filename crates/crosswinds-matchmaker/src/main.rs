use std::{
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header::AUTHORIZATION},
    routing::{get, post},
};
use clap::{Parser, Subcommand};
use crosswinds_matchmaker::{pairing, storage};
use crosswinds_protocol::matchmaking::{QueueEntry, QueueRegion, QueueStatus, ReadyAnswer};
use crosswinds_telemetry::{
    Context, Operation, Runtime, SpanKind, TraceHeaders, axum as otel_axum,
};
use serde::Deserialize;
use sqlx::{PgPool, postgres::PgPoolOptions};
use uuid::Uuid;

mod room_process;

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
}

type ApiResult<T> = Result<Json<T>, (StatusCode, &'static str)>;

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let command = Cli::parse().command;
    match command {
        Command::Replay { input } => {
            replay(serde_json::from_slice(&std::fs::read(input)?)?)?;
            Ok(())
        }
        serve => {
            let _telemetry = Runtime::start("crosswinds-matchmaker");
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
        } => {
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
            });
            let mut app = Router::new()
                .route("/v1/ping", get(|| async { StatusCode::NO_CONTENT }))
                .route("/v1/regions", get(regions_list))
                .route("/v1/queue", get(status).post(join).delete(cancel))
                .route("/v1/ready", post(ready))
                .route("/v1/queue/{match_id}/leave", post(leave_assignment))
                .with_state(state.clone());
            if let Some(otel) = crosswinds_telemetry::application() {
                let tracer = otel_axum::Tracer::new(otel)?;
                app = app.layer(axum::middleware::from_fn_with_state(
                    tracer,
                    otel_axum::trace,
                ));
            }
            let socket = tokio::net::TcpListener::bind(bind).await?;
            eprintln!("Campaign matchmaking listening on {}", socket.local_addr()?);
            tokio::select! {
                result = axum::serve(socket, app).with_graceful_shutdown(shutdown_signal()) => result?,
                result = worker(state, lock) => result?,
            }
        }
    }
    Ok(())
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
    operation.finish(if error.is_some() { "failed" } else { "ok" }, error);
    result
}

fn queue_wait(queued_at: i64, outcome: &'static str, parent: &Context) {
    let started = std::time::UNIX_EPOCH + Duration::from_secs(queued_at.max(0) as u64);
    Operation::at("queue.wait", SpanKind::Internal, parent, started).finish(outcome, None);
}

fn cycle_failure(error: &'static str) {
    Operation::start("queue.cycle_failure").finish("failed", Some(error));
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
    let credential = headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .and_then(|value| Uuid::parse_str(value).ok())
        .filter(|id| id.get_version_num() == 4)
        .ok_or((
            StatusCode::UNAUTHORIZED,
            "Campaign player credential is missing or invalid",
        ))?;
    storage::identify(&service.pool, credential)
        .await
        .map_err(database_error)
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
    let admission = TraceHeaders::from_context(&Context::current());
    if !db(
        "join",
        storage::join_with_trace(&service.pool, player, entry, admission.traceparent()),
    )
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
    db("status", storage::status(&service.pool, player))
        .await
        .map(Json)
        .map_err(database_error)
}

async fn cancel(State(service): State<Arc<Service>>, headers: HeaderMap) -> ApiResult<QueueStatus> {
    let player = identify(&service, &headers).await?;
    let (_, queued_at) = db("cancel", storage::cancel_with_wait(&service.pool, player))
        .await
        .map_err(database_error)?;
    if let Some(queued_at) = queued_at {
        queue_wait(queued_at, "cancelled", &Context::current());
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
    let id = Uuid::parse_str(&answer.match_id)
        .map_err(|_| (StatusCode::BAD_REQUEST, "Invalid ready check identifier"))?;
    db(
        "answer",
        storage::answer(&service.pool, player, id, answer.accept),
    )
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
    let queue = QueueMetrics::new();
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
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
    players: crosswinds_telemetry::opentelemetry::metrics::Gauge<u64>,
    oldest: crosswinds_telemetry::opentelemetry::metrics::Gauge<u64>,
    search: crosswinds_telemetry::opentelemetry::metrics::Histogram<f64>,
    lag: crosswinds_telemetry::opentelemetry::metrics::Histogram<f64>,
    cycle: crosswinds_telemetry::opentelemetry::metrics::Histogram<f64>,
    pool_size: crosswinds_telemetry::opentelemetry::metrics::Gauge<u64>,
    pool_idle: crosswinds_telemetry::opentelemetry::metrics::Gauge<u64>,
    conflicts: crosswinds_telemetry::opentelemetry::metrics::Counter<u64>,
}

impl QueueMetrics {
    fn new() -> Option<Self> {
        let meter = crosswinds_telemetry::meter()?;
        Some(Self {
            players: meter
                .u64_gauge("crosswinds.queue.players")
                .with_unit("{player}")
                .build(),
            oldest: meter
                .u64_gauge("crosswinds.queue.oldest_wait")
                .with_unit("s")
                .build(),
            lag: meter
                .f64_histogram("crosswinds.queue.worker.lag")
                .with_unit("s")
                .build(),
            cycle: meter
                .f64_histogram("crosswinds.queue.worker.duration")
                .with_unit("s")
                .build(),
            pool_size: meter
                .u64_gauge("crosswinds.db.pool.connections")
                .with_unit("{connection}")
                .build(),
            pool_idle: meter
                .u64_gauge("crosswinds.db.pool.idle")
                .with_unit("{connection}")
                .build(),
            conflicts: meter
                .u64_counter("crosswinds.queue.reserve_conflicts")
                .build(),
            search: meter
                .f64_histogram("crosswinds.queue.pairing.duration")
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
                .record(storage::now().saturating_sub(oldest).max(0) as u64, &[]);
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
                &[crosswinds_telemetry::KeyValue::new(
                    "crosswinds.outcome",
                    outcome,
                )],
            );
        }
        let Some(pair) = pair else { break };
        let reservation = db("reserve", storage::reserve(&service.pool, &pair)).await?;
        if reservation.is_none()
            && let Some(metrics) = metrics
        {
            metrics.conflicts.add(1, &[]);
        }
    }
    Ok(())
}
