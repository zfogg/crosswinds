use std::{fmt, future::Future, sync::OnceLock, time::Duration};

use gotel::{opentelemetry::Context, tracers::tokio_postgres::Tracer};

pub type DbPool = deadpool_postgres::Pool;
pub type DbClient = deadpool_postgres::Client;
pub type DbTx<'a> = deadpool_postgres::Transaction<'a>;
pub type DbResult<T> = Result<T, DbError>;
pub type PgResult<T> = Result<T, tokio_postgres::Error>;

#[derive(Debug)]
pub enum DbError {
    Postgres(tokio_postgres::Error),
    Pool(deadpool_postgres::PoolError),
    Io(std::io::Error),
    InvalidData(String),
}

impl DbError {
    pub fn as_db_error(&self) -> Option<&tokio_postgres::error::DbError> {
        match self {
            Self::Postgres(err) => err.as_db_error(),
            Self::Pool(deadpool_postgres::PoolError::Backend(err)) => err.as_db_error(),
            Self::Pool(_) | Self::Io(_) | Self::InvalidData(_) => None,
        }
    }

    pub fn code(&self) -> Option<&tokio_postgres::error::SqlState> {
        self.as_db_error().map(|err| err.code())
    }

    pub fn is_closed(&self) -> bool {
        match self {
            Self::Postgres(err) => err.is_closed(),
            Self::Pool(deadpool_postgres::PoolError::Closed) => true,
            Self::Pool(deadpool_postgres::PoolError::Backend(err)) => err.is_closed(),
            Self::Pool(_) | Self::Io(_) | Self::InvalidData(_) => false,
        }
    }

    pub fn is_timeout(&self) -> bool {
        matches!(self, Self::Pool(deadpool_postgres::PoolError::Timeout(_)))
    }
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Postgres(err) => fmt::Display::fmt(err, f),
            Self::Pool(err) => fmt::Display::fmt(err, f),
            Self::Io(err) => fmt::Display::fmt(err, f),
            Self::InvalidData(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for DbError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Postgres(err) => Some(err),
            Self::Pool(err) => Some(err),
            Self::Io(err) => Some(err),
            Self::InvalidData(_) => None,
        }
    }
}

impl From<tokio_postgres::Error> for DbError {
    fn from(err: tokio_postgres::Error) -> Self {
        Self::Postgres(err)
    }
}

impl From<deadpool_postgres::PoolError> for DbError {
    fn from(err: deadpool_postgres::PoolError) -> Self {
        Self::Pool(err)
    }
}

impl From<std::io::Error> for DbError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

static DB_TRACER: OnceLock<Tracer> = OnceLock::new();

pub fn init_tracer(app: &gotel::Application, namespace: &str) -> Result<(), gotel::NamingError> {
    let tracer = Tracer::new(app, "storage.postgres", namespace)?;
    let _ = DB_TRACER.set(tracer);
    Ok(())
}

pub fn init_tracer_with_server(
    app: &gotel::Application,
    namespace: &str,
    host: Option<String>,
    port: Option<u16>,
) -> Result<(), gotel::NamingError> {
    let mut tracer = Tracer::new(app, "storage.postgres", namespace)?;
    if let (Some(host), Some(port)) = (host, port) {
        tracer = tracer.with_server(host, port);
    }
    let _ = DB_TRACER.set(tracer);
    Ok(())
}

fn tracer() -> Option<&'static Tracer> {
    if let Some(tracer) = DB_TRACER.get() {
        return Some(tracer);
    }
    let app = gotel::process::application()?;
    let tracer = match Tracer::new(app, "storage.postgres", "matchmaker") {
        Ok(tracer) => tracer,
        Err(err) => {
            bevy_log::warn!("Failed to initialize PostgreSQL telemetry tracer: {err}");
            return None;
        }
    };
    let _ = DB_TRACER.set(tracer);
    DB_TRACER.get()
}

const POOL_WAIT_TIMEOUT: Duration = Duration::from_secs(5);
const POOL_CREATE_TIMEOUT: Duration = Duration::from_secs(5);
const POOL_RECYCLE_TIMEOUT: Duration = Duration::from_secs(5);

