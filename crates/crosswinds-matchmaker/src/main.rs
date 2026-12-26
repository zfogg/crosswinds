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
use crosswinds_matchmaker::{
    accounts, auth_api,
    db_exec::{self, DbClient, DbError, DbPool, DbResult, get_client, traced},
    finish_span, logging, pairing, storage,
    teammates::History,
};
use crosswinds_protocol::{
    RoomMode,
    matchmaking::{QueueEntry, QueueRegion, QueueStatus, ReadyAnswer},
};
use gotel::{
    metrics::WindowGauge,
    opentelemetry::{
        Context,
        logs::{LogRecord, Logger, LoggerProvider, Severity},
        trace::{SpanKind, TraceContextExt},
    },
    process::Span as Operation,
    propagation::TraceHeaders,
    tracers::axum as otel_axum,
};
use serde::Deserialize;
use uuid::Uuid;

#[cfg(test)]
mod queue_auth_tests;
mod queue_statistics;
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
        /// Choose which rating policy reserves matches. Shadow observes both policies.
        #[arg(
            long,
            env = "CROSSWINDS_PAIRING_MODE",
            value_enum,
            default_value = "role"
        )]
        pairing_mode: PairingMode,
        /// Maximum deviation from 50% win odds for established teams at the start of a search.
        #[arg(long, env = "CROSSWINDS_MAX_WIN_ODDS_GAP", value_parser = parse_win_odds_gap)]
        max_win_odds_gap: Option<f64>,
        /// Maximum opposing-role rating gap for established roles at the start of a search.
        #[arg(long, env = "CROSSWINDS_MAX_ROLE_RATING_GAP", value_parser = parse_role_rating_gap)]
        max_role_rating_gap: Option<f64>,
    },
    /// Replay timestamped tickets from a JSON array and print one JSON record per match.
    Replay { input: PathBuf },
}

fn parse_role_rating_gap(input: &str) -> Result<f64, String> {
    input
        .parse::<f64>()
        .ok()
        .filter(|gap| gap.is_finite() && *gap >= 0.0)
        .ok_or_else(|| "expected a finite, nonnegative rating gap".into())
}

fn parse_win_odds_gap(input: &str) -> Result<f64, String> {
    let gap = parse_role_rating_gap(input)?;
    if gap <= 0.5 {
        Ok(gap)
    } else {
        Err("expected a win odds gap between 0 and 0.5".into())
    }
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum PairingMode {
    Role,
    Overall,
    Shadow,
}

impl PairingMode {
    fn name(self) -> &'static str {
        match self {
            Self::Role => "role",
            Self::Overall => "overall",
            Self::Shadow => "shadow",
        }
    }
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
    pool: DbPool,
    regions: Vec<Region>,
    server: PathBuf,
    room_dir: PathBuf,
    allow_legacy_credentials: bool,
    voice: voice::VoiceHub,
    pairing_mode: PairingMode,
    quality_limits: pairing::QualityLimits,
}

