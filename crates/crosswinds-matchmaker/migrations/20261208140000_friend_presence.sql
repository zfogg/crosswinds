ALTER TABLE players ADD COLUMN social_seen_at BIGINT NOT NULL DEFAULT 0;

CREATE INDEX accepted_friendships_by_high_player
    ON friendships (high_player) WHERE accepted;
