CARGO ?= cargo
DPRINT ?= dprint
ifeq ($(OS),Windows_NT)
HOOK_SH ?= "$(shell git --exec-path)/../../../bin/sh.exe"
else
HOOK_SH ?= sh
endif

.PHONY: build setup format format-check test

build:
	$(CARGO) build --locked --workspace

setup:
	git submodule update --init -- deps/dprint-pre-commit
	$(HOOK_SH) deps/dprint-pre-commit/scripts/install.sh --variant dprint

format:
	$(DPRINT) fmt

format-check:
	$(DPRINT) check

test: override export CROSSWINDS_DATABASE_NAME := crosswinds_test
test:
	$(CARGO) test --locked --workspace
