--! get_social_lobby_for_player : (active_check?, check_expires?, last_launch?, queue_ticket?)
SELECT p.*
FROM social_parties p
JOIN social_members m ON m.party_id = p.id
WHERE m.player_id = :player_id;

--! touch_player_social_presence
UPDATE players
SET social_seen_at = :now::bigint
WHERE id = :player_id
    AND social_seen_at < :now::bigint - 8;

--! touch_social_member_presence
UPDATE social_members
SET seen_at = :now::bigint
WHERE player_id = :player_id
    AND seen_at < :now::bigint - 8;

--! can_promote_party_leader
SELECT EXISTS (
    SELECT 1
    FROM social_members me
    JOIN social_parties p ON p.id = me.party_id
    JOIN social_members owner ON owner.player_id = p.leader
    WHERE me.player_id = :player_id
        AND me.slot > 0
        AND p.queue_ticket IS NULL
        AND owner.seen_at < :stale_before
)::bool AS candidate;

--! promote_expired_party_leader
UPDATE social_parties p
SET leader = :player_id
FROM
    social_members me,
    social_members owner
WHERE me.party_id = p.id
    AND me.player_id = :player_id
    AND me.slot > 0
    AND p.queue_ticket IS NULL
    AND owner.player_id = p.leader
    AND owner.seen_at < :stale_before
RETURNING p.id;

--! list_player_mutes : (public_tag?)
SELECT
    p.public_tag,
    m.text_muted,
    m.voice_muted
FROM player_mutes m
JOIN players p ON p.id = m.target_id
WHERE m.player_id = :player_id
    AND (m.text_muted OR m.voice_muted)
ORDER BY p.public_tag;

--! list_friends : (display_name?, public_tag?)
SELECT
    p.display_name,
    p.public_tag,
    f.accepted,
    (f.requester = :player_id::uuid)::bool AS outgoing,
    (p.social_seen_at > :online_after::bigint)::bool AS online
FROM friendships f
JOIN players p ON p.id = CASE WHEN f.low_player = :player_id::uuid THEN f.high_player ELSE f.low_player END
WHERE :player_id::uuid IN (f.low_player, f.high_player)
ORDER BY
    lower(p.display_name),
    p.public_tag;

--! list_friend_active_matches : (public_tag?, mode?, hero?)
SELECT
    p.public_tag,
    r.id AS reservation_id,
    coalesce(q.flushed_at, r.deadline)::bigint AS started_at,
    (q.preferences ->> 'mode')::text AS mode,
    (q.preferences ->> 'hero')::text AS hero
FROM friendships f
JOIN players p ON p.id = CASE WHEN f.low_player = :player_id::uuid THEN f.high_player ELSE f.low_player END
JOIN queue_players q ON q.player_id = p.id
JOIN reservations r ON r.id = q.reservation_id
WHERE :player_id::uuid IN (f.low_player, f.high_player)
    AND f.accepted
    AND r.state = 'assigned'
    AND (r.expires_at IS NULL OR r.expires_at > :now)
    AND NOT EXISTS (
        SELECT 1
        FROM match_results mr
        WHERE mr.match_id = r.id
    )
ORDER BY
    coalesce(q.flushed_at, r.deadline) DESC,
    p.public_tag;

--! list_social_invites : (display_name?, public_tag?)
SELECT
    p.display_name,
    p.public_tag
FROM social_invites i
JOIN players p ON p.id = i.inviter
WHERE i.player_id = :player_id
ORDER BY
    lower(p.display_name),
    p.public_tag;

--! list_chat_blocked_tags : (public_tag?)
SELECT p.public_tag
FROM party_chat_blocks b
JOIN players p ON p.id = b.blocked_player
WHERE b.player_id = :player_id;

--! list_party_members (queue_ticket?) : (display_name?, public_tag?)
SELECT
    p.display_name,
    p.public_tag,
    m.slot,
    (m.player_id = :leader_id::uuid)::bool AS is_leader,
    (m.preferences IS NOT NULL)::bool AS is_ready,
    EXISTS (
        SELECT 1
        FROM queue_players q
        WHERE q.ticket_id = :queue_ticket::uuid
            AND q.player_id = m.player_id
    )::bool AS is_queued
FROM social_members m
JOIN players p ON p.id = m.player_id
WHERE m.party_id = :party_id
ORDER BY
    m.slot = 0,
    m.slot;

--! get_spectatable_reservation
SELECT
    r.region,
    r.port
FROM reservations r
WHERE r.id = :reservation_id
    AND r.state = 'assigned'
    AND r.port IS NOT NULL
    AND EXISTS (
        SELECT 1
        FROM queue_players q
        JOIN friendships f ON f.accepted
            AND ((f.low_player = :viewer_id::uuid AND f.high_player = q.player_id) OR (f.high_player = :viewer_id::uuid AND f.low_player = q.player_id))
        WHERE q.reservation_id = r.id
    )
    AND (r.expires_at IS NULL OR r.expires_at > :now)
    AND NOT EXISTS (
        SELECT 1
        FROM match_results mr
        WHERE mr.match_id = r.id
    );

