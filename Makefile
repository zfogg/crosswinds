CARGO ?= cargo
DPRINT ?= dprint
SEQUEL ?= sequel
SQL_FILES := $(wildcard crates/crosswinds-matchmaker/migrations/*.sql crates/crosswinds-matchmaker/queries/*.sql crates/crosswinds-matchmaker/tests/queries/*.sql dev/postgres/*.sql)
ifeq ($(OS),Windows_NT)
HOOK_INSTALLER = powershell.exe -NoProfile -File deps/dprint-pre-commit/scripts/install.ps1
else
HOOK_INSTALLER = sh deps/dprint-pre-commit/scripts/install.sh
endif

.PHONY: build setup format format-sql format-check format-sql-check cornucopia test

build:
	$(CARGO) build --locked --workspace

setup:
	git submodule update --init -- deps/dprint-pre-commit
	$(HOOK_INSTALLER) --variant dprint

format: format-sql
	$(DPRINT) fmt

format-sql:
	$(SEQUEL) format --dialect postgresql --edit-file $(SQL_FILES)

format-check: format-sql-check
	$(DPRINT) check

format-sql-check:
	@for f in $(SQL_FILES); do \
		$(SEQUEL) format --dialect postgresql "$$f" | cmp -s - "$$f" || { echo "SQL needs formatting: $$f" >&2; exit 1; }; \
	done

cornucopia:
	@command -v cornucopia >/dev/null 2>&1 || { \
		echo "Error: cornucopia v1.1.0 is required. Install with: cargo install cornucopia --version 1.1.0 --locked" >&2; \
		exit 1; \
	}
	@url="$${DATABASE_URL:-postgres://crosswinds_test:crosswinds-test-local@127.0.0.1:55432/crosswinds_test}"; \
	printf 'y\n' | cornucopia live -c cornucopia.toml "$$url"; \
	mkdir -p crates/crosswinds-db-test; \
	printf 'y\n' | cornucopia live -c cornucopia-test.toml "$$url"

test: override export CROSSWINDS_DATABASE_NAME := crosswinds_test
test:
	$(CARGO) test --locked --workspace
