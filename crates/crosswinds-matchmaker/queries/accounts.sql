-- name: LockPlayfabSignIn :exec
SELECT pg_advisory_xact_lock(hashtextextended($1::text, 43524401760413));

-- name: GetPlayerByPlayfabId :one
-- optional
SELECT
    id,
    display_name,
    public_tag
FROM players
WHERE playfab_id = $1;

-- name: CreateAccountPlayer :one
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
    $1,
    $2,
    'Player' || public_tag,
    public_tag
FROM tag
RETURNING
    id,
    display_name,
    public_tag;

-- name: CreateAccountSession :exec
INSERT INTO account_sessions (
    token_digest,
    player_id,
    expires_at
)
VALUES (
    $1,
    $2,
    $3
);

-- name: LockPlayerByCredentialForClaim :one
-- optional
SELECT
    id,
    playfab_id
FROM players
WHERE credential = $1
FOR UPDATE;

-- name: ClaimLegacyPlayerAccount :one
-- optional
WITH tag AS (
    SELECT nextval('player_public_tags') AS public_tag
)
UPDATE players
SET
    playfab_id = $2,
    display_name = 'Player' || tag.public_tag,
    public_tag = tag.public_tag
FROM tag
WHERE id = $1
RETURNING
    id,
    display_name,
    players.public_tag;

-- name: AuthenticateAccountSession :one
-- optional
SELECT
    p.id,
    p.display_name,
    p.public_tag
FROM account_sessions s
JOIN players p ON p.id = s.player_id
WHERE s.token_digest = $1
    AND s.expires_at > $2;

-- name: RevokeAccountSession :execrows
DELETE FROM account_sessions
WHERE token_digest = $1
    AND expires_at > $2;

-- name: ExpireAccountSessions :execrows
DELETE FROM account_sessions
WHERE expires_at <= $1;

-- name: RenameAccountPlayer :one
-- optional
UPDATE players
SET display_name = $2
WHERE id = $1
    AND playfab_id IS NOT NULL
RETURNING
    id,
    display_name,
    public_tag;

-- name: ListRoomProfiles :many
SELECT
    q.seat,
    p.display_name,
    p.public_tag
FROM queue_players q
JOIN players p ON p.id = q.player_id
WHERE q.reservation_id = $1
    AND q.seat IS NOT NULL
    AND p.playfab_id IS NOT NULL;
