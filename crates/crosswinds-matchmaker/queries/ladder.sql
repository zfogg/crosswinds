-- name: EnsureCurrentCampaignSeason :one
WITH season AS (
    SELECT date_trunc('quarter', statement_timestamp() AT TIME ZONE 'UTC') AS starts
)
INSERT INTO campaign_seasons (
    id,
    starts_at,
    ends_at
)
SELECT
    (extract(year FROM starts) * 10 + extract(quarter FROM starts))::integer,
    starts AT TIME ZONE 'UTC',
    (starts + interval '3 months') AT TIME ZONE 'UTC'
FROM season
ON CONFLICT (id) DO UPDATE SET
    id = EXCLUDED.id
RETURNING id;

-- name: FinalizeExpiredCampaignSeasons :exec
UPDATE campaign_seasons s
SET finalized_at = now()
WHERE s.finalized_at IS NULL
    AND s.ends_at <= now()
    AND NOT EXISTS (
        SELECT 1
        FROM reservations r
        WHERE r.season_id = s.id
            AND r.state IN ('ready', 'starting', 'assigned')
    );

-- name: GetReservationSeason :one
SELECT season_id
FROM reservations
WHERE id = sqlc.arg('match_id');

-- name: ListSeasonRatingsForSeats :many
SELECT
    coalesce(s.rating, sqlc.arg('default_rating'))::float8 AS rating,
    coalesce(s.uncertainty, sqlc.arg('default_uncertainty'))::float8 AS uncertainty,
    coalesce(s.score, 0)::integer AS score
FROM unnest(sqlc.arg('seats')::uuid[]) WITH ORDINALITY AS seat(player_id, position)
LEFT JOIN campaign_standings s ON s.season_id = sqlc.arg('season_id')
    AND s.player_id = seat.player_id
ORDER BY seat.position;

-- name: UpsertCampaignStanding :exec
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
    sqlc.arg('season_id'),
    sqlc.arg('player_id'),
    sqlc.arg('rating'),
    sqlc.arg('uncertainty'),
    sqlc.arg('score'),
    sqlc.arg('wins'),
    sqlc.arg('losses')
)
ON CONFLICT (season_id, player_id) DO UPDATE SET
    rating = EXCLUDED.rating,
    uncertainty = EXCLUDED.uncertainty,
    score = EXCLUDED.score,
    wins = campaign_standings.wins + EXCLUDED.wins,
    losses = campaign_standings.losses + EXCLUDED.losses;

-- name: InsertCampaignScoreChange :exec
INSERT INTO campaign_score_changes (
    match_id,
    player_id,
    score_before,
    score_after
)
VALUES (
    sqlc.arg('match_id'),
    sqlc.arg('player_id'),
    sqlc.arg('score_before'),
    sqlc.arg('score_after')
);

-- name: MatchResultExists :one
SELECT EXISTS (
    SELECT 1
    FROM match_results
    WHERE match_id = sqlc.arg('match_id')
)::bool AS exists;

-- name: ListCampaignSeasons :many
SELECT
    id,
    (finalized_at IS NOT NULL)::bool AS finalized
FROM campaign_seasons
ORDER BY starts_at DESC;

-- name: GetPlayerStandingInSeason :one
-- optional
-- nullable: rank
WITH ranked AS (
    SELECT
        p.id,
        p.public_tag,
        p.display_name,
        coalesce(s.score, 0)::integer AS score,
        coalesce(s.wins, 0)::integer AS wins,
        coalesce(s.losses, 0)::integer AS losses,
        CASE
            WHEN s.wins + s.losses >= sqlc.arg('placement_matches') THEN row_number() OVER (
                ORDER BY
                    coalesce(s.wins + s.losses >= sqlc.arg('placement_matches'), false) DESC,
                    s.score DESC NULLS LAST,
                    p.id
            )
            ELSE NULL::bigint
        END AS rank
    FROM players p
    LEFT JOIN campaign_standings s ON s.player_id = p.id
        AND s.season_id = sqlc.arg('season_id')
    WHERE p.public_tag IS NOT NULL
)
SELECT
    public_tag,
    display_name,
    rank,
    score,
    wins,
    losses
FROM ranked
WHERE id = sqlc.arg('player_id');

-- name: ListSeasonStandings :many
-- nullable: rank
WITH ranked AS (
    SELECT
        p.id,
        p.public_tag,
        p.display_name,
        coalesce(s.score, 0)::integer AS score,
        coalesce(s.wins, 0)::integer AS wins,
        coalesce(s.losses, 0)::integer AS losses,
        CASE
            WHEN s.wins + s.losses >= sqlc.arg('placement_matches') THEN row_number() OVER (
                ORDER BY
                    coalesce(s.wins + s.losses >= sqlc.arg('placement_matches'), false) DESC,
                    s.score DESC NULLS LAST,
                    p.id
            )
            ELSE NULL::bigint
        END AS rank
    FROM players p
    LEFT JOIN campaign_standings s ON s.player_id = p.id
        AND s.season_id = sqlc.arg('season_id')
    WHERE p.public_tag IS NOT NULL
)
SELECT
    public_tag,
    display_name,
    rank,
    score,
    wins,
    losses
