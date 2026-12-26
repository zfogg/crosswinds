CARGO ?= cargo
DPRINT ?= dprint
SEQUEL ?= sequel
SQL_FILES := $(wildcard crates/crosswinds-matchmaker/migrations/*.sql crates/crosswinds-matchmaker/queries/*.sql crates/crosswinds-matchmaker/tests/queries/*.sql dev/postgres/*.sql)
ifeq ($(OS),Windows_NT)
HOOK_INSTALLER = powershell.exe -NoProfile -File deps/dprint-pre-commit/scripts/install.ps1
else
HOOK_INSTALLER = sh deps/dprint-pre-commit/scripts/install.sh
endif

.PHONY: build setup format format-sql format-check format-sql-check sqlc test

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

sqlc:
	@command -v bash >/dev/null 2>&1 || { \
		echo "Error: bash is required to run the sqlc Rust plugin wrapper." >&2; \
		echo "On Windows, install Git Bash: https://git-scm.com/downloads/win" >&2; \
		exit 1; \
	}
	@bash -c 'set -euo pipefail; \
		dir="$(CURDIR)/tools"; \
		py="$$(command -v python3 || command -v python || true)"; \
		if [ -z "$$py" ]; then echo "Error: python3 or python is required for tools/sqlc-gen-rust.py" >&2; exit 1; fi; \
		bash_bin="$$(command -v bash)"; \
		if command -v cygpath >/dev/null 2>&1; then \
			printf "BASH_EXE=%s\nPYTHON_EXE=%s\n" "$$(cygpath -w "$$bash_bin")" "$$(cygpath -w "$$py")" > "$$dir/.sqlc-env"; \
			dir="$$(cygpath -u "$$dir")"; \
		else \
			printf "BASH_EXE=%s\nPYTHON_EXE=%s\n" "$$bash_bin" "$$py" > "$$dir/.sqlc-env"; \
		fi; \
		export PATH="$$dir:$$PATH"; \
		sqlc generate'

test: override export CROSSWINDS_DATABASE_NAME := crosswinds_test
test:
	$(CARGO) test --locked --workspace
