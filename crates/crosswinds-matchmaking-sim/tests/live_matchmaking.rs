//! Fast end-to-end live matchmaking integration test.
//!
//! Not run by default (`#[ignore]`). Spins up an isolated schema in Compose
//! `crosswinds_test`, starts `crosswinds-matchmaker` and `crosswinds-matchmaking-sim`
//! with 48 seeded players, and asserts as soon as all 48 players are live across
//! 4 concurrent 5v5 Campaign games actively ticking in `RoomPhase::Playing`
//! (40 players in-game + 8 actively searching in queue, zero canceled rooms).
//!
//! Run with Compose PostgreSQL up (`docker compose up -d --wait postgres`):
//! ```sh
//! make test-matchmaking-extensive
//! ```
//! or directly:
//! ```sh
//! cargo build --locked -p crosswinds-matchmaker -p crosswinds-server
//! env -u DATABASE_URL CROSSWINDS_DATABASE_NAME=crosswinds_test \
//!   cargo test --locked -p crosswinds-matchmaking-sim --test live_matchmaking -- --ignored --nocapture
//! ```

use std::{
    fs,
    net::{TcpListener, UdpSocket},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use uuid::Uuid;

const TEST_DATABASE: &str = "crosswinds_test";
const DEFAULT_POSTGRES_PORT: u16 = 55432;
const EXPECTED_PLAYERS: usize = 48;
const REQUIRED_CONCURRENT_GAMES: usize = 4;
const UDP_PORT_COUNT: u16 = 16;

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let rooms = self.0.join("rooms");
        if let Ok(entries) = fs::read_dir(&rooms) {
            let mut signaled = false;
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    let _ = fs::write(path.join(crosswinds_protocol::ROOM_CANCEL_FILE), []);
                    signaled = true;
                }
            }
            if signaled {
                // Give managed crosswinds-server processes one heartbeat tick to see `canceled`
                // and exit cleanly before removing the directory.
                std::thread::sleep(Duration::from_millis(1200));
            }
        }
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn check_test_database_env() -> Result<u16, String> {
    for variable in ["CROSSWINDS_DATABASE_NAME", "PGDATABASE"] {
        if let Some(value) = std::env::var_os(variable)
            && value != TEST_DATABASE
        {
            return Err(format!(
                "{variable} must be {TEST_DATABASE} for database tests"
            ));
        }
    }
    if std::env::var_os("DATABASE_URL").is_some() {
        return Err(
            "Unset DATABASE_URL before running database tests; tests use Compose crosswinds_test"
                .into(),
        );
    }
    match std::env::var("CROSSWINDS_TEST_POSTGRES_PORT") {
        Ok(value) => value
            .parse::<u16>()
            .ok()
            .filter(|&port| port != 0)
            .ok_or_else(|| "CROSSWINDS_TEST_POSTGRES_PORT must be a valid TCP port".into()),
        Err(std::env::VarError::NotPresent) => Ok(DEFAULT_POSTGRES_PORT),
        Err(error) => Err(error.to_string()),
    }
}

fn sibling_binary(name: &str) -> PathBuf {
    let sim_bin = Path::new(env!("CARGO_BIN_EXE_crosswinds-matchmaking-sim"));
    let dir = sim_bin
        .parent()
        .expect("simulator binary has parent directory");
    let candidate = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    assert!(
        candidate.is_file(),
        "Missing sibling binary {}. Build it first with: cargo build --locked -p crosswinds-matchmaker -p crosswinds-server",
        candidate.display()
    );
    candidate
}

fn reserve_free_tcp_port() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind ephemeral TCP port");
    listener.local_addr().expect("TCP local addr").port()
}

fn find_free_udp_range(count: u16) -> (u16, u16) {
    let mut base = 16_000u16;
    while base <= 28_000 {
        let mut sockets = Vec::with_capacity(usize::from(count));
        let mut all_free = true;
        for offset in 0..count {
            match UdpSocket::bind(("127.0.0.1", base + offset)) {
                Ok(sock) => sockets.push(sock),
                Err(_) => {
                    all_free = false;
                    break;
                }
            }
        }
        if all_free {
            drop(sockets);
            return (base, base + count - 1);
        }
        base += count;
    }
    panic!("Could not find {count} contiguous free UDP ports");
}

async fn connect_pg(url: &str) -> tokio_postgres::Client {
    let (client, connection) = tokio_postgres::connect(url, tokio_postgres::NoTls)
        .await
        .expect("connect to Compose crosswinds_test PostgreSQL (is `docker compose up -d --wait postgres` running?)");
    tokio::spawn(async move {
        let _ = connection.await;
    });
    client
}

