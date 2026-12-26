CREATE TABLE players (
    id uuid PRIMARY KEY,
    credential bytea UNIQUE NOT NULL,
    rating double precision NOT NULL DEFAULT 25,
    uncertainty double precision NOT NULL DEFAULT 8.333333333333334
);

CREATE TABLE tickets (
    id uuid PRIMARY KEY,
    party_code uuid UNIQUE,
    expected_size smallint NOT NULL CHECK (expected_size BETWEEN 1 AND 5),
    queued_at bigint NOT NULL
);

CREATE TABLE reservations (
    id uuid PRIMARY KEY,
    region text NOT NULL,
    deadline bigint NOT NULL,
    state text NOT NULL CHECK (state IN ('ready', 'starting', 'assigned', 'finished', 'canceled')),
    port integer,
    expires_at bigint
);

CREATE UNIQUE INDEX live_port ON reservations (region, port)
    WHERE state IN ('starting', 'assigned') AND port IS NOT NULL;

CREATE TABLE queue_players (
    player_id uuid PRIMARY KEY REFERENCES players,
    ticket_id uuid NOT NULL REFERENCES tickets ON DELETE CASCADE,
    preferences jsonb NOT NULL,
    flushed_at bigint NOT NULL,
    reservation_id uuid REFERENCES reservations,
    seat smallint CHECK (seat BETWEEN 0 AND 9),
    accepted boolean NOT NULL DEFAULT false,
    invitation bytea,
    UNIQUE (reservation_id, seat)
);

CREATE INDEX queue_by_ticket ON queue_players (ticket_id);
CREATE INDEX queue_by_reservation ON queue_players (reservation_id);

CREATE TABLE match_results (
    match_id uuid PRIMARY KEY REFERENCES reservations,
    winning_team smallint NOT NULL CHECK (winning_team IN (0, 1)),
    recorded_at timestamptz NOT NULL DEFAULT now(),
    seats uuid[] NOT NULL CHECK (cardinality(seats) = 10)
);
