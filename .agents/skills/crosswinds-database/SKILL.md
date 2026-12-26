---
name: crosswinds-database
description: Crosswinds PostgreSQL, Cornucopia v1.1.0 codegen, deadpool-postgres, tokio-postgres, sequel formatting, named query telemetry in Spaniel, and query performance conventions. Use when writing, editing, debugging, or benchmarking SQL queries, migrations, Cornucopia codegen, or Spaniel database dashboards and alerts.
---

# Crosswinds Database

## Local & test databases

Start PostgreSQL via Docker Compose from the repository root and leave it running while developing:

```sh
docker compose up -d --wait postgres
```

- **Development database:** `crosswinds`
  - DSN: `postgres://crosswinds:crosswinds-local@127.0.0.1:55432/crosswinds`
  - Pass `--database-url postgres://crosswinds:crosswinds-local@127.0.0.1:55432/crosswinds` to `crosswinds-matchmaker serve`.
- **Test database:** `crosswinds_test`
  - Run tests with `make test` (sets `CROSSWINDS_DATABASE_NAME=crosswinds_test`).
  - Unset `DATABASE_URL` before running database tests.
  - Database tests use `crates/crosswinds-matchmaker/tests/support/postgres.rs`, apply migrations via `db_exec::migrate` (`_crosswinds_migrations`), and isolate each test in its own schema.
  - Prefix new database test names with `postgres_` so CI runners without Docker skip them.

## Cornucopia v1.1.0 + `deadpool-postgres` codegen setup

- CLI: `cornucopia v1.1.0` (`cargo install cornucopia --version 1.1.0 --locked`).
- Config: `cornucopia.toml` at the repo root.
- Stack: `deadpool-postgres` `0.15` (with `serde`), `tokio-postgres` `0.7` (with `with-chrono-0_4`, `with-uuid-1`, `with-serde_json-1`).
- Generated Rust crate (committed to git; do not edit by hand): `crates/crosswinds-db` (workspace member).
  - Modules: `src/queries/{accounts,ladder,queue_statistics,relationships,rooms,social,storage}.rs`, `src/client/async_/{deadpool,generic_client}.rs`, `src/types.rs`.
- Regenerate after adding or editing any `.sql` file:

```sh
make cornucopia
```

`crosswinds-matchmaker` wraps every `crosswinds_db::queries::*` call in `db_exec::traced` / `db_exec::traced_opt` (`gotel::tracers::tokio_postgres::Tracer` via Cargo feature `db-tokio-postgres`), passing the query's static name, SQL string, and bind count. This emits `gotel.db.query.name` on spans and metrics while mapping `Error::is_closed()` to `Outcome::Cancelled`, `Ok(None)` to `Outcome::Success`, and keeping bind values out of telemetry.

## Where queries live

- **Production queries:** `crates/crosswinds-matchmaker/queries/`
  - `accounts.sql` — accounts, sessions, profiles
  - `ladder.sql` — seasons, standings, public match history & results
  - `queue_statistics.sql` — leaderboard & queue health metrics
  - `relationships.sql` — besties/haters relationship evidence
  - `rooms.sql` — worker advisory lock, voice access
  - `social.sql` — friends, mutes, blocks, parties, chat, spectator tickets
  - `storage.sql` — queue state, tickets, reservations, ratings, match results, backfill
- **Test queries:** `crates/crosswinds-matchmaker/tests/queries/`
- You have permission to create **new domain `.sql` files** in either directory when adding a distinct feature or when a file gets unwieldy. `make cornucopia` and `make format-sql` pick them up automatically.

## Query & naming conventions

1. **Every query must be named** using Cornucopia syntax: `--! query_name (nullable_params?) : (nullable_cols?)`.
   - Use `.opt()` on queries that should return `Option<T>`, `.one()` for required single-row results, and `.all()` for multi-row results.
   - Mark nullable input parameters in `(param?)` and nullable output columns in `: (col?)`.
2. **Name every query parameter** using `:param` (with explicit PostgreSQL casts when needed, e.g., `:player_id::uuid`). Never use anonymous positional `$1`, `$2` parameters.
3. **Avoid `void`-returning `SELECT` queries**: Cornucopia rejects `void` columns (e.g., wrap `pg_advisory_xact_lock(...)` in `WITH lock AS (SELECT pg_advisory_xact_lock(...)) SELECT true AS locked FROM lock;`).
4. **Avoid dynamic SQL** (`format!`). Inline CTEs or split into distinct named queries.
5. **Keep schema columns `NOT NULL`** unless nullability is genuinely required by the domain. Do not add nullable columns just for convenience.

## Formatting SQL with `zfogg/sequel`

- Run `make format` (which invokes `make format-sql`) or `make format-sql` directly.
- Run `make format-check` / `make format-sql-check` to verify formatting without modifying files.
- `sequel format --dialect postgresql --edit-file` is the single formatting engine for all SQL in the repo, including `crates/crosswinds-matchmaker/migrations/*.sql`.
- Because migrations are now formatted with `make format-sql` (and the local DB was reset when moving off SQLx checksum validation to `_crosswinds_migrations`), `make format-sql` formats migrations, production queries, test queries, and `dev/postgres/*.sql` uniformly.

## Telemetry, Spaniel dashboards, and alerts

- Every generated query executed through `db_exec::traced` / `db_exec::traced_opt` emits `gotel.db.query.name` on:
  - SQL client spans (`telemetry_spans`, `kind = 3`, alongside span `name` and SQL verb `db.operation.name`)
  - Metrics `db.client.operation.duration` (histogram, unit `s`) and `gotel.db.query.count` (counter)
- Keep `dev/spaniel/dashboards/` and `dev/spaniel/alerts/` aligned whenever you add critical queries, rename queries, or change DB telemetry attributes.
- Start local Spaniel with `docker compose up -d --wait spaniel` and verify real traces, metrics, and correlated logs via **Spaniel MCP** or **HTTP** while developing and debugging.

## Performance & memory efficiency

- Write queries for **speed and bounded memory**, choosing the optimal query plan over what merely "reads nicely."
- Prefer set-based operations (`jsonb_to_recordset`, single-pass CTEs, filtered aggregates) over row-by-row round trips in loops.
- Always bound list queries with `LIMIT` and index-friendly `WHERE`/`ORDER BY` clauses.
- Inspect hot queries with `EXPLAIN (ANALYZE, BUFFERS)` against local PostgreSQL and watch p95 latency and total DB time (`count() * avg(duration_ns)`) by `gotel.db.query.name` in Spaniel.
