use std::collections::HashMap;

use crosswinds_protocol::{
    RoomMode,
    campaign_result::{PlayerRelationship, Relationships},
};
use crosswinds_sim::bodies::{Besties, Haters, RELATIONSHIP_WINDOW_DAYS, RelationshipEvidence};
use gotel::process::Span;
use sqlx::PgPool;
use uuid::Uuid;

use crate::storage;

const DAY: i64 = 86_400;
const RECENT_DAYS: i64 = 30;
const STREAK_DAYS: i64 = 7;
const RECENT_MATCHES_REQUIRED: i64 = 10;
const PAIR_OCCASIONS_REQUIRED: i64 = 3;
const STREAK_MATCHES: i64 = 5;

#[derive(Default, sqlx::FromRow)]
struct EvidenceRow {
    tag: i64,
    name: String,
    day: i64,
    assists: i64,
    parties: i64,
    matches: i64,
    kills: i64,
    deaths: i64,
    recent_matches: i64,
    recent_besties: i64,
    recent_haters: i64,
    streak_besties: i64,
    streak_haters: i64,
}

pub(super) async fn for_player(
    pool: &PgPool,
    player: Uuid,
    mode: RoomMode,
) -> sqlx::Result<Relationships> {
    let span = Span::start("ladder.relationships");
    span.attribute("mode", mode.name());
    let now = storage::now();
    let rows = sqlx::query_as::<_, EvidenceRow>(
        "WITH played AS (
             SELECT match_id,seats,array_position(seats,$1) AS own_position,
                    extract(epoch FROM recorded_at)::bigint AS observed,
                    row_number() OVER (ORDER BY recorded_at DESC, match_id DESC) AS ordinal
             FROM match_results JOIN reservations ON reservations.id=match_results.match_id
             WHERE seats @> ARRAY[$1]::uuid[] AND recorded_at >= to_timestamp($2::bigint) AND reservations.arena=$5
         ), activity AS (
             SELECT count(*) FILTER (WHERE observed >= $3) AS recent_matches FROM played
         ), evidence AS (
             SELECT seat.player AS other, m.observed, m.ordinal,
                    coalesce(pair.shared_assists,0) AS shared_assists, 0 AS parties,
                    (((m.own_position-1)/5) <> ((seat.position-1)/5))::int AS oppositions,
                    CASE WHEN m.own_position < seat.position
                         THEN coalesce(pair.first_kills,0) ELSE coalesce(pair.second_kills,0) END AS kills,
                    CASE WHEN m.own_position < seat.position
                         THEN coalesce(pair.second_kills,0) ELSE coalesce(pair.first_kills,0) END AS deaths
             FROM played m
             CROSS JOIN LATERAL unnest(m.seats) WITH ORDINALITY AS seat(player,position)
             LEFT JOIN campaign_relationships pair ON pair.match_id=m.match_id
                AND pair.first_player=CASE WHEN m.own_position < seat.position THEN $1 ELSE seat.player END
                AND pair.second_player=CASE WHEN m.own_position < seat.position THEN seat.player ELSE $1 END
             WHERE seat.position<>m.own_position
               AND (pair.shared_assists>0 OR ((m.own_position-1)/5) <> ((seat.position-1)/5))
             UNION ALL
             SELECT high_player,joined_at,NULL,0,1,0,0,0 FROM party_occasions WHERE low_player=$1 AND joined_at >= $2 AND (shared OR arena=$5)
             UNION ALL
             SELECT low_player,joined_at,NULL,0,1,0,0,0 FROM party_occasions WHERE high_player=$1 AND joined_at >= $2 AND (shared OR arena=$5)
         ), runs AS (
             SELECT other,shared_assists>0 AS allies,
                    ordinal - row_number() OVER (PARTITION BY other,(shared_assists>0) ORDER BY ordinal) AS run
             FROM evidence
             WHERE observed >= $4 AND ordinal IS NOT NULL
               AND (shared_assists>0 OR kills>0 OR deaths>0)
         ), streaks AS (
             SELECT other,
                    coalesce(max(length) FILTER (WHERE allies),0) AS besties,
                    coalesce(max(length) FILTER (WHERE NOT allies),0) AS haters
             FROM (SELECT other,allies,count(*) AS length FROM runs GROUP BY other,allies,run) runs_by_pair
             GROUP BY other
         )
         SELECT p.public_tag AS tag,p.display_name AS name,e.observed/86400 AS day,
                sum(e.shared_assists)::bigint AS assists,sum(e.parties)::bigint AS parties,
                sum(e.oppositions)::bigint AS matches,sum(e.kills)::bigint AS kills,sum(e.deaths)::bigint AS deaths,
                a.recent_matches,
                count(*) FILTER (WHERE e.observed >= $3 AND (e.shared_assists>0 OR e.parties>0)) AS recent_besties,
                count(*) FILTER (WHERE e.observed >= $3 AND (e.kills>0 OR e.deaths>0)) AS recent_haters,
                coalesce(s.besties,0) AS streak_besties,
                coalesce(s.haters,0) AS streak_haters
         FROM evidence e JOIN players p ON p.id=e.other
         CROSS JOIN activity a
         LEFT JOIN streaks s ON s.other=e.other
         WHERE p.public_tag IS NOT NULL
         GROUP BY p.public_tag,p.display_name,day,a.recent_matches,s.besties,s.haters
         ORDER BY p.public_tag,day",
    )
    .bind(player)
    .bind(now - RELATIONSHIP_WINDOW_DAYS * DAY)
    .bind(now - RECENT_DAYS * DAY)
    .bind(now - STREAK_DAYS * DAY)
    .bind(mode == RoomMode::Arena)
    .fetch_all(pool)
    .await;
    span.finish(
        if rows.is_ok() { "ok" } else { "failed" },
        rows.as_ref().err().map(|_| "ladder.relationships"),
    );
    Ok(rank(rows?, now / DAY))
}

