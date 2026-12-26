use std::collections::HashMap;

use crosswinds_db::queries::relationships as q;
use crosswinds_protocol::{
    RoomMode,
    campaign_result::{PlayerRelationship, Relationships},
};
use crosswinds_sim::bodies::{Besties, Haters, RELATIONSHIP_WINDOW_DAYS, RelationshipEvidence};
use gotel::process::Span;
use uuid::Uuid;

use crate::db_exec::{DbPool, DbResult, get_client, traced};
use crate::storage;

const DAY: i64 = 86_400;
const RECENT_DAYS: i64 = 30;
const STREAK_DAYS: i64 = 7;
const RECENT_MATCHES_REQUIRED: i64 = 10;
const PAIR_OCCASIONS_REQUIRED: i64 = 3;
const STREAK_MATCHES: i64 = 5;

#[derive(Default)]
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
    pool: &DbPool,
    player: Uuid,
    mode: RoomMode,
) -> DbResult<Relationships> {
    let span = Span::start("ladder.relationships");
    span.attribute("mode", mode.name());
    let now = storage::now();
    let window_start = now - RELATIONSHIP_WINDOW_DAYS * DAY;
    let is_arena = mode == RoomMode::Arena;
    let recent_start = now - RECENT_DAYS * DAY;
    let streak_start = now - STREAK_DAYS * DAY;
    let client = get_client(pool).await?;
    let rows = traced(
        "list_player_relationship_evidence",
        "WITH played AS (...), activity AS (...), evidence AS (...), runs AS (...), streaks AS (...) SELECT ... FROM evidence e JOIN players p ON p.id = e.other ...",
        5,
        || async {
            let stmt = q::list_player_relationship_evidence();
            stmt.bind(
                &client,
                &player,
                &window_start,
                &is_arena,
                &recent_start,
                &streak_start,
            )
            .all()
            .await
        },
    )
    .await
    .map(|rows| {
        rows.into_iter()
            .map(|row| EvidenceRow {
                tag: row.tag,
                name: row.name,
                day: row.day,
                assists: row.assists,
                parties: row.parties,
                matches: row.matches,
                kills: row.kills,
                deaths: row.deaths,
                recent_matches: row.recent_matches,
                recent_besties: row.recent_besties,
                recent_haters: row.recent_haters,
                streak_besties: row.streak_besties,
                streak_haters: row.streak_haters,
            })
            .collect::<Vec<_>>()
    });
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
