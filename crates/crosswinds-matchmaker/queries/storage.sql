-- name: AcquireQueueWriteLock :exec
SELECT pg_advisory_xact_lock(43524401760411);

-- name: FindPlayerByCredential :one
-- optional
SELECT id
FROM players
WHERE credential = sqlc.narg('credential');

-- name: UpsertPlayerByCredential :one
INSERT INTO players (
    id,
    credential
)
VALUES (
    sqlc.arg('id'),
    sqlc.narg('credential')
)
ON CONFLICT (credential) DO UPDATE SET
    credential = excluded.credential
RETURNING id;

-- name: RecordPartyOccasions :execrows
INSERT INTO party_occasions (
    party_id,
    low_player,
    high_player,
    joined_at,
    arena,
    shared
)
SELECT
    sqlc.arg('party_id'),
    least(sqlc.arg('player_id')::uuid, members.peer),
    greatest(sqlc.arg('player_id')::uuid, members.peer),
    sqlc.arg('joined_at'),
    sqlc.arg('arena'),
    sqlc.arg('shared')
FROM unnest(sqlc.arg('peers')::uuid[]) AS members(peer)
WHERE members.peer <> sqlc.arg('player_id')::uuid
ON CONFLICT DO NOTHING;

-- name: PlayerExistsInQueue :one
SELECT EXISTS (
    SELECT 1
    FROM queue_players
    WHERE player_id = sqlc.arg('player_id')
)::bool AS exists;

-- name: UpsertTicketForParty :one
INSERT INTO tickets (
    id,
    party_code,
    expected_size,
    queued_at
)
VALUES (
    sqlc.arg('id'),
    sqlc.narg('party_code'),
    sqlc.arg('expected_size'),
    sqlc.arg('queued_at')
)
ON CONFLICT (party_code) DO UPDATE SET
    party_code = excluded.party_code
RETURNING
    id,
    expected_size;

-- name: GetTicketMembershipStats :one
SELECT
    count(*)::bigint AS count,
    coalesce(bool_or(coalesce(preferences ->> 'mode', 'Campaign') <> sqlc.arg('mode')::text), false)::bool AS incompatible
FROM queue_players
WHERE ticket_id = sqlc.arg('ticket_id');

-- name: ListTicketPlayerIds :many
SELECT player_id
FROM queue_players
WHERE ticket_id = sqlc.arg('ticket_id');

-- name: InsertQueuePlayer :exec
INSERT INTO queue_players (
    player_id,
    ticket_id,
    preferences,
    flushed_at,
    admission_traceparent
)
VALUES (
    sqlc.arg('player_id'),
    sqlc.arg('ticket_id'),
    sqlc.arg('preferences'),
    sqlc.arg('flushed_at'),
    sqlc.narg('admission_traceparent')
);

-- name: TouchQueuePlayerFlushedAt :exec
UPDATE queue_players
SET flushed_at = sqlc.arg('flushed_at')
WHERE player_id = sqlc.arg('player_id');

-- name: GetQueueEntryStatus :one
-- optional
-- nullable: state, deadline
SELECT
    t.queued_at,
    t.expected_size,
    (
        SELECT count(*)
        FROM queue_players q2
        WHERE q2.ticket_id = q.ticket_id
    )::bigint AS joined,
    q.reservation_id,
    r.state,
    r.deadline,
    q.seat,
    q.accepted,
    q.invitation,
    coalesce(r.arena, (q.preferences ->> 'mode') = 'Arena', false)::bool AS arena,
    (
        SELECT count(*)
        FROM queue_players q3
        WHERE q3.reservation_id = q.reservation_id
            AND q3.accepted
    )::bigint AS accepted_count
FROM queue_players q
JOIN tickets t ON t.id = q.ticket_id
LEFT JOIN reservations r ON r.id = q.reservation_id
WHERE q.player_id = sqlc.arg('player_id');

-- name: DeleteDeclinedReservationPlayers :many
DELETE FROM queue_players qp
WHERE qp.reservation_id = sqlc.arg('reservation_id')::uuid
    AND (
        qp.player_id = ANY(sqlc.arg('player_ids')::uuid[])
        OR qp.ticket_id IN (
            SELECT party.queue_ticket
            FROM social_parties party
            JOIN queue_players declined ON declined.ticket_id = party.queue_ticket
            WHERE declined.reservation_id = sqlc.arg('reservation_id')::uuid
                AND declined.player_id = ANY(sqlc.arg('player_ids')::uuid[])
        )
    )