type ApiResult<T> = Result<Json<T>, (StatusCode, &'static str)>;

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
            pairing_mode,
            max_win_odds_gap,
            max_role_rating_gap,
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
            let pool = db_exec::pool_from_url_with_max_size(&database_url, 12)?;
            storage::migrate(&pool).await?;
            if let Some(otel) = gotel::process::application()
                && let Err(error) = db_exec::init_tracer(otel, "matchmaker")
            {
                bevy_log::warn!("Failed to initialize PostgreSQL telemetry tracer: {error}");
            }
            let lock = get_client(&pool).await?;
            let owns_worker: bool = traced("try_acquire_worker_lock", 0, || async {
                let stmt = crosswinds_db::queries::rooms::try_acquire_worker_lock();
                stmt.bind(&lock).one().await
            })
            .await?;
            if !owns_worker {
                return Err("Another matchmaker is already running against this database".into());
            }
            let backfill = Operation::start("rating.roles.backfill");
            let report = storage::backfill_role_ratings(&pool).await;
            match &report {
                Ok(report) if report.matches > 0 => {
                    let count = report.matches as f64;
                    let overall_brier = report.overall_squared_error / count;
                    let role_brier = report.role_squared_error / count;
                    backfill.attribute("rating.matches", report.matches as i64);
                    backfill.attribute("rating.teammate_groups", report.teammate_groups as i64);
                    backfill.attribute("rating.overall_brier", overall_brier);
                    backfill.attribute("rating.role_teammate_brier", role_brier);
                    let message = format!(
                        "Replayed {} Campaign results for role and teammate ratings (overall Brier {:.4}, role and teammate Brier {:.4})",
                        report.matches, overall_brier, role_brier
                    );
                    eprintln!("{message}");
                    if let Some(app) = gotel::process::application() {
                        let logger = app.logger_provider().logger("crosswinds");
                        let mut record = logger.create_log_record();
                        let context = backfill.context();
                        let span = context.span();
                        let trace = span.span_context();
                        record.set_event_name("rating.roles.backfill");
                        record.set_severity_number(Severity::Info);
                        record.set_timestamp(std::time::SystemTime::now());
                        record.set_body(message.into());
                        record.add_attribute("rating.matches", report.matches as i64);
                        record
                            .add_attribute("rating.teammate_groups", report.teammate_groups as i64);
                        record.add_attribute("rating.overall_brier", overall_brier);
                        record.add_attribute("rating.role_teammate_brier", role_brier);
                        record.set_trace_context(
                            trace.trace_id(),
                            trace.span_id(),
                            Some(trace.trace_flags()),
                        );
                        logger.emit(record);
                    }
                    backfill.finish("rebuilt", None);
                }
                Ok(_) => backfill.finish("current", None),
                Err(_) => backfill.finish("failed", Some("rating.roles.backfill")),
            }
            report?;
            std::fs::create_dir_all(&room_dir)?;
            let state = Arc::new(Service {
                pool,
                regions,
                server: server.canonicalize()?,
                room_dir: room_dir.canonicalize()?,
                allow_legacy_credentials,
                voice: voice::VoiceHub::default(),
                pairing_mode,
                quality_limits: pairing::QualityLimits {
                    win_odds_gap: max_win_odds_gap,
                    role_rating_gap: max_role_rating_gap,
                },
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
            bevy_log::info!(
                name: "matchmaker.listening",
                { port = socket.local_addr()?.port() },
                "Campaign matchmaking listening"
            );
            tokio::select! {
                result = axum::serve(socket, app).with_graceful_shutdown(shutdown_signal()) => result?,
                result = worker(state.clone(), lock) => result?,
                () = queue_statistics::observe_leaderboard(&state.pool) => {},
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
        .route("/v1/social/spectate", post(social_api::spectate))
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
    query: impl std::future::Future<Output = DbResult<T>>,
) -> DbResult<T> {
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
        error if error.is_timeout() => "db.pool_timeout",
        error if error.is_closed() => "db.pool_closed",
        DbError::InvalidData(_) => "db.invalid_data",
        _ => "db.query",
    });
    finish_span!(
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
    finish_span!(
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
    if entry.mode == RoomMode::Coop {
        return Err((
            StatusCode::BAD_REQUEST,
            "Start a co-op match from your party",
        ));
    }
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
            bevy_log::warn!("Could not request Campaign room leave: {error}");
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

fn database_error(error: DbError) -> (StatusCode, &'static str) {
    match error {
        DbError::InvalidData(_) => {
            bevy_log::warn!("Campaign database returned invalid data: {error}");
        }
        _ => {
            bevy_log::warn!("Campaign database request failed: {error}");
        }
    }
    (
        StatusCode::SERVICE_UNAVAILABLE,
        "Campaign queue is temporarily unavailable",
    )
}

async fn worker(
    service: Arc<Service>,
    lock: DbClient,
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
            let pool_status = service.pool.status();
            queue.pool_size.record(pool_status.size as u64, &[]);
            queue.pool_idle.record(pool_status.available as u64, &[]);
        }
        if let Err(error) = traced("ping_worker_lock", 0, || async {
            let stmt = crosswinds_db::queries::rooms::ping_worker_lock();
            stmt.bind(&lock).one().await
        })
        .await
        {
            cycle_failure("db.worker_lock");
            return Err(error.into());
        }
        if scheduled >= next_session_cleanup {
            next_session_cleanup = scheduled + Duration::from_secs(60);
            if let Err(error) = accounts::expire_sessions(&service.pool, storage::now()).await {
                bevy_log::warn!("Campaign session cleanup failed: {error}");
            }
        }
        if let Err(error) = match_waiting(&service, queue.as_ref()).await {
            cycle_failure("queue.update");
            bevy_log::warn!("Campaign queue update failed: {error}");
        }
        rooms.update(&service).await;
        if let Some(queue) = &queue {
            queue.cycle.record(started.elapsed().as_secs_f64(), &[]);
        }
    }
}

struct QueueMetrics {
    statistics: queue_statistics::QueueStatistics,
    players: gotel::opentelemetry::metrics::Gauge<u64>,
    oldest: WindowGauge,
    search: gotel::opentelemetry::metrics::Histogram<f64>,
    role_gap: gotel::opentelemetry::metrics::Histogram<f64>,
    budget_hits: gotel::opentelemetry::metrics::Counter<u64>,
    quality_rejections: gotel::opentelemetry::metrics::Counter<u64>,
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
            statistics: queue_statistics::QueueStatistics::new(&meter),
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
            role_gap: meter.f64_histogram("queue.pairing.role_gap").build(),
            budget_hits: meter.u64_counter("queue.pairing.budget_hits").build(),
            quality_rejections: meter
                .u64_counter("queue.pairing.quality_rejections")
                .build(),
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

fn record_pairing_evaluation(
    policy: &'static str,
    pair: Option<&pairing::Pairing>,
    tickets: &[pairing::Ticket],
    history: &History,
    stats: &pairing::SearchStats,
    role_gap: &gotel::opentelemetry::metrics::Histogram<f64>,
) {
    let evaluation = Operation::start("queue.pairing.evaluation");
    evaluation.attribute("queue.policy", policy);
    evaluation.attribute(
        "queue.budget_hits",
        stats.budget_hits.min(i64::MAX as u64) as i64,
    );
    evaluation.attribute(
        "queue.quality_rejections",
        stats.quality_rejections.min(i64::MAX as u64) as i64,
    );
    if let Some(pair) = pair {
        let quality = pairing::quality_details(pair, tickets, history);
        evaluation.attribute("queue.teammate_gap", pairing::history_gap(pair, history));
        let odds_gap = (quality.odds - 0.5).abs();
        evaluation.attribute("queue.win_odds_gap", odds_gap);
        if quality.established_role_pairs == crosswinds_protocol::TEAM_SIZE {
            evaluation.attribute("queue.established_win_odds_gap", odds_gap);
        }
        if let Some(gap) = quality.worst_established_role_gap {
            evaluation.attribute("queue.worst_established_role_gap", gap);
        }
        evaluation.attribute(
            "queue.established_role_pairs",
            quality.established_role_pairs as i64,
        );
        let mean_role_gap = quality.total_role_gap / crosswinds_protocol::TEAM_SIZE as f64;
        evaluation.attribute("queue.role_gap", mean_role_gap);
        evaluation.attribute("queue.worst_role_gap", quality.worst_role_gap);
        evaluation.attribute(
            "queue.autofill_role_mismatches",
            pair.autofill_role_mismatches as i64,
        );
        evaluation.attribute("queue.primary_roles", pair.primary_roles as i64);
        evaluation.attribute("queue.secondary_roles", pair.secondary_roles as i64);
        evaluation.attribute(
            "queue.autofill_gap",
            pair.autofill_by_team[0].abs_diff(pair.autofill_by_team[1]) as i64,
        );
        evaluation.attribute(
            "queue.provisional_gap",
            pair.provisional_by_team[0].abs_diff(pair.provisional_by_team[1]) as i64,
        );
        evaluation.attribute("queue.max_ping_ms", i64::from(pair.max_ping_ms));
        evaluation.attribute(
            "queue.max_wait_secs",
            pair.waits_secs.into_iter().max().unwrap_or(0),
        );
        evaluation.attribute(
            "queue.mean_wait_secs",
            pair.waits_secs.iter().map(|&wait| wait as f64).sum::<f64>() / pair.seats.len() as f64,
        );
        role_gap.record(
            mean_role_gap,
            &[gotel::opentelemetry::KeyValue::new("policy", policy)],
        );
    }
    let outcome = if pair.is_some() {
        "matched"
    } else if stats.quality_rejections > 0 {
        "quality_limited"
    } else {
        "unmatched"
    };
    evaluation.finish(outcome, None);
}

fn compare_pairing(
    tickets: &[pairing::Ticket],
    now: i64,
    mode: PairingMode,
    history: &History,
    limits: pairing::QualityLimits,
    role_gap: Option<gotel::opentelemetry::metrics::Histogram<f64>>,
) -> (Option<pairing::Pairing>, pairing::SearchStats) {
    let enough = tickets
        .iter()
        .map(|ticket| ticket.players.len())
        .sum::<usize>()
        >= crosswinds_matchmaker::ratings::MATCH_SIZE;
    if !enough {
        return (None, pairing::SearchStats::default());
    }
    if matches!(mode, PairingMode::Role) {
        let (role, stats) = pairing::find_with_limits(tickets, now, history, limits);
        if let Some(role_gap) = role_gap {
            record_pairing_evaluation("role", role.as_ref(), tickets, history, &stats, &role_gap);
        }
        return (role, stats);
    }
    let overall = pairing::find_overall(tickets, now);
    let baseline = pairing::SearchStats::default();
    if matches!(mode, PairingMode::Shadow)
        && let Some(role_gap) = role_gap
    {
        let operation = Operation::start("queue.pairing.shadow");
        let _guard = operation.context().attach();
        let (role, stats) = pairing::find_with_limits(tickets, now, history, limits);
        record_pairing_evaluation(
            "overall",
            overall.as_ref(),
            tickets,
            history,
            &baseline,
            &role_gap,
        );
        record_pairing_evaluation("role", role.as_ref(), tickets, history, &stats, &role_gap);
        operation.finish("compared", None);
        return (overall, stats);
    }
    (overall, baseline)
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
            metrics.statistics.waiting(&waiting);
        }
        let candidate_count = waiting
            .iter()
            .map(|ticket| ticket.players.len())
            .sum::<usize>();
        let started = std::time::Instant::now();
        let mode = service.pairing_mode;
        let history = if matches!(mode, PairingMode::Overall) {
            History::default()
        } else {
            db(
                "teammate_history",
                storage::teammate_history(&service.pool, &waiting),
            )
            .await?
        };
        let context = Context::current();
        let role_gap = metrics.map(|metrics| metrics.role_gap.clone());
        let automatic = if candidate_count >= crosswinds_matchmaker::ratings::MATCH_SIZE
            && !matches!(mode, PairingMode::Overall)
        {
            db(
                "quality_calibration",
                storage::automatic_quality_limits(&service.pool),
            )
            .await?
        } else {
            pairing::QualityLimits::default()
        };
        let limits = pairing::QualityLimits {
            win_odds_gap: service
                .quality_limits
                .win_odds_gap
                .or(automatic.win_odds_gap),
            role_rating_gap: service
                .quality_limits
                .role_rating_gap
                .or(automatic.role_rating_gap),
        };
        if candidate_count >= crosswinds_matchmaker::ratings::MATCH_SIZE
            && !matches!(mode, PairingMode::Overall)
        {
            let calibration = Operation::start("queue.quality_calibration");
            if let Some(value) = limits.win_odds_gap {
                calibration.attribute("queue.win_odds_limit", value);
            }
            if let Some(value) = limits.role_rating_gap {
                calibration.attribute("queue.role_gap_limit", value);
            }
            calibration.finish(
                if automatic.win_odds_gap.is_some() {
                    "calibrated"
                } else {
                    "learning"
                },
                None,
            );
        }
        let (pair, stats) = tokio::task::spawn_blocking(move || {
            let _guard = context.attach();
            compare_pairing(&waiting, storage::now(), mode, &history, limits, role_gap)
        })
        .await?;
        if let Some(metrics) = metrics {
            let policy = [gotel::opentelemetry::KeyValue::new("policy", mode.name())];
            if stats.budget_hits > 0 {
                metrics.budget_hits.add(stats.budget_hits, &policy);
            }
            if stats.quality_rejections > 0 {
                metrics
                    .quality_rejections
                    .add(stats.quality_rejections, &policy);
            }
            let outcome = if pair.is_some() {
                "matched"
            } else if candidate_count < crosswinds_protocol::TEAM_SIZE * 2 {
                "candidate_shortage"
            } else if stats.quality_rejections > 0 && matches!(mode, PairingMode::Role) {
                "quality_limited"
            } else {
                "incompatible"
            };
            metrics.search.record(
                started.elapsed().as_secs_f64(),
                &[
                    gotel::opentelemetry::KeyValue::new("outcome", outcome),
                    gotel::opentelemetry::KeyValue::new("policy", mode.name()),
                ],
            );
        }
        let Some(pair) = pair else { break };
        let reservation = db("reserve", storage::reserve(&service.pool, &pair)).await;
        if let Some(metrics) = metrics {
            let outcome = match &reservation {
                Ok(Some(_)) => "reserved",
                Ok(None) => "conflict",
                Err(_) => "failed",
            };
            metrics.statistics.reservation(&pair, outcome, mode.name());
        }
        let reservation = reservation?;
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
