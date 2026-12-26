CREATE TABLE campaign_combat (
    match_id UUID NOT NULL REFERENCES match_results(match_id) ON DELETE CASCADE,
    player_id UUID NOT NULL REFERENCES players(id) ON DELETE CASCADE,
    kills BIGINT NOT NULL CHECK (kills >= 0),
    deaths BIGINT NOT NULL CHECK (deaths >= 0),
    assists BIGINT NOT NULL CHECK (assists >= 0),
    playtime_seconds BIGINT NOT NULL CHECK (playtime_seconds >= 0),
    PRIMARY KEY (player_id, match_id)
);

CREATE TABLE player_mutes (
    player_id UUID NOT NULL REFERENCES players(id) ON DELETE CASCADE,
    target_id UUID NOT NULL REFERENCES players(id) ON DELETE CASCADE,
    text_muted BOOLEAN NOT NULL DEFAULT false,
    voice_muted BOOLEAN NOT NULL DEFAULT false,
    PRIMARY KEY (player_id, target_id),
    CHECK (player_id <> target_id)
);

CREATE TABLE player_reports (
    player_id UUID NOT NULL REFERENCES players(id) ON DELETE CASCADE,
    target_id UUID NOT NULL REFERENCES players(id) ON DELETE CASCADE,
    reason TEXT NOT NULL CHECK (reason IN ('harassment', 'cheating', 'inappropriate_name', 'other')),
    reported_on DATE NOT NULL DEFAULT ((now() AT TIME ZONE 'UTC')::date),
    reported_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (player_id, target_id, reason, reported_on),
    CHECK (player_id <> target_id)
);
