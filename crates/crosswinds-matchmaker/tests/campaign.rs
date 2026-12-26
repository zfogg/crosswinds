use std::collections::{BTreeMap, BTreeSet};

use crosswinds_matchmaker::{
    db_exec::{self, DbPool, DbResult},
    pairing,
    ratings::{self, RoleRating},
    storage,
};
use crosswinds_protocol::matchmaking::{QueueEntry, QueueStatus};
use uuid::Uuid;

#[path = "support/postgres.rs"]
mod test_database;

fn entry(primary: Option<u8>, party: Option<String>) -> QueueEntry {
    QueueEntry {
        mode: crosswinds_protocol::RoomMode::Campaign,
        primary,
        secondary: None,
        max_ping_ms: 90,
        region_ping_ms: BTreeMap::from([("near".into(), 30), ("far".into(), 120)]),
        party,
    }
}

fn player(number: u128, primary: u8, ping: u16) -> pairing::Player {
    let mut entry = entry(Some(primary), None);
    entry.region_ping_ms.insert("near".into(), ping);
    pairing::Player {
        id: Uuid::from_u128(number),
        rating: 25.0,
        uncertainty: 25.0 / 3.0,
        entry,
        locked_role: None,
        role_ratings: [None; 5],
        autofill_protected: false,
    }
}

#[test]
fn arena_and_campaign_players_do_not_share_a_match() {
    let mut tickets: Vec<_> = (0..10)
        .map(|i| {
            let mut player = player(i + 1, (i % 5 + 1) as u8, 25);
            if i < 5 {
                player.entry.mode = crosswinds_protocol::RoomMode::Arena;
            }
            pairing::Ticket {
                id: player.id,
                queued_at: 0,
                players: vec![player],
            }
        })
        .collect();
    assert!(pairing::find(&tickets, 20).is_none());
    for ticket in &mut tickets {
        ticket.players[0].entry.mode = crosswinds_protocol::RoomMode::Arena;
    }
    assert_eq!(
        pairing::find(&tickets, 20).unwrap().mode,
        crosswinds_protocol::RoomMode::Arena
    );
}

#[test]
fn an_incompatible_oldest_does_not_block_two_balanced_teams() {
    let mut tickets = vec![
        pairing::Ticket {
            id: Uuid::from_u128(100),
            queued_at: 0,
            players: vec![player(1, 1, 150)],
        },
        pairing::Ticket {
            id: Uuid::from_u128(101),
            queued_at: 10,
            players: vec![player(2, 1, 40), player(3, 2, 45)],
        },
    ];
    for (index, role) in [3, 4, 5, 1, 2, 3, 4, 5].into_iter().enumerate() {
        tickets.push(pairing::Ticket {
            id: Uuid::from_u128(102 + index as u128),
            queued_at: 11 + index as i64,
            players: vec![player(4 + index as u128, role, 35)],
        });
    }
    let pair = pairing::find(&tickets, 50).expect("compatible teams");
    assert_eq!(pair.region, "near");
    assert_eq!(pair.max_ping_ms, 45);
    assert_eq!(pair.primary_roles, 10);
    assert_eq!(pair.tide_win_odds, 0.5);
    assert_eq!(&pair.seats[..2], &[Uuid::from_u128(2), Uuid::from_u128(3)]);
    assert!(!pair.tickets.contains(&tickets[0].id));
}

#[test]
fn waiting_widens_skill_and_keeps_a_party_and_its_ping_cap_intact() {
    let mut second = player(2, 1, 45);
    second.entry.secondary = Some(2);
    let first = pairing::Ticket {
        id: Uuid::from_u128(100),
        queued_at: 10,
        players: vec![player(1, 1, 40), second],
    };
    let mut tickets = vec![first];
    for (index, role) in [3, 4, 5, 1, 2, 3, 4, 5].into_iter().enumerate() {
        let mut member = player(3 + index as u128, role, 30);
        member.rating = 50.0;
        tickets.push(pairing::Ticket {
            id: Uuid::from_u128(101 + index as u128),
            queued_at: 20,
            players: vec![member],
        });
    }
    assert!(pairing::find(&tickets, 25).is_none());
    let pair = pairing::find(&tickets, 120).expect("wait widens skill range");
    assert_eq!(&pair.seats[..2], &[Uuid::from_u128(1), Uuid::from_u128(2)]);
    assert_eq!((pair.primary_roles, pair.secondary_roles), (9, 1));
    tickets[0].players[1].entry.max_ping_ms = 44;
    assert!(pairing::find(&tickets, 1_000).is_none());
}

fn experienced(rating: f64) -> Option<RoleRating> {
    Some(RoleRating {
        rating,
        uncertainty: 2.0,
        games: 10_000,
    })
}

