CREATE TABLE campaign_seasons (
    id integer PRIMARY KEY,
    starts_at timestamptz NOT NULL UNIQUE,
    ends_at timestamptz NOT NULL,
    finalized_at timestamptz,
    CHECK (starts_at < ends_at),
    CHECK (finalized_at IS NULL OR finalized_at >= ends_at)
);

ALTER TABLE reservations ADD COLUMN season_id integer REFERENCES campaign_seasons;
ALTER TABLE match_results ADD COLUMN bridge_story jsonb;

CREATE INDEX reservations_by_unsettled_season ON reservations (season_id)
    WHERE state IN ('ready', 'starting', 'assigned');

CREATE TABLE campaign_standings (
    season_id integer NOT NULL REFERENCES campaign_seasons,
    player_id uuid NOT NULL REFERENCES players,
    rating double precision NOT NULL,
    uncertainty double precision NOT NULL,
    score integer NOT NULL,
    wins integer NOT NULL CHECK (wins >= 0),
    losses integer NOT NULL CHECK (losses >= 0),
    PRIMARY KEY (season_id, player_id)
);

CREATE INDEX campaign_standings_by_score
    ON campaign_standings (season_id, score DESC, player_id)
    WHERE wins + losses >= 10;

CREATE TABLE campaign_score_changes (
    match_id uuid NOT NULL REFERENCES match_results,
    player_id uuid NOT NULL REFERENCES players,
    score_before integer NOT NULL,
    score_after integer NOT NULL,
    PRIMARY KEY (match_id, player_id)
);

CREATE INDEX campaign_score_changes_by_player ON campaign_score_changes (player_id);
CREATE INDEX match_result_history_by_seat ON match_results USING gin (seats);