RETURNING qp.ticket_id;

-- name: DeleteEmptyTickets :exec
DELETE FROM tickets t
WHERE t.id = ANY(sqlc.arg('ticket_ids')::uuid[])
    AND NOT EXISTS (
        SELECT 1
        FROM queue_players q
        WHERE q.ticket_id = t.id
    );

-- name: ShrinkPartialTickets :exec
UPDATE tickets t
SET
    expected_size = remaining.size,
    party_code = NULL
FROM (
    SELECT
        ticket_id,
        count(*)::smallint AS size
    FROM queue_players
    WHERE ticket_id = ANY(sqlc.arg('ticket_ids')::uuid[])
    GROUP BY ticket_id
) remaining
WHERE t.id = remaining.ticket_id;

-- name: ReleaseReservationQueuePlayers :exec
UPDATE queue_players
SET
    reservation_id = NULL,
    seat = NULL,
    accepted = false,
    invitation = NULL,
    flushed_at = sqlc.arg('flushed_at')
WHERE reservation_id = sqlc.narg('reservation_id');

-- name: CancelReservation :exec
UPDATE reservations
SET state = 'canceled'
WHERE id = sqlc.arg('reservation_id');

-- name: GetTicketReservationState :one
-- optional
-- nullable: state
SELECT
    q.reservation_id,
    r.state
FROM queue_players q
LEFT JOIN reservations r ON r.id = q.reservation_id
WHERE q.ticket_id = sqlc.arg('ticket_id')
LIMIT 1;

-- name: DeleteTicketById :exec
DELETE FROM tickets
WHERE id = sqlc.arg('ticket_id');

-- name: GetQueueCancellationInfo :one
-- optional
-- nullable: state
SELECT
    q.ticket_id,
    q.reservation_id,
    r.state,
    t.queued_at
FROM queue_players q
JOIN tickets t ON t.id = q.ticket_id
LEFT JOIN reservations r ON r.id = q.reservation_id
WHERE q.player_id = sqlc.arg('player_id');

-- name: DeleteQueuePlayer :exec
DELETE FROM queue_players
WHERE player_id = sqlc.arg('player_id');

-- name: DeleteTicketIfEmpty :exec
DELETE FROM tickets t
WHERE t.id = sqlc.arg('ticket_id')
    AND NOT EXISTS (
        SELECT 1
        FROM queue_players q
        WHERE q.ticket_id = t.id
    );

-- name: FindActiveReadyPlayer :one
-- optional
SELECT q.player_id
FROM queue_players q
JOIN reservations r ON r.id = q.reservation_id
WHERE q.player_id = sqlc.arg('player_id')
    AND r.id = sqlc.arg('reservation_id')
    AND r.state = 'ready'
    AND r.deadline > sqlc.arg('now');

-- name: AcceptReadyCheckPlayer :exec
UPDATE queue_players
SET accepted = true
WHERE player_id = sqlc.arg('player_id');

-- name: StartReservationIfAllAccepted :exec
UPDATE reservations
SET
    state = 'starting',
    expires_at = sqlc.narg('expires_at')
WHERE id = sqlc.arg('reservation_id')
    AND (
        SELECT count(*)
        FROM queue_players
        WHERE reservation_id = sqlc.arg('reservation_id')
            AND accepted
    ) = 10;

-- name: ListExpiredReadyReservations :many
SELECT id
FROM reservations
WHERE state = 'ready'
    AND deadline <= sqlc.arg('now');

-- name: ListUnreadyReservationPlayers :many
SELECT player_id
FROM queue_players
WHERE reservation_id = sqlc.narg('reservation_id')
    AND NOT accepted;

-- name: ExpireStaleTicketsWithWait :many
WITH expired AS (
    DELETE FROM tickets
    WHERE id IN (
        SELECT ticket_id
        FROM queue_players
        WHERE reservation_id IS NULL
            AND flushed_at < sqlc.arg('stale_before')
    )
    RETURNING queued_at
)
SELECT queued_at
FROM expired
ORDER BY queued_at
LIMIT 100;

-- name: ExpireStaleTickets :exec
DELETE FROM tickets
WHERE id IN (
    SELECT ticket_id
    FROM queue_players
    WHERE reservation_id IS NULL
        AND flushed_at < sqlc.arg('stale_before')
);

