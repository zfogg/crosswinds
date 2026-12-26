-- name: GetSocialLobbyForPlayer :one
-- optional
SELECT p.*
FROM social_parties p
JOIN social_members m ON m.party_id = p.id
WHERE m.player_id = sqlc.arg('player_id');

-- name: TouchPlayerSocialPresence :exec
UPDATE players
SET social_seen_at = sqlc.arg('now')
WHERE id = sqlc.arg('player_id')
    AND social_seen_at < sqlc.arg('now') - 8;

-- name: TouchSocialMemberPresence :exec
UPDATE social_members
SET seen_at = sqlc.arg('now')
WHERE player_id = sqlc.arg('player_id')
    AND seen_at < sqlc.arg('now') - 8;

-- name: CanPromotePartyLeader :one
SELECT EXISTS (
    SELECT 1
    FROM social_members me
    JOIN social_parties p ON p.id = me.party_id
    JOIN social_members owner ON owner.player_id = p.leader
    WHERE me.player_id = sqlc.arg('player_id')
        AND me.slot > 0
        AND p.queue_ticket IS NULL
        AND owner.seen_at < sqlc.arg('stale_before')
)::bool AS candidate;

-- name: PromoteExpiredPartyLeader :one
-- optional
UPDATE social_parties p
SET leader = sqlc.arg('player_id')
FROM
    social_members me,
    social_members owner
WHERE me.party_id = p.id
    AND me.player_id = sqlc.arg('player_id')
    AND me.slot > 0
    AND p.queue_ticket IS NULL
    AND owner.player_id = p.leader
    AND owner.seen_at < sqlc.arg('stale_before')
RETURNING p.id;

-- name: ListPlayerMutes :many
SELECT
    p.public_tag,
    m.text_muted,
    m.voice_muted
FROM player_mutes m
JOIN players p ON p.id = m.target_id
WHERE m.player_id = sqlc.arg('player_id')
    AND (m.text_muted OR m.voice_muted)
ORDER BY p.public_tag;

-- name: ListFriends :many
SELECT
    p.display_name,
    p.public_tag,
    f.accepted,
    (f.requester = sqlc.arg('player_id')::uuid)::bool AS outgoing,
    (p.social_seen_at > sqlc.arg('online_after')::bigint)::bool AS online
FROM friendships f
JOIN players p ON p.id = CASE WHEN f.low_player = sqlc.arg('player_id')::uuid THEN f.high_player ELSE f.low_player END
WHERE sqlc.arg('player_id')::uuid IN (f.low_player, f.high_player)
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
JOIN players p ON p.id = CASE WHEN f.low_player = sqlc.arg('player_id')::uuid THEN f.high_player ELSE f.low_player END
JOIN queue_players q ON q.player_id = p.id
JOIN reservations r ON r.id = q.reservation_id
WHERE sqlc.arg('player_id')::uuid IN (f.low_player, f.high_player)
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
WHERE i.player_id = sqlc.arg('player_id')
ORDER BY
    lower(p.display_name),
    p.public_tag;

-- name: ListChatBlockedTags :many
SELECT p.public_tag
FROM party_chat_blocks b
JOIN players p ON p.id = b.blocked_player
WHERE b.player_id = sqlc.arg('player_id');

-- name: ListPartyMembers :many
SELECT
    p.display_name,
    p.public_tag,
    m.slot,
    (m.player_id = sqlc.arg('leader_id')::uuid)::bool AS is_leader,
    (m.preferences IS NOT NULL)::bool AS is_ready,
    EXISTS (
        SELECT 1
        FROM queue_players q
        WHERE q.ticket_id = sqlc.narg('queue_ticket')::uuid
            AND q.player_id = m.player_id
    )::bool AS is_queued
FROM social_members m
JOIN players p ON p.id = m.player_id
WHERE m.party_id = sqlc.arg('party_id')
ORDER BY
    m.slot = 0,
    m.slot;

-- name: GetSpectatableReservation :one
-- optional
SELECT
    r.region,
    r.port
