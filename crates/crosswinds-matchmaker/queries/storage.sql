--! acquire_queue_write_lock
WITH lock AS (
    SELECT pg_advisory_xact_lock(43524401760411)
)
SELECT true AS locked
FROM lock;

--! find_player_by_credential (credential?)
SELECT id
FROM players
WHERE credential = :credential;

--! upsert_player_by_credential (credential?)
INSERT INTO players (
    id,
    credential
)
VALUES (
    :id,
    :credential
)
ON CONFLICT (credential) DO UPDATE SET
    credential = excluded.credential
RETURNING id;

--! record_party_occasions
INSERT INTO party_occasions (
    party_id,
    low_player,
    high_player,
    joined_at,
    arena,
    shared
)
SELECT
    :party_id,
    least(:player_id::uuid, members.peer),
    greatest(:player_id::uuid, members.peer),
    :joined_at,
    :arena,
    :shared
FROM unnest(:peers::uuid[]) AS members(peer)
WHERE members.peer <> :player_id::uuid
ON CONFLICT DO NOTHING;

--! player_exists_in_queue
SELECT EXISTS (
    SELECT 1
    FROM queue_players
    WHERE player_id = :player_id
)::bool AS exists;

--! upsert_ticket_for_party (party_code?)
INSERT INTO tickets (
    id,
    party_code,
    expected_size,
    queued_at
)
VALUES (
    :id,
    :party_code,
    :expected_size,
    :queued_at
)
ON CONFLICT (party_code) DO UPDATE SET
    party_code = excluded.party_code
RETURNING
    id,
    expected_size;

--! get_ticket_membership_stats
SELECT
    count(*)::bigint AS count,
    coalesce(bool_or(coalesce(preferences ->> 'mode', 'Campaign') <> :mode::text), false)::bool AS incompatible
FROM queue_players
WHERE ticket_id = :ticket_id;

--! list_ticket_player_ids
SELECT player_id
FROM queue_players
WHERE ticket_id = :ticket_id;

--! insert_queue_player (admission_traceparent?)
INSERT INTO queue_players (
    player_id,
    ticket_id,
    preferences,
    flushed_at,
    admission_traceparent
)
VALUES (
    :player_id,
    :ticket_id,
    :preferences,
    :flushed_at,
    :admission_traceparent
);

--! touch_queue_player_flushed_at
UPDATE queue_players
SET flushed_at = :flushed_at
WHERE player_id = :player_id;

--! get_queue_entry_status : (reservation_id?, state?, deadline?, seat?, invitation?)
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
WHERE q.player_id = :player_id;

--! delete_declined_reservation_players
DELETE FROM queue_players qp
WHERE qp.reservation_id = :reservation_id::uuid
    AND (
        qp.player_id = ANY(:player_ids::uuid[])
        OR qp.ticket_id IN (
            SELECT party.queue_ticket
            FROM social_parties party
            JOIN queue_players declined ON declined.ticket_id = party.queue_ticket
            WHERE declined.reservation_id = :reservation_id::uuid
                AND declined.player_id = ANY(:player_ids::uuid[])
        )
    )
RETURNING qp.ticket_id;

--! delete_empty_tickets
DELETE FROM tickets t
WHERE t.id = ANY(:ticket_ids::uuid[])
    AND NOT EXISTS (
        SELECT 1
        FROM queue_players q
        WHERE q.ticket_id = t.id
    );

--! shrink_partial_tickets
UPDATE tickets t
SET
    expected_size = remaining.size,
    party_code = NULL
FROM (
    SELECT
        ticket_id,
        count(*)::smallint AS size
    FROM queue_players
    WHERE ticket_id = ANY(:ticket_ids::uuid[])
    GROUP BY ticket_id
) remaining
WHERE t.id = remaining.ticket_id;

--! release_reservation_queue_players (reservation_id?)
UPDATE queue_players
SET
    reservation_id = NULL,
    seat = NULL,
    accepted = false,
    invitation = NULL,
    flushed_at = :flushed_at
WHERE reservation_id = :reservation_id;

--! cancel_reservation
UPDATE reservations
SET state = 'canceled'
WHERE id = :reservation_id;

--! get_ticket_reservation_state : (reservation_id?, state?)
SELECT
    q.reservation_id,
    r.state
FROM queue_players q
LEFT JOIN reservations r ON r.id = q.reservation_id
WHERE q.ticket_id = :ticket_id
LIMIT 1;

--! delete_ticket_by_id
DELETE FROM tickets
WHERE id = :ticket_id;

--! get_queue_cancellation_info : (reservation_id?, state?)
SELECT
    q.ticket_id,
    q.reservation_id,
    r.state,
    t.queued_at
FROM queue_players q
JOIN tickets t ON t.id = q.ticket_id
LEFT JOIN reservations r ON r.id = q.reservation_id
WHERE q.player_id = :player_id;

--! delete_queue_player
DELETE FROM queue_players
WHERE player_id = :player_id;