struct Candidate {
    player: PlayerRelationship,
    besties: f64,
    haters: f64,
    recent_besties: i64,
    recent_haters: i64,
    streak_besties: i64,
    streak_haters: i64,
}

fn rank(rows: Vec<EvidenceRow>, today: i64) -> Relationships {
    let recent_matches = rows.first().map_or(0, |row| row.recent_matches);
    let mut candidates = HashMap::new();
    for row in rows {
        let EvidenceRow {
            tag,
            name,
            day,
            assists,
            parties,
            matches,
            kills,
            deaths,
            recent_besties,
            recent_haters,
            streak_besties,
            streak_haters,
            ..
        } = row;
        let count = |value| u32::try_from(value).unwrap_or(u32::MAX);
        let evidence = RelationshipEvidence {
            shared_assists: count(assists),
            party_occasions: count(parties),
            opposing_matches: count(matches),
            kills_either_way: count(kills.saturating_add(deaths)),
        };
        let candidate = candidates.entry(tag).or_insert_with(|| Candidate {
            player: PlayerRelationship {
                public_tag: format!("{tag:06}"),
                handle: format!("{name}#{tag:06}"),
                shared_assists: 0,
                party_occasions: 0,
                opposing_matches: 0,
                kills: 0,
                deaths: 0,
            },
            besties: 0.0,
            haters: 0.0,
            recent_besties: 0,
            recent_haters: 0,
            streak_besties: 0,
            streak_haters: 0,
        });
        candidate.recent_besties += recent_besties;
        candidate.recent_haters += recent_haters;
        candidate.streak_besties = candidate.streak_besties.max(streak_besties);
        candidate.streak_haters = candidate.streak_haters.max(streak_haters);
        candidate.besties += evidence.besties_score((today - day) as f64);
        candidate.haters += evidence.haters_score((today - day) as f64);
        let player = &mut candidate.player;
        player.shared_assists = player
            .shared_assists
            .saturating_add(evidence.shared_assists);
        player.party_occasions = player
            .party_occasions
            .saturating_add(evidence.party_occasions);
        player.opposing_matches = player
            .opposing_matches
            .saturating_add(evidence.opposing_matches);
        player.kills = player.kills.saturating_add(count(kills));
        player.deaths = player.deaths.saturating_add(count(deaths));
    }
    let qualifies = |occasions, streak| {
        streak >= STREAK_MATCHES
            || (recent_matches >= RECENT_MATCHES_REQUIRED && occasions >= PAIR_OCCASIONS_REQUIRED)
    };
    let top = |eligible: &dyn Fn(&Candidate) -> bool, score: fn(&Candidate) -> f64| {
        let mut ranked: Vec<_> = candidates.iter().filter(|(_, row)| eligible(row)).collect();
        ranked.sort_by(|(a_tag, a), (b_tag, b)| {
            score(b).total_cmp(&score(a)).then_with(|| a_tag.cmp(b_tag))
        });
        ranked
            .into_iter()
            .take(3)
            .map(|(_, row)| row.player.clone())
            .collect()
    };
    Relationships {
        besties: top(
            &|row| qualifies(row.recent_besties, row.streak_besties),
            |row| row.besties,
        ),
        haters: top(
            &|row| qualifies(row.recent_haters, row.streak_haters),
            |row| row.haters,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(tag: i64, day: i64, recent_matches: i64) -> EvidenceRow {
        EvidenceRow {
            tag,
            name: format!("Player{tag}"),
            day,
            recent_matches,
            ..Default::default()
        }
    }

    #[test]
    fn activity_gate_ignores_casual_matches_and_requires_actual_pair_contact() {
        let ranked = rank(
            vec![
                EvidenceRow {
                    matches: 5,
                    ..row(1, 100, 5)
                },
                EvidenceRow {
                    assists: 60,
                    recent_besties: 1,
                    streak_besties: 1,
                    ..row(2, 100, 5)
                },
                EvidenceRow {
                    kills: 40,
                    recent_haters: 1,
                    streak_haters: 1,
                    ..row(3, 100, 5)
                },
                EvidenceRow {
                    parties: 5,
                    recent_besties: 5,
                    ..row(4, 100, 5)
                },
            ],
            100,
        );
        assert!(ranked.besties.is_empty());
        assert!(ranked.haters.is_empty());
    }

    #[test]
    fn five_consecutive_recent_matches_can_qualify_without_ten_games() {
        let ranked = rank(
            vec![
                EvidenceRow {
                    assists: 5,
                    recent_besties: 5,
                    streak_besties: 5,
                    ..row(1, 100, 5)
                },
                EvidenceRow {
                    matches: 5,
                    kills: 5,
                    recent_haters: 5,
                    streak_haters: 5,
                    ..row(2, 100, 5)
                },
                EvidenceRow {
                    assists: 5,
                    recent_besties: 5,
                    streak_besties: 4,
                    ..row(3, 95, 5)
                },
                EvidenceRow {
                    matches: 5,
                    deaths: 5,
                    recent_haters: 5,
                    streak_haters: 4,
                    ..row(4, 95, 5)
                },
            ],
            100,
        );
        assert_eq!(
            ranked
                .besties
                .iter()
                .map(|row| row.public_tag.as_str())
                .collect::<Vec<_>>(),
            ["000001"]
        );
        assert_eq!(
            ranked
                .haters
                .iter()
                .map(|row| row.public_tag.as_str())
                .collect::<Vec<_>>(),
            ["000002"]
        );
    }

    #[test]
    fn both_ranks_favor_recency_and_drop_stale_pairs() {
        let ranked = rank(
            vec![
                EvidenceRow {
                    parties: 50,
                    ..row(1, 10, 10)
                },
                EvidenceRow {
                    parties: 3,
                    recent_besties: 3,
                    ..row(2, 100, 10)
                },
                EvidenceRow {
                    parties: 4,
                    recent_besties: 4,
                    ..row(3, 75, 10)
                },
                EvidenceRow {
                    matches: 10,
                    kills: 12,
                    recent_haters: 4,
                    ..row(4, 75, 10)
                },
                EvidenceRow {
                    matches: 3,
                    deaths: 4,
                    recent_haters: 3,
                    ..row(5, 100, 10)
                },
                EvidenceRow {
                    matches: 30,
                    kills: 70,
                    ..row(6, 50, 10)
                },
                EvidenceRow {
                    parties: 3,
                    recent_besties: 3,
                    ..row(7, 100, 10)
                },
            ],
            100,
        );
        assert_eq!(
            ranked
                .besties
                .iter()
                .map(|row| row.public_tag.as_str())
                .collect::<Vec<_>>(),
            ["000002", "000007", "000003"]
        );
        assert_eq!(
            ranked
                .haters
                .iter()
                .map(|row| row.public_tag.as_str())
                .collect::<Vec<_>>(),
            ["000005", "000004"]
        );
    }
}
