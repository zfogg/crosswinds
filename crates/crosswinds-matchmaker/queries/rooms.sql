-- name: TryAcquireWorkerLock :one
SELECT pg_try_advisory_lock(43524401760412)::bool AS acquired;

-- name: PingWorkerLock :exec
SELECT 1;

-- name: GetVoiceAccess :one
-- optional
SELECT
    m.party_id,
    p.public_tag,
    ARRAY(
        SELECT
            CASE
                WHEN b.player_id = sqlc.arg('player_id') THEN b.blocked_player
                ELSE b.player_id
            END
        FROM party_chat_blocks b
        WHERE sqlc.arg('player_id') IN (b.player_id, b.blocked_player)
    )::uuid[] AS blocks
FROM social_members m
JOIN players p ON p.id = m.player_id
WHERE m.player_id = sqlc.arg('player_id');
