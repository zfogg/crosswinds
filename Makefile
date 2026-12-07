CARGO ?= cargo
DPRINT ?= dprint
ifeq ($(OS),Windows_NT)
HOOK_INSTALLER = powershell.exe -NoProfile -File deps/dprint-pre-commit/scripts/install.ps1
else
HOOK_INSTALLER = sh deps/dprint-pre-commit/scripts/install.sh
endif

.PHONY: build setup format format-check test

build:
	$(CARGO) build --locked --workspace

setup:
	git submodule update --init -- deps/dprint-pre-commit
	$(HOOK_INSTALLER) --variant dprint

format:
	$(DPRINT) fmt

format-check:
	$(DPRINT) check

test: override export CROSSWINDS_DATABASE_NAME := crosswinds_test
test:
	$(CARGO) test --locked --workspace
