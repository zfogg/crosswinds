CREATE SEQUENCE player_public_tags AS bigint;

ALTER TABLE players
    ALTER COLUMN credential DROP NOT NULL,
    ADD COLUMN playfab_id text UNIQUE,
    ADD COLUMN display_name text,
    ADD COLUMN public_tag bigint UNIQUE,
    ADD CONSTRAINT complete_player_profile CHECK (
        (playfab_id IS NULL AND display_name IS NULL AND public_tag IS NULL AND credential IS NOT NULL)
        OR
        (playfab_id IS NOT NULL AND display_name IS NOT NULL AND public_tag IS NOT NULL
            AND public_tag > 0 AND char_length(display_name) BETWEEN 1 AND 24
            AND position('#' IN display_name) = 0)
    );

CREATE TABLE account_sessions (
    token_digest bytea PRIMARY KEY CHECK (octet_length(token_digest) = 32),
    player_id uuid NOT NULL REFERENCES players (id) ON DELETE CASCADE,
    expires_at bigint NOT NULL
);

CREATE INDEX account_sessions_by_expiry ON account_sessions (expires_at);
