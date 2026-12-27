CARGO ?= cargo
DPRINT ?= dprint
SEQUEL ?= sequel
SQL_FILES := $(wildcard crates/crosswinds-matchmaker/migrations/*.sql crates/crosswinds-matchmaker/queries/*.sql crates/crosswinds-matchmaker/tests/queries/*.sql dev/postgres/*.sql)
ifeq ($(OS),Windows_NT)
HOOK_INSTALLER = powershell.exe -NoProfile -File deps/dprint-pre-commit/scripts/install.ps1
else
HOOK_INSTALLER = sh deps/dprint-pre-commit/scripts/install.sh
endif

.PHONY: build setup format format-sql format-check format-sql-check cornucopia test test-sim test-protocol test-client test-server test-matchmaking test-matchmaking-extensive

build:
	$(CARGO) build --locked --workspace

setup:
	git submodule update --init -- deps/dprint-pre-commit
	$(HOOK_INSTALLER) --variant dprint

format: format-sql
	$(DPRINT) fmt

format-sql:
	@command -v "$(SEQUEL)" >/dev/null 2>&1 || { \
		echo "Error: $(SEQUEL) is required for SQL formatting. Set SEQUEL=/path/to/sequel or add sequel to PATH." >&2; \
		exit 1; \
	}
	$(SEQUEL) format --dialect postgresql --edit-file $(SQL_FILES)

format-check:
	@if command -v "$(SEQUEL)" >/dev/null 2>&1; then \
		$(MAKE) format-sql-check; \
	fi
	$(DPRINT) check

format-sql-check:
	@command -v "$(SEQUEL)" >/dev/null 2>&1 || { \
		echo "Error: $(SEQUEL) is required for SQL formatting. Set SEQUEL=/path/to/sequel or add sequel to PATH." >&2; \
		exit 1; \
	}
	@set -e; \
	tmp="$$(mktemp)"; \
	trap 'rm -f "$$tmp"' EXIT; \
	for f in $(SQL_FILES); do \
		if ! $(SEQUEL) format --dialect postgresql "$$f" >"$$tmp"; then \
			echo "Error: $(SEQUEL) failed on $$f" >&2; \
			exit 1; \
		fi; \
		if ! cmp -s "$$tmp" "$$f"; then \
			echo "SQL needs formatting: $$f" >&2; \
			exit 1; \
		fi; \
	done

cornucopia:
	@command -v cornucopia >/dev/null 2>&1 || { \
		echo "Error: cornucopia v1.1.0 is required. Install with: cargo install cornucopia --version 1.1.0 --locked" >&2; \
		exit 1; \
	}
	@set -e; \
	url="$${DATABASE_URL:-postgres://crosswinds_test:crosswinds-test-local@127.0.0.1:55432/crosswinds_test}"; \
	printf 'y\n' | cornucopia live -c cornucopia.toml "$$url"; \
	mkdir -p crates/crosswinds-db-test; \
	printf 'y\n' | cornucopia live -c cornucopia-test.toml "$$url"

test: override export CROSSWINDS_DATABASE_NAME := crosswinds_test
test:
	$(CARGO) test --locked --workspace

test-sim:
	$(CARGO) test --locked -p crosswinds-sim

test-protocol:
	$(CARGO) test --locked -p crosswinds-protocol

test-client:
	$(CARGO) test --locked -p crosswinds-client

test-server:
	$(CARGO) test --locked -p crosswinds-server

test-matchmaking: override export CROSSWINDS_DATABASE_NAME := crosswinds_test
test-matchmaking:
	$(CARGO) test --locked -p crosswinds-matchmaker -p crosswinds-matchmaking-sim

test-matchmaking-extensive: override export CROSSWINDS_DATABASE_NAME := crosswinds_test
test-matchmaking-extensive:
	$(CARGO) build --locked -p crosswinds-matchmaker -p crosswinds-server
	$(CARGO) test --locked -p crosswinds-matchmaking-sim --test live_matchmaking -- --ignored --nocapture
