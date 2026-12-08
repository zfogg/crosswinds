use std::collections::HashMap;

use crosswinds_protocol::campaign_result::{PlayerRelationship, Relationships};
use crosswinds_sim::bodies::{Besties, Haters, RELATIONSHIP_WINDOW_DAYS, RelationshipEvidence};
use gotel::process::Span;
use sqlx::PgPool;
use uuid::Uuid;

use crate::storage;

const DAY: i64 = 86_400;

type EvidenceRow = (i64, String, i64, i64, i64, i64, i64, i64);

pub(super) async fn for_player(pool: &PgPool, player: Uuid) -> sqlx::Result<Relationships> {
    let span = Span::start("ladder.relationships");
    let now = storage::now();
    let rows = sqlx::query_as::<_, EvidenceRow>(
        "WITH played AS (
             SELECT match_id,seats,array_position(seats,$1) AS own_position,
                    extract(epoch FROM recorded_at)::bigint AS observed
             FROM match_results
             WHERE seats @> ARRAY[$1]::uuid[] AND recorded_at >= to_timestamp($2::bigint)
         ), evidence AS (
             SELECT seat.player AS other, m.observed,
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
             SELECT high_player,joined_at,0,1,0,0,0 FROM party_occasions WHERE low_player=$1 AND joined_at >= $2
             UNION ALL
             SELECT low_player,joined_at,0,1,0,0,0 FROM party_occasions WHERE high_player=$1 AND joined_at >= $2
         )
         SELECT p.public_tag,p.display_name,e.observed/86400 AS day,
                sum(e.shared_assists)::bigint,sum(e.parties)::bigint,sum(e.oppositions)::bigint,
                sum(e.kills)::bigint,sum(e.deaths)::bigint
         FROM evidence e JOIN players p ON p.id=e.other
         WHERE p.public_tag IS NOT NULL
         GROUP BY p.public_tag,p.display_name,day
         ORDER BY p.public_tag,day",
    )
    .bind(player)
    .bind(now - RELATIONSHIP_WINDOW_DAYS * DAY)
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
}

fn rank(rows: Vec<EvidenceRow>, today: i64) -> Relationships {
    let mut candidates = HashMap::new();
    for (tag, name, day, assists, parties, matches, kills, deaths) in rows {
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
        });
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
    let top = |score: fn(&Candidate) -> f64| {
        let mut ranked: Vec<_> = candidates
            .iter()
            .filter(|(_, row)| score(row) > 0.0)
            .collect();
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
        besties: top(|candidate| candidate.besties),
        haters: top(|candidate| candidate.haters),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_recent_parties_and_reciprocal_combat_with_deterministic_ties() {
        let ranked = rank(
            vec![
                (1, "Old party".into(), 10, 0, 50, 0, 0, 0),
                (2, "New party".into(), 100, 0, 3, 0, 0, 0),
                (3, "Close rival".into(), 100, 0, 0, 1, 1, 1),
                (4, "Frequent opponent".into(), 100, 0, 0, 4, 0, 0),
                (5, "Assist partner".into(), 100, 5, 0, 0, 0, 0),
                (6, "Second assist partner".into(), 100, 5, 0, 0, 0, 0),
            ],
            100,
        );
        assert_eq!(
            ranked
                .besties
                .iter()
                .map(|row| row.public_tag.as_str())
                .collect::<Vec<_>>(),
            ["000002", "000005", "000006"]
        );
        assert_eq!(ranked.haters[0].public_tag, "000003");
        assert_eq!(ranked.haters[0].deaths, 1);
    }
}