FROM reservations r
WHERE r.id = sqlc.arg('reservation_id')
    AND r.state = 'assigned'
    AND r.port IS NOT NULL
    AND EXISTS (
        SELECT 1
        FROM queue_players q
        JOIN friendships f ON f.accepted
            AND ((f.low_player = sqlc.arg('viewer_id')::uuid AND f.high_player = q.player_id) OR (f.high_player = sqlc.arg('viewer_id')::uuid AND f.low_player = q.player_id))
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
JOIN social_members me ON me.player_id = sqlc.arg('viewer_id')
WHERE c.party_id = sqlc.arg('party_id')
    AND c.id > me.chat_after
    AND NOT EXISTS (
        SELECT 1
        FROM party_chat_blocks b
        WHERE (b.player_id = sqlc.arg('viewer_id') AND b.blocked_player = c.sender)
            OR (b.player_id = c.sender AND b.blocked_player = sqlc.arg('viewer_id'))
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
    sqlc.arg('party_id'),
    sqlc.arg('sender_id'),
    sqlc.arg('body')
WHERE NOT EXISTS (
    SELECT 1
    FROM party_messages
    WHERE party_id = sqlc.arg('party_id')
        AND sender = sqlc.arg('sender_id')
        AND sent_at > now() - interval '500 milliseconds'
);

-- name: PrunePartyChatMessages :exec
DELETE FROM party_messages pm
WHERE pm.party_id = sqlc.arg('party_id')
    AND pm.id < (
        SELECT pm2.id
        FROM party_messages pm2
        WHERE pm2.party_id = sqlc.arg('party_id')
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
    sqlc.arg('reporter_id'),
    c.id,
    c.sender,
    c.body
FROM party_messages c
JOIN social_members me ON me.player_id = sqlc.arg('reporter_id')
WHERE c.party_id = sqlc.arg('party_id')
    AND c.id = sqlc.arg('message_id')
    AND c.id > me.chat_after
    AND c.sender <> sqlc.arg('reporter_id')
ON CONFLICT DO NOTHING;

-- name: GetPlayerIdByPublicTag :one
-- optional
SELECT id
FROM players
WHERE public_tag = sqlc.narg('public_tag');

-- name: PlayerDisplayNameMatches :one
SELECT (lower(display_name) = lower(sqlc.arg('display_name')::text))::bool AS matches
FROM players
WHERE id = sqlc.arg('player_id');

-- name: InsertFriendRequest :exec
INSERT INTO friendships (
    low_player,
    high_player,
    requester
)
VALUES (
    least(sqlc.arg('requester_id')::uuid, sqlc.arg('target_id')::uuid),
    greatest(sqlc.arg('requester_id')::uuid, sqlc.arg('target_id')::uuid),
    sqlc.arg('requester_id')::uuid
)
ON CONFLICT DO NOTHING;

-- name: IsEitherPlayerAtFriendLimit :one
SELECT EXISTS (
    SELECT 1
    FROM unnest(ARRAY[sqlc.arg('first_id')::uuid, sqlc.arg('second_id')::uuid]::uuid[]) AS each(id)
    WHERE (
        SELECT count(*)
        FROM friendships
        WHERE accepted
            AND (low_player = each.id OR high_player = each.id)
    ) >= sqlc.arg('friend_limit')::bigint
)::bool AS full;

-- name: GetFriendshipAcceptedStatus :one
-- optional
SELECT accepted
FROM friendships
WHERE low_player = least(sqlc.arg('player_id')::uuid, sqlc.arg('other_id')::uuid)
    AND high_player = greatest(sqlc.arg('player_id')::uuid, sqlc.arg('other_id')::uuid)
    AND requester = sqlc.arg('other_id')::uuid;

-- name: AcceptFriendship :execrows
UPDATE friendships
SET accepted = true
WHERE low_player = least(sqlc.arg('player_id')::uuid, sqlc.arg('other_id')::uuid)
    AND high_player = greatest(sqlc.arg('player_id')::uuid, sqlc.arg('other_id')::uuid)
    AND requester = sqlc.arg('other_id')::uuid;

-- name: DeleteFriendship :exec
DELETE FROM friendships
WHERE low_player = least(sqlc.arg('player_id')::uuid, sqlc.arg('other_id')::uuid)
    AND high_player = greatest(sqlc.arg('player_id')::uuid, sqlc.arg('other_id')::uuid);

-- name: DeleteInvitesBetweenPlayers :exec
DELETE FROM social_invites
WHERE (inviter = sqlc.arg('player_id') AND player_id = sqlc.arg('other_id'))
    OR (inviter = sqlc.arg('other_id') AND player_id = sqlc.arg('player_id'));

-- name: ClearPartyCheck :exec
UPDATE social_parties
SET
    active_check = NULL,
    check_expires = NULL
WHERE id = sqlc.arg('party_id');

-- name: ClearPartyMemberPreferences :exec
UPDATE social_members
SET preferences = NULL
WHERE party_id = sqlc.arg('party_id');

-- name: FindAvailablePartySlot :one
-- optional
SELECT slot::smallint AS slot
FROM unnest(ARRAY[1, 2, 3, 4, 5, 0]) WITH ORDINALITY AS available(slot, position)
WHERE NOT EXISTS (
    SELECT 1
    FROM social_members
    WHERE party_id = sqlc.arg('party_id')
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
    sqlc.arg('party_id'),
    sqlc.arg('player_id'),
    sqlc.arg('slot')
);

-- name: ListOtherPartyMembers :many
SELECT player_id
FROM social_members
WHERE party_id = sqlc.arg('party_id')
    AND player_id <> sqlc.arg('player_id');

-- name: DeleteInvitesForPlayer :exec
DELETE FROM social_invites
WHERE player_id = sqlc.arg('player_id');

-- name: DeletePartyMember :execrows
DELETE FROM social_members
WHERE party_id = sqlc.arg('party_id')
    AND player_id = sqlc.arg('player_id');

-- name: DeleteInvitesByInviter :exec
DELETE FROM social_invites
WHERE party_id = sqlc.arg('party_id')
    AND inviter = sqlc.arg('inviter_id');

-- name: GetNextPartyLeader :one
-- optional
SELECT player_id
FROM social_members
WHERE party_id = sqlc.arg('party_id')
ORDER BY
    slot = 0,
    slot
LIMIT 1;

-- name: SetPartyLeader :exec
UPDATE social_parties
SET leader = sqlc.arg('leader_id')
WHERE id = sqlc.arg('party_id');

-- name: DeleteParty :exec
DELETE FROM social_parties
WHERE id = sqlc.arg('party_id');

-- name: ListBenchSwapOccupants :many
SELECT player_id
FROM social_members
WHERE party_id = sqlc.arg('party_id')
    AND slot IN (0, sqlc.arg('role'))
ORDER BY slot;

-- name: SwapPartyBenchSlots :exec
UPDATE social_members
SET slot = sqlc.arg('role') - slot
WHERE party_id = sqlc.arg('party_id')
    AND slot IN (0, sqlc.arg('role'));

-- name: ListActivePartyMembersForLaunch :many
SELECT
    player_id,
    slot,
    preferences
FROM social_members
WHERE party_id = sqlc.arg('party_id')
    AND slot > 0
ORDER BY slot;

-- name: AnyPlayerInQueue :one
SELECT EXISTS (
    SELECT 1
    FROM queue_players
    WHERE player_id = ANY(sqlc.arg('player_ids')::uuid[])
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
    sqlc.arg('id'),
    sqlc.arg('region'),
    sqlc.arg('deadline'),
    'starting',
    sqlc.narg('expires_at'),
    true
);

-- name: CreateSocialTicket :exec
INSERT INTO tickets (
    id,
    expected_size,
    queued_at
)
VALUES (
    sqlc.arg('id'),
    sqlc.arg('expected_size'),
    sqlc.arg('queued_at')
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
    sqlc.arg('player_id'),
    sqlc.arg('ticket_id'),
    sqlc.arg('preferences'),
    sqlc.arg('flushed_at'),
    sqlc.narg('locked_role'),
    sqlc.narg('admission_traceparent'),
    sqlc.narg('reservation_id'),
    sqlc.narg('seat'),
    sqlc.arg('accepted')
);

-- name: MarkPartyLaunched :exec
UPDATE social_parties
SET
    last_launch = sqlc.narg('ticket_id'),
    queue_ticket = sqlc.narg('ticket_id')
WHERE id = sqlc.arg('party_id');

-- name: InsertPlayerReport :exec
INSERT INTO player_reports (
    player_id,
    target_id,
    reason
)
VALUES (
    sqlc.arg('player_id'),
    sqlc.arg('target_id'),
    sqlc.arg('reason')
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
    sqlc.arg('player_id'),
    sqlc.arg('target_id'),
    coalesce(sqlc.narg('text_muted')::boolean, false),
    coalesce(sqlc.narg('voice_muted')::boolean, false)
)
ON CONFLICT (player_id, target_id) DO UPDATE SET
    text_muted = coalesce(sqlc.narg('text_muted')::boolean, player_mutes.text_muted),
    voice_muted = coalesce(sqlc.narg('voice_muted')::boolean, player_mutes.voice_muted);

-- name: DeleteEmptyPlayerMute :exec
DELETE FROM player_mutes
WHERE player_id = sqlc.arg('player_id')
    AND target_id = sqlc.arg('target_id')
    AND NOT text_muted
    AND NOT voice_muted;

-- name: InsertChatBlock :exec
INSERT INTO party_chat_blocks (
    player_id,
    blocked_player
)
VALUES (
    sqlc.arg('player_id'),
    sqlc.arg('blocked_player')
)
ON CONFLICT DO NOTHING;

-- name: DeleteChatBlock :exec
DELETE FROM party_chat_blocks
WHERE player_id = sqlc.arg('player_id')
    AND blocked_player = sqlc.arg('blocked_player');

-- name: CreateSocialParty :exec
INSERT INTO social_parties (
    id,
    leader
)
VALUES (
    sqlc.arg('id'),
    sqlc.arg('leader_id')
);

-- name: ConsumeSocialInvite :one
-- optional
DELETE FROM social_invites
WHERE player_id = sqlc.arg('player_id')
    AND inviter = sqlc.arg('inviter_id')
RETURNING party_id;

-- name: PromotePartyMemberIfInParty :execrows
UPDATE social_parties
SET leader = sqlc.arg('new_leader_id')
WHERE id = sqlc.arg('party_id')
    AND EXISTS (
        SELECT 1
        FROM social_members
        WHERE party_id = sqlc.arg('party_id')
            AND player_id = sqlc.arg('new_leader_id')
    );

-- name: ArePlayersAcceptedFriends :one
SELECT EXISTS (
    SELECT 1
    FROM friendships
    WHERE low_player = least(sqlc.arg('player_id')::uuid, sqlc.arg('other_id')::uuid)
        AND high_player = greatest(sqlc.arg('player_id')::uuid, sqlc.arg('other_id')::uuid)
        AND accepted
)::bool AS accepted;

-- name: UpsertSocialInvite :exec
INSERT INTO social_invites (
    party_id,
    player_id,
    inviter
)
VALUES (
    sqlc.arg('party_id'),
    sqlc.arg('player_id'),
    sqlc.arg('inviter_id')
)
ON CONFLICT (party_id, player_id) DO UPDATE SET
    inviter = excluded.inviter;

-- name: GetSocialMemberSlot :one
SELECT slot
FROM social_members
WHERE player_id = sqlc.arg('player_id');

-- name: IsPartySlotAvailable :one
SELECT (NOT EXISTS (
    SELECT 1
    FROM social_members
    WHERE party_id = sqlc.arg('party_id')
        AND slot = sqlc.arg('slot')
))::bool AS available;

-- name: SetSocialMemberSlot :exec
UPDATE social_members
SET slot = sqlc.arg('slot')
WHERE player_id = sqlc.arg('player_id');

-- name: StartPartyReadyCheck :exec
UPDATE social_parties
SET
    active_check = sqlc.narg('active_check'),
    check_expires = sqlc.narg('check_expires'),
    coop_check = sqlc.arg('coop_check')
WHERE id = sqlc.arg('party_id');

-- name: SetSocialMemberReadyPreferences :execrows
UPDATE social_members
SET preferences = sqlc.narg('preferences')
WHERE player_id = sqlc.arg('player_id')
    AND slot > 0;

-- name: IsSocialMemberActiveSlot :one
SELECT (slot > 0)::bool AS active
FROM social_members
WHERE player_id = sqlc.arg('player_id');
