CARGO ?= cargo
DPRINT ?= dprint

.PHONY: build format format-check test

build:
	$(CARGO) build --locked --workspace

format:
	$(DPRINT) fmt

format-check:
	$(DPRINT) check

test: override export CROSSWINDS_DATABASE_NAME := crosswinds_test
test:
	$(CARGO) test --locked --workspace
