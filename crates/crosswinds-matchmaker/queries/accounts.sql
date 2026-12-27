--! lock_playfab_sign_in
WITH lock AS (
    SELECT pg_advisory_xact_lock(hashtextextended(:playfab_id::text, 43524401760413))
)
SELECT true AS locked
FROM lock;

--! get_player_by_playfab_id (playfab_id?)
SELECT
    id,
    display_name,
    public_tag
FROM players
WHERE playfab_id = :playfab_id;

--! create_account_player (playfab_id?)
WITH tag AS (
    SELECT nextval('player_public_tags') AS public_tag
)
INSERT INTO players (
    id,
    playfab_id,
    display_name,
    public_tag
)
SELECT
    :id,
    :playfab_id,
    'Player' || public_tag,
    public_tag
FROM tag
RETURNING
    id,
    display_name,
    public_tag;

--! create_account_session
INSERT INTO account_sessions (
    token_digest,
    player_id,
    expires_at
)
VALUES (
    :token_digest,
    :player_id,
    :expires_at
);

--! lock_player_by_credential_for_claim (credential?) : (playfab_id?)
SELECT
    id,
    playfab_id
FROM players
WHERE credential = :credential
FOR UPDATE;

--! claim_legacy_player_account (playfab_id?)
WITH tag AS (
    SELECT nextval('player_public_tags') AS public_tag
)
UPDATE players
SET
    playfab_id = :playfab_id,
    display_name = 'Player' || tag.public_tag,
    public_tag = tag.public_tag
FROM tag
WHERE id = :id
RETURNING
    id,
    display_name,
    players.public_tag;

--! authenticate_account_session
SELECT
    p.id,
    p.display_name,
    p.public_tag,
    s.expires_at
FROM account_sessions s
JOIN players p ON p.id = s.player_id
WHERE s.token_digest = :token_digest
    AND s.expires_at > :now
    AND p.playfab_id IS NOT NULL;

--! renew_account_session
UPDATE account_sessions
SET expires_at = :new_expires_at
WHERE token_digest = :token_digest
    AND expires_at > :now
    AND expires_at < :new_expires_at;

--! revoke_account_session
DELETE FROM account_sessions
WHERE token_digest = :token_digest
    AND expires_at > :now;

--! expire_account_sessions
DELETE FROM account_sessions
WHERE expires_at <= :now;

--! rename_account_player (display_name?)
UPDATE players
SET display_name = :display_name
WHERE id = :id
    AND playfab_id IS NOT NULL
RETURNING
    id,
    display_name,
    public_tag;

--! list_room_profiles (reservation_id?)
SELECT
    q.seat,
    p.display_name,
    p.public_tag
FROM queue_players q
JOIN players p ON p.id = q.player_id
WHERE q.reservation_id = :reservation_id
    AND q.seat IS NOT NULL
    AND p.playfab_id IS NOT NULL;
