-- name: GetSocialLobbyForPlayer :one
-- optional
SELECT p.*
FROM social_parties p
JOIN social_members m ON m.party_id = p.id
WHERE m.player_id = $1;

-- name: TouchPlayerSocialPresence :exec
UPDATE players
SET social_seen_at = $2
WHERE id = $1
    AND social_seen_at < $2 - 8;

-- name: TouchSocialMemberPresence :exec
UPDATE social_members
SET seen_at = $2
WHERE player_id = $1
    AND seen_at < $2 - 8;

-- name: CanPromotePartyLeader :one
SELECT EXISTS (
    SELECT 1
    FROM social_members me
    JOIN social_parties p ON p.id = me.party_id
    JOIN social_members owner ON owner.player_id = p.leader
    WHERE me.player_id = $1
        AND me.slot > 0
        AND p.queue_ticket IS NULL
        AND owner.seen_at < $2
)::bool AS candidate;

-- name: PromoteExpiredPartyLeader :one
-- optional
UPDATE social_parties p
SET leader = $1
FROM
    social_members me,
    social_members owner
WHERE me.party_id = p.id
    AND me.player_id = $1
    AND me.slot > 0
    AND p.queue_ticket IS NULL
    AND owner.player_id = p.leader
    AND owner.seen_at < $2
RETURNING p.id;

-- name: ListPlayerMutes :many
SELECT
    p.public_tag,
    m.text_muted,
    m.voice_muted
FROM player_mutes m
JOIN players p ON p.id = m.target_id
WHERE m.player_id = $1
    AND (m.text_muted OR m.voice_muted)
ORDER BY p.public_tag;

-- name: ListFriends :many
SELECT
    p.display_name,
    p.public_tag,
    f.accepted,
    (f.requester = $1::uuid)::bool AS outgoing,
    (p.social_seen_at > $2::bigint)::bool AS online
FROM friendships f
JOIN players p ON p.id = CASE WHEN f.low_player = $1::uuid THEN f.high_player ELSE f.low_player END
WHERE $1::uuid IN (f.low_player, f.high_player)
ORDER BY
    lower(p.display_name),
    p.public_tag;

-- name: ListFriendActiveMatches :many
-- nullable: mode, hero
SELECT
    p.public_tag,
    r.id AS reservation_id,
    coalesce(q.flushed_at, r.deadline)::bigint AS started_at,
    (q.preferences ->> 'mode')::text AS mode,
    (q.preferences ->> 'hero')::text AS hero
FROM friendships f
JOIN players p ON p.id = CASE WHEN f.low_player = $1::uuid THEN f.high_player ELSE f.low_player END
JOIN queue_players q ON q.player_id = p.id
JOIN reservations r ON r.id = q.reservation_id
WHERE $1::uuid IN (f.low_player, f.high_player)
    AND f.accepted
    AND r.state = 'assigned'
ORDER BY
    coalesce(q.flushed_at, r.deadline) DESC,
    p.public_tag;

-- name: ListSocialInvites :many
SELECT
    p.display_name,
    p.public_tag
FROM social_invites i
JOIN players p ON p.id = i.inviter
WHERE i.player_id = $1
ORDER BY
    lower(p.display_name),
    p.public_tag;

-- name: ListChatBlockedTags :many
SELECT p.public_tag
FROM party_chat_blocks b
JOIN players p ON p.id = b.blocked_player
WHERE b.player_id = $1;

-- name: ListPartyMembers :many
SELECT
    p.display_name,
    p.public_tag,
    m.slot,
    (m.player_id = $2::uuid)::bool AS is_leader,
    (m.preferences IS NOT NULL)::bool AS is_ready,
    EXISTS (
        SELECT 1
        FROM queue_players q
        WHERE q.ticket_id = sqlc.narg('queue_ticket')::uuid
            AND q.player_id = m.player_id
    )::bool AS is_queued
FROM social_members m
JOIN players p ON p.id = m.player_id
WHERE m.party_id = $1
ORDER BY
    m.slot = 0,
    m.slot;

-- name: GetSpectatableReservation :one
-- optional
SELECT
    r.region,
    r.port
FROM reservations r
WHERE r.id = $1
    AND r.state = 'assigned'
    AND r.port IS NOT NULL
    AND EXISTS (
        SELECT 1
        FROM queue_players q
        JOIN friendships f ON f.accepted
            AND ((f.low_player = $2::uuid AND f.high_player = q.player_id) OR (f.high_player = $2::uuid AND f.low_player = q.player_id))
        WHERE q.reservation_id = r.id
    );

-- name: ListPartyChatHistory :many
SELECT
    c.id,
    p.display_name,
    p.public_tag,
    c.body
FROM party_messages c
JOIN players p ON p.id = c.sender
JOIN social_members me ON me.player_id = $2
WHERE c.party_id = $1
    AND c.id > me.chat_after
    AND NOT EXISTS (
        SELECT 1
        FROM party_chat_blocks b
        WHERE (b.player_id = $2 AND b.blocked_player = c.sender)
            OR (b.player_id = c.sender AND b.blocked_player = $2)
    )
