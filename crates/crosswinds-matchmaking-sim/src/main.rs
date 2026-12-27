use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use clap::Parser;
use crosswinds_protocol::{
    RoomMode,
    matchmaking::{QueueEntry, QueueStatus, ReadyAnswer},
};
use gotel::{
    opentelemetry::{Context, trace::SpanKind},
    process::Span as Operation,
    propagation::TraceHeaders,
};
use tokio::sync::{Mutex, Notify};
use uuid::Uuid;

mod driver;
mod room_runner;
mod seed;

#[path = "../../logging.rs"]
mod logging;
#[path = "../../telemetry_config.rs"]
mod telemetry_config;

#[derive(Debug, Parser)]
#[command(about = "Seed Crosswinds players and run live concurrent matchmaking traffic")]
struct Cli {
    /// Base HTTP URL of the running crosswinds-matchmaker service.
    #[arg(
        long,
        env = "CROSSWINDS_MATCHMAKER",
        default_value = "http://127.0.0.1:5808"
    )]
    matchmaker_url: String,

    /// Optional PostgreSQL URL to seed realistic accounts and sessions before queueing.
    /// When omitted, legacy UUIDv4 bearer credentials are used.
    #[arg(long, env = "DATABASE_URL", hide_env_values = true)]
    database_url: Option<String>,

    /// Total number of simulated players participating in live matchmaking.
    #[arg(
        long,
        env = "CROSSWINDS_SIM_PLAYERS",
        default_value_t = 48,
        value_parser = clap::value_parser!(u16).range(10..=200)
    )]
    players: u16,

    /// Number of 2-player parties formed out of the simulated roster.
    #[arg(long, env = "CROSSWINDS_SIM_PARTY_PAIRS", default_value_t = 4)]
    party_pairs: usize,

    /// Region name from the matchmaker's regions.json.
    #[arg(long, env = "CROSSWINDS_SIM_REGION", default_value = "local")]
    region: String,

    /// Minimum opening skirmish duration (seconds) before the pushing team breaks the core.
    #[arg(
        long,
        env = "CROSSWINDS_SIM_MIN_SKIRMISH_SECS",
        default_value_t = 25,
        value_parser = clap::value_parser!(u64).range(10..=180)
    )]
    min_skirmish_secs: u64,

    /// Safety cap (seconds) for any single simulated match runner.
    #[arg(
        long,
        env = "CROSSWINDS_SIM_MAX_MATCH_SECS",
        default_value_t = 300,
        value_parser = clap::value_parser!(u64).range(60..=900)
    )]
    max_match_secs: u64,

    /// Milliseconds between initial player joins so multiple matches form together.
    #[arg(long, env = "CROSSWINDS_SIM_STARTUP_STAGGER_MS", default_value_t = 20)]
    startup_stagger_ms: u64,

    /// Milliseconds between `/v1/queue` status polls while waiting for a match.
    #[arg(
        long,
        env = "CROSSWINDS_SIM_POLL_MS",
        default_value_t = 500,
        value_parser = clap::value_parser!(u64).range(50..=5000)
    )]
    poll_ms: u64,

    /// Maximum random jitter (milliseconds) before accepting a ready check.
    #[arg(long, env = "CROSSWINDS_SIM_READY_JITTER_MS", default_value_t = 450)]
    ready_jitter_ms: u64,

    /// Minimum seconds a player rests after a match finishes before re-queueing.
    #[arg(long, env = "CROSSWINDS_SIM_REQUEUE_MIN_SECS", default_value_t = 2)]
    requeue_min_secs: u64,

    /// Maximum seconds a player rests after a match finishes before re-queueing.
    #[arg(long, env = "CROSSWINDS_SIM_REQUEUE_MAX_SECS", default_value_t = 6)]
    requeue_max_secs: u64,

    /// Only seed the database and exit without queueing.
    #[arg(long)]
    seed_only: bool,
}

#[derive(Default)]
struct FleetCounters {
    searching: AtomicUsize,
    ready_check: AtomicUsize,
    in_match: AtomicUsize,
}

struct DuoParty {
    pending: Mutex<Option<String>>,
    notify: Notify,
}

impl DuoParty {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            pending: Mutex::new(None),
            notify: Notify::new(),
        })
    }

    async fn next_party_code(&self) -> Option<String> {
        let mut guard = self.pending.lock().await;
        if let Some(code) = guard.take() {
            self.notify.notify_waiters();
            return Some(code);
        }
        let fresh = format!("2-{}", Uuid::new_v4());
        *guard = Some(fresh.clone());
        drop(guard);
        if tokio::time::timeout(Duration::from_secs(12), self.notify.notified())
            .await
            .is_ok()
        {
            return Some(fresh);
        }
        let mut guard = self.pending.lock().await;
        if guard.as_deref() == Some(fresh.as_str()) {
            *guard = None;
            None
        } else {
            Some(fresh)
        }
    }
}