fn full_party(id: u128) -> pairing::Ticket {
    pairing::Ticket {
        id: Uuid::from_u128(100 + id),
        queued_at: 0,
        players: (0..5).map(|i| player(id + i, i as u8 + 1, 30)).collect(),
    }
}

#[test]
fn role_history_changes_the_best_assignment_inside_a_party() {
    let mut tide = full_party(1);
    let mut gale = full_party(6);
    for member in &mut tide.players[..2] {
        member.entry.primary = None;
    }
    tide.players[0].role_ratings[..2].copy_from_slice(&[experienced(5.0), experienced(55.0)]);
    tide.players[1].role_ratings[..2].copy_from_slice(&[experienced(45.0), experienced(5.0)]);
    gale.players[0].role_ratings[0] = experienced(45.0);
    gale.players[1].role_ratings[1] = experienced(55.0);

    let tickets = [tide, gale];
    let overall = pairing::find_overall(&tickets, 0).unwrap();
    let roles = pairing::find(&tickets, 0).unwrap();
    assert_eq!(overall.seats[..2], [Uuid::from_u128(1), Uuid::from_u128(2)]);
    assert_eq!(roles.seats[..2], [Uuid::from_u128(2), Uuid::from_u128(1)]);
    assert_eq!(pairing::role_quality(&roles, &tickets), (0.5, 0.0));
    assert!(pairing::role_quality(&overall, &tickets).1 > 80.0);
    assert_eq!(roles.primary_roles, overall.primary_roles);
}

#[test]
fn an_overall_rating_gap_does_not_exclude_a_good_role_match() {
    let mut tide = full_party(1);
    let mut gale = full_party(6);
    for member in &mut tide.players {
        member.role_ratings.fill(experienced(35.0));
    }
    for member in &mut gale.players {
        member.rating = 50.0;
        member.role_ratings.fill(experienced(35.0));
    }
    let tickets = [tide, gale];
    assert!(pairing::find_overall(&tickets, 0).is_none());
    let pair = pairing::find(&tickets, 0).expect("overlapping role skill");
    assert!((pair.tide_win_odds - 0.5).abs() < 0.01);
    assert_eq!(pair.primary_roles, 10);
}

#[test]
fn quality_limits_wait_for_rating_evidence_and_relax_with_queue_age() {
    let mut tide = full_party(1);
    let mut gale = full_party(6);
    for member in &mut tide.players {
        member.rating = 34.0;
        member.role_ratings.fill(experienced(34.0));
    }
    for member in &mut gale.players {
        member.role_ratings.fill(experienced(25.0));
    }
    let mut tickets = [tide, gale];
    let history = Default::default();
    assert!(pairing::find(&tickets, 0).is_some());
    for limits in [
        pairing::QualityLimits {
            win_odds_gap: Some(0.05),
            role_rating_gap: None,
        },
        pairing::QualityLimits {
            win_odds_gap: None,
            role_rating_gap: Some(4.0),
        },
    ] {
        let (strict, stats) = pairing::find_with_limits(&tickets, 0, &history, limits);
        assert!(strict.is_none());
        assert!(stats.quality_rejections > 0);
        assert!(
            pairing::find_with_limits(&tickets, 180, &history, limits)
                .0
                .is_some()
        );
    }

    let limits = pairing::QualityLimits {
        win_odds_gap: Some(0.05),
        role_rating_gap: Some(4.0),
    };
    for member in &mut tickets[1].players {
        member.role_ratings.fill(None);
    }
    let (early, stats) = pairing::find_with_limits(&tickets, 0, &history, limits);
    assert!(early.is_some(), "a low-data team must still get a match");
    assert_eq!(stats.quality_rejections, 0);
}

#[test]
fn shortlist_finds_a_compatible_full_party_past_twenty_unsplittable_neighbors() {
    let mut tickets = vec![full_party(1)];
    for i in 0..20 {
        let mut awkward = full_party(10 + 5 * i);
        awkward.queued_at = 1 + i as i64;
        awkward.players.truncate(4);
        tickets.push(awkward);
    }
    let mut other = full_party(120);
    other.queued_at = 21;
    let other_id = other.id;
    tickets.push(other);
    assert!(pairing::find_overall(&tickets, 30).is_none());
    let plan = pairing::find(&tickets, 30).expect("find the complementary party");
    assert_eq!(plan.tickets, [tickets[0].id, other_id]);
    assert_eq!(plan.primary_roles, 10);
}

