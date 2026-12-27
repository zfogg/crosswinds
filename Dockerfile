# syntax=docker/dockerfile:1

ARG CARGO_PROFILE=dev

FROM rust:1.100.1-slim-trixie AS builder
ARG CARGO_PROFILE

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates git \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY . .

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/app/target \
    if [ "$CARGO_PROFILE" = "release" ]; then \
        cargo build --locked --release -p crosswinds-matchmaker -p crosswinds-server -p crosswinds-matchmaking-sim \
        && cp target/release/crosswinds-matchmaker target/release/crosswinds-server target/release/crosswinds-matchmaking-sim /usr/local/bin/; \
    else \
        cargo build --locked -p crosswinds-matchmaker -p crosswinds-server -p crosswinds-matchmaking-sim \
        && cp target/debug/crosswinds-matchmaker target/debug/crosswinds-server target/debug/crosswinds-matchmaking-sim /usr/local/bin/; \
    fi

FROM debian:trixie-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --home-dir /var/lib/crosswinds --shell /usr/sbin/nologin crosswinds \
    && mkdir -p /var/lib/crosswinds/rooms /var/lib/crosswinds/server /etc/crosswinds \
    && chown -R crosswinds:crosswinds /var/lib/crosswinds

COPY --from=builder /usr/local/bin/crosswinds-matchmaker /usr/local/bin/crosswinds-server /usr/local/bin/crosswinds-matchmaking-sim /usr/local/bin/

USER crosswinds
WORKDIR /var/lib/crosswinds