--! delete_ticket_if_empty
DELETE FROM tickets t
WHERE t.id = :ticket_id
    AND NOT EXISTS (
        SELECT 1
        FROM queue_players q
        WHERE q.ticket_id = t.id
    );

--! find_active_ready_player
SELECT q.player_id
FROM queue_players q
JOIN reservations r ON r.id = q.reservation_id
WHERE q.player_id = :player_id
    AND r.id = :reservation_id
    AND r.state = 'ready'
    AND r.deadline > :now;

--! accept_ready_check_player
UPDATE queue_players
SET accepted = true
WHERE player_id = :player_id;

--! start_reservation_if_all_accepted (expires_at?)
UPDATE reservations
SET
    state = 'starting',
    expires_at = :expires_at
WHERE id = :reservation_id
    AND (
        SELECT count(*)
        FROM queue_players
        WHERE reservation_id = :reservation_id
            AND accepted
    ) = 10;

--! list_expired_ready_reservations
SELECT id
FROM reservations
WHERE state = 'ready'
    AND deadline <= :now;

--! list_unready_reservation_players (reservation_id?)
SELECT player_id
FROM queue_players
WHERE reservation_id = :reservation_id
    AND NOT accepted;

--! expire_stale_tickets_with_wait
WITH expired AS (
    DELETE FROM tickets
    WHERE id IN (
        SELECT ticket_id
        FROM queue_players
        WHERE reservation_id IS NULL
            AND flushed_at < :stale_before
    )
    RETURNING queued_at
)
SELECT queued_at
FROM expired
ORDER BY queued_at
LIMIT 100;

--! expire_stale_tickets
DELETE FROM tickets
WHERE id IN (
    SELECT ticket_id
    FROM queue_players
    WHERE reservation_id IS NULL
        AND flushed_at < :stale_before
);

--! list_waiting_queue_rows : (locked_role?)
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

--! list_eligible_players_for_reservation
SELECT player_id
FROM queue_players
WHERE player_id = ANY(:player_ids::uuid[])
    AND ticket_id = ANY(:ticket_ids::uuid[])
    AND reservation_id IS NULL
    AND flushed_at >= :fresh_after
    AND coalesce(preferences ->> 'mode', 'Campaign') = :mode::text;

--! create_ready_reservation (season_id?)
INSERT INTO reservations (
    id,
    region,
    deadline,
    state,
    season_id,
    arena
)
VALUES (
    :id,
    :region,
    :deadline,
    'ready',
    :season_id,
    :arena
);

--! assign_seats_to_reservation (reservation_id?)
UPDATE queue_players AS q
SET
    reservation_id = :reservation_id,
    seat = (assignment.seat - 1)::smallint
FROM unnest(:seats::uuid[]) WITH ORDINALITY AS assignment(player, seat)
WHERE q.player_id = assignment.player;

--! list_active_rooms : (port?, expires_at?)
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

--! list_admission_traceparents (reservation_id?)
SELECT admission_traceparent
FROM queue_players
WHERE reservation_id = :reservation_id
    AND admission_traceparent IS NOT NULL
ORDER BY seat
LIMIT 10;

--! list_occupied_ports_in_region (now?)
SELECT port
FROM reservations
WHERE region = :region
    AND port IS NOT NULL
    AND (state IN ('starting', 'assigned', 'canceled') OR (state = 'finished' AND expires_at > :now));

--! assign_port_to_reservation (port?)
UPDATE reservations
SET port = :port
WHERE id = :reservation_id
    AND state = 'starting';

--! clear_canceled_reservation_port
UPDATE reservations
SET port = NULL
WHERE id = :reservation_id
    AND state = 'canceled';

--! set_player_invitation (invitation?, reservation_id?, seat?)
UPDATE queue_players
SET invitation = :invitation
WHERE reservation_id = :reservation_id
    AND seat = :seat;

--! mark_reservation_assigned (expires_at?)
UPDATE reservations
SET
    state = 'assigned',
    expires_at = :expires_at
WHERE id = :reservation_id
    AND state = 'starting';

--! list_published_ticket_times (reservation_id?)
SELECT t.queued_at
FROM tickets t
WHERE EXISTS (
    SELECT 1
    FROM queue_players q
    WHERE q.ticket_id = t.id
        AND q.reservation_id = :reservation_id
);

--! get_reservation_coop_flag
SELECT coop
FROM reservations
WHERE id = :reservation_id;

--! list_reservation_player_ids (reservation_id?)
SELECT player_id
FROM queue_players
WHERE reservation_id = :reservation_id;

--! touch_reservation_players_flushed_at (reservation_id?)
UPDATE queue_players
SET flushed_at = :flushed_at
WHERE reservation_id = :reservation_id;

--! get_assigned_player_seat
SELECT q.seat
FROM queue_players q
JOIN reservations r ON r.id = q.reservation_id
WHERE r.id = :reservation_id
    AND q.player_id = :player_id
    AND r.state = 'assigned';

--! list_assigned_players_by_seats
SELECT q.player_id
FROM queue_players q
JOIN reservations r ON r.id = q.reservation_id
WHERE r.id = :reservation_id
    AND q.seat = ANY(:seats::smallint[])
    AND r.state = 'assigned';

