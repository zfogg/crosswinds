--! count_queue_players_and_tickets
SELECT
    count(*) AS players,
    count(DISTINCT ticket_id) AS tickets
FROM queue_players;

--! get_match_result_seats
SELECT seats
FROM match_results
WHERE match_id = :match_id;

--! count_queue_players
SELECT count(*) AS count
FROM queue_players;

--! get_single_queue_player_id
SELECT player_id
FROM queue_players;

--! seed_leaderboard_players
INSERT INTO players (id, credential, rating)
SELECT
    ('00000000-0000-0000-0000-' || lpad(n::text, 12, '0'))::uuid,
    convert_to(n::text, 'UTF8'),
    10 + n * 10
FROM generate_series(1, 11) AS n;

--! seed_leaderboard_role_ratings
INSERT INTO player_role_ratings (player_id, role, rating, uncertainty, games)
SELECT
    id,
    1,
    rating,
    5,
    1
FROM players
WHERE rating IN (20, 30);

--! seed_leaderboard_reservations
INSERT INTO reservations (id, region, deadline, state)
VALUES
    ('00000000-0000-0000-0001-000000000001', 'local', 0, 'finished'),
    ('00000000-0000-0000-0001-000000000002', 'local', 0, 'finished');

--! seed_leaderboard_match_results
INSERT INTO match_results (match_id, winning_team, recorded_at, seats)
SELECT
    id,
    CASE WHEN id::text LIKE '%001' THEN 0 ELSE 1 END,
    CASE WHEN id::text LIKE '%001' THEN now() ELSE now() - interval '2 days' END,
    (
        SELECT array_agg(id ORDER BY id)
        FROM players
        WHERE rating <= 110
    )
FROM reservations;

--! insert_canceled_and_replacement_reservations
INSERT INTO reservations (id, region, deadline, state, port, expires_at)
VALUES
    (:canceled_id, 'local', 0, 'canceled', :port, 0),
    (:replacement_id, 'local', 0, 'starting', NULL, 0);