-- name: ListWaitingQueueRows :many
WITH eligible AS (
    SELECT
        t.id,
        t.queued_at
    FROM tickets t
    JOIN queue_players q ON q.ticket_id = t.id
    GROUP BY t.id
    HAVING count(*) = t.expected_size
        AND bool_and(q.reservation_id IS NULL)
)
SELECT
    q.ticket_id,
    e.queued_at,
    q.player_id,
    CASE
        WHEN q.preferences ->> 'mode' = 'Arena' THEN 25.0
        ELSE p.rating
    END::float8 AS rating,
    CASE
        WHEN q.preferences ->> 'mode' = 'Arena' THEN 25.0 / 3
        ELSE p.uncertainty
    END::float8 AS uncertainty,
    q.preferences,
    q.locked_role,
    p.autofill_protected,
    coalesce(
        (
            SELECT
                jsonb_object_agg(
                    rr.role,
                    jsonb_build_object(
                        'rating', rr.rating,
                        'uncertainty', rr.uncertainty,
                        'games', rr.games
                    )
                )
            FROM player_role_ratings rr
            WHERE rr.player_id = p.id
        ),
        '{}'::jsonb
    )::jsonb AS role_ratings
FROM eligible e
JOIN queue_players q ON q.ticket_id = e.id
JOIN players p ON p.id = q.player_id
ORDER BY q.player_id;

-- name: ListEligiblePlayersForReservation :many
SELECT player_id
FROM queue_players
WHERE player_id = ANY(sqlc.arg('player_ids')::uuid[])
    AND ticket_id = ANY(sqlc.arg('ticket_ids')::uuid[])
    AND reservation_id IS NULL
    AND flushed_at >= sqlc.arg('fresh_after')
    AND coalesce(preferences ->> 'mode', 'Campaign') = sqlc.arg('mode')::text;

-- name: CreateReadyReservation :exec
INSERT INTO reservations (
    id,
    region,
    deadline,
    state,
    season_id,
    arena
)
VALUES (
    sqlc.arg('id'),
    sqlc.arg('region'),
    sqlc.arg('deadline'),
    'ready',
    sqlc.narg('season_id'),
    sqlc.arg('arena')
);

-- name: AssignSeatsToReservation :exec
UPDATE queue_players AS q
SET
    reservation_id = sqlc.narg('reservation_id'),
    seat = (assignment.seat - 1)::smallint
FROM unnest(sqlc.arg('seats')::uuid[]) WITH ORDINALITY AS assignment(player, seat)
WHERE q.player_id = assignment.player;

-- name: ListActiveRooms :many
SELECT
    id,
    region,
    state,
    port,
    expires_at,
    arena,
    coop
FROM reservations
WHERE state IN ('starting', 'assigned')
    OR (state = 'canceled' AND port IS NOT NULL)
ORDER BY
    deadline,
    id;

-- name: ListAdmissionTraceparents :many
SELECT admission_traceparent
FROM queue_players
WHERE reservation_id = sqlc.narg('reservation_id')
    AND admission_traceparent IS NOT NULL
ORDER BY seat
LIMIT 10;

-- name: ListOccupiedPortsInRegion :many
SELECT port
FROM reservations
WHERE region = sqlc.arg('region')
    AND port IS NOT NULL
    AND (state IN ('starting', 'assigned', 'canceled') OR (state = 'finished' AND expires_at > sqlc.narg('now')));

-- name: AssignPortToReservation :execrows
UPDATE reservations
SET port = sqlc.narg('port')
WHERE id = sqlc.arg('reservation_id')
    AND state = 'starting';

-- name: ClearCanceledReservationPort :exec
UPDATE reservations
SET port = NULL
WHERE id = sqlc.arg('reservation_id')
    AND state = 'canceled';

-- name: SetPlayerInvitation :exec
UPDATE queue_players
SET invitation = sqlc.narg('invitation')
WHERE reservation_id = sqlc.narg('reservation_id')
    AND seat = sqlc.narg('seat');

-- name: MarkReservationAssigned :execrows
UPDATE reservations
SET
    state = 'assigned',
    expires_at = sqlc.narg('expires_at')
WHERE id = sqlc.arg('reservation_id')
    AND state = 'starting';