fn build_pool(
    url: &str,
    max_size: Option<usize>,
) -> Result<DbPool, Box<dyn std::error::Error + Send + Sync>> {
    let config: tokio_postgres::Config = url.parse()?;
    if config.get_ssl_mode() == tokio_postgres::config::SslMode::Require {
        return Err(
            "PostgreSQL TLS (sslmode=require) is not supported without a TLS connector configured"
                .into(),
        );
    }
    let mgr_config = deadpool_postgres::ManagerConfig {
        recycling_method: deadpool_postgres::RecyclingMethod::Fast,
    };
    let mgr = deadpool_postgres::Manager::from_config(config, tokio_postgres::NoTls, mgr_config);
    let timeouts = deadpool_postgres::Timeouts {
        wait: Some(POOL_WAIT_TIMEOUT),
        create: Some(POOL_CREATE_TIMEOUT),
        recycle: Some(POOL_RECYCLE_TIMEOUT),
    };
    let mut builder = deadpool_postgres::Pool::builder(mgr)
        .runtime(deadpool_postgres::Runtime::Tokio1)
        .timeouts(timeouts);
    if let Some(max_size) = max_size {
        builder = builder.max_size(max_size);
    }
    let pool = builder.build()?;
    Ok(pool)
}

pub fn pool_from_url(url: &str) -> Result<DbPool, Box<dyn std::error::Error + Send + Sync>> {
    build_pool(url, None)
}

pub fn pool_from_url_with_max_size(
    url: &str,
    max_size: usize,
) -> Result<DbPool, Box<dyn std::error::Error + Send + Sync>> {
    build_pool(url, Some(max_size))
}

pub async fn get_client(pool: &DbPool) -> DbResult<DbClient> {
    pool.get().await.map_err(DbError::Pool)
}

pub const MIGRATIONS: &[(&str, &str)] = &[
    (
        "0001_campaign.sql",
        include_str!("../migrations/0001_campaign.sql"),
    ),
    (
        "0002_accounts.sql",
        include_str!("../migrations/0002_accounts.sql"),
    ),
    (
        "20261207180000_admission_trace_context.sql",
        include_str!("../migrations/20261207180000_admission_trace_context.sql"),
    ),
    (
        "20261207210000_campaign_ladder.sql",
        include_str!("../migrations/20261207210000_campaign_ladder.sql"),
    ),
    (
        "20261207220000_social.sql",
        include_str!("../migrations/20261207220000_social.sql"),
    ),
    (
        "20261207230000_coop.sql",
        include_str!("../migrations/20261207230000_coop.sql"),
    ),
    (
        "20261207231000_party_chat.sql",
        include_str!("../migrations/20261207231000_party_chat.sql"),
    ),
    (
        "20261208093000_player_profiles.sql",
        include_str!("../migrations/20261208093000_player_profiles.sql"),
    ),
    (
        "20261208140000_friend_presence.sql",
        include_str!("../migrations/20261208140000_friend_presence.sql"),
    ),
    (
        "20261208141000_match_identity.sql",
        include_str!("../migrations/20261208141000_match_identity.sql"),
    ),
    (
        "20261208142000_player_relationships.sql",
        include_str!("../migrations/20261208142000_player_relationships.sql"),
    ),
    (
        "20261208180000_campaign_role_ratings.sql",
        include_str!("../migrations/20261208180000_campaign_role_ratings.sql"),
    ),
    (
        "20261208190000_campaign_teammate_ratings.sql",
        include_str!("../migrations/20261208190000_campaign_teammate_ratings.sql"),
    ),
    (
        "20261209120000_arena_results.sql",
        include_str!("../migrations/20261209120000_arena_results.sql"),
    ),
    (
        "20261209130000_party_membership_occasions.sql",
        include_str!("../migrations/20261209130000_party_membership_occasions.sql"),
    ),
    (
        "20261209180000_campaign_autofill_protection.sql",
        include_str!("../migrations/20261209180000_campaign_autofill_protection.sql"),
    ),
    (
        "20261210180000_matchmaking_quality_samples.sql",
        include_str!("../migrations/20261210180000_matchmaking_quality_samples.sql"),
    ),
];

fn migration_version(filename: &str) -> Result<i64, String> {
    filename
        .split('_')
        .next()
        .and_then(|prefix| prefix.parse::<i64>().ok())
        .ok_or_else(|| format!("Invalid migration filename: {filename}"))
}

