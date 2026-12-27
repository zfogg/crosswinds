--! insert_finished_near_reservation
INSERT INTO reservations (id, region, deadline, state)
VALUES (:id, 'near', 0, 'finished');

--! insert_match_result
INSERT INTO match_results (match_id, winning_team, seats)
VALUES (:match_id, 0, :seats);

--! insert_match_result_with_timestamp
INSERT INTO match_results (match_id, winning_team, recorded_at, seats)
VALUES (:match_id, 0, to_timestamp(:recorded_at_epoch), :seats);

--! mark_match_result_role_ratings_recorded
UPDATE match_results
SET role_ratings_recorded = true
WHERE match_id = :match_id;

--! insert_quality_sample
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
);

--! set_all_quality_sample_players
UPDATE matchmaking_quality_samples
SET players = :players;

--! list_autofill_protected_players
SELECT id
FROM players
WHERE autofill_protected;

--! list_player_role_ratings
SELECT
    role,
    rating,
    games
FROM player_role_ratings
WHERE player_id = :player_id
ORDER BY role;

--! get_teammate_games
SELECT games
FROM teammate_ratings
WHERE members = :members;

--! count_teammate_rating_rows
SELECT count(*) AS count
FROM teammate_ratings
WHERE members = :members;

--! get_player_rating
SELECT rating
FROM players
WHERE id = :id;

--! ticket_exists
SELECT EXISTS (
    SELECT 1
    FROM tickets
    WHERE id = :id
) AS exists;

--! age_other_region_tickets
UPDATE tickets
SET queued_at = queued_at - 60
WHERE id IN (
    SELECT ticket_id
    FROM queue_players
    WHERE preferences->'region_ping_ms' ? 'other'
);

--! expire_reservation_deadline
UPDATE reservations
SET deadline = 0
WHERE id = :id;

--! get_reservation_season : (season_id?)
SELECT season_id
FROM reservations
WHERE id = :id;

--! move_campaign_season_to_past
UPDATE campaign_seasons
SET
    starts_at = now() - interval '4 months',
    ends_at = now() - interval '1 month'
WHERE id = :id;

--! is_campaign_season_finalized
SELECT finalized_at IS NOT NULL AS finalized
FROM campaign_seasons
WHERE id = :id;

--! count_match_results
SELECT count(*) AS count
FROM match_results;

--! count_campaign_standings
SELECT count(*) AS count
FROM campaign_standings;

--! count_campaign_score_changes
SELECT count(*) AS count
FROM campaign_score_changes;

--! count_default_rating_players
SELECT count(*) AS count
FROM players
WHERE rating = 25;

--! count_changed_rating_players
SELECT count(*) AS count
FROM players
WHERE rating <> 25;

--! count_player_role_ratings
SELECT count(*) AS count
FROM player_role_ratings;

--! count_teammate_ratings
SELECT count(*) AS count
FROM teammate_ratings;

--! get_season_standing_totals : (wins?, losses?)
SELECT
    count(*) AS players,
    sum(wins) AS wins,
    sum(losses) AS losses
FROM campaign_standings
WHERE season_id = :season_id;

--! count_initial_score_changes
SELECT count(*) AS count
FROM campaign_score_changes
WHERE match_id = :match_id
    AND score_before = 0;

--! get_match_result_seats
SELECT seats
FROM match_results
WHERE match_id = :match_id;

--! list_teammate_ratings
SELECT
    members,
    games
FROM teammate_ratings;