-- name: ListPublishedTicketTimes :many
SELECT t.queued_at
FROM tickets t
WHERE EXISTS (
    SELECT 1
    FROM queue_players q
    WHERE q.ticket_id = t.id
        AND q.reservation_id = sqlc.narg('reservation_id')
);

-- name: GetReservationCoopFlag :one
-- optional
SELECT coop
FROM reservations
WHERE id = sqlc.arg('reservation_id');

-- name: ListReservationPlayerIds :many
SELECT player_id
FROM queue_players
WHERE reservation_id = sqlc.narg('reservation_id');

-- name: TouchReservationPlayersFlushedAt :exec
UPDATE queue_players
SET flushed_at = sqlc.arg('flushed_at')
WHERE reservation_id = sqlc.narg('reservation_id');

-- name: GetAssignedPlayerSeat :one
-- optional
SELECT q.seat
FROM queue_players q
JOIN reservations r ON r.id = q.reservation_id
WHERE r.id = sqlc.arg('reservation_id')
    AND q.player_id = sqlc.arg('player_id')
    AND r.state = 'assigned';

-- name: ListAssignedPlayersBySeats :many
SELECT q.player_id
FROM queue_players q
JOIN reservations r ON r.id = q.reservation_id
WHERE r.id = sqlc.arg('reservation_id')
    AND q.seat = ANY(sqlc.arg('seats')::smallint[])
    AND r.state = 'assigned';

-- name: FinishCoopReservation :execrows
UPDATE reservations
SET
    state = 'finished',
    expires_at = sqlc.narg('expires_at')
WHERE id = sqlc.arg('reservation_id')
    AND coop
    AND state = 'assigned';

-- name: DeleteTicketsForReservation :exec
DELETE FROM tickets
WHERE id IN (
    SELECT ticket_id
    FROM queue_players
    WHERE reservation_id = sqlc.narg('reservation_id')
);

-- name: UpsertPlayerRoleRatings :exec
INSERT INTO player_role_ratings (
    player_id,
    role,
    rating,
    uncertainty,
    games
)
SELECT
    rows.player_id,
    rows.role,
    rows.rating,
    rows.uncertainty,
    rows.games
FROM jsonb_to_recordset(sqlc.arg('rows')::jsonb) AS rows(player_id uuid, role smallint, rating float8, uncertainty float8, games bigint)
ON CONFLICT (player_id, role) DO UPDATE SET
    rating = EXCLUDED.rating,
    uncertainty = EXCLUDED.uncertainty,
    games = EXCLUDED.games;

-- name: ListTeammateRatingsForPlayers :many
SELECT
    members,
    effect,
    games
FROM teammate_ratings
WHERE members <@ sqlc.arg('player_ids')::uuid[];

-- name: UpsertTeammateRatings :exec
INSERT INTO teammate_ratings (
    members,
    effect,
    games
)
SELECT
    members,
    effect,
    games
FROM jsonb_to_recordset(sqlc.arg('rows')::jsonb) AS ratings(members uuid[], effect float8, games bigint)
ON CONFLICT (members) DO UPDATE SET
    effect = EXCLUDED.effect,
    games = EXCLUDED.games;

-- name: UpsertQualitySample :exec
INSERT INTO matchmaking_quality_samples (
    match_id,
    win_odds_gap,
    role_gap,
    players
)
VALUES (
    sqlc.arg('match_id'),
    sqlc.arg('win_odds_gap'),
    sqlc.arg('role_gap'),
    sqlc.arg('players')
)
ON CONFLICT (match_id) DO UPDATE SET
    win_odds_gap = EXCLUDED.win_odds_gap,
    role_gap = EXCLUDED.role_gap,
    players = EXCLUDED.players;

-- name: ListRecentQualitySamples :many
SELECT
    s.win_odds_gap,
    s.role_gap,
    s.players
FROM matchmaking_quality_samples s
JOIN match_results r ON r.match_id = s.match_id
ORDER BY
    r.recorded_at DESC,
    r.match_id DESC
LIMIT sqlc.arg('limit')::bigint;

-- name: HasPendingRoleBackfill :one
SELECT EXISTS (
    SELECT 1
    FROM match_results m
    JOIN reservations r ON r.id = m.match_id
    WHERE NOT r.arena
        AND NOT r.coop
        AND (NOT role_ratings_recorded OR NOT teammate_ratings_recorded OR NOT quality_sample_recorded)
)::bool AS pending;

