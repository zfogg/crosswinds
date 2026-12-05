# Crosswinds development

Use Docker Compose for local PostgreSQL. Start it from the repository root and leave it running while developing or rerunning tests.

```sh
docker compose up -d --wait postgres
```

PostgreSQL is available on **127.0.0.1:55432**. The Compose volume contains the `crosswinds` development database and the `crosswinds_test` database, cloned from the clean development database at initialization. Each database has its own login. For the development matchmaker, pass `--database-url postgres://crosswinds:crosswinds-local@127.0.0.1:55432/crosswinds` to `crosswinds-matchmaker serve`. The service applies the regular SQLx migrations at startup.

```sh
cargo test --locked -p crosswinds-matchmaker
```

Database tests assume Compose PostgreSQL is already running. They apply the same migrations to the persistent `crosswinds_test` database and create a fresh schema per test. Use `crates/crosswinds-matchmaker/tests/support/postgres.rs` for new database tests. The helper chooses `crosswinds_test` automatically. If the process sets `CROSSWINDS_DATABASE_NAME` or `PGDATABASE`, the value must be `crosswinds_test`. Remove any `CROSSWINDS_DATABASE_NAME` declaration from `.env` and `.env.local`, and unset `DATABASE_URL` before running database tests.

Prefix new database test names with `postgres_` so CI runners without Docker can skip them.
