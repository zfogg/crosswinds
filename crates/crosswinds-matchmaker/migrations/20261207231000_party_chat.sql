CREATE SEQUENCE party_message_ids;
ALTER TABLE social_members ADD COLUMN chat_after bigint NOT NULL DEFAULT nextval('party_message_ids');

CREATE TABLE party_messages (
    id bigint PRIMARY KEY DEFAULT nextval('party_message_ids'),
    party_id uuid NOT NULL REFERENCES social_parties ON DELETE CASCADE,
    sender uuid NOT NULL REFERENCES players,
    body text NOT NULL CHECK (char_length(body) BETWEEN 1 AND 240),
    sent_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX party_messages_recent ON party_messages (party_id, id DESC);

CREATE TABLE party_chat_blocks (
    player_id uuid NOT NULL REFERENCES players,
    blocked_player uuid NOT NULL REFERENCES players,
    PRIMARY KEY (player_id, blocked_player),
    CHECK (player_id <> blocked_player)
);

CREATE TABLE party_chat_reports (
    reporter uuid NOT NULL REFERENCES players,
    message_id bigint NOT NULL,
    sender uuid NOT NULL REFERENCES players,
    body text NOT NULL,
    reported_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (reporter, message_id)
);
