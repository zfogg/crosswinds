use std::{collections::BTreeSet, net::Ipv4Addr, path::Path, time::Duration};

use crosswinds_matchmaker::storage;
use sqlx::{
    AssertSqlSafe, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions, PgSslMode},
};
use uuid::Uuid;

const DEVELOPMENT_DATABASE: &str = "crosswinds";
const TEST_DATABASE: &str = "crosswinds_test";
const DATABASE_NAME_VARIABLE: &str = "CROSSWINDS_DATABASE_NAME";
const POSTGRES_PORT: u16 = 55432;

type TestResult = Result<(), Box<dyn std::error::Error + Send + Sync>>;
type TestTaskResult = Result<sqlx::Result<()>, tokio::task::JoinError>;

pub async fn run<F>(test: impl FnOnce(PgPool) -> F) -> TestResult
where
    F: Future<Output = sqlx::Result<()>> + Send + 'static,
{
    check_configuration()?;
    let options = PgConnectOptions::new_without_pgpass()
        .host("127.0.0.1")
        .hostaddr(Ipv4Addr::LOCALHOST)
        .port(POSTGRES_PORT)
        .username(TEST_DATABASE)
        .password("crosswinds-test-local")
        .database(TEST_DATABASE)
        .ssl_mode(PgSslMode::Disable);
    let pool = connect(options.clone(), "public").await.map_err(|error| {
        format!(
            "Cannot connect to {TEST_DATABASE} on 127.0.0.1:{POSTGRES_PORT}. Start PostgreSQL with docker compose up -d --wait postgres. {error}"
        )
    })?;
    let (database, user): (String, String) =
        sqlx::query_as("SELECT current_database()::text, current_user::text")
            .fetch_one(&pool)
            .await?;
    if database != TEST_DATABASE || user != TEST_DATABASE {
        return Err(
            format!("Expected database and role {TEST_DATABASE}, got {database}/{user}").into(),
        );
    }

    storage::migrate(&pool).await?;
    // The generated identifier contains only a fixed prefix and hexadecimal digits.
    // Each test gets its own tables even across concurrent Cargo invocations.
    let schema = format!("test_{}", Uuid::new_v4().simple());
    sqlx::query(AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
        .execute(&pool)
        .await?;
    let result = run_in_schema(options, &schema, test).await;
    let cleanup = sqlx::query(AssertSqlSafe(format!("DROP SCHEMA {schema} CASCADE")))
        .execute(&pool)
        .await;
    pool.close().await;
    cleanup?;
    match result? {
        Ok(result) => Ok(result?),
        Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
        Err(error) => Err(error.into()),
    }
}

async fn run_in_schema<F>(
    options: PgConnectOptions,
    schema: &str,
    test: impl FnOnce(PgPool) -> F,
) -> Result<TestTaskResult, Box<dyn std::error::Error + Send + Sync>>
where
    F: Future<Output = sqlx::Result<()>> + Send + 'static,
{
    let pool = connect(options, schema).await?;
    let result = match storage::migrate(&pool).await {
        Ok(()) => Ok(tokio::spawn(test(pool.clone())).await),
        Err(error) => Err(error.into()),
    };
    pool.close().await;
    result
}

async fn connect(options: PgConnectOptions, schema: &str) -> sqlx::Result<PgPool> {
    PgPoolOptions::new()
        .max_connections(4)
        .acquire_timeout(Duration::from_secs(3))
        .connect_with(options.options([("search_path", schema)]))
        .await
}

fn check_configuration() -> TestResult {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace = manifest.join("../..");
    let directories = BTreeSet::from([
        workspace.canonicalize()?,
        manifest.canonicalize()?,
        std::env::current_dir()?.canonicalize()?,
    ]);
    for directory in directories {
        for file in [".env", ".env.local"] {
            reject_dotenv_database_name(&directory.join(file))?;
        }
    }

    for variable in [DATABASE_NAME_VARIABLE, "PGDATABASE"] {
        let Some(name) = std::env::var_os(variable) else {
            continue;
        };
        if name == DEVELOPMENT_DATABASE {
            return Err(format!(
                "Tests cannot use the development database {DEVELOPMENT_DATABASE}"
            )
            .into());
        }
        if name != TEST_DATABASE {
            return Err(format!("{variable} must be {TEST_DATABASE} for tests").into());
        }
    }
    if std::env::var_os("DATABASE_URL").is_some() {
        return Err("Unset DATABASE_URL before running database tests. Tests use the Compose crosswinds_test database.".into());
    }
    Ok(())
}

fn reject_dotenv_database_name(path: &Path) -> TestResult {
    let entries = match dotenvy::from_path_iter(path) {
        Ok(entries) => entries,
        Err(dotenvy::Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(());
        }
        Err(_) => return Err(format!("Could not check {}", path.display()).into()),
    };
    for entry in entries {
        let (key, _) = entry.map_err(|_| format!("Could not check {}", path.display()))?;
        if key == DATABASE_NAME_VARIABLE {
            return Err(format!(
                "{DATABASE_NAME_VARIABLE} in {} is forbidden for database tests. Remove the entry and rerun.",
                path.display()
            )
            .into());
        }
    }
    Ok(())
}