#[test]
fn autofill_prefers_same_role_parity_and_protects_the_primary() {
    let mut tickets = [full_party(1), full_party(6)];
    for ticket in &mut tickets {
        for (member, (primary, secondary)) in ticket.players.iter_mut().zip([
            (1, Some(2)),
            (1, Some(3)),
            (4, None),
            (4, None),
            (5, None),
        ]) {
            member.entry.primary = Some(primary);
            member.entry.secondary = secondary;
        }
    }
    tickets[0].players[1].autofill_protected = true;
    let plan = pairing::find(&tickets, 0).unwrap();
    assert_eq!(plan.autofill_by_team, [1, 1]);
    assert_eq!(plan.seats[0], tickets[0].players[1].id);
    let autofill_roles = plan.seats.map(|id| {
        tickets
            .iter()
            .flat_map(|ticket| &ticket.players)
            .find(|member| member.id == id)
            .unwrap()
    });
    let auto_at = |team: usize| {
        (0..5).find(|&seat| {
            let member = autofill_roles[team * 5 + seat];
            let role = Some((seat + 1) as u8);
            role != member.entry.primary && role != member.entry.secondary
        })
    };
    assert_eq!(auto_at(0), auto_at(1));
}

#[test]
fn split_provisional_players_evenly_when_skill_and_roles_allow() {
    let mut tickets: Vec<_> = (0..10)
        .map(|i| pairing::Ticket {
            id: Uuid::from_u128(100 + i),
            queued_at: 0,
            players: vec![player(1 + i, (i % 5 + 1) as u8, 30)],
        })
        .collect();
    let baseline = pairing::find_overall(&tickets, 0).unwrap();
    for ticket in &mut tickets {
        let member = &mut ticket.players[0];
        if !baseline.seats[..4].contains(&member.id) {
            member.role_ratings.fill(experienced(25.0));
            member.uncertainty = 2.0;
        }
    }
    let plan = pairing::find(&tickets, 0).unwrap();
    assert_eq!(plan.provisional_by_team, [2, 2]);
    assert_eq!(plan.primary_roles, 10);
}

// A deterministic generator makes each failing queue reproducible in cargo test.
struct QueueFuzzer(u64);

impl QueueFuzzer {
    fn below(&mut self, upper: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % upper
    }

    fn queue(&mut self, seed: u64) -> Vec<pairing::Ticket> {
        let mut remaining = 9 + self.below(3);
        let mut tickets = Vec::new();
        let mut id = 1;
        while remaining > 0 {
            let size = match seed % 4 {
                0 => 1,
                1 => 5.min(remaining),
                _ => (1 + self.below(5)).min(remaining),
            };
            remaining -= size;
            let mut players = Vec::new();
            for _ in 0..size {
                let primary = self.below(6) as u8;
                let mut member = player(id, primary, 0);
                member.entry.primary = (primary != 0).then_some(primary);
                if primary != 0 && self.below(2) == 0 {
                    member.entry.secondary = Some((primary + self.below(4) as u8) % 5 + 1);
                }
                // Keep all overall ratings inside the initial skill window. The
                // independent feasibility check can then ignore rating windows.
                member.rating = 22.0 + self.below(7) as f64;
                member.uncertainty = 0.5 + self.below(12) as f64;
                member.role_ratings = std::array::from_fn(|_| {
                    (self.below(4) != 0).then(|| RoleRating {
                        rating: 10.0 + self.below(31) as f64,
                        uncertainty: 0.5 + self.below(12) as f64,
                        games: 1 + self.below(200) as i64,
                    })
                });
                member.entry.max_ping_ms = 30 + self.below(65) as u16;
                member.entry.region_ping_ms.clear();
                if seed % 3 != 0 {
                    member.entry.region_ping_ms.insert("common".into(), 15);
                }
                for region in ["east", "west", "central"] {
                    if self.below(4) != 0 {
                        member
                            .entry
                            .region_ping_ms
                            .insert(region.into(), self.below(120) as u16);
                    }
                }
                players.push(member);
                id += 1;
            }
            tickets.push(pairing::Ticket {
                id: Uuid::from_u128(100 + tickets.len() as u128),
                queued_at: self.below(210) as i64 - 100,
                players,
            });
        }
        tickets
    }
}

fn feasible(tickets: &[pairing::Ticket]) -> bool {
    // Exhaustively enumerate whole-ticket five-player teams per region, then
    // look for two disjoint teams. No matcher ranking or scoring is used here.
    ["common", "east", "west", "central"]
        .into_iter()
        .any(|region| {
            let compatible: Vec<_> = tickets
                .iter()
                .filter(|ticket| {
                    ticket.players.iter().all(|player| {
                        player
                            .entry
                            .region_ping_ms
                            .get(region)
                            .is_some_and(|&ping| ping <= player.entry.max_ping_ms)
                    })
                })
                .collect();
            let team_masks: Vec<_> = (1..1 << compatible.len())
                .filter(|mask| {
                    compatible
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| mask & (1 << i) != 0)
                        .map(|(_, ticket)| ticket.players.len())
                        .sum::<usize>()
                        == 5
                })
                .collect();
            team_masks
                .iter()
                .enumerate()
                .any(|(i, a)| team_masks[i + 1..].iter().any(|b| a & b == 0))
        })
}