--! finish_coop_reservation (expires_at?)
UPDATE reservations
SET
    state = 'finished',
    expires_at = :expires_at
WHERE id = :reservation_id
    AND coop
    AND state = 'assigned';

--! delete_tickets_for_reservation (reservation_id?)
DELETE FROM tickets
WHERE id IN (
    SELECT ticket_id
    FROM queue_players
    WHERE reservation_id = :reservation_id
);

--! upsert_player_role_ratings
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
FROM jsonb_to_recordset(:rows::jsonb) AS rows(player_id uuid, role smallint, rating float8, uncertainty float8, games bigint)
ON CONFLICT (player_id, role) DO UPDATE SET
    rating = EXCLUDED.rating,
    uncertainty = EXCLUDED.uncertainty,
    games = EXCLUDED.games;

--! list_teammate_ratings_for_players
SELECT
    members,
    effect,
    games
FROM teammate_ratings
WHERE members <@ :player_ids::uuid[];

--! upsert_teammate_ratings
INSERT INTO teammate_ratings (
    members,
    effect,
    games
)
SELECT
    members,
    effect,
    games
FROM jsonb_to_recordset(:rows::jsonb) AS ratings(members uuid[], effect float8, games bigint)
ON CONFLICT (members) DO UPDATE SET
    effect = EXCLUDED.effect,
    games = EXCLUDED.games;

--! upsert_quality_sample
INSERT INTO matchmaking_quality_samples (
    match_id,
    win_odds_gap,
    role_gap,
    players
)
VALUES (
    :match_id,
    :win_odds_gap,
    :role_gap,
    :players
)
ON CONFLICT (match_id) DO UPDATE SET
    win_odds_gap = EXCLUDED.win_odds_gap,
    role_gap = EXCLUDED.role_gap,
    players = EXCLUDED.players;

--! list_recent_quality_samples
SELECT
    s.win_odds_gap,
    s.role_gap,
    s.players
FROM matchmaking_quality_samples s
JOIN match_results r ON r.match_id = s.match_id
ORDER BY
    r.recorded_at DESC,
    r.match_id DESC
LIMIT :limit::bigint;

--! has_pending_role_backfill
SELECT EXISTS (
    SELECT 1
    FROM match_results m
    JOIN reservations r ON r.id = m.match_id
    WHERE NOT r.arena
        AND NOT r.coop
        AND (NOT role_ratings_recorded OR NOT teammate_ratings_recorded OR NOT quality_sample_recorded)
)::bool AS pending;

--! list_campaign_results_for_backfill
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

--! mark_results_ratings_recorded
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

--! get_assigned_non_coop_reservation_arena
SELECT arena
FROM reservations
WHERE id = :reservation_id
    AND state = 'assigned'
    AND NOT coop;

--! list_result_players_for_reservation : (role_rating?, role_uncertainty?, role_games?)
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
WHERE r.id = :reservation_id
    AND r.state = 'assigned'
    AND q.seat IS NOT NULL
ORDER BY q.seat;

--! insert_match_result (bridge_story?, map_name?)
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
    :match_id,
    :winning_team,
    :seats,
    :bridge_story,
    :map_name,
    :recorded::boolean,
    :recorded::boolean,
    :recorded::boolean
);

--! insert_campaign_combat_rows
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
    :match_id::uuid,
    seat.player_id,
    seat.kills,
    seat.deaths,
    seat.assists,
    :playtime_seconds::bigint,
    seat.hero_name
FROM jsonb_to_recordset(:seats::jsonb) AS seat(player_id uuid, kills bigint, deaths bigint, assists bigint, hero_name text);

--! insert_campaign_relationships
INSERT INTO campaign_relationships (
    match_id,
    first_player,
    second_player,
    shared_assists,
    first_kills,
    second_kills
)
SELECT
    :match_id,
    (:seats::uuid[])[pair.first + 1],
    (:seats::uuid[])[pair.second + 1],
    pair.shared_assists,
    pair.first_kills,
    pair.second_kills
FROM jsonb_to_recordset(:pairs::jsonb) AS pair(first int, second int, shared_assists bigint, first_kills bigint, second_kills bigint)
WHERE pair.first >= 0
    AND pair.first < pair.second
    AND pair.second < 10
    AND ((pair.first / 5 = pair.second / 5 AND pair.first_kills = 0 AND pair.second_kills = 0) OR (pair.first / 5 <> pair.second / 5 AND pair.shared_assists = 0))
ON CONFLICT DO NOTHING;

--! update_player_rating_and_protection (autofill_protected?)
UPDATE players
SET
    rating = :rating,
    uncertainty = :uncertainty,
    autofill_protected = coalesce(:autofill_protected::boolean, autofill_protected)
WHERE id = :player_id;

--! mark_reservation_finished (expires_at?)
UPDATE reservations
SET
    state = 'finished',
    expires_at = :expires_at
WHERE id = :reservation_id;