struct HttpClient {
    base_url: String,
    agent: ureq::Agent,
}

impl HttpClient {
    fn new(base_url: String) -> Self {
        let trimmed = base_url.trim_end_matches('/').to_owned();
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(8)))
            .max_redirects(0)
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            base_url: trimmed,
            agent,
        }
    }

    async fn ping(&self) -> bool {
        let agent = self.agent.clone();
        let url = format!("{}/v1/ping", self.base_url);
        tokio::task::spawn_blocking(move || {
            agent
                .get(&url)
                .call()
                .is_ok_and(|resp| resp.status().is_success())
        })
        .await
        .unwrap_or(false)
    }

    async fn queue_status(&self, bearer: &str) -> Result<QueueStatus, String> {
        let agent = self.agent.clone();
        let url = format!("{}/v1/queue", self.base_url);
        let auth = format!("Bearer {bearer}");
        tokio::task::spawn_blocking(move || {
            let mut req = agent.get(&url).header("Authorization", &auth);
            for (k, v) in TraceHeaders::from_context(&Context::current()) {
                req = req.header(&k, &v);
            }
            let mut resp = req.call().map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("GET /v1/queue returned {}", resp.status()));
            }
            resp.body_mut().read_json().map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())?
    }

    async fn join_queue(&self, bearer: &str, entry: QueueEntry) -> Result<QueueStatus, String> {
        let span = Operation::at(
            "sim.queue.join",
            SpanKind::Client,
            &Context::current(),
            std::time::SystemTime::now(),
        );
        let context = span.context();
        let agent = self.agent.clone();
        let url = format!("{}/v1/queue", self.base_url);
        let auth = format!("Bearer {bearer}");
        let result = tokio::task::spawn_blocking(move || {
            let mut req = agent.post(&url).header("Authorization", &auth);
            for (k, v) in TraceHeaders::from_context(&context) {
                req = req.header(&k, &v);
            }
            let mut resp = req.send_json(&entry).map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("POST /v1/queue returned {}", resp.status()));
            }
            resp.body_mut().read_json().map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())?;
        span.finish(if result.is_ok() { "ok" } else { "failed" }, None);
        result
    }

    async fn answer_ready(
        &self,
        bearer: &str,
        match_id: String,
        accept: bool,
    ) -> Result<QueueStatus, String> {
        let span = Operation::at(
            "sim.queue.ready",
            SpanKind::Client,
            &Context::current(),
            std::time::SystemTime::now(),
        );
        let context = span.context();
        let agent = self.agent.clone();
        let url = format!("{}/v1/ready", self.base_url);
        let auth = format!("Bearer {bearer}");
        let payload = ReadyAnswer { match_id, accept };
        let result = tokio::task::spawn_blocking(move || {
            let mut req = agent.post(&url).header("Authorization", &auth);
            for (k, v) in TraceHeaders::from_context(&context) {
                req = req.header(&k, &v);
            }
            let mut resp = req.send_json(&payload).map_err(|e| e.to_string())?;
            if !resp.status().is_success() {
                return Err(format!("POST /v1/ready returned {}", resp.status()));
            }
            resp.body_mut().read_json().map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())?;
        span.finish(if result.is_ok() { "ok" } else { "failed" }, None);
        result
    }

    async fn cancel_queue(&self, bearer: &str) {
        let agent = self.agent.clone();
        let url = format!("{}/v1/queue", self.base_url);
        let auth = format!("Bearer {bearer}");
        let _ = tokio::task::spawn_blocking(move || {
            let _ = agent.delete(&url).header("Authorization", &auth).call();
        })
        .await;
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum PlayerPhase {
    Idle,
    Searching,
    Ready,
    InMatch,
}

fn transition_counter(counters: &FleetCounters, prev: &mut PlayerPhase, next: PlayerPhase) {
    if *prev == next {
        return;
    }
    match *prev {
        PlayerPhase::Idle => {}
        PlayerPhase::Searching => {
            counters.searching.fetch_sub(1, Ordering::Relaxed);
        }
        PlayerPhase::Ready => {
            counters.ready_check.fetch_sub(1, Ordering::Relaxed);
        }
        PlayerPhase::InMatch => {
            counters.in_match.fetch_sub(1, Ordering::Relaxed);
        }
    }
    match next {
        PlayerPhase::Idle => {}
        PlayerPhase::Searching => {
            counters.searching.fetch_add(1, Ordering::Relaxed);
        }
        PlayerPhase::Ready => {
            counters.ready_check.fetch_add(1, Ordering::Relaxed);
        }
        PlayerPhase::InMatch => {
            counters.in_match.fetch_add(1, Ordering::Relaxed);
        }
    }
    *prev = next;
}

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let cli = Cli::parse();
    let _telemetry = telemetry_config::Telemetry::start("crosswinds-matchmaking-sim");
    logging::init();
    run_async(cli)
}

#[tokio::main]
async fn run_async(cli: Cli) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let player_count = usize::from(cli.players);
    let accounts = if let Some(database_url) = &cli.database_url {
        seed::seed_database_accounts(database_url, player_count).await?
    } else {
        seed::legacy_accounts(player_count)
    };

    if cli.seed_only {
        println!("Seeded {} simulated Crosswinds players.", accounts.len());
        return Ok(());
    }

    let http = Arc::new(HttpClient::new(cli.matchmaker_url.clone()));
    let wait_started = Instant::now();
    while !http.ping().await {
        if wait_started.elapsed() > Duration::from_secs(60) {
            return Err("Matchmaker did not respond to /v1/ping within 60 seconds".into());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }

    let shutdown = Arc::new(AtomicBool::new(false));
    let shutdown_signal = Arc::clone(&shutdown);
    tokio::spawn(async move {
        wait_for_shutdown().await;
        shutdown_signal.store(true, Ordering::Release);
    });

    if let Some(database_url) = cli.database_url.clone() {
        let refresh_accounts = accounts.clone();
        let refresh_shutdown = Arc::clone(&shutdown);
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(4 * 3600));
            interval.tick().await;
            while !refresh_shutdown.load(Ordering::Acquire) {
                interval.tick().await;
                if refresh_shutdown.load(Ordering::Acquire) {
                    break;
                }
                if let Err(error) = seed::extend_sessions(&database_url, &refresh_accounts).await {
                    bevy_log::warn!("Could not extend simulated player sessions: {error}");
                }
            }
        });
    }

    let coordinator = room_runner::RoomCoordinator::new(cli.min_skirmish_secs, cli.max_match_secs);
    let counters = Arc::new(FleetCounters::default());

    let party_pairs = cli.party_pairs.min(accounts.len() / 2);
    let parties: Vec<_> = (0..party_pairs).map(|_| DuoParty::new()).collect();

    bevy_log::info!(
        name: "sim.fleet_started",
        {
            sim.players = accounts.len() as i64,
            sim.party_pairs = party_pairs as i64,
            sim.min_skirmish_secs = cli.min_skirmish_secs as i64,
        },
        "Live matchmaking fleet started"
    );

    let mut handles = Vec::with_capacity(accounts.len());
    for account in accounts {
        let duo = if account.index < party_pairs * 2 {
            Some(Arc::clone(&parties[account.index / 2]))
        } else {
            None
        };
        let http = Arc::clone(&http);
        let coordinator = Arc::clone(&coordinator);
        let counters = Arc::clone(&counters);
        let shutdown = Arc::clone(&shutdown);
        let region = cli.region.clone();
        let startup_delay = Duration::from_millis(cli.startup_stagger_ms * account.index as u64);
        let poll_interval = Duration::from_millis(cli.poll_ms);
        let ready_jitter_ms = cli.ready_jitter_ms;
        let requeue_min = cli.requeue_min_secs;
        let requeue_max = cli.requeue_max_secs.max(requeue_min);

        handles.push(tokio::spawn(async move {
            run_player(
                account,
                duo,
                http,
                coordinator,
                counters,
                shutdown,
                region,
                startup_delay,
                poll_interval,
                ready_jitter_ms,
                requeue_min,
                requeue_max,
            )
            .await;
        }));
    }

    let status_coordinator = Arc::clone(&coordinator);
    let status_counters = Arc::clone(&counters);
    let status_shutdown = Arc::clone(&shutdown);
    let total_players = cli.players;
    let reporter = tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(15));
        interval.tick().await;
        while !status_shutdown.load(Ordering::Acquire) {
            interval.tick().await;
            if status_shutdown.load(Ordering::Acquire) {
                break;
            }
            let active_matches = status_coordinator.active_match_count().await;
            let searching = status_counters.searching.load(Ordering::Relaxed);
            let ready = status_counters.ready_check.load(Ordering::Relaxed);
            let in_match = status_counters.in_match.load(Ordering::Relaxed);
            let (completed, avg_secs) = status_coordinator.completed_stats();
            println!(
                "[matchmaking-sim] players={total_players} active_matches={active_matches} in_match={in_match} ready_check={ready} searching={searching} completed_matches={completed} avg_match_secs={avg_secs:.1}"
            );
        }
    });

    for handle in handles {
        let _ = handle.await;
    }
    reporter.abort();
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn run_player(
    account: seed::SimAccount,
    duo: Option<Arc<DuoParty>>,
    http: Arc<HttpClient>,
    coordinator: Arc<room_runner::RoomCoordinator>,
    counters: Arc<FleetCounters>,
    shutdown: Arc<AtomicBool>,
    region: String,
    startup_delay: Duration,
    poll_interval: Duration,
    ready_jitter_ms: u64,
    requeue_min: u64,
    requeue_max: u64,
) {
    let mut phase = PlayerPhase::Idle;
    let mut round_number = 0u64;

    if !startup_delay.is_zero() {
        tokio::time::sleep(startup_delay).await;
    }

    while !shutdown.load(Ordering::Acquire) {
        let status = match http.queue_status(&account.bearer_token).await {
            Ok(status) => status,
            Err(error) => {
                bevy_log::warn!(
                    "Queue status check failed for {}: {error}",
                    account.display_name
                );
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }
        };

        match status {
            QueueStatus::Idle => {
                transition_counter(&counters, &mut phase, PlayerPhase::Idle);
                let party = match &duo {
                    Some(party) => party.next_party_code().await,
                    None => None,
                };
                if shutdown.load(Ordering::Acquire) {
                    break;
                }
                let entry = account.queue_entry(&region, RoomMode::Campaign, party);
                match http.join_queue(&account.bearer_token, entry).await {
                    Ok(_) => transition_counter(&counters, &mut phase, PlayerPhase::Searching),
                    Err(error) => {
                        bevy_log::warn!("Queue join failed for {}: {error}", account.display_name);
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                }
            }
            QueueStatus::Party { .. }
            | QueueStatus::Searching { .. }
            | QueueStatus::Starting { .. } => {
                transition_counter(&counters, &mut phase, PlayerPhase::Searching);
                tokio::time::sleep(poll_interval).await;
            }
            QueueStatus::Ready {
                match_id,
                you_accepted,
                ..
            } => {
                transition_counter(&counters, &mut phase, PlayerPhase::Ready);
                if !you_accepted {
                    if ready_jitter_ms > 0 {
                        let jitter_ms = 100
                            + ((account.index as u64 * 37 + round_number * 53) % ready_jitter_ms);
                        tokio::time::sleep(Duration::from_millis(jitter_ms)).await;
                    }
                    if let Err(error) = http
                        .answer_ready(&account.bearer_token, match_id, true)
                        .await
                    {
                        bevy_log::warn!(
                            "Ready check answer failed for {}: {error}",
                            account.display_name
                        );
                    }
                } else {
                    tokio::time::sleep(poll_interval).await;
                }
            }
            QueueStatus::Assigned {
                mode,
                match_id,
                seat,
                invitation,
                ..
            } => {
                transition_counter(&counters, &mut phase, PlayerPhase::InMatch);
                let mut done_rx = coordinator
                    .join_assigned_match(
                        match_id.clone(),
                        mode,
                        room_runner::SeatAssignment { seat, invitation },
                    )
                    .await;
                while done_rx.borrow().is_none() {
                    if shutdown.load(Ordering::Acquire) {
                        break;
                    }
                    if done_rx.changed().await.is_err() {
                        break;
                    }
                }
                transition_counter(&counters, &mut phase, PlayerPhase::Idle);
                round_number += 1;

                // Wait for matchmaker to persist the result and clear our ticket before re-queueing.
                let clear_deadline = Instant::now() + Duration::from_secs(20);
                while !shutdown.load(Ordering::Acquire) && Instant::now() < clear_deadline {
                    if matches!(
                        http.queue_status(&account.bearer_token).await,
                        Ok(QueueStatus::Idle)
                    ) {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }

                let span = requeue_max.saturating_sub(requeue_min) + 1;
                let pause_secs =
                    requeue_min + ((account.index as u64 * 17 + round_number * 29) % span);
                tokio::time::sleep(Duration::from_secs(pause_secs)).await;
            }
        }
    }

    if phase != PlayerPhase::InMatch {
        http.cancel_queue(&account.bearer_token).await;
    }
    transition_counter(&counters, &mut phase, PlayerPhase::Idle);
}

async fn wait_for_shutdown() {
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
