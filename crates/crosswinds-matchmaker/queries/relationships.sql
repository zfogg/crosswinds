-- name: ListPlayerRelationshipEvidence :many
WITH played AS (
    SELECT
        match_id,
        seats,
        array_position(seats, sqlc.arg('player_id')::uuid) AS own_position,
        extract(epoch FROM recorded_at)::bigint AS observed,
        row_number() OVER (ORDER BY recorded_at DESC, match_id DESC) AS ordinal
    FROM match_results
    JOIN reservations ON reservations.id = match_results.match_id
    WHERE seats @> ARRAY[sqlc.arg('player_id')::uuid]::uuid[]
        AND recorded_at >= to_timestamp(sqlc.arg('window_start')::bigint)
        AND reservations.arena = sqlc.arg('arena')
),
activity AS (
    SELECT count(*) FILTER (WHERE observed >= sqlc.arg('recent_start')::bigint) AS recent_matches
    FROM played
),
evidence AS (
    SELECT
        seat.player AS other,
        m.observed AS observed,
        m.ordinal AS ordinal,
        coalesce(pair.shared_assists, 0) AS shared_assists,
        0 AS parties,
        (((m.own_position - 1) / 5) <> ((seat.position - 1) / 5))::int AS oppositions,
        CASE
            WHEN m.own_position < seat.position THEN coalesce(pair.first_kills, 0)
            ELSE coalesce(pair.second_kills, 0)
        END AS kills,
        CASE
            WHEN m.own_position < seat.position THEN coalesce(pair.second_kills, 0)
            ELSE coalesce(pair.first_kills, 0)
        END AS deaths
    FROM played m
    CROSS JOIN LATERAL unnest(m.seats) WITH ORDINALITY AS seat(player, position)
    LEFT JOIN campaign_relationships pair ON pair.match_id = m.match_id
        AND pair.first_player = CASE WHEN m.own_position < seat.position THEN sqlc.arg('player_id')::uuid ELSE seat.player END
        AND pair.second_player = CASE WHEN m.own_position < seat.position THEN seat.player ELSE sqlc.arg('player_id')::uuid END
    WHERE seat.position <> m.own_position
        AND (pair.shared_assists > 0 OR ((m.own_position - 1) / 5) <> ((seat.position - 1) / 5))
    UNION ALL
    SELECT
        high_player,
        joined_at,
        NULL,
        0,
        1,
        0,
        0,
        0
    FROM party_occasions
    WHERE low_player = sqlc.arg('player_id')::uuid
        AND joined_at >= sqlc.arg('window_start')::bigint
        AND (shared OR arena = sqlc.arg('arena'))
    UNION ALL
    SELECT
        low_player,
        joined_at,
        NULL,
        0,
        1,
        0,
        0,
        0
    FROM party_occasions
    WHERE high_player = sqlc.arg('player_id')::uuid
        AND joined_at >= sqlc.arg('window_start')::bigint
        AND (shared OR arena = sqlc.arg('arena'))
),
runs AS (
    SELECT
        other,
        shared_assists > 0 AS allies,
        ordinal - row_number() OVER (PARTITION BY other, (shared_assists > 0) ORDER BY ordinal) AS run
    FROM evidence
    WHERE observed >= sqlc.arg('streak_start')::bigint
        AND ordinal IS NOT NULL
        AND (shared_assists > 0 OR kills > 0 OR deaths > 0)
),
streaks AS (
    SELECT
        other,
        coalesce(max(length) FILTER (WHERE allies), 0) AS besties,
        coalesce(max(length) FILTER (WHERE NOT allies), 0) AS haters
    FROM (
        SELECT
            other,
            allies,
            count(*) AS length
        FROM runs
        GROUP BY
            other,
            allies,
            run
    ) runs_by_pair
    GROUP BY other
)
SELECT
    p.public_tag AS tag,
    p.display_name AS name,
    (e.observed / 86400)::bigint AS day,
    sum(e.shared_assists)::bigint AS assists,
    sum(e.parties)::bigint AS parties,
    sum(e.oppositions)::bigint AS matches,
    sum(e.kills)::bigint AS kills,
    sum(e.deaths)::bigint AS deaths,
    a.recent_matches,
    coalesce(sum(CASE WHEN e.observed >= sqlc.arg('recent_start')::bigint AND (e.shared_assists > 0 OR e.parties > 0) THEN 1 ELSE 0 END), 0)::bigint AS recent_besties,
    coalesce(sum(CASE WHEN e.observed >= sqlc.arg('recent_start')::bigint AND (e.kills > 0 OR e.deaths > 0) THEN 1 ELSE 0 END), 0)::bigint AS recent_haters,
    coalesce(s.besties, 0)::bigint AS streak_besties,
    coalesce(s.haters, 0)::bigint AS streak_haters
FROM evidence e
JOIN players p ON p.id = e.other
CROSS JOIN activity a
LEFT JOIN streaks s ON s.other = e.other
WHERE p.public_tag IS NOT NULL
GROUP BY
    p.public_tag,
    p.display_name,
    day,
    a.recent_matches,
    s.besties,
    s.haters
ORDER BY
    p.public_tag,
    day;
