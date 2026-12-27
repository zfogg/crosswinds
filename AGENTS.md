# Crosswinds development

## Install the development tools

Run `./scripts/install.ps1` in Windows PowerShell or `./scripts/install.sh` on Linux, macOS, and WSL. Both accept `--help` and `--no-hooks`. The installers use the Rust version and components in `rust-toolchain.toml` and the sccache and dprint versions in `scripts/tool-versions.env`. Linux and macOS need `curl`, `tar`, and `unzip`. Add Cargo's `bin` directory to your shell PATH if needed.

Cargo uses sccache for this workspace, including direct `cargo` commands. Keep incremental compilation enabled for development and use `SCCACHE_ALLOW_INCREMENTAL=cache` so incremental crates also use the shared cache; the workspace config supplies this setting. Do not override it or set `CARGO_INCREMENTAL=0` when developing. Leave `CARGO_INCREMENTAL` unset to use Cargo's profile defaults and consistent cache keys. A cache hit does not update the incremental directory, so the first rebuild after an edit can be slower. Incremental compilations are not distributed. If a rustc incremental bug produces a bad cached artifact, rebuild with `SCCACHE_RECACHE=1`. Run `sccache --show-stats` to see the counters or `pwsh -File scripts/check-sccache.ps1` to verify an incremental Rust cache hit using two fresh build directories.

Development builds and tests keep source line information for Crosswinds backtraces and disable debug information for third-party dependencies to reduce build output, especially Windows PDBs. Use the default `target/` for regular development so repeated commands reuse the same outputs. Cargo stores separate artifacts when the compiler, target, profile, or resolved features differ. Cargo Home caches dependency downloads, and sccache shares compatible compiler outputs between checkouts. To clear Crosswinds outputs while keeping compiled third-party dependencies, run `cargo clean -p crosswinds-client -p crosswinds-matchmaker -p crosswinds-protocol -p crosswinds-server -p crosswinds-sim`.

For automatic Windows cleanup across checkouts, use the [dotfiles installer](https://github.com/zfogg/dotfiles/blob/master/install.ps1), which manages the per-user Cargo build cache task.

Run `make setup` to initialize `deps/dprint-pre-commit` and install the shared dprint hook. The development installers also initialize the submodule when installing the hook. If you already have a custom pre-commit hook, call `git-hooks/pre-commit` from it. The hook formats the staged snapshot and preserves unstaged edits. Run `make format` to format the working tree and `make format-check` to check it. dprint covers Rust, Markdown, TOML, JSON, YAML, Python, and shell, and `sequel` (`make format-sql` / `make format-sql-check`) formats all PostgreSQL SQL, including migrations, queries, test queries, and `dev/postgres/*.sql`.

On pushes to `main` or `master`, CI formats the branch, pushes a formatting commit when needed, and checks the exact resulting revision. GitHub's workflow token cannot update `.github/workflows/`. Format workflow YAML locally with the hook or `make format`. The final CI format check includes workflow YAML. Pull requests run the test matrix. The matrix uses the GitHub Actions cache for sccache and verifies a Rust cache hit before running workspace tests.

## Simulation Randomness

All gameplay randomness in `crosswinds-sim` — including character skills, minion behavior, hero bot behavior, arena cover, and any future randomized mechanics — must go through the engine's seeded randomness (`crosswinds_sim::RandomSeed` and `crosswinds_sim::SimRng`).

- Accept a UTF-8 seed of at most `MAX_RANDOM_SEED_GLYPHS` (128) UTF-8 glyphs via `--random-seed` or `CROSSWINDS_RANDOM_SEED`, hashed deterministically into a simulation seed. When neither is set, initialize from the computer's current nanosecond time (`RandomSeed::from_system_time`).
- Pull randomness from `MatchState::rng()`, subsystem `SimRng` instances (`Waves`, `Bot`), or domain-separated child streams derived with `RandomSeed::derive` / `SimRng::fork`.
- Never use `std::collections::hash_map::RandomState`, `rand::thread_rng()`, OS entropy, wall-clock time, or unordered `HashMap`/`HashSet` iteration to drive `crosswinds-sim` outcomes.
- Pass an explicit `RandomSeed` in tests that assert exact timings or compare two `MatchState` runs side by side, and preserve the match seed in recorded replays and network room loads.
- Keep raw user seed strings out of OTLP telemetry; record only bounded attributes such as `random.seed_source`.

## OpenTelemetry

Instrument every new feature using gotel. Record meaningful state changes, latency,
cancellation, and failures with the spans, metrics, and structured logs that help
diagnose the feature. Use stable unprefixed signal names and bounded attributes.
Keep credentials, invite codes, script bodies, file paths, player identities, and
raw errors out of telemetry. Keep export work off gameplay and network hot paths.

Use the regular Bevy tracing macros for application logs. Give an event an explicit
`name:` only after reviewing its message and fields for OTLP export. Unnamed
diagnostics remain local, including diagnostics that need raw error details.

Refactor instrumentation alongside its code. Keep the Spaniel dashboards and alerts
in `dev/spaniel/` aligned when changing signal names, attributes, or behavior.

Use the project’s Spaniel MCP while developing and debugging. Start local Spaniel
with `docker compose up -d --wait spaniel`, then verify actual traces, metrics, and
correlated logs through MCP. Exercise relevant success, failure, and cancellation
paths. Use the exported signals to confirm where a repro first diverges.

## Local PostgreSQL

Use Docker Compose for local PostgreSQL. Start it from the repository root and leave it running while developing or rerunning tests.

```sh
docker compose up -d --wait postgres
```

PostgreSQL is available on **127.0.0.1:55432**. The Compose volume contains the `crosswinds` development database and the `crosswinds_test` database, cloned from the clean development database at initialization. Each database has its own login. For the development matchmaker, pass `--database-url postgres://crosswinds:crosswinds-local@127.0.0.1:55432/crosswinds` to `crosswinds-matchmaker serve`. The service applies the regular SQLx migrations at startup.

```sh
make build
make format
make format-check
make test
```

Use GNU Make from the repository root. `make test` runs the workspace tests with `CROSSWINDS_DATABASE_NAME=crosswinds_test`.

Database tests assume Compose PostgreSQL is already running. They apply the same migrations to the persistent `crosswinds_test` database and create a fresh schema per test. Use `crates/crosswinds-matchmaker/tests/support/postgres.rs` for new database tests. If `.env` or `.env.local` declares `CROSSWINDS_DATABASE_NAME`, its value must be `crosswinds_test`. Tests check both files before connecting and always use the fixed Compose database name. The same restriction applies to exported `CROSSWINDS_DATABASE_NAME` and `PGDATABASE`. Unset `DATABASE_URL` before running database tests.

Prefix new database test names with `postgres_` so CI runners without Docker can skip them.