FROM ranked
WHERE (sqlc.arg('search')::text = '' AND rank IS NOT NULL)
    OR (sqlc.arg('search')::text <> '' AND ((position('#' IN sqlc.arg('search')::text) = 0 AND strpos(lower(display_name), lower(sqlc.arg('search')::text)) > 0) OR lower(display_name || '#' || lpad(public_tag::text, greatest(6, length(public_tag::text)), '0')) = lower(sqlc.arg('search')::text)))
ORDER BY
    rank NULLS LAST,
    public_tag
LIMIT sqlc.arg('limit')::bigint OFFSET sqlc.arg('offset')::bigint;

-- name: GetPlayerByPublicTag :one
-- optional
SELECT
    id,
    display_name
FROM players
WHERE public_tag = sqlc.narg('public_tag');

-- name: GetPlayerCampaignRecord :one
SELECT
    count(*) FILTER (WHERE (array_position(seats, sqlc.arg('player_id')::uuid) <= 5) = (winning_team = 0)) AS wins,
    count(*) FILTER (WHERE (array_position(seats, sqlc.arg('player_id')::uuid) <= 5) <> (winning_team = 0)) AS losses
FROM match_results m
JOIN reservations r ON r.id = m.match_id
WHERE seats @> ARRAY[sqlc.arg('player_id')::uuid]::uuid[]
    AND NOT r.arena;

-- name: GetPlayerRecentCampaignStats :one
SELECT
    count(*) FILTER (WHERE (array_position(m.seats, sqlc.arg('player_id')::uuid) <= 5) = (m.winning_team = 0)) AS recent_wins,
    count(*) FILTER (WHERE (array_position(m.seats, sqlc.arg('player_id')::uuid) <= 5) <> (m.winning_team = 0)) AS recent_losses,
    count(c.match_id) AS tracked_matches,
    coalesce(sum(c.kills), 0)::bigint AS kills,
    coalesce(sum(c.deaths), 0)::bigint AS deaths,
    coalesce(sum(c.assists), 0)::bigint AS assists,
    coalesce(sum(c.playtime_seconds), 0)::bigint AS playtime_seconds
FROM match_results m
JOIN reservations r ON r.id = m.match_id
LEFT JOIN campaign_combat c ON c.player_id = sqlc.arg('player_id')::uuid
    AND c.match_id = m.match_id
WHERE m.seats @> ARRAY[sqlc.arg('player_id')::uuid]::uuid[]
    AND NOT r.arena
    AND m.recorded_at >= now() - interval '720 hours';

-- name: ListPlayerMatchHistory :many
SELECT
    m.match_id,
    m.winning_team,
    r.season_id,
    to_char(m.recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"')::text AS recorded_at,
    ((array_position(m.seats, sqlc.arg('player_id')::uuid) <= 5) = (m.winning_team = 0))::bool AS player_won,
    m.map_name,
    c.hero_name,
    r.arena
FROM match_results m
JOIN reservations r ON r.id = m.match_id
LEFT JOIN campaign_combat c ON c.match_id = m.match_id
    AND c.player_id = sqlc.arg('player_id')::uuid
WHERE m.seats @> ARRAY[sqlc.arg('player_id')::uuid]::uuid[]
ORDER BY
    m.recorded_at DESC,
    m.match_id DESC
LIMIT 20;

-- name: BeginRepeatableReadOnlyTransaction :exec
SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY;

-- name: GetPublicMatchResult :one
-- optional
SELECT
    m.winning_team,
    r.season_id,
    to_char(m.recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS"Z"')::text AS recorded_at,
    m.bridge_story,
    m.map_name,
    r.arena
FROM match_results m
JOIN reservations r ON r.id = m.match_id
WHERE m.match_id = sqlc.arg('match_id');

-- name: ListPublicMatchSeats :many
SELECT
    seat.position::bigint AS position,
    p.public_tag,
    p.display_name,
    s.score_before,
    s.score_after,
    c.hero_name,
    c.kills,
    c.deaths,
    c.assists
FROM match_results m
CROSS JOIN LATERAL unnest(m.seats) WITH ORDINALITY AS seat(player_id, position)
JOIN players p ON p.id = seat.player_id
LEFT JOIN campaign_score_changes s ON s.match_id = m.match_id
    AND s.player_id = p.id
LEFT JOIN campaign_combat c ON c.match_id = m.match_id
    AND c.player_id = p.id
WHERE m.match_id = sqlc.arg('match_id')
ORDER BY seat.position;

-- name: IsMatchPendingForPlayer :one
SELECT EXISTS (
    SELECT 1
    FROM queue_players q
    JOIN reservations r ON r.id = q.reservation_id
    WHERE r.id = sqlc.arg('match_id')
        AND q.player_id = sqlc.arg('player_id')
        AND r.state = 'assigned'
        AND NOT r.coop
)::bool AS pending;