-- name: ListCampaignResultsForBackfill :many
SELECT
    m.match_id,
    m.winning_team,
    m.seats
FROM match_results m
JOIN reservations r ON r.id = m.match_id
WHERE NOT r.arena
    AND NOT r.coop
ORDER BY
    m.recorded_at,
    m.match_id;

-- name: MarkResultsRatingsRecorded :exec
UPDATE match_results m
SET
    role_ratings_recorded = true,
    teammate_ratings_recorded = true,
    quality_sample_recorded = true
FROM reservations r
WHERE r.id = m.match_id
    AND NOT r.arena
    AND NOT r.coop
    AND (NOT role_ratings_recorded OR NOT teammate_ratings_recorded OR NOT quality_sample_recorded);

-- name: GetAssignedNonCoopReservationArena :one
-- optional
SELECT arena
FROM reservations
WHERE id = sqlc.arg('reservation_id')
    AND state = 'assigned'
    AND NOT coop;

-- name: ListResultPlayersForReservation :many
-- nullable: role_rating, role_uncertainty, role_games
SELECT
    p.id,
    q.seat,
    p.rating,
    p.uncertainty,
    q.preferences,
    rr.rating AS role_rating,
    rr.uncertainty AS role_uncertainty,
    rr.games AS role_games
FROM queue_players q
JOIN players p ON q.player_id = p.id
JOIN reservations r ON r.id = q.reservation_id
LEFT JOIN player_role_ratings rr ON rr.player_id = p.id
    AND rr.role = q.seat % 5 + 1
WHERE r.id = sqlc.arg('reservation_id')
    AND r.state = 'assigned'
    AND q.seat IS NOT NULL
ORDER BY q.seat;

-- name: InsertMatchResult :exec
INSERT INTO match_results (
    match_id,
    winning_team,
    seats,
    bridge_story,
    map_name,
    role_ratings_recorded,
    teammate_ratings_recorded,
    quality_sample_recorded
)
VALUES (
    sqlc.arg('match_id'),
    sqlc.arg('winning_team'),
    sqlc.arg('seats'),
    sqlc.narg('bridge_story'),
    sqlc.narg('map_name'),
    sqlc.arg('recorded')::boolean,
    sqlc.arg('recorded')::boolean,
    sqlc.arg('recorded')::boolean
);

-- name: InsertCampaignCombatRows :exec
INSERT INTO campaign_combat (
    match_id,
    player_id,
    kills,
    deaths,
    assists,
    playtime_seconds,
    hero_name
)
SELECT
    sqlc.arg('match_id')::uuid,
    seat.player_id,
    seat.kills,
    seat.deaths,
    seat.assists,
    sqlc.arg('playtime_seconds')::bigint,
    seat.hero_name
FROM jsonb_to_recordset(sqlc.arg('seats')::jsonb) AS seat(player_id uuid, kills bigint, deaths bigint, assists bigint, hero_name text);

-- name: InsertCampaignRelationships :exec
INSERT INTO campaign_relationships (
    match_id,
    first_player,
    second_player,
    shared_assists,
    first_kills,
    second_kills
)
SELECT
    sqlc.arg('match_id'),
    (sqlc.arg('seats')::uuid[])[pair.first + 1],
    (sqlc.arg('seats')::uuid[])[pair.second + 1],
    pair.shared_assists,
    pair.first_kills,
    pair.second_kills
FROM jsonb_to_recordset(sqlc.arg('pairs')::jsonb) AS pair(first int, second int, shared_assists bigint, first_kills bigint, second_kills bigint)
WHERE pair.first >= 0
    AND pair.first < pair.second
    AND pair.second < 10
    AND ((pair.first / 5 = pair.second / 5 AND pair.first_kills = 0 AND pair.second_kills = 0) OR (pair.first / 5 <> pair.second / 5 AND pair.shared_assists = 0))
ON CONFLICT DO NOTHING;

-- name: UpdatePlayerRatingAndProtection :exec
UPDATE players
SET
    rating = sqlc.arg('rating'),
    uncertainty = sqlc.arg('uncertainty'),
    autofill_protected = coalesce(sqlc.narg('autofill_protected')::boolean, autofill_protected)
WHERE id = sqlc.arg('player_id');

-- name: MarkReservationFinished :exec
UPDATE reservations
SET
    state = 'finished',
    expires_at = sqlc.narg('expires_at')
WHERE id = sqlc.arg('reservation_id');
