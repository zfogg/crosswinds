CREATE TABLE matchmaking_quality_samples (
    match_id uuid PRIMARY KEY REFERENCES match_results(match_id),
    win_odds_gap double precision NOT NULL CHECK (win_odds_gap BETWEEN 0 AND 0.5),
    role_gap double precision NOT NULL CHECK (role_gap >= 0),
    players uuid[] NOT NULL CHECK (cardinality(players) = 10)
);
ALTER TABLE match_results ADD COLUMN quality_sample_recorded boolean NOT NULL DEFAULT false;
CREATE INDEX results_needing_quality_samples ON match_results (match_id) WHERE NOT quality_sample_recorded;
