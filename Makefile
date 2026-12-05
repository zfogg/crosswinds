CARGO ?= cargo

.PHONY: build format test

build:
	$(CARGO) build --locked --workspace

format:
	$(CARGO) fmt --all

test: override export CROSSWINDS_DATABASE_NAME := crosswinds_test
test:
	$(CARGO) test --locked --workspace
