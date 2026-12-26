ALTER TABLE reservations ADD COLUMN arena boolean NOT NULL DEFAULT false;

ALTER TABLE party_occasions ADD COLUMN arena boolean NOT NULL DEFAULT false;