ORDER BY c.id DESC
LIMIT 24;

-- name: InsertPartyChatMessage :execrows
INSERT INTO party_messages (
    party_id,
    sender,
    body
)
SELECT
    $1,
    $2,
    $3
WHERE NOT EXISTS (
    SELECT 1
    FROM party_messages
    WHERE party_id = $1
        AND sender = $2
        AND sent_at > now() - interval '500 milliseconds'
);

-- name: PrunePartyChatMessages :exec
DELETE FROM party_messages pm
WHERE pm.party_id = $1
    AND pm.id < (
        SELECT pm2.id
        FROM party_messages pm2
        WHERE pm2.party_id = $1
        ORDER BY pm2.id DESC
        OFFSET 63
        LIMIT 1
    );

-- name: InsertPartyChatReport :execrows
INSERT INTO party_chat_reports (
    reporter,
    message_id,
    sender,
    body
)
SELECT
    $2,
    c.id,
    c.sender,
    c.body
FROM party_messages c
JOIN social_members me ON me.player_id = $2
WHERE c.party_id = $1
    AND c.id = $3
    AND c.id > me.chat_after
    AND c.sender <> $2
ON CONFLICT DO NOTHING;

-- name: GetPlayerIdByPublicTag :one
-- optional
SELECT id
FROM players
WHERE public_tag = $1;

-- name: PlayerDisplayNameMatches :one
SELECT (lower(display_name) = lower($2::text))::bool AS matches
FROM players
WHERE id = $1;

-- name: InsertFriendRequest :exec
INSERT INTO friendships (
    low_player,
    high_player,
    requester
)
VALUES (
    least($1::uuid, $2::uuid),
    greatest($1::uuid, $2::uuid),
    $1::uuid
)
ON CONFLICT DO NOTHING;

-- name: IsEitherPlayerAtFriendLimit :one
SELECT EXISTS (
    SELECT 1
    FROM unnest(ARRAY[$1::uuid, $2::uuid]::uuid[]) AS each(id)
    WHERE (
        SELECT count(*)
        FROM friendships
        WHERE accepted
            AND (low_player = each.id OR high_player = each.id)
    ) >= $3::bigint
)::bool AS full;

-- name: GetFriendshipAcceptedStatus :one
-- optional
SELECT accepted
FROM friendships
WHERE low_player = least($1::uuid, $2::uuid)
    AND high_player = greatest($1::uuid, $2::uuid)
    AND requester = $2::uuid;

-- name: AcceptFriendship :execrows
UPDATE friendships
SET accepted = true
WHERE low_player = least($1::uuid, $2::uuid)
    AND high_player = greatest($1::uuid, $2::uuid)
    AND requester = $2::uuid;

-- name: DeleteFriendship :exec
DELETE FROM friendships
WHERE low_player = least($1::uuid, $2::uuid)
    AND high_player = greatest($1::uuid, $2::uuid);

-- name: DeleteInvitesBetweenPlayers :exec
DELETE FROM social_invites
WHERE (inviter = $1 AND player_id = $2)
    OR (inviter = $2 AND player_id = $1);

-- name: ClearPartyCheck :exec
UPDATE social_parties
SET
    active_check = NULL,
    check_expires = NULL
WHERE id = $1;

-- name: ClearPartyMemberPreferences :exec
UPDATE social_members
SET preferences = NULL
WHERE party_id = $1;

-- name: FindAvailablePartySlot :one
-- optional
SELECT slot::smallint AS slot
FROM unnest(ARRAY[1, 2, 3, 4, 5, 0]) WITH ORDINALITY AS available(slot, position)
WHERE NOT EXISTS (
    SELECT 1
    FROM social_members
    WHERE party_id = $1
        AND social_members.slot = available.slot
)
ORDER BY position
LIMIT 1;

-- name: InsertPartyMember :exec
INSERT INTO social_members (
    party_id,
    player_id,
    slot
)
VALUES (
    $1,
    $2,
    $3
);

-- name: ListOtherPartyMembers :many
SELECT player_id
FROM social_members
WHERE party_id = $1
    AND player_id <> $2;

-- name: DeleteInvitesForPlayer :exec
DELETE FROM social_invites
WHERE player_id = $1;

-- name: DeletePartyMember :execrows
DELETE FROM social_members
WHERE party_id = $1
    AND player_id = $2;

-- name: DeleteInvitesByInviter :exec
DELETE FROM social_invites
WHERE party_id = $1
    AND inviter = $2;

-- name: GetNextPartyLeader :one
-- optional
SELECT player_id
FROM social_members
WHERE party_id = $1
ORDER BY
    slot = 0,
    slot
LIMIT 1;

-- name: SetPartyLeader :exec
UPDATE social_parties
SET leader = $2
WHERE id = $1;

-- name: DeleteParty :exec
DELETE FROM social_parties
WHERE id = $1;

-- name: ListBenchSwapOccupants :many
SELECT player_id
FROM social_members
WHERE party_id = $1
    AND slot IN (0, $2)