--! list_party_chat_history : (display_name?, public_tag?)
SELECT
    c.id,
    p.display_name,
    p.public_tag,
    c.body
FROM party_messages c
JOIN players p ON p.id = c.sender
JOIN social_members me ON me.player_id = :viewer_id
WHERE c.party_id = :party_id
    AND c.id > me.chat_after
    AND NOT EXISTS (
        SELECT 1
        FROM party_chat_blocks b
        WHERE (b.player_id = :viewer_id AND b.blocked_player = c.sender)
            OR (b.player_id = c.sender AND b.blocked_player = :viewer_id)
    )
ORDER BY c.id DESC
LIMIT 24;

--! insert_party_chat_message
INSERT INTO party_messages (
    party_id,
    sender,
    body
)
SELECT
    :party_id,
    :sender_id,
    :body
WHERE NOT EXISTS (
    SELECT 1
    FROM party_messages
    WHERE party_id = :party_id
        AND sender = :sender_id
        AND sent_at > now() - interval '500 milliseconds'
);

--! prune_party_chat_messages
DELETE FROM party_messages pm
WHERE pm.party_id = :party_id
    AND pm.id < (
        SELECT pm2.id
        FROM party_messages pm2
        WHERE pm2.party_id = :party_id
        ORDER BY pm2.id DESC
        OFFSET 63
        LIMIT 1
    );

--! insert_party_chat_report
INSERT INTO party_chat_reports (
    reporter,
    message_id,
    sender,
    body
)
SELECT
    :reporter_id,
    c.id,
    c.sender,
    c.body
FROM party_messages c
JOIN social_members me ON me.player_id = :reporter_id
WHERE c.party_id = :party_id
    AND c.id = :message_id
    AND c.id > me.chat_after
    AND c.sender <> :reporter_id
ON CONFLICT DO NOTHING;

--! get_player_id_by_public_tag (public_tag?)
SELECT id
FROM players
WHERE public_tag = :public_tag;

--! player_display_name_matches
SELECT (lower(display_name) = lower(:display_name::text))::bool AS matches
FROM players
WHERE id = :player_id;

--! insert_friend_request
INSERT INTO friendships (
    low_player,
    high_player,
    requester
)
VALUES (
    least(:requester_id::uuid, :target_id::uuid),
    greatest(:requester_id::uuid, :target_id::uuid),
    :requester_id::uuid
)
ON CONFLICT DO NOTHING;

--! is_either_player_at_friend_limit
SELECT EXISTS (
    SELECT 1
    FROM unnest(ARRAY[:first_id::uuid, :second_id::uuid]::uuid[]) AS each(id)
    WHERE (
        SELECT count(*)
        FROM friendships
        WHERE accepted
            AND (low_player = each.id OR high_player = each.id)
    ) >= :friend_limit::bigint
)::bool AS full;

--! get_friendship_accepted_status
SELECT accepted
FROM friendships
WHERE low_player = least(:player_id::uuid, :other_id::uuid)
    AND high_player = greatest(:player_id::uuid, :other_id::uuid)
    AND requester = :other_id::uuid;

--! accept_friendship
UPDATE friendships
SET accepted = true
WHERE low_player = least(:player_id::uuid, :other_id::uuid)
    AND high_player = greatest(:player_id::uuid, :other_id::uuid)
    AND requester = :other_id::uuid;

--! delete_friendship
DELETE FROM friendships
WHERE low_player = least(:player_id::uuid, :other_id::uuid)
    AND high_player = greatest(:player_id::uuid, :other_id::uuid);

--! delete_invites_between_players
DELETE FROM social_invites
WHERE (inviter = :player_id AND player_id = :other_id)
    OR (inviter = :other_id AND player_id = :player_id);

--! clear_party_check
UPDATE social_parties
SET
    active_check = NULL,
    check_expires = NULL
WHERE id = :party_id;

--! clear_party_member_preferences
UPDATE social_members
SET preferences = NULL
WHERE party_id = :party_id;

--! find_available_party_slot
SELECT slot::smallint AS slot
FROM unnest(ARRAY[1, 2, 3, 4, 5, 0]) WITH ORDINALITY AS available(slot, position)
WHERE NOT EXISTS (
    SELECT 1
    FROM social_members
    WHERE party_id = :party_id
        AND social_members.slot = available.slot
)
ORDER BY position
LIMIT 1;

--! insert_party_member
INSERT INTO social_members (
    party_id,
    player_id,
    slot
)
VALUES (
    :party_id,
    :player_id,
    :slot
);

--! list_other_party_members
SELECT player_id
FROM social_members
WHERE party_id = :party_id
    AND player_id <> :player_id;

--! delete_invites_for_player
DELETE FROM social_invites
WHERE player_id = :player_id;

--! delete_party_member
DELETE FROM social_members
WHERE party_id = :party_id
    AND player_id = :player_id;

--! delete_invites_by_inviter
DELETE FROM social_invites
WHERE party_id = :party_id
    AND inviter = :inviter_id;

--! get_next_party_leader
SELECT player_id
FROM social_members
WHERE party_id = :party_id
ORDER BY
    slot = 0,
    slot
LIMIT 1;

