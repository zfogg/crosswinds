CARGO ?= cargo
DPRINT ?= dprint
SEQUEL ?= sequel
SQL_FILES := $(wildcard crates/crosswinds-matchmaker/migrations/*.sql crates/crosswinds-matchmaker/queries/*.sql crates/crosswinds-matchmaker/tests/queries/*.sql dev/postgres/*.sql)
INSTALL_BINS := crosswinds-client crosswinds-server crosswinds-matchmaker

_RAW_DEBUG := $(strip $(DEBUG))
_RAW_RELEASE := $(strip $(RELEASE))

ifneq ($(_RAW_DEBUG),)
ifeq ($(filter 0 1,$(_RAW_DEBUG)),)
$(error DEBUG must be 0 or 1 (got '$(DEBUG)'))
endif
endif
ifneq ($(_RAW_RELEASE),)
ifeq ($(filter 0 1,$(_RAW_RELEASE)),)
$(error RELEASE must be 0 or 1 (got '$(RELEASE)'))
endif
endif
ifneq ($(_RAW_DEBUG),)
ifneq ($(_RAW_RELEASE),)
ifeq ($(_RAW_DEBUG),$(_RAW_RELEASE))
$(error Conflicting build flags: DEBUG=$(_RAW_DEBUG) and RELEASE=$(_RAW_RELEASE) cannot both be $(_RAW_DEBUG))
endif
endif
endif

ifneq ($(_RAW_DEBUG),)
_EXPLICIT_MODE := 1
IS_DEBUG := $(_RAW_DEBUG)
else ifneq ($(_RAW_RELEASE),)
_EXPLICIT_MODE := 1
IS_DEBUG := $(if $(filter 1,$(_RAW_RELEASE)),0,1)
else
_EXPLICIT_MODE := 0
IS_DEBUG := 1
endif
IS_RELEASE := $(if $(filter 1,$(IS_DEBUG)),0,1)
DEBUG := $(IS_DEBUG)
RELEASE := $(IS_RELEASE)
CARGO_PROFILE := $(if $(filter 1,$(RELEASE)),release,debug)

ifeq ($(OS),Windows_NT)
UNAME_S ?= Windows_NT
UNAME_M ?= $(PROCESSOR_ARCHITECTURE)
EXE := .exe
HOOK_INSTALLER = powershell.exe -NoProfile -File deps/dprint-pre-commit/scripts/install.ps1
else
UNAME_S ?= $(shell uname -s)
UNAME_M ?= $(shell uname -m)
EXE :=
HOOK_INSTALLER = sh deps/dprint-pre-commit/scripts/install.sh
endif

HOMEBREW_PREFIX_CANDIDATE ?= /opt/homebrew
ifneq ($(strip $(SUDO_USER)$(DOAS_USER)),)
IS_ELEVATED := 1
else ifneq ($(UNAME_S),Windows_NT)
ifeq ($(shell id -u 2>/dev/null),0)
IS_ELEVATED := 1
else
IS_ELEVATED := 0
endif
else
IS_ELEVATED := 0
endif

ifeq ($(UNAME_S),Windows_NT)
DEFAULT_PREFIX :=
else ifeq ($(IS_ELEVATED),1)
ifeq ($(UNAME_S),Darwin)
ifneq ($(wildcard $(HOMEBREW_PREFIX_CANDIDATE)),)
DEFAULT_PREFIX := $(HOMEBREW_PREFIX_CANDIDATE)
else ifeq ($(UNAME_M),arm64)
DEFAULT_PREFIX := $(HOMEBREW_PREFIX_CANDIDATE)
else
DEFAULT_PREFIX := /usr/local
endif
else
DEFAULT_PREFIX := /usr
endif
else
DEFAULT_PREFIX := $(HOME)/.local
endif

ifeq ($(origin prefix),command line)
ifneq ($(origin PREFIX),command line)
PREFIX := $(prefix)
endif
endif
ifneq ($(strip $(PREFIX)),)
else ifneq ($(strip $(prefix)),)
PREFIX := $(prefix)
else
PREFIX := $(DEFAULT_PREFIX)
endif
DESTDIR ?=

.DEFAULT_GOAL := all

.PHONY: all build install uninstall help setup format format-sql format-check format-sql-check cornucopia test test-sim test-protocol test-client test-server test-matchmaking test-matchmaking-extensive

all: build

help:
	@echo 'Targets: all build install uninstall setup format format-check cornucopia test help'
	@echo 'Options: DEBUG=$(DEBUG) RELEASE=$(RELEASE) PREFIX=$(PREFIX) DESTDIR=$(DESTDIR)'

build:
ifeq ($(RELEASE),1)
	$(CARGO) build --locked --workspace --release
else
	$(CARGO) build --locked --workspace
endif

ifeq ($(UNAME_S),Windows_NT)
install:
ifeq ($(strip $(PREFIX)),)
	$(error PREFIX is required on Windows (for example: make install PREFIX=C:/path/to/install))
endif
	$(MAKE) build
	@set -eu; \
	prefix_clean='$(PREFIX)'; prefix_clean=$${prefix_clean%/}; \
	destdir_clean='$(DESTDIR)'; destdir_clean=$${destdir_clean%/}; \
	if [ -n "$$destdir_clean" ]; then \
		case "$$prefix_clean" in /*) install_root="$$destdir_clean$$prefix_clean" ;; *) install_root="$$destdir_clean/$$prefix_clean" ;; esac; \
	else \
		install_root="$$prefix_clean"; \
	fi; \
	mkdir -p "$$install_root/bin"; \
	for bin in $(INSTALL_BINS); do \
		cp "target/$(CARGO_PROFILE)/$$bin$(EXE)" "$$install_root/bin/$$bin$(EXE)"; \
	done; \
	printf '\nInstall prefix: %s\n' "$(PREFIX)"; \
	if [ -n "$(DESTDIR)" ]; then printf 'Staging DESTDIR: %s\n' "$(DESTDIR)"; fi; \
	printf 'Primary targets:\n'; \
	for bin in $(INSTALL_BINS); do \
		printf '  %s\n' "$$install_root/bin/$$bin$(EXE)"; \
	done
else
install:
	@set -eu; \
	if [ -z "$(strip $(PREFIX))" ]; then \
		printf 'Error: PREFIX is required.\n' >&2; \
		exit 1; \
	fi; \
	profile="$(CARGO_PROFILE)"; \
	elevated=0; \
	if [ -n "$${SUDO_USER:-}" ] || [ -n "$${DOAS_USER:-}" ]; then \
		elevated=1; \
	elif [ "$$(id -u 2>/dev/null || echo 1)" = "0" ] && [ -x "target/$$profile/crosswinds-client$(EXE)" ]; then \
		elevated=1; \
	fi; \
	if [ "$$elevated" = "1" ] && [ ! -x "target/$$profile/crosswinds-client$(EXE)" ] && [ "$(_EXPLICIT_MODE)" = "0" ]; then \
		for candidate in release debug; do \
			if [ -x "target/$$candidate/crosswinds-client$(EXE)" ]; then \
				profile="$$candidate"; \
				break; \
			fi; \
		done; \
	fi; \
	if [ "$$elevated" = "1" ]; then \
		for bin in $(INSTALL_BINS); do \
			if [ ! -x "target/$$profile/$$bin$(EXE)" ]; then \
				printf 'Error: target/%s/%s%s is not built. Run "make" first, then run "sudo make install".\n' "$$profile" "$$bin" "$(EXE)" >&2; \
				exit 1; \
			fi; \
		done; \
	else \
		$(MAKE) build; \
	fi; \
	prefix_clean='$(PREFIX)'; prefix_clean=$${prefix_clean%/}; \
	destdir_clean='$(DESTDIR)'; destdir_clean=$${destdir_clean%/}; \
	if [ -n "$$destdir_clean" ]; then \
		case "$$prefix_clean" in /*) install_root="$$destdir_clean$$prefix_clean" ;; *) install_root="$$destdir_clean/$$prefix_clean" ;; esac; \
	else \
		install_root="$$prefix_clean"; \
	fi; \
	umask 022; \
	mkdir -p "$$install_root/bin"; \
	for bin in $(INSTALL_BINS); do \
		target="$$install_root/bin/$$bin$(EXE)"; \
		cp "target/$$profile/$$bin$(EXE)" "$$target.tmp.$$$$"; \
		chmod 755 "$$target.tmp.$$$$"; \
		mv -f "$$target.tmp.$$$$" "$$target"; \
	done; \
	printf '\nInstall prefix: %s\n' "$(PREFIX)"; \
	if [ -n "$(DESTDIR)" ]; then printf 'Staging DESTDIR: %s\n' "$(DESTDIR)"; fi; \
	printf 'Primary targets:\n'; \
	for bin in $(INSTALL_BINS); do \
		printf '  %s\n' "$$install_root/bin/$$bin$(EXE)"; \
	done
endif

uninstall:
ifeq ($(strip $(PREFIX)),)
	$(error PREFIX is required (for example: make uninstall PREFIX=C:/path/to/install))
endif
	@set -eu; \
	prefix_clean='$(PREFIX)'; prefix_clean=$${prefix_clean%/}; \
	destdir_clean='$(DESTDIR)'; destdir_clean=$${destdir_clean%/}; \
	if [ -n "$$destdir_clean" ]; then \
		case "$$prefix_clean" in /*) install_root="$$destdir_clean$$prefix_clean" ;; *) install_root="$$destdir_clean/$$prefix_clean" ;; esac; \
	else \
		install_root="$$prefix_clean"; \
	fi; \
	for bin in $(INSTALL_BINS); do \
		rm -f "$$install_root/bin/$$bin$(EXE)"; \
	done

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
