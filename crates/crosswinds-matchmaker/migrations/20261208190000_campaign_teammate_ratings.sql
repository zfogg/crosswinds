CREATE TABLE teammate_ratings (
    members uuid[] PRIMARY KEY CHECK (cardinality(members) IN (2, 5)),
    effect double precision NOT NULL CHECK (effect BETWEEN -8 AND 8),
    games bigint NOT NULL CHECK (games > 0)
);

CREATE INDEX teammate_ratings_members ON teammate_ratings USING gin (members);

ALTER TABLE match_results ADD COLUMN teammate_ratings_recorded boolean NOT NULL DEFAULT false;

CREATE INDEX results_needing_teammate_ratings ON match_results (match_id)
    WHERE NOT teammate_ratings_recorded;