--! set_party_leader
UPDATE social_parties
SET leader = :leader_id
WHERE id = :party_id;

--! delete_party
DELETE FROM social_parties
WHERE id = :party_id;

--! list_bench_swap_occupants
SELECT player_id
FROM social_members
WHERE party_id = :party_id
    AND slot IN (0, :role)
ORDER BY slot;

--! swap_party_bench_slots
UPDATE social_members
SET slot = :role - slot
WHERE party_id = :party_id
    AND slot IN (0, :role);

--! list_active_party_members_for_launch : (preferences?)
SELECT
    player_id,
    slot,
    preferences
FROM social_members
WHERE party_id = :party_id
    AND slot > 0
ORDER BY slot;

--! any_player_in_queue
SELECT EXISTS (
    SELECT 1
    FROM queue_players
    WHERE player_id = ANY(:player_ids::uuid[])
)::bool AS unavailable;

--! create_coop_reservation (expires_at?)
INSERT INTO reservations (
    id,
    region,
    deadline,
    state,
    expires_at,
    coop
)
VALUES (
    :id,
    :region,
    :deadline,
    'starting',
    :expires_at,
    true
);

--! create_social_ticket
INSERT INTO tickets (
    id,
    expected_size,
    queued_at
)
VALUES (
    :id,
    :expected_size,
    :queued_at
);

--! insert_social_queue_player (locked_role?, admission_traceparent?, reservation_id?, seat?)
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
    :player_id,
    :ticket_id,
    :preferences,
    :flushed_at,
    :locked_role,
    :admission_traceparent,
    :reservation_id,
    :seat,
    :accepted
);

--! mark_party_launched (ticket_id?)
UPDATE social_parties
SET
    last_launch = :ticket_id,
    queue_ticket = :ticket_id
WHERE id = :party_id;

--! insert_player_report
INSERT INTO player_reports (
    player_id,
    target_id,
    reason
)
VALUES (
    :player_id,
    :target_id,
    :reason
)
ON CONFLICT DO NOTHING;

--! upsert_player_mute (text_muted?, voice_muted?)
INSERT INTO player_mutes (
    player_id,
    target_id,
    text_muted,
    voice_muted
)
VALUES (
    :player_id,
    :target_id,
    coalesce(:text_muted::boolean, false),
    coalesce(:voice_muted::boolean, false)
)
ON CONFLICT (player_id, target_id) DO UPDATE SET
    text_muted = coalesce(:text_muted::boolean, player_mutes.text_muted),
    voice_muted = coalesce(:voice_muted::boolean, player_mutes.voice_muted);

--! delete_empty_player_mute
DELETE FROM player_mutes
WHERE player_id = :player_id
    AND target_id = :target_id
    AND NOT text_muted
    AND NOT voice_muted;

--! insert_chat_block
INSERT INTO party_chat_blocks (
    player_id,
    blocked_player
)
VALUES (
    :player_id,
    :blocked_player
)
ON CONFLICT DO NOTHING;

--! delete_chat_block
DELETE FROM party_chat_blocks
WHERE player_id = :player_id
    AND blocked_player = :blocked_player;

--! create_social_party
INSERT INTO social_parties (
    id,
    leader
)
VALUES (
    :id,
    :leader_id
);

--! consume_social_invite
DELETE FROM social_invites
WHERE player_id = :player_id
    AND inviter = :inviter_id
RETURNING party_id;

--! promote_party_member_if_in_party
UPDATE social_parties
SET leader = :new_leader_id
WHERE id = :party_id
    AND EXISTS (
        SELECT 1
        FROM social_members
        WHERE party_id = :party_id
            AND player_id = :new_leader_id
    );

--! are_players_accepted_friends
SELECT EXISTS (
    SELECT 1
    FROM friendships
    WHERE low_player = least(:player_id::uuid, :other_id::uuid)
        AND high_player = greatest(:player_id::uuid, :other_id::uuid)
        AND accepted
)::bool AS accepted;

--! upsert_social_invite
INSERT INTO social_invites (
    party_id,
    player_id,
    inviter
)
VALUES (
    :party_id,
    :player_id,
    :inviter_id
)
ON CONFLICT (party_id, player_id) DO UPDATE SET
    inviter = excluded.inviter;

--! get_social_member_slot
SELECT slot
FROM social_members
WHERE player_id = :player_id;

--! is_party_slot_available
SELECT (NOT EXISTS (
    SELECT 1
    FROM social_members
    WHERE party_id = :party_id
        AND slot = :slot
))::bool AS available;

--! set_social_member_slot
UPDATE social_members
SET slot = :slot
WHERE player_id = :player_id;

--! start_party_ready_check (active_check?, check_expires?)
UPDATE social_parties
SET
    active_check = :active_check,
    check_expires = :check_expires,
    coop_check = :coop_check
WHERE id = :party_id;

--! set_social_member_ready_preferences (preferences?)
UPDATE social_members
SET preferences = :preferences
WHERE player_id = :player_id
    AND slot > 0;

--! is_social_member_active_slot
SELECT (slot > 0)::bool AS active
FROM social_members
WHERE player_id = :player_id;
