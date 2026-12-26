---
name: crosswinds-database
description: Crosswinds PostgreSQL, sqlc codegen, sequel formatting, named query telemetry in Spaniel, and query performance conventions. Use when writing, editing, debugging, or benchmarking SQL queries, migrations, sqlc codegen, or Spaniel database dashboards and alerts.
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
  - Database tests use `crates/crosswinds-matchmaker/tests/support/postgres.rs`, apply migrations, and isolate each test in its own schema.
  - Prefix new database test names with `postgres_` so CI runners without Docker skip them.

## `sqlc` + Rust codegen setup

- Config: `sqlc.yaml` at the repo root.
- Plugin: `tools/sqlc-gen-rust.py` (invoked as a `sqlc` JSON process plugin).
- Generated Rust modules (committed to git; do not edit by hand):
  - Production queries: `crates/crosswinds-matchmaker/src/db/`
  - Test queries: `crates/crosswinds-matchmaker/tests/db/`
- Regenerate after adding or editing any `.sql` file:

```sh
make sqlc
```

The generator emits statically typed Rust parameter signatures, `sqlx::FromRow` row structs, and PostgreSQL enum types (`db::types`). Every generated function automatically executes through `gotel::tracers::sqlx09::Tracer` with the query's static name and bind count, preserving `sqlx::Error::RowNotFound => Outcome::Success` and keeping bind values out of telemetry.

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
- You have permission to create **new domain `.sql` files** in either directory when adding a distinct feature or when a file gets unwieldy. `sqlc` and `make format-sql` pick them up automatically.

## Query & naming conventions

1. **Every query must be named** with `-- name: PascalCaseName :one | :many | :exec | :execrows`.
   - Add `-- optional` on `:one` queries that should return `Option<T>` (`fetch_optional`).
   - Add `-- nullable: col1, col2` when `sqlc` infers `NOT NULL` for a nullable expression (e.g., `CASE WHEN ... THEN row_number() ... ELSE NULL END`).
2. **Name every query parameter** using `sqlc.arg('name')` or `sqlc.narg('name')` (with explicit PostgreSQL casts when needed, e.g., `sqlc.arg('player_id')::uuid`). Never use anonymous positional `$1`, `$2` parameters.
3. **Avoid dynamic SQL** (`format!` / `AssertSqlSafe`). Inline CTEs or split into distinct named queries.
4. **Keep schema columns `NOT NULL`** unless nullability is genuinely required by the domain. Do not add nullable columns just for convenience.

## Formatting SQL with `zfogg/sequel`

- Run `make format` (which invokes `make format-sql`) or `make format-sql` directly.
- Run `make format-check` / `make format-sql-check` to verify formatting without modifying files.
- `sequel format --dialect postgresql --edit-file` formats `queries/*.sql`, `tests/queries/*.sql`, and `dev/postgres/*.sql`.
- **Migrations:** Already-applied migrations are excluded from `make format-sql` because SQLx validates exact SHA-384 byte checksums in `_sqlx_migrations`. Format **new** migration files with `sequel format --dialect postgresql --edit-file <path>` before applying or committing them, and never reformat an already-applied migration.

## Telemetry, Spaniel dashboards, and alerts

- Every generated query emits `gotel.db.query.name` on:
  - SQL client spans (`telemetry_spans`, `kind = 3`, alongside span `name` and SQL verb `db.operation.name`)
  - Metrics `db.client.operation.duration` (histogram, unit `s`) and `gotel.db.query.count` (counter)
- Keep `dev/spaniel/dashboards/` and `dev/spaniel/alerts/` aligned whenever you add critical queries, rename queries, or change DB telemetry attributes.
- Start local Spaniel with `docker compose up -d --wait spaniel` and verify real traces, metrics, and correlated logs via **Spaniel MCP** or **HTTP** while developing and debugging.

## Performance & memory efficiency

- Write queries for **speed and bounded memory**, choosing the optimal query plan over what merely "reads nicely."
- Prefer set-based operations (`jsonb_to_recordset`, single-pass CTEs, filtered aggregates) over row-by-row round trips in loops.
- Always bound list queries with `LIMIT` and index-friendly `WHERE`/`ORDER BY` clauses.
- Inspect hot queries with `EXPLAIN (ANALYZE, BUFFERS)` against local PostgreSQL and watch p95 latency and total DB time (`count() * avg(duration_ns)`) by `gotel.db.query.name` in Spaniel.
