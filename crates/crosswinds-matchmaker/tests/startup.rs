use std::process::Command;

use uuid::Uuid;

#[test]
fn serve_checks_account_configuration_before_opening_resources() {
    let missing_regions = std::env::temp_dir().join(format!("crosswinds-{}.json", Uuid::new_v4()));
    let legacy_only = if cfg!(debug_assertions) {
        "kind: NotFound"
    } else {
        "Running without PlayFab requires a debug build"
    };
    for (title, secret, legacy, expected) in [
        (None, None, false, "Set CROSSWINDS_PLAYFAB_TITLE_ID"),
        (None, None, true, legacy_only),
        (Some("A42"), Some("test-key"), false, "kind: NotFound"),
        (Some("A42"), Some("test-key"), true, "kind: NotFound"),
        (
            Some("A42"),
            None,
            true,
            "Configure both a valid PlayFab title ID",
        ),
        (
            None,
            Some("test-key"),
            false,
            "Configure both a valid PlayFab title ID",
        ),
        (
            Some("A42"),
            Some(""),
            true,
            "Configure both a valid PlayFab title ID",
        ),
        (
            Some("bad/title"),
            Some("test-key"),
            true,
            "Configure both a valid PlayFab title ID",
        ),
    ] {
        // Every invocation exits before opening a database connection or listener.
        let mut command = Command::new(env!("CARGO_BIN_EXE_crosswinds-matchmaker"));
        command
            .env_remove("CROSSWINDS_PLAYFAB_TITLE_ID")
            .env_remove("CROSSWINDS_PLAYFAB_SECRET_KEY")
            .env_remove("CROSSWINDS_ALLOW_LEGACY_CREDENTIALS")
            .args(["serve", "--database-url", "invalid", "--regions"])
            .arg(&missing_regions)
            .args(["--server", ".", "--room-dir", "."]);
        if let Some(title) = title {
            command.env("CROSSWINDS_PLAYFAB_TITLE_ID", title);
        }
        if let Some(secret) = secret {
            command.env("CROSSWINDS_PLAYFAB_SECRET_KEY", secret);
        }
        if legacy {
            command.arg("--allow-legacy-credentials");
        }
        let output = command.output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success() && stderr.contains(expected),
            "legacy={legacy}, title={title:?}, key present={}, expected {expected:?}, got {stderr}",
            secret.is_some(),
        );
    }
}

async fn isolated_empty_schema_pool() -> (
    crosswinds_matchmaker::db_exec::DbPool,
    crosswinds_matchmaker::db_exec::DbPool,
    String,
) {
    let schema = format!("sqlx_upgrade_{}", Uuid::new_v4().simple());
    let base_url =
        "postgres://crosswinds_test:crosswinds-test-local@127.0.0.1:55432/crosswinds_test";
    let admin = crosswinds_matchmaker::db_exec::pool_from_url(base_url).unwrap();
    let admin_client = admin.get().await.unwrap();
    admin_client
        .batch_execute(&format!("CREATE SCHEMA {schema}"))
        .await
        .unwrap();
    drop(admin_client);

    let mut config = deadpool_postgres::Config::new();
    config.host = Some("127.0.0.1".into());
    config.port = Some(55432);
    config.user = Some("crosswinds_test".into());
    config.password = Some("crosswinds-test-local".into());
    config.dbname = Some("crosswinds_test".into());
    config.options = Some(format!("-c search_path={schema}"));
    let pool = config
        .create_pool(
            Some(deadpool_postgres::Runtime::Tokio1),
            tokio_postgres::NoTls,
        )
        .unwrap();
    (admin, pool, schema)
}

