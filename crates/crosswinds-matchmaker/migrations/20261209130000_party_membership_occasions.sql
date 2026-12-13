-- Earlier Arena occasions were keyed by match, so they cannot identify a party.
DELETE FROM party_occasions WHERE arena;

-- Existing rows represent mode-independent Friends & Party memberships.
ALTER TABLE party_occasions ADD COLUMN shared boolean NOT NULL DEFAULT true;
ALTER TABLE party_occasions DROP CONSTRAINT party_occasions_pkey;
ALTER TABLE party_occasions ADD PRIMARY KEY (party_id, low_player, high_player, arena, shared);
