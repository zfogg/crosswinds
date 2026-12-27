--! insert_starting_reservation
INSERT INTO reservations (id, region, deadline, state)
VALUES (:id, 'test', 0, 'starting');

--! insert_finished_reservation
INSERT INTO reservations (id, region, deadline, state)
VALUES (:id, 'test', 0, 'finished');

--! insert_ticket
INSERT INTO tickets (id, expected_size, queued_at)
VALUES (:id, 1, 0);

--! insert_queue_player
INSERT INTO queue_players (
    player_id,
    ticket_id,
    preferences,
    flushed_at,
    reservation_id,
    seat
)
VALUES (
    :player_id,
    :ticket_id,
    '{}'::jsonb,
    0,
    :reservation_id,
    :seat
);

--! count_players
SELECT count(*) AS count
FROM players;

--! set_player_rating
UPDATE players
SET rating = 32.5
WHERE id = :id;

--! insert_match_result
INSERT INTO match_results (match_id, winning_team, seats)
VALUES (:match_id, 0, :seats);

--! get_player_rating
SELECT rating
FROM players
WHERE id = :id;

--! get_match_result_seats
SELECT seats
FROM match_results
WHERE match_id = :match_id;

--! get_claim_race_state : (playfab_id?)
SELECT
    playfab_id,
    (SELECT count(*) FROM players) AS total_players,
    (SELECT count(*) FROM account_sessions) AS total_sessions
FROM players
WHERE id = :id;

--! get_session_expires_at
SELECT expires_at
FROM account_sessions
WHERE token_digest = :token_digest;