async fn import_sqlx_migrations(
    tx: &DbTx<'_>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let has_sqlx: bool = tx
        .query_one(
            "SELECT EXISTS (
                SELECT 1
                FROM pg_catalog.pg_class c
                JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
                WHERE n.nspname = current_schema()
                  AND c.relname = '_sqlx_migrations'
                  AND c.relkind IN ('r', 'p')
            )",
            &[],
        )
        .await?
        .get(0);
    if !has_sqlx {
        return Ok(());
    }

    let mut by_version = std::collections::HashMap::with_capacity(MIGRATIONS.len());
    for &(filename, _) in MIGRATIONS {
        by_version.insert(migration_version(filename)?, filename);
    }

    let rows = tx
        .query(
            "SELECT version, success FROM _sqlx_migrations ORDER BY version",
            &[],
        )
        .await?;
    for row in rows {
        let version: i64 = row.get(0);
        let success: bool = row.get(1);
        if !success {
            return Err(format!("SQLx migration {version} did not succeed").into());
        }
        let Some(&filename) = by_version.get(&version) else {
            return Err(format!("Unknown SQLx migration version {version}").into());
        };
        tx.execute(
            "INSERT INTO _crosswinds_migrations (version) VALUES ($1) ON CONFLICT (version) DO NOTHING",
            &[&filename],
        )
        .await?;
    }
    Ok(())
}

pub async fn migrate(pool: &DbPool) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut client = pool.get().await?;
    let tx = client.transaction().await?;
    // Serialize concurrent migrators; released automatically on commit or rollback.
    tx.execute("SELECT pg_advisory_xact_lock(43524401760414)", &[])
        .await?;
    tx.batch_execute(
        "CREATE TABLE IF NOT EXISTS _crosswinds_migrations (
            version text PRIMARY KEY,
            applied_at timestamptz NOT NULL DEFAULT now()
        );",
    )
    .await?;

    import_sqlx_migrations(&tx).await?;

    let rows = tx
        .query("SELECT version FROM _crosswinds_migrations", &[])
        .await?;
    let applied: std::collections::HashSet<String> = rows
        .into_iter()
        .map(|row| row.get::<_, String>(0))
        .collect();

    for &(version, sql) in MIGRATIONS {
        if applied.contains(version) {
            continue;
        }
        tx.batch_execute(sql).await?;
        tx.execute(
            "INSERT INTO _crosswinds_migrations (version) VALUES ($1)",
            &[&version],
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

include!(concat!(env!("OUT_DIR"), "/query_sql.rs"));

pub async fn traced<T, F>(
    name: &'static str,
    bind_count: usize,
    driver: impl FnOnce() -> F,
) -> PgResult<T>
where
    F: Future<Output = PgResult<T>>,
{
    if let Some(tracer) = tracer() {
        let parent = Context::current();
        tracer
            .run(&parent, name, lookup(name), bind_count, driver)
            .await
    } else {
        driver().await
    }
}

pub async fn traced_opt<T, F>(
    name: &'static str,
    bind_count: usize,
    driver: impl FnOnce() -> F,
) -> PgResult<Option<T>>
where
    F: Future<Output = PgResult<Option<T>>>,
{
    traced(name, bind_count, driver).await
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::*;

    #[test]
    fn invalid_data_error_contract() {
        let err = DbError::InvalidData("corrupt row".to_owned());
        assert!(err.as_db_error().is_none());
        assert!(err.code().is_none());
        assert!(!err.is_closed());
        assert!(!err.is_timeout());
        assert!(err.source().is_none());
        assert_eq!(err.to_string(), "corrupt row");
    }

    #[test]
    fn lookup_matches_snake_case_query_names() {
        let sql = lookup("begin_repeatable_read_only_transaction");
        assert!(
            sql.contains("REPEATABLE READ READ ONLY"),
            "unexpected SQL for begin_repeatable_read_only_transaction: {sql:?}"
        );
        assert!(
            !lookup("try_acquire_worker_lock").is_empty(),
            "expected non-empty SQL for try_acquire_worker_lock"
        );
        assert!(
            !lookup("ping_worker_lock").is_empty(),
            "expected non-empty SQL for ping_worker_lock"
        );
        assert!(
            !lookup("list_player_mutes").is_empty(),
            "expected non-empty SQL for list_player_mutes"
        );
    }

    #[test]
    fn pool_rejects_sslmode_require_without_tls() {
        let result = pool_from_url("postgres://user:pass@127.0.0.1:5432/db?sslmode=require");
        assert!(result.is_err());
    }
}
