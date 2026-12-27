//! End-to-end live matchmaking integration test.
//!
//! Not run by default (`#[ignore]`). Spins up an isolated schema in Compose
//! `crosswinds_test`, starts `crosswinds-matchmaker` and `crosswinds-matchmaking-sim`
//! with 48 seeded players, and asserts that:
//! - all 48 players are seeded with durable accounts and sessions,
//! - at least 4 concurrent 5v5 Campaign games (`state = 'assigned'`) run simultaneously,
//! - all 4+ games run for at least 30 seconds and finish cleanly with persisted results,
//!   combat stats, bridge stories, ladder standings, and role ratings.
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
const REQUIRED_CONCURRENT_GAMES: i64 = 4;
const MIN_GAME_SECONDS: i64 = 30;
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
    let deadline = Instant::now() + Duration::from_secs(30);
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
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    panic!("crosswinds-matchmaker did not answer /v1/ping within 30s");
}

#[tokio::test]
#[ignore = "runs a 48-player live matchmaking soak with 4 concurrent 5v5 Campaign games (30s+ each) against Compose PostgreSQL"]
async fn postgres_live_matchmaking_runs_four_concurrent_games_for_30s_plus() {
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
                .stderr(Stdio::inherit())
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
                .args(["--min-skirmish-secs", "20"])
                .args(["--max-match-secs", "240"])
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit())
                .spawn()
                .expect("spawn crosswinds-matchmaking-sim"),
        );

        let db = connect_pg(&schema_url).await;
        let started = Instant::now();
        let deadline = started + Duration::from_secs(240);
        let mut peak_concurrent_assigned = 0i64;
        let mut finished_matches = 0i64;

        while Instant::now() < deadline {
            if let Some(status) = matchmaker.0.try_wait().expect("poll matchmaker") {
                panic!("crosswinds-matchmaker exited unexpectedly: {status}");
            }
            if let Some(status) = simulator.0.try_wait().expect("poll simulator") {
                panic!("crosswinds-matchmaking-sim exited unexpectedly: {status}");
            }

            let assigned: i64 = db
                .query_one(
                    "SELECT count(*) FROM reservations WHERE state = 'assigned'",
                    &[],
                )
                .await
                .expect("query assigned reservations")
                .get(0);
            if assigned > peak_concurrent_assigned {
                peak_concurrent_assigned = assigned;
            }

            finished_matches = db
                .query_one("SELECT count(*) FROM match_results", &[])
                .await
                .expect("query match_results count")
                .get(0);

            if peak_concurrent_assigned >= REQUIRED_CONCURRENT_GAMES
                && finished_matches >= REQUIRED_CONCURRENT_GAMES
            {
                break;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }

        let player_count: i64 = db
            .query_one("SELECT count(*) FROM players", &[])
            .await
            .expect("query players count")
            .get(0);
        let canceled_rooms: i64 = db
            .query_one(
                "SELECT count(*) FROM reservations WHERE state = 'canceled'",
                &[],
            )
            .await
            .expect("query canceled reservations")
            .get(0);
        let combat_summary = db
            .query_one(
                "SELECT count(*)::bigint, coalesce(min(playtime_seconds), 0)::bigint, coalesce(max(playtime_seconds), 0)::bigint, coalesce(sum(kills), 0)::bigint
                 FROM campaign_combat",
                &[],
            )
            .await
            .expect("query campaign_combat summary");
        let combat_rows: i64 = combat_summary.get(0);
        let min_playtime: i64 = combat_summary.get(1);
        let max_playtime: i64 = combat_summary.get(2);
        let total_kills: i64 = combat_summary.get(3);

        let bridge_matches: i64 = db
            .query_one(
                "SELECT count(*) FROM match_results
                 WHERE map_name = 'Gale Reach'
                   AND jsonb_array_length(coalesce(bridge_story, '[]'::jsonb)) >= 1",
                &[],
            )
            .await
            .expect("query bridge stories")
            .get(0);
        let standings_count: i64 = db
            .query_one(
                "SELECT count(*) FROM campaign_standings WHERE wins + losses >= 1",
                &[],
            )
            .await
            .expect("query campaign_standings")
            .get(0);
        let role_ratings_count: i64 = db
            .query_one("SELECT count(*) FROM player_role_ratings", &[])
            .await
            .expect("query player_role_ratings")
            .get(0);

        eprintln!(
            "live matchmaking test summary: elapsed={:.1}s players={player_count} peak_concurrent={peak_concurrent_assigned} finished={finished_matches} canceled={canceled_rooms} combat_rows={combat_rows} playtime={min_playtime}..{max_playtime}s kills={total_kills} standings={standings_count} role_ratings={role_ratings_count}",
            started.elapsed().as_secs_f64()
        );

        assert_eq!(
            player_count, EXPECTED_PLAYERS as i64,
            "expected all {EXPECTED_PLAYERS} simulated players to be seeded"
        );
        assert!(
            peak_concurrent_assigned >= REQUIRED_CONCURRENT_GAMES,
            "expected at least {REQUIRED_CONCURRENT_GAMES} concurrent assigned games, observed {peak_concurrent_assigned}"
        );
        assert!(
            finished_matches >= REQUIRED_CONCURRENT_GAMES,
            "expected at least {REQUIRED_CONCURRENT_GAMES} completed matches within 240s, observed {finished_matches}"
        );
        assert_eq!(
            canceled_rooms, 0,
            "expected zero canceled rooms during the live soak"
        );
        assert_eq!(
            combat_rows,
            finished_matches * 10,
            "expected 10 combat rows per completed match"
        );
        assert!(
            min_playtime >= MIN_GAME_SECONDS,
            "expected every completed match to run at least {MIN_GAME_SECONDS}s, shortest was {min_playtime}s"
        );
        assert_eq!(
            bridge_matches, finished_matches,
            "expected every completed Gale Reach match to record a Storm Anchor bridge opening"
        );
        assert!(
            standings_count >= REQUIRED_CONCURRENT_GAMES * 10,
            "expected at least 40 players with recorded ladder standings, got {standings_count}"
        );
        assert!(
            role_ratings_count >= REQUIRED_CONCURRENT_GAMES * 10,
            "expected at least 40 player role rating rows, got {role_ratings_count}"
        );

        // Shut down child processes cleanly before schema teardown.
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
