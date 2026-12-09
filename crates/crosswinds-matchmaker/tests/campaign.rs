use std::collections::BTreeMap;

use crosswinds_matchmaker::{pairing, storage};
use crosswinds_protocol::matchmaking::{QueueEntry, QueueStatus};
use sqlx::PgPool;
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
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM tickets WHERE id=$1)")
            .bind(original.id)
            .fetch_one(&pool)
            .await?;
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
        sqlx::query("UPDATE tickets SET queued_at=queued_at-60 WHERE id IN (
                        SELECT ticket_id FROM queue_players WHERE preferences->'region_ping_ms' ? 'other'
                    )")
            .execute(&pool)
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

async fn exercise_reservations(pool: PgPool) -> sqlx::Result<()> {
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
    sqlx::query("UPDATE reservations SET deadline=0 WHERE id=$1")
        .bind(ready)
        .execute(&pool)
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
    let season: i32 = sqlx::query_scalar("SELECT season_id FROM reservations WHERE id=$1")
        .bind(ready)
        .fetch_one(&pool)
        .await?;
    sqlx::query(
        "UPDATE campaign_seasons SET starts_at=now()-interval '4 months',
            ends_at=now()-interval '1 month' WHERE id=$1",
    )
    .bind(season)
    .execute(&pool)
    .await?;
    storage::expire(&pool).await?;
    let finalized: bool =
        sqlx::query_scalar("SELECT finalized_at IS NOT NULL FROM campaign_seasons WHERE id=$1")
            .bind(season)
            .fetch_one(&pool)
            .await?;
    assert!(
        !finalized,
        "the assigned room still has a result to publish"
    );

    // Force a write failure after the result INSERT to verify complete rollback.
    sqlx::raw_sql(
        "CREATE FUNCTION reject_rating() RETURNS trigger LANGUAGE plpgsql AS
         'BEGIN RAISE EXCEPTION ''test write failure''; END';
         CREATE TRIGGER reject_rating BEFORE UPDATE OF rating ON players
         FOR EACH ROW EXECUTE FUNCTION reject_rating();",
    )
    .execute(&pool)
    .await?;
    assert!(storage::result(&pool, ready, 0).await.is_err());
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM match_results")
        .fetch_one(&pool)
        .await?;
    assert_eq!(count, 0);
    for table in ["campaign_standings", "campaign_score_changes"] {
        let count: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
                .fetch_one(&pool)
                .await?;
        assert_eq!(count, 0);
    }
    let unchanged: i64 = sqlx::query_scalar("SELECT count(*) FROM players WHERE rating=25")
        .fetch_one(&pool)
        .await?;
    assert_eq!(unchanged, 10);
    sqlx::query("DROP TRIGGER reject_rating ON players")
        .execute(&pool)
        .await?;
    let (a, b) = tokio::join!(
        storage::result(&pool, ready, 0),
        storage::result(&pool, ready, 0)
    );
    assert_ne!(a?, b?);
    let changed: i64 = sqlx::query_scalar("SELECT count(*) FROM players WHERE rating<>25")
        .fetch_one(&pool)
        .await?;
    assert_eq!(changed, 10);
    let matches: (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*), sum(wins), sum(losses) FROM campaign_standings WHERE season_id=$1",
    )
    .bind(season)
    .fetch_one(&pool)
    .await?;
    assert_eq!(matches, (10, 5, 5));
    let history: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM campaign_score_changes WHERE match_id=$1 AND score_before=0",
    )
    .bind(ready)
    .fetch_one(&pool)
    .await?;
    assert_eq!(history, 10);
    storage::expire(&pool).await?;
    let finalized: bool =
        sqlx::query_scalar("SELECT finalized_at IS NOT NULL FROM campaign_seasons WHERE id=$1")
            .bind(season)
            .fetch_one(&pool)
            .await?;
    assert!(finalized);
    for player in players {
        assert!(matches!(
            storage::status(&pool, player).await?,
            QueueStatus::Idle
        ));
        assert!(storage::join(&pool, player, entry(None, None)).await?);
    }
    assert_eq!(storage::waiting(&pool).await?.len(), 10);
    Ok(())
}
