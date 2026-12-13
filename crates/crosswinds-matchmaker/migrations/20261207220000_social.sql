CREATE TABLE friendships (
    low_player uuid NOT NULL REFERENCES players,
    high_player uuid NOT NULL REFERENCES players,
    requester uuid NOT NULL REFERENCES players,
    accepted boolean NOT NULL DEFAULT false,
    PRIMARY KEY (low_player, high_player),
    CHECK (low_player < high_player),
    CHECK (requester IN (low_player, high_player))
);

CREATE TABLE social_parties (
    id uuid PRIMARY KEY,
    leader uuid NOT NULL REFERENCES players,
    active_check uuid,
    check_expires bigint,
    last_launch uuid,
    queue_ticket uuid REFERENCES tickets ON DELETE SET NULL,
    CHECK ((active_check IS NULL) = (check_expires IS NULL))
);

CREATE TABLE social_members (
    party_id uuid NOT NULL REFERENCES social_parties ON DELETE CASCADE,
    player_id uuid PRIMARY KEY REFERENCES players,
    slot smallint NOT NULL CHECK (slot BETWEEN 0 AND 5),
    preferences jsonb,
    seen_at bigint NOT NULL DEFAULT extract(epoch FROM now())::bigint,
    UNIQUE (party_id, slot) DEFERRABLE INITIALLY IMMEDIATE
);

CREATE TABLE social_invites (
    party_id uuid NOT NULL REFERENCES social_parties ON DELETE CASCADE,
    player_id uuid NOT NULL REFERENCES players,
    inviter uuid NOT NULL REFERENCES players,
    PRIMARY KEY (party_id, player_id)
);

ALTER TABLE queue_players ADD COLUMN locked_role smallint CHECK (locked_role BETWEEN 1 AND 5);
