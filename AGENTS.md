# Crosswinds development

Use Docker Compose for local PostgreSQL. Start it from the repository root and leave it running while developing or rerunning tests.

```sh
docker compose up -d --wait postgres
```

PostgreSQL is available on **127.0.0.1:55432**. The Compose volume contains the `crosswinds` development database and the `crosswinds_test` database, cloned from the clean development database at initialization. Each database has its own login. For the development matchmaker, pass `--database-url postgres://crosswinds:crosswinds-local@127.0.0.1:55432/crosswinds` to `crosswinds-matchmaker serve`. The service applies the regular SQLx migrations at startup.

```sh
make build
make format
make test
```

Use GNU Make from the repository root. `make test` runs the workspace tests with `CROSSWINDS_DATABASE_NAME=crosswinds_test`.

Database tests assume Compose PostgreSQL is already running. They apply the same migrations to the persistent `crosswinds_test` database and create a fresh schema per test. Use `crates/crosswinds-matchmaker/tests/support/postgres.rs` for new database tests. If `.env` or `.env.local` declares `CROSSWINDS_DATABASE_NAME`, its value must be `crosswinds_test`. Tests check both files before connecting and always use the fixed Compose database name. The same restriction applies to exported `CROSSWINDS_DATABASE_NAME` and `PGDATABASE`. Unset `DATABASE_URL` before running database tests.

Prefix new database test names with `postgres_` so CI runners without Docker can skip them.
