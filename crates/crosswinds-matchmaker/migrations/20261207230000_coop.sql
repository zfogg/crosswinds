ALTER TABLE reservations ADD COLUMN coop boolean NOT NULL DEFAULT false;

ALTER TABLE reservations ADD CONSTRAINT coop_unrated CHECK(NOT coop OR season_id IS NULL);

ALTER TABLE social_parties ADD COLUMN coop_check boolean NOT NULL DEFAULT false;
