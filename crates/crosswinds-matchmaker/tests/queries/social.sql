--! seed_accepted_friends
WITH seed AS (
    INSERT INTO players (
        id,
        playfab_id,
        display_name,
        public_tag
    )
    SELECT
        gen_random_uuid(),
        'seed-' || i,
        'Sprite ' || i,
        nextval('player_public_tags')
    FROM generate_series(1, :count::int) AS i
    RETURNING id
)
INSERT INTO friendships (
    low_player,
    high_player,
    requester,
    accepted
)
SELECT
    least(:player_id::uuid, id),
    greatest(:player_id::uuid, id),
    :player_id::uuid,
    true
FROM seed;

--! set_player_social_seen_at
UPDATE players
SET social_seen_at = :seen_at
WHERE id = :id;

--! count_player_reports
SELECT count(*)
FROM player_reports
WHERE player_id = :player_id
    AND target_id = :target_id;

--! count_party_occasions_for_pair
SELECT count(*)
FROM party_occasions
WHERE low_player = least(:first_player::uuid, :second_player::uuid)
    AND high_player = greatest(:first_player::uuid, :second_player::uuid);

--! reset_social_member_seen_at
UPDATE social_members
SET seen_at = 0
WHERE player_id = :player_id;

--! count_match_results
SELECT count(*)
FROM match_results;

--! count_campaign_standings
SELECT count(*)
FROM campaign_standings;

--! get_player_rating
SELECT rating
FROM players
WHERE id = :id;

--! insert_accepted_friendship
INSERT INTO friendships (
    low_player,
    high_player,
    requester,
    accepted
)
VALUES (
    :low_player,
    :high_player,
    :requester,
    true
);

--! insert_solo_ticket
INSERT INTO tickets (
    id,
    expected_size,
    queued_at
)
VALUES (
    :id,
    1,
    :queued_at
);

--! insert_assigned_test_reservation
INSERT INTO reservations (
    id,
    region,
    deadline,
    state,
    port,
    expires_at
)
VALUES (
    :id,
    'us-east',
    :deadline,
    'assigned',
    7777,
    :expires_at
);

--! insert_assigned_queue_player
INSERT INTO queue_players (
    player_id,
    ticket_id,
    preferences,
    flushed_at,
    reservation_id,
    seat,
    accepted
)
VALUES (
    :player_id,
    :ticket_id,
    '{}'::jsonb,
    :flushed_at,
    :reservation_id,
    0,
    true
);
