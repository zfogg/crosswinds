--! count_players_with_changed_rating
SELECT count(*)
FROM players
WHERE rating <> 25;

--! get_reservation_season : (season_id?)
SELECT season_id
FROM reservations
WHERE id = :match_id;

--! insert_campaign_standing_seed
INSERT INTO campaign_standings (
    season_id,
    player_id,
    rating,
    uncertainty,
    score,
    wins,
    losses
)
VALUES (
    :season_id,
    :player_id,
    25,
    5,
    1000,
    9,
    0
);

--! list_reservation_players_by_seat
SELECT player_id
FROM queue_players
WHERE reservation_id = :reservation_id
ORDER BY seat;

--! insert_party_occasion
INSERT INTO party_occasions (
    party_id,
    low_player,
    high_player,
    joined_at
)
VALUES (
    :party_id,
    least(:first_player::uuid, :second_player::uuid),
    greatest(:first_player::uuid, :second_player::uuid),
    :joined_at
);

--! set_match_result_age_days
UPDATE match_results
SET recorded_at = now() - (:days_ago::int * interval '1 day')
WHERE match_id = :match_id;

--! copy_finished_reservation
INSERT INTO reservations (
    id,
    region,
    deadline,
    state,
    season_id
)
SELECT
    :new_id,
    region,
    0,
    'finished',
    season_id
FROM reservations
WHERE id = :source_id;

--! copy_match_result_offset_hours
INSERT INTO match_results (
    match_id,
    winning_team,
    seats,
    recorded_at
)
SELECT
    :new_match_id,
    winning_team,
    seats,
    recorded_at + (:offset_hours::int * interval '1 hour')
FROM match_results
WHERE match_id = :source_match_id;

--! copy_campaign_relationships
INSERT INTO campaign_relationships (
    match_id,
    first_player,
    second_player,
    shared_assists,
    first_kills,
    second_kills
)
SELECT
    :new_match_id,
    first_player,
    second_player,
    shared_assists,
    first_kills,
    second_kills
FROM campaign_relationships
WHERE match_id = :source_match_id;