ORDER BY slot;

-- name: SwapPartyBenchSlots :exec
UPDATE social_members
SET slot = $2 - slot
WHERE party_id = $1
    AND slot IN (0, $2);

-- name: ListActivePartyMembersForLaunch :many
SELECT
    player_id,
    slot,
    preferences
FROM social_members
WHERE party_id = $1
    AND slot > 0
ORDER BY slot;

-- name: AnyPlayerInQueue :one
SELECT EXISTS (
    SELECT 1
    FROM queue_players
    WHERE player_id = ANY($1::uuid[])
)::bool AS unavailable;

-- name: CreateCoopReservation :exec
INSERT INTO reservations (
    id,
    region,
    deadline,
    state,
    expires_at,
    coop
)
VALUES (
    $1,
    $2,
    $3,
    'starting',
    $4,
    true
);

-- name: CreateSocialTicket :exec
INSERT INTO tickets (
    id,
    expected_size,
    queued_at
)
VALUES (
    $1,
    $2,
    $3
);

-- name: InsertSocialQueuePlayer :exec
INSERT INTO queue_players (
    player_id,
    ticket_id,
    preferences,
    flushed_at,
    locked_role,
    admission_traceparent,
    reservation_id,
    seat,
    accepted
)
VALUES (
    $1,
    $2,
    $3,
    $4,
    $5,
    $6,
    $7,
    $8,
    $9
);

-- name: MarkPartyLaunched :exec
UPDATE social_parties
SET
    last_launch = $2,
    queue_ticket = $2
WHERE id = $1;

-- name: InsertPlayerReport :exec
INSERT INTO player_reports (
    player_id,
    target_id,
    reason
)
VALUES (
    $1,
    $2,
    $3
)
ON CONFLICT DO NOTHING;

-- name: UpsertPlayerMute :exec
INSERT INTO player_mutes (
    player_id,
    target_id,
    text_muted,
    voice_muted
)
VALUES (
    $1,
    $2,
    coalesce(sqlc.narg('text_muted')::boolean, false),
    coalesce(sqlc.narg('voice_muted')::boolean, false)
)
ON CONFLICT (player_id, target_id) DO UPDATE SET
    text_muted = coalesce(sqlc.narg('text_muted')::boolean, player_mutes.text_muted),
    voice_muted = coalesce(sqlc.narg('voice_muted')::boolean, player_mutes.voice_muted);

-- name: DeleteEmptyPlayerMute :exec
DELETE FROM player_mutes
WHERE player_id = $1
    AND target_id = $2
    AND NOT text_muted
    AND NOT voice_muted;

-- name: InsertChatBlock :exec
INSERT INTO party_chat_blocks (
    player_id,
    blocked_player
)
VALUES (
    $1,
    $2
)
ON CONFLICT DO NOTHING;

-- name: DeleteChatBlock :exec
DELETE FROM party_chat_blocks
WHERE player_id = $1
    AND blocked_player = $2;

-- name: CreateSocialParty :exec
INSERT INTO social_parties (
    id,
    leader
)
VALUES (
    $1,
    $2
);

-- name: ConsumeSocialInvite :one
-- optional
DELETE FROM social_invites
WHERE player_id = $1
    AND inviter = $2
RETURNING party_id;

-- name: PromotePartyMemberIfInParty :execrows
UPDATE social_parties
SET leader = $2
WHERE id = $1
    AND EXISTS (
        SELECT 1
        FROM social_members
        WHERE party_id = $1
            AND player_id = $2
    );

-- name: ArePlayersAcceptedFriends :one
SELECT EXISTS (
    SELECT 1
    FROM friendships
    WHERE low_player = least($1::uuid, $2::uuid)
        AND high_player = greatest($1::uuid, $2::uuid)
        AND accepted
)::bool AS accepted;

-- name: UpsertSocialInvite :exec
INSERT INTO social_invites (
    party_id,
    player_id,
    inviter
)
VALUES (
    $1,
    $2,
    $3
)
ON CONFLICT (party_id, player_id) DO UPDATE SET
    inviter = excluded.inviter;

-- name: GetSocialMemberSlot :one
SELECT slot
FROM social_members
WHERE player_id = $1;

-- name: IsPartySlotAvailable :one
SELECT (NOT EXISTS (
    SELECT 1
    FROM social_members
    WHERE party_id = $1
        AND slot = $2
))::bool AS available;

-- name: SetSocialMemberSlot :exec
UPDATE social_members
SET slot = $2
WHERE player_id = $1;

-- name: StartPartyReadyCheck :exec
UPDATE social_parties
SET
    active_check = $2,
    check_expires = $3,
    coop_check = $4
WHERE id = $1;

-- name: SetSocialMemberReadyPreferences :execrows
UPDATE social_members
SET preferences = $2
WHERE player_id = $1
    AND slot > 0;

-- name: IsSocialMemberActiveSlot :one
SELECT (slot > 0)::bool AS active
FROM social_members
WHERE player_id = $1;
