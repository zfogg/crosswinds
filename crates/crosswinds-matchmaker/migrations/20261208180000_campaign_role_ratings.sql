CREATE TABLE player_role_ratings (
    player_id uuid NOT NULL REFERENCES players(id),
    role smallint NOT NULL CHECK (role BETWEEN 1 AND 5),
    rating double precision NOT NULL,
    uncertainty double precision NOT NULL CHECK (uncertainty > 0),
    games bigint NOT NULL CHECK (games > 0),
    PRIMARY KEY (player_id, role)
);

ALTER TABLE match_results ADD COLUMN role_ratings_recorded boolean NOT NULL DEFAULT false;

CREATE INDEX results_needing_role_ratings ON match_results (match_id)
    WHERE NOT role_ratings_recorded;
