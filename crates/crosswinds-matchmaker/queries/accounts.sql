-- name: LockPlayfabSignIn :exec
SELECT pg_advisory_xact_lock(hashtextextended(sqlc.arg('playfab_id')::text, 43524401760413));

-- name: GetPlayerByPlayfabId :one
-- optional
SELECT
    id,
    display_name,
    public_tag
FROM players
WHERE playfab_id = sqlc.narg('playfab_id');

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
    sqlc.arg('id'),
    sqlc.narg('playfab_id'),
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
    sqlc.arg('token_digest'),
    sqlc.arg('player_id'),
    sqlc.arg('expires_at')
);

-- name: LockPlayerByCredentialForClaim :one
-- optional
SELECT
    id,
    playfab_id
FROM players
WHERE credential = sqlc.narg('credential')
FOR UPDATE;

-- name: ClaimLegacyPlayerAccount :one
-- optional
WITH tag AS (
    SELECT nextval('player_public_tags') AS public_tag
)
UPDATE players
SET
    playfab_id = sqlc.narg('playfab_id'),
    display_name = 'Player' || tag.public_tag,
    public_tag = tag.public_tag
FROM tag
WHERE id = sqlc.arg('id')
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
WHERE s.token_digest = sqlc.arg('token_digest')
    AND s.expires_at > sqlc.arg('now');

-- name: RevokeAccountSession :execrows
DELETE FROM account_sessions
WHERE token_digest = sqlc.arg('token_digest')
    AND expires_at > sqlc.arg('now');

-- name: ExpireAccountSessions :execrows
DELETE FROM account_sessions
WHERE expires_at <= sqlc.arg('now');

-- name: RenameAccountPlayer :one
-- optional
UPDATE players
SET display_name = sqlc.narg('display_name')
WHERE id = sqlc.arg('id')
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
WHERE q.reservation_id = sqlc.narg('reservation_id')
    AND q.seat IS NOT NULL
    AND p.playfab_id IS NOT NULL;