#[test]
fn fuzz_role_aware_pairing_against_exhaustive_feasibility() {
    let mut matches = 0;
    let mut rejections = 0;
    for seed in 1..=512 {
        let mut fuzzer = QueueFuzzer(seed * 0x9e3779b9);
        let mut tickets = fuzzer.queue(seed);
        let expected = feasible(&tickets);
        let pair = pairing::find(&tickets, 100);
        assert_eq!(pair.is_some(), expected, "seed {seed}");
        let Some(pair) = pair else {
            rejections += 1;
            continue;
        };
        matches += 1;
        let seats: BTreeSet<_> = pair.seats.into_iter().collect();
        assert_eq!(seats.len(), 10, "seed {seed}");
        let mut primary = 0;
        let mut secondary = 0;
        let mut max_ping = 0;
        let mut count = 0;
        for ticket in &tickets {
            if !pair.tickets.contains(&ticket.id) {
                assert!(
                    ticket
                        .players
                        .iter()
                        .all(|member| !seats.contains(&member.id)),
                    "seed {seed}"
                );
                continue;
            }
            let mut team = None;
            for member in &ticket.players {
                let seat = pair
                    .seats
                    .iter()
                    .position(|id| *id == member.id)
                    .expect("whole ticket");
                assert_eq!(*team.get_or_insert(seat / 5), seat / 5, "seed {seed}");
                let role = (seat % 5 + 1) as u8;
                primary += usize::from(member.entry.primary == Some(role));
                secondary += usize::from(member.entry.secondary == Some(role));
                let ping = member.entry.region_ping_ms[&pair.region];
                assert!(ping <= member.entry.max_ping_ms, "seed {seed}");
                max_ping = max_ping.max(ping);
                assert_eq!(
                    pair.waits_secs[seat],
                    (100 - ticket.queued_at).max(0),
                    "seed {seed}"
                );
                count += 1;
            }
        }
        assert_eq!(count, 10, "seed {seed}");
        assert_eq!(
            (pair.primary_roles, pair.secondary_roles, pair.max_ping_ms),
            (primary, secondary, max_ping),
            "seed {seed}"
        );
        assert!((0.0..=1.0).contains(&pair.tide_win_odds), "seed {seed}");

        let inputs = pair.seats.map(|id| {
            tickets
                .iter()
                .flat_map(|t| &t.players)
                .find(|p| p.id == id)
                .unwrap()
        });
        let inputs: [_; 10] = std::array::from_fn(|i| {
            ratings::effective(inputs[i].rating(), inputs[i].role_ratings[i % 5])
        });
        let (odds, _) = skillratings::weng_lin::expected_score_two_teams(
            &inputs[..5],
            &inputs[5..],
            &Default::default(),
        );
        assert!((pair.tide_win_odds - odds).abs() < 1e-12, "seed {seed}");

        tickets.reverse();
        for ticket in &mut tickets {
            ticket.players.reverse();
        }
        let reversed = pairing::find(&tickets, 100).unwrap();
        assert_eq!(pair.seats, reversed.seats, "seed {seed}");
        assert_eq!(pair.region, reversed.region, "seed {seed}");
    }
    assert!(
        matches > 100 && rejections > 100,
        "coverage: {matches} matches, {rejections} rejections"
    );
}

