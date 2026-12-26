-- name: GetQueueLeaderboardStandings :one
-- nullable: median_rating, central_spread, tide_win_fraction
WITH recent AS MATERIALIZED (
    SELECT
        seats,
        winning_team,
        recorded_at
    FROM match_results
    WHERE recorded_at >= now() - interval '7 days'
),
today AS (
    SELECT
        count(*) AS matches,
        avg((winning_team = 0)::int)::float8 AS tide_win_fraction
    FROM recent
    WHERE recorded_at >= now() - interval '24 hours'
),
ratings AS (
    SELECT
        count(*) AS rated_players,
        percentile_cont(0.5) WITHIN GROUP (ORDER BY p.rating)::float8 AS median_rating,
        (percentile_cont(0.9) WITHIN GROUP (ORDER BY p.rating) - percentile_cont(0.1) WITHIN GROUP (ORDER BY p.rating))::float8 AS central_spread
    FROM players p
    WHERE EXISTS (
        SELECT 1
        FROM player_role_ratings r
        WHERE r.player_id = p.id
    )
)
SELECT
    ratings.rated_players,
    today.matches AS matches_today,
    ratings.median_rating,
    ratings.central_spread,
    today.tide_win_fraction,
    (
        SELECT count(DISTINCT player_id)
        FROM recent
        CROSS JOIN LATERAL unnest(recent.seats) AS entrant(player_id)
    ) AS active_players
FROM today
CROSS JOIN ratings;