async fn wait_for_matchmaker_ping(url: &str, matchmaker: &mut ChildGuard) {
    let ping_url = format!("{url}/v1/ping");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(2)))
        .http_status_as_error(false)
        .build()
        .into();
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        if let Some(status) = matchmaker.0.try_wait().expect("poll matchmaker") {
            panic!("crosswinds-matchmaker exited before becoming ready: {status}");
        }
        let ok = {
            let agent = agent.clone();
            let ping_url = ping_url.clone();
            tokio::task::spawn_blocking(move || {
                agent
                    .get(&ping_url)
                    .call()
                    .is_ok_and(|resp| resp.status().is_success())
            })
            .await
            .unwrap_or(false)
        };
        if ok {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("crosswinds-matchmaker did not answer /v1/ping within 20s");
}

#[tokio::test]
#[ignore = "runs a 48-player live matchmaking test verifying 4 concurrent 5v5 Campaign games enter Playing against Compose PostgreSQL"]
async fn postgres_live_matchmaking_launches_four_concurrent_games_for_48_players() {
    let pg_port = check_test_database_env().expect("valid test database configuration");
    let matchmaker_bin = sibling_binary("crosswinds-matchmaker");
    let server_bin = sibling_binary("crosswinds-server");
    let sim_bin = PathBuf::from(env!("CARGO_BIN_EXE_crosswinds-matchmaking-sim"));

    let schema = format!("sim_live_{}", Uuid::new_v4().simple());
    let base_url = format!(
        "postgres://crosswinds_test:crosswinds-test-local@127.0.0.1:{pg_port}/{TEST_DATABASE}"
    );
    let schema_url = format!("{base_url}?options=-c%20search_path%3D{schema}");

    let admin = connect_pg(&base_url).await;
    admin
        .batch_execute(&format!("CREATE SCHEMA {schema}"))
        .await
        .expect("create isolated test schema");

    let result = tokio::spawn(async move {
        let started = Instant::now();
        let http_port = reserve_free_tcp_port();
        let (first_udp, last_udp) = find_free_udp_range(UDP_PORT_COUNT);
        let temp_dir = TempDirGuard(
            std::env::temp_dir().join(format!("crosswinds-live-sim-{}", Uuid::new_v4().simple())),
        );
        let room_dir = temp_dir.0.join("rooms");
        fs::create_dir_all(&room_dir).expect("create temp room dir");

        let matchmaker_url = format!("http://127.0.0.1:{http_port}");
        let regions_path = temp_dir.0.join("regions.json");
        let regions_json = serde_json::json!([
            {
                "name": "local",
                "probe": format!("{matchmaker_url}/v1/ping"),
                "bind_ip": "127.0.0.1",
                "public_ip": "127.0.0.1",
                "first_port": first_udp,
                "last_port": last_udp,
            }
        ]);
        fs::write(
            &regions_path,
            serde_json::to_vec_pretty(&regions_json).expect("serialize regions.json"),
        )
        .expect("write regions.json");

        let mut matchmaker = ChildGuard(
            Command::new(&matchmaker_bin)
                .env_remove("DATABASE_URL")
                .env_remove("CROSSWINDS_PLAYFAB_TITLE_ID")
                .env_remove("CROSSWINDS_PLAYFAB_SECRET_KEY")
                .arg("serve")
                .args(["--database-url", &schema_url])
                .args(["--bind", &format!("127.0.0.1:{http_port}")])
                .arg("--regions")
                .arg(&regions_path)
                .arg("--server")
                .arg(&server_bin)
                .arg("--room-dir")
                .arg(&room_dir)
                .arg("--allow-legacy-credentials")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn crosswinds-matchmaker"),
        );

        wait_for_matchmaker_ping(&matchmaker_url, &mut matchmaker).await;

        let mut simulator = ChildGuard(
            Command::new(&sim_bin)
                .env_remove("DATABASE_URL")
                .args(["--matchmaker-url", &matchmaker_url])
                .args(["--database-url", &schema_url])
                .args(["--players", &EXPECTED_PLAYERS.to_string()])
                .args(["--party-pairs", "4"])
                .args(["--region", "local"])
                .args(["--startup-stagger-ms", "0"])
                .args(["--poll-ms", "250"])
                .args(["--ready-jitter-ms", "0"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn crosswinds-matchmaking-sim"),
        );

        let db = connect_pg(&schema_url).await;
        let deadline = started + Duration::from_secs(30);
        let mut assigned_ids: Vec<Uuid> = Vec::new();
        let mut playing_rooms = 0usize;
        let mut queued_players = 0i64;
        let mut assigned_players = 0i64;

        while Instant::now() < deadline {
            if let Some(status) = matchmaker.0.try_wait().expect("poll matchmaker") {
                panic!("crosswinds-matchmaker exited unexpectedly: {status}");
            }
            if let Some(status) = simulator.0.try_wait().expect("poll simulator") {
                panic!("crosswinds-matchmaking-sim exited unexpectedly: {status}");
            }

            let rows = db
                .query(
                    "SELECT id FROM reservations WHERE state = 'assigned' AND port IS NOT NULL",
                    &[],
                )
                .await
                .expect("query assigned reservations");
            assigned_ids = rows.into_iter().map(|row| row.get::<_, Uuid>(0)).collect();

            playing_rooms = assigned_ids
                .iter()
                .filter(|id| {
                    fs::read_to_string(room_dir.join(id.to_string()).join("heartbeat"))
                        .is_ok_and(|content| content == "playing")
                })
                .count();

            let queue_row = db
                .query_one(
                    "SELECT count(*)::bigint, count(*) FILTER (WHERE reservation_id IS NOT NULL)::bigint FROM queue_players",
                    &[],
                )
                .await
                .expect("query queue_players");
            queued_players = queue_row.get(0);
            assigned_players = queue_row.get(1);

            if playing_rooms >= REQUIRED_CONCURRENT_GAMES
                && queued_players == EXPECTED_PLAYERS as i64
                && assigned_players == (REQUIRED_CONCURRENT_GAMES * 10) as i64
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }

        let player_count: i64 = db
            .query_one("SELECT count(*) FROM players", &[])
            .await
            .expect("query players count")
            .get(0);
        let session_count: i64 = db
            .query_one("SELECT count(*) FROM account_sessions", &[])
            .await
            .expect("query account_sessions count")
            .get(0);
        let distinct_ports: i64 = db
            .query_one(
                "SELECT count(DISTINCT port) FROM reservations WHERE state = 'assigned'",
                &[],
            )
            .await
            .expect("query distinct assigned ports")
            .get(0);
        let canceled_rooms: i64 = db
            .query_one(
                "SELECT count(*) FROM reservations WHERE state = 'canceled'",
                &[],
            )
            .await
            .expect("query canceled reservations")
            .get(0);

        eprintln!(
            "live matchmaking test passed in {:.2}s: players={player_count} sessions={session_count} queued={queued_players} in_game={assigned_players} playing_rooms={playing_rooms} distinct_ports={distinct_ports} canceled={canceled_rooms}",
            started.elapsed().as_secs_f64()
        );

        assert_eq!(
            player_count, EXPECTED_PLAYERS as i64,
            "expected all {EXPECTED_PLAYERS} simulated players to be seeded"
        );
        assert_eq!(
            session_count, EXPECTED_PLAYERS as i64,
            "expected active sessions for all {EXPECTED_PLAYERS} simulated players"
        );
        assert_eq!(
            queued_players, EXPECTED_PLAYERS as i64,
            "expected all {EXPECTED_PLAYERS} players active in matchmaking"
        );
        assert_eq!(
            assigned_ids.len(),
            REQUIRED_CONCURRENT_GAMES,
            "expected {REQUIRED_CONCURRENT_GAMES} concurrent assigned games"
        );
        assert_eq!(
            distinct_ports, REQUIRED_CONCURRENT_GAMES as i64,
            "expected each concurrent room to lease a distinct UDP port"
        );
        assert_eq!(
            assigned_players,
            (REQUIRED_CONCURRENT_GAMES * 10) as i64,
            "expected 40 seats assigned across the 4 concurrent 5v5 games"
        );
        assert_eq!(
            playing_rooms, REQUIRED_CONCURRENT_GAMES,
            "expected all {REQUIRED_CONCURRENT_GAMES} concurrent rooms to reach live Playing state"
        );
        assert_eq!(
            canceled_rooms, 0,
            "expected zero canceled rooms during concurrent launch"
        );

        // Tear down simulator, matchmaker, and managed room processes cleanly.
        drop(simulator);
        drop(matchmaker);
        drop(temp_dir);
    })
    .await;

    let cleanup = admin
        .batch_execute(&format!("DROP SCHEMA IF EXISTS {schema} CASCADE"))
        .await;
    cleanup.expect("drop isolated test schema");
    if let Err(err) = result {
        if err.is_panic() {
            std::panic::resume_unwind(err.into_panic());
        }
        panic!("live matchmaking integration test task failed: {err}");
    }
}