async fn seed_sqlx_ledger(
    pool: &crosswinds_matchmaker::db_exec::DbPool,
    migrations: &[(&str, &str)],
) {
    let mut client = pool.get().await.unwrap();
    let tx = client.transaction().await.unwrap();
    tx.batch_execute(
        "CREATE TABLE _sqlx_migrations (
            version bigint PRIMARY KEY,
            description text NOT NULL,
            installed_on timestamptz NOT NULL DEFAULT now(),
            success boolean NOT NULL,
            checksum bytea NOT NULL,
            execution_time bigint NOT NULL
        );",
    )
    .await
    .unwrap();
    for &(filename, sql) in migrations {
        let (version_str, rest) = filename.split_once('_').unwrap();
        let version: i64 = version_str.parse().unwrap();
        let description = rest.strip_suffix(".sql").unwrap().replace('_', " ");
        let checksum = [0xABu8; 48];
        tx.batch_execute(sql).await.unwrap();
        tx.execute(
            "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
             VALUES ($1, $2, true, $3, 0)",
            &[&version, &description, &checksum.as_slice()],
        )
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn postgres_migrate_upgrades_populated_sqlx_database() {
    use crosswinds_matchmaker::db_exec::{self, MIGRATIONS};

    let (admin, pool, schema) = isolated_empty_schema_pool().await;
    // Simulate a database created by the old SQLx binary with all 17 migrations applied.
    seed_sqlx_ledger(&pool, MIGRATIONS).await;
    let player_id = Uuid::new_v4();
    let credential = blake3::hash(player_id.as_bytes());
    let client = pool.get().await.unwrap();
    client
        .execute(
            "INSERT INTO players (id, credential, rating) VALUES ($1, $2, 42.5)",
            &[&player_id, &credential.as_bytes().as_slice()],
        )
        .await
        .unwrap();
    let original_checksums: Vec<(i64, Vec<u8>)> = client
        .query(
            "SELECT version, checksum FROM _sqlx_migrations ORDER BY version",
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .map(|row| (row.get(0), row.get(1)))
        .collect();
    drop(client);

    // Run new migrator twice (upgrade + idempotency).
    db_exec::migrate(&pool).await.unwrap();
    db_exec::migrate(&pool).await.unwrap();

    let client = pool.get().await.unwrap();
    let rating: f64 = client
        .query_one("SELECT rating FROM players WHERE id = $1", &[&player_id])
        .await
        .unwrap()
        .get(0);
    assert_eq!(rating, 42.5);
    let imported: i64 = client
        .query_one("SELECT count(*) FROM _crosswinds_migrations", &[])
        .await
        .unwrap()
        .get(0);
    assert_eq!(imported, MIGRATIONS.len() as i64);
    let after_checksums: Vec<(i64, Vec<u8>)> = client
        .query(
            "SELECT version, checksum FROM _sqlx_migrations ORDER BY version",
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .map(|row| (row.get(0), row.get(1)))
        .collect();
    assert_eq!(after_checksums, original_checksums);
    drop(client);

    // Cleanup isolated schema.
    pool.close();
    admin
        .get()
        .await
        .unwrap()
        .batch_execute(&format!("DROP SCHEMA {schema} CASCADE"))
        .await
        .unwrap();
    admin.close();
}

#[tokio::test]
async fn postgres_migrate_rejects_bad_sqlx_ledger() {
    use crosswinds_matchmaker::db_exec::{self, MIGRATIONS};

    let (admin, pool, schema) = isolated_empty_schema_pool().await;
    seed_sqlx_ledger(&pool, &MIGRATIONS[..1]).await;
    let client = pool.get().await.unwrap();
    client
        .execute(
            "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
             VALUES (999999, 'unknown', true, $1, 0)",
            &[&vec![0u8; 48].as_slice()],
        )
        .await
        .unwrap();
    drop(client);

    let err = db_exec::migrate(&pool).await.unwrap_err();
    assert!(
        err.to_string().contains("Unknown SQLx migration version"),
        "unexpected error: {err}"
    );
    let client = pool.get().await.unwrap();
    let table_exists: bool = client
        .query_one(
            "SELECT to_regclass('_crosswinds_migrations') IS NOT NULL",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert!(!table_exists, "transaction should have rolled back");

    // Failed (dirty) SQLx migration must also fail closed.
    client
        .execute("DELETE FROM _sqlx_migrations WHERE version = 999999", &[])
        .await
        .unwrap();
    client
        .execute(
            "UPDATE _sqlx_migrations SET success = false WHERE version = 1",
            &[],
        )
        .await
        .unwrap();
    drop(client);
    let err = db_exec::migrate(&pool).await.unwrap_err();
    assert!(
        err.to_string().contains("did not succeed"),
        "unexpected error: {err}"
    );

    pool.close();
    admin
        .get()
        .await
        .unwrap()
        .batch_execute(&format!("DROP SCHEMA {schema} CASCADE"))
        .await
        .unwrap();
    admin.close();
}
