CREATE TABLE campaign_relationships (
    match_id uuid NOT NULL REFERENCES match_results ON DELETE CASCADE,
    first_player uuid NOT NULL REFERENCES players,
    second_player uuid NOT NULL REFERENCES players,
    shared_assists bigint NOT NULL CHECK (shared_assists >= 0),
    first_kills bigint NOT NULL CHECK (first_kills >= 0),
    second_kills bigint NOT NULL CHECK (second_kills >= 0),
    PRIMARY KEY (match_id, first_player, second_player),
    CHECK (first_player <> second_player)
);

CREATE TABLE party_occasions (
    party_id uuid NOT NULL,
    low_player uuid NOT NULL REFERENCES players,
    high_player uuid NOT NULL REFERENCES players,
    joined_at bigint NOT NULL,
    PRIMARY KEY (party_id, low_player, high_player),
    CHECK (low_player < high_player)
);
CREATE INDEX party_occasions_low_recent ON party_occasions (low_player, joined_at);
CREATE INDEX party_occasions_high_recent ON party_occasions (high_player, joined_at);