#[tokio::test]
async fn postgres_quality_limits_activate_only_after_diverse_established_matches() {
    test_database::run(|pool| async move {
        let mut players = Vec::new();
        for _ in 0..40 {
            players.push(storage::identify(&pool, Uuid::new_v4()).await?);
        }
        for i in 0..100 {
            let room = Uuid::new_v4();
            let seats: Vec<_> = (0..10).map(|j| players[(i * 10 + j) % 40]).collect();
            let client = db_exec::get_client(&pool).await?;
            client
                .execute(
                    "INSERT INTO reservations (id,region,deadline,state) VALUES ($1,'near',0,'finished')",
                    &[&room],
                )
                .await?;
            client
                .execute(
                    "INSERT INTO match_results (match_id,winning_team,seats) VALUES ($1,0,$2)",
                    &[&room, &seats],
                )
                .await?;
            client
                .execute(
                    "INSERT INTO matchmaking_quality_samples (match_id,win_odds_gap,role_gap,players) VALUES ($1,$2,$3,$4)",
                    &[&room, &0.16_f64, &9.0_f64, &seats],
                )
                .await?;
            drop(client);
            if i == 98 {
                let limits = storage::automatic_quality_limits(&pool).await?;
                assert!(limits.win_odds_gap.is_none());
                assert!(limits.role_rating_gap.is_none());
            }
        }
        let limits = storage::automatic_quality_limits(&pool).await?;
        assert_eq!(limits.win_odds_gap, Some(0.16));
        assert_eq!(limits.role_rating_gap, Some(9.0));
        let sample_players = &players[..10];
        db_exec::get_client(&pool)
            .await?
            .execute(
                "UPDATE matchmaking_quality_samples SET players=$1",
                &[&sample_players],
            )
            .await?;
        assert!(storage::automatic_quality_limits(&pool).await?.win_odds_gap.is_none());
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn postgres_autofill_protection_follows_completed_games() {
    test_database::run(|pool| async move {
        let mut players = Vec::new();
        for _ in 0..10 {
            players.push(storage::identify(&pool, Uuid::new_v4()).await?);
        }
        let mut previous = None;
        for round in 0..2 {
            for &id in &players {
                let role = previous
                    .as_ref()
                    .and_then(|(seats, flex): &([Uuid; 10], Uuid)| {
                        (id != *flex).then(|| {
                            (seats.iter().position(|&seat| seat == id).unwrap() % 5 + 1) as u8
                        })
                    });
                let primary = if round == 0 { Some(1) } else { role };
                assert!(storage::join(&pool, id, entry(primary, None)).await?);
            }
            let waiting = storage::waiting(&pool).await?;
            let pair = pairing::find(&waiting, storage::now()).unwrap();
            let room = storage::reserve(&pool, &pair).await?.unwrap();
            for &id in &players {
                assert!(storage::answer(&pool, id, room, true).await?);
            }
            storage::publish(&pool, room, &vec![vec![42]; 10]).await?;
            assert!(storage::result(&pool, room, 0).await?);
            let protected: Vec<Uuid> = db_exec::get_client(&pool)
                .await?
                .query("SELECT id FROM players WHERE autofill_protected", &[])
                .await?
                .into_iter()
                .map(|row| row.get(0))
                .collect();
            if let Some((_, flex)) = previous {
                assert_eq!(pair.primary_roles, 9);
                assert_eq!(protected, [flex]);
            } else {
                assert_eq!(protected.len(), 8);
                assert!(!protected.contains(&pair.seats[0]));
                assert!(!protected.contains(&pair.seats[5]));
                previous = Some((pair.seats, pair.seats[1]));
            }
        }
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_historical_role_backfill_replays_and_resumes_without_double_counting() {
    test_database::run(|pool| async move {
        let mut seats = Vec::new();
        for _ in 0..10 {
            seats.push(storage::identify(&pool, Uuid::new_v4()).await?);
        }
        let client = db_exec::get_client(&pool).await?;
        for time in [3, 1, 2] {
            let room = Uuid::new_v4();
            client
                .execute(
                    "INSERT INTO reservations (id,region,deadline,state) VALUES ($1,'near',0,'finished')",
                    &[&room],
                )
                .await?;
            let mut match_seats = seats.clone();
            if time == 3 {
                match_seats.swap(0, 9);
            }
            let timestamp = f64::from(time);
            client
                .execute(
                    "INSERT INTO match_results (match_id,winning_team,recorded_at,seats)
                     VALUES ($1,0,to_timestamp($2),$3)",
                    &[&room, &timestamp, &match_seats],
                )
                .await?;
            if time == 1 {
                // Markers left behind by a previous deployment must not prevent
                // a chronological rebuild when an older service writes results.
                client
                    .execute(
                        "UPDATE match_results SET role_ratings_recorded=true WHERE match_id=$1",
                        &[&room],
                    )
                    .await?;
            }
        }
        drop(client);
        let (one, two) = tokio::join!(storage::backfill_role_ratings(&pool), storage::backfill_role_ratings(&pool));
        let (one, two) = (one?, two?);
        let report = if one.matches > 0 {
            assert_eq!(two.matches, 0);
            one
        } else {
            two
        };
        assert_eq!(report.matches, 3);
        assert!(report.role_squared_error.is_finite());
        assert!(report.overall_squared_error.is_finite());

        let client = db_exec::get_client(&pool).await?;
        let history: Vec<(i16, f64, i64)> = client
            .query(
                "SELECT role,rating,games FROM player_role_ratings WHERE player_id=$1 ORDER BY role",
                &[&seats[0]],
            )
            .await?
            .into_iter()
            .map(|row| (row.get(0), row.get(1), row.get(2)))
            .collect();
        assert_eq!(history.len(), 2);
        assert_eq!((history[0].0, history[0].2), (1, 2));
        assert_eq!((history[1].0, history[1].2), (5, 1));
        assert!(history[0].1 > 25.0);
        let mut same_team = vec![seats[1], seats[2]];
        same_team.sort();
        let count: i64 = client
            .query_one(
                "SELECT games FROM teammate_ratings WHERE members=$1",
                &[&same_team],
            )
            .await?
            .get(0);
        assert_eq!(count, 3);
        let mut opposite = vec![seats[1], seats[6]];
        opposite.sort();
        let count: i64 = client
            .query_one(
                "SELECT count(*) FROM teammate_ratings WHERE members=$1",
                &[&opposite],
            )
            .await?
            .get(0);
        assert_eq!(count, 0);
        assert!(report.teammate_groups > 22);
        drop(client);
        assert_eq!(storage::backfill_role_ratings(&pool).await?.matches, 0);
        let overall: f64 = db_exec::get_client(&pool)
            .await?
            .query_one("SELECT rating FROM players WHERE id=$1", &[&seats[0]])
            .await?
            .get(0);
        assert_eq!(overall, 25.0);
        Ok(())
    }).await.unwrap();
}

#[tokio::test]
async fn postgres_leaving_queue_preserves_party_invite_and_wait() {
    test_database::run(|pool| async move {
        let party = format!("2-{}", Uuid::new_v4());
        let first = storage::identify(&pool, Uuid::new_v4()).await?;
        let second = storage::identify(&pool, Uuid::new_v4()).await?;
        assert!(storage::join(&pool, first, entry(None, Some(party.clone()))).await?);
        assert!(storage::join(&pool, second, entry(None, Some(party.clone()))).await?);
        let original = storage::waiting(&pool).await?.pop().unwrap();

        assert_eq!(
            storage::cancel_with_wait(&pool, first).await?,
            (true, Some(original.queued_at))
        );
        assert_eq!(storage::cancel_with_wait(&pool, first).await?, (true, None));
        assert!(matches!(
            storage::status(&pool, first).await?,
            QueueStatus::Idle
        ));
        assert!(matches!(
            storage::status(&pool, second).await?,
            QueueStatus::Party { joined: 1, .. }
        ));
        assert!(storage::waiting(&pool).await?.is_empty());

        assert!(storage::join(&pool, first, entry(None, Some(party))).await?);
        let rejoined = storage::waiting(&pool).await?.pop().unwrap();
        assert_eq!(rejoined.id, original.id);
        assert_eq!(rejoined.queued_at, original.queued_at);

        assert!(storage::cancel(&pool, first).await?);
        assert!(storage::cancel(&pool, second).await?);
        let exists: bool = db_exec::get_client(&pool)
            .await?
            .query_one(
                "SELECT EXISTS(SELECT 1 FROM tickets WHERE id=$1)",
                &[&original.id],
            )
            .await?
            .get(0);
        assert!(!exists);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_departing_party_member_keeps_teammates_in_queue() {
    test_database::run(|pool| async move {
        let party = format!("2-{}", Uuid::new_v4());
        let mut players = Vec::new();
        for i in 0..10 {
            let player = storage::identify(&pool, Uuid::new_v4()).await?;
            let code = (i < 2).then(|| party.clone());
            assert!(storage::join(&pool, player, entry(None, code)).await?);
            players.push(player);
        }
        let waiting = storage::waiting(&pool).await?;
        let original = waiting
            .iter()
            .find(|ticket| ticket.players.len() == 2)
            .unwrap();
        let ready = storage::reserve(&pool, &pairing::find(&waiting, storage::now()).unwrap())
            .await?
            .unwrap();
        assert!(storage::answer(&pool, players[0], ready, false).await?);
        let waiting = storage::waiting(&pool).await?;
        let survivor = waiting
            .iter()
            .find(|ticket| ticket.id == original.id)
            .unwrap();
        assert_eq!(survivor.queued_at, original.queued_at);
        assert_eq!(survivor.players.len(), 1);
        assert_eq!(survivor.players[0].id, players[1]);
        assert!(matches!(
            storage::status(&pool, players[0]).await?,
            QueueStatus::Idle
        ));

        assert!(storage::join(&pool, players[0], entry(None, None)).await?);
        let waiting = storage::waiting(&pool).await?;
        let plan = pairing::find(&waiting, storage::now()).unwrap();
        let room = storage::reserve(&pool, &plan).await?.unwrap();
        for &player in &players {
            assert!(storage::answer(&pool, player, room, true).await?);
        }
        storage::publish(&pool, room, &vec![vec![42]; 10]).await?;
        let seat = storage::assigned_seat(&pool, room, players[1])
            .await?
            .unwrap();
        storage::abandon_room(&pool, room, &[seat]).await?;
        assert!(matches!(
            storage::status(&pool, players[1]).await?,
            QueueStatus::Idle
        ));
        assert_eq!(storage::waiting(&pool).await?.len(), 9);
        assert!(!storage::result(&pool, room, 0).await?);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_waiting_includes_tickets_past_the_first_96() {
    test_database::run(|pool| async move {
        for i in 0..106 {
            let player = storage::identify(&pool, Uuid::new_v4()).await?;
            let mut preferences = entry(None, None);
            if i < 96 {
                preferences.region_ping_ms = BTreeMap::from([("other".into(), 100)]);
            }
            assert!(storage::join(&pool, player, preferences).await?);
        }
        db_exec::get_client(&pool)
            .await?
            .execute(
                "UPDATE tickets SET queued_at=queued_at-60 WHERE id IN (
                    SELECT ticket_id FROM queue_players WHERE preferences->'region_ping_ms' ? 'other'
                )",
                &[],
            )
            .await?;
        let waiting = storage::waiting(&pool).await?;
        assert_eq!(waiting.len(), 106);
        assert_eq!(pairing::find(&waiting, storage::now()).unwrap().region, "near");
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_campaign_reservations_survive_retry_decline_and_expiration() {
    test_database::run(exercise_reservations).await.unwrap();
}

async fn exercise_reservations(pool: DbPool) -> DbResult<()> {
    let mut players = Vec::new();
    for index in 0..10 {
        let player = storage::identify(&pool, Uuid::new_v4()).await?;
        players.push(player);
        let input = entry(Some(index % 5 + 1), None);
        let (a, b) = tokio::join!(
            storage::join(&pool, player, input.clone()),
            storage::join(&pool, player, input),
        );
        assert!(a? && b?);
    }
    let initial = storage::waiting(&pool).await?;
    assert_eq!(initial.len(), 10);
    let match_plan = pairing::find(&initial, storage::now()).unwrap();
    let (a, b) = tokio::join!(
        storage::reserve(&pool, &match_plan),
        storage::reserve(&pool, &match_plan)
    );
    let (a, b) = (a?, b?);
    assert_ne!(a.is_some(), b.is_some());
    let ready = a.or(b).unwrap();
    assert!(storage::answer(&pool, players[9], ready, false).await?);
    let retained = storage::waiting(&pool).await?;
    assert_eq!(retained.len(), 9);
    for ticket in &retained {
        assert!(
            initial
                .iter()
                .any(|old| old.id == ticket.id && old.queued_at == ticket.queued_at)
        );
    }
    assert!(storage::join(&pool, players[9], entry(Some(5), None)).await?);
    let waiting = storage::waiting(&pool).await?;
    let plan = pairing::find(&waiting, storage::now()).unwrap();
    let ready = storage::reserve(&pool, &plan).await?.unwrap();
    for &player in &players[..9] {
        assert!(storage::answer(&pool, player, ready, true).await?);
    }
    db_exec::get_client(&pool)
        .await?
        .execute("UPDATE reservations SET deadline=0 WHERE id=$1", &[&ready])
        .await?;
    storage::expire(&pool).await?;
    for ticket in storage::waiting(&pool).await? {
        assert!(
            retained
                .iter()
                .any(|old| old.id == ticket.id && old.queued_at == ticket.queued_at)
        );
    }
    assert!(matches!(
        storage::status(&pool, players[9]).await?,
        QueueStatus::Idle
    ));
    assert!(storage::join(&pool, players[9], entry(Some(5), None)).await?);
    let ready = storage::reserve(
        &pool,
        &pairing::find(&storage::waiting(&pool).await?, storage::now()).unwrap(),
    )
    .await?
    .unwrap();
    for &player in &players {
        assert!(storage::answer(&pool, player, ready, true).await?);
    }
    storage::publish(&pool, ready, &vec![vec![42]; 10]).await?;
    assert!(matches!(
        storage::status(&pool, players[0]).await?,
        QueueStatus::Assigned { .. }
    ));

    // The active room keeps its assigned season after the season ends.
    let client = db_exec::get_client(&pool).await?;
    let season: i32 = client
        .query_one("SELECT season_id FROM reservations WHERE id=$1", &[&ready])
        .await?
        .get(0);
    client
        .execute(
            "UPDATE campaign_seasons SET starts_at=now()-interval '4 months',
                ends_at=now()-interval '1 month' WHERE id=$1",
            &[&season],
        )
        .await?;
    drop(client);
    storage::expire(&pool).await?;
    let finalized: bool = db_exec::get_client(&pool)
        .await?
        .query_one(
            "SELECT finalized_at IS NOT NULL FROM campaign_seasons WHERE id=$1",
            &[&season],
        )
        .await?
        .get(0);
    assert!(
        !finalized,
        "the assigned room still has a result to publish"
    );

    // Force a write failure after the result INSERT to verify complete rollback.
    db_exec::get_client(&pool)
        .await?
        .batch_execute(
            "CREATE FUNCTION reject_rating() RETURNS trigger LANGUAGE plpgsql AS
             'BEGIN RAISE EXCEPTION ''test write failure''; END';
             CREATE TRIGGER reject_rating BEFORE UPDATE OF rating ON players
             FOR EACH ROW EXECUTE FUNCTION reject_rating();",
        )
        .await?;
    assert!(storage::result(&pool, ready, 0).await.is_err());
    let client = db_exec::get_client(&pool).await?;
    let count: i64 = client
        .query_one("SELECT count(*) FROM match_results", &[])
        .await?
        .get(0);
    assert_eq!(count, 0);
    for table in ["campaign_standings", "campaign_score_changes"] {
        let query = format!("SELECT count(*) FROM {table}");
        let count: i64 = client.query_one(&query, &[]).await?.get(0);
        assert_eq!(count, 0);
    }
    let unchanged: i64 = client
        .query_one("SELECT count(*) FROM players WHERE rating=25", &[])
        .await?
        .get(0);
    assert_eq!(unchanged, 10);
    let role_rows: i64 = client
        .query_one("SELECT count(*) FROM player_role_ratings", &[])
        .await?
        .get(0);
    assert_eq!(role_rows, 0);
    let group_rows: i64 = client
        .query_one("SELECT count(*) FROM teammate_ratings", &[])
        .await?
        .get(0);
    assert_eq!(group_rows, 0);
    client
        .execute("DROP TRIGGER reject_rating ON players", &[])
        .await?;
    drop(client);
    let (a, b) = tokio::join!(
        storage::result(&pool, ready, 0),
        storage::result(&pool, ready, 0)
    );
    assert_ne!(a?, b?);
    let client = db_exec::get_client(&pool).await?;
    let changed: i64 = client
        .query_one("SELECT count(*) FROM players WHERE rating<>25", &[])
        .await?
        .get(0);
    assert_eq!(changed, 10);
    let row = client
        .query_one(
            "SELECT count(*), sum(wins), sum(losses) FROM campaign_standings WHERE season_id=$1",
            &[&season],
        )
        .await?;
    let matches: (i64, i64, i64) = (row.get(0), row.get(1), row.get(2));
    assert_eq!(matches, (10, 5, 5));
    let history: i64 = client
        .query_one(
            "SELECT count(*) FROM campaign_score_changes WHERE match_id=$1 AND score_before=0",
            &[&ready],
        )
        .await?
        .get(0);
    assert_eq!(history, 10);
    drop(client);
    storage::expire(&pool).await?;
    let finalized: bool = db_exec::get_client(&pool)
        .await?
        .query_one(
            "SELECT finalized_at IS NOT NULL FROM campaign_seasons WHERE id=$1",
            &[&season],
        )
        .await?
        .get(0);
    assert!(finalized);
    for player in players {
        assert!(matches!(
            storage::status(&pool, player).await?,
            QueueStatus::Idle
        ));
        assert!(storage::join(&pool, player, entry(None, None)).await?);
    }
    let client = db_exec::get_client(&pool).await?;
    let completed_seats: Vec<Uuid> = client
        .query_one(
            "SELECT seats FROM match_results WHERE match_id=$1",
            &[&ready],
        )
        .await?
        .get(0);
    // All ten players queued solo. Only the ten pairs and one full lineup
    // per team count, and both result submissions together must count once.
    let groups: Vec<(Vec<Uuid>, i64)> = client
        .query("SELECT members,games FROM teammate_ratings", &[])
        .await?
        .into_iter()
        .map(|row| (row.get(0), row.get(1)))
        .collect();
    drop(client);
    assert_eq!(groups.len(), 22);
    for (ids, games) in groups {
        assert_eq!(games, 1);
        let first_side = completed_seats[..5].contains(&ids[0]);
        assert!(
            ids.iter()
                .all(|id| completed_seats[..5].contains(id) == first_side)
        );
    }
    let waiting = storage::waiting(&pool).await?;
    assert_eq!(waiting.len(), 10);
    let history = storage::teammate_history(&pool, &waiting).await?;
    let pair = pairing::find_with_history(&waiting, storage::now(), &history).unwrap();
    let (odds, _) = pairing::quality_with_history(&pair, &waiting, &history);
    assert!((odds - pair.tide_win_odds).abs() < 1e-12);
    for member in waiting.iter().flat_map(|ticket| &ticket.players) {
        let seat = completed_seats
            .iter()
            .position(|&id| id == member.id)
            .unwrap();
        let role = seat % 5;
        assert_eq!(member.role_ratings.iter().flatten().count(), 1);
        let history = member.role_ratings[role].unwrap();
        assert_eq!(history.games, 1);
        assert_eq!(history.rating > 25.0, seat < 5);
    }
    assert_eq!(storage::backfill_role_ratings(&pool).await?.matches, 0);
    Ok(())
}
