use std::collections::BTreeMap;

use axum::http::StatusCode;
use crosswinds_db_test::queries::ladder as test_queries;
use crosswinds_matchmaker::{accounts, db_exec, ladder_api, pairing, storage};
use crosswinds_protocol::{
    RoomMode, Team,
    campaign_result::{
        BridgeOpening, CampaignCombat, CombatLink, CombatRecord, PublicMatch, PublicPlayer,
        StandingsPage,
    },
    matchmaking::{QueueEntry, QueueStatus},
};
use serde::de::DeserializeOwned;
use tokio::net::TcpListener;

#[path = "support/postgres.rs"]
mod test_database;

async fn get(endpoint: &str, path: &str, token: Option<&str>) -> (StatusCode, Vec<u8>) {
    let url = format!("{endpoint}{path}");
    let token = token.map(str::to_owned);
    tokio::task::spawn_blocking(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(5)))
            .http_status_as_error(false)
            .build()
            .into();
        let mut request = agent.get(&url);
        if let Some(token) = token {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
        let mut response = request.call().unwrap();
        let status = response.status().as_u16();
        let bytes = response.body_mut().read_to_vec().unwrap();
        (StatusCode::from_u16(status).unwrap(), bytes)
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn postgres_arena_results_rank_connections_without_changing_campaign() {
    test_database::run(|pool| async move {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let endpoint = format!("http://{}", listener.local_addr()?);
        let app = ladder_api::router(pool.clone());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut players = Vec::new();
        for i in 0..10 {
            let account =
                accounts::issue_session(&pool, &format!("arena-{i}"), None, storage::now())
                    .await?
                    .unwrap()
                    .account;
            players.push((account.id, account.profile().public_tag));
        }
        let profile_path = format!("/v1/players/{}", players[0].1);
        let parties = [
            format!("5-{}", uuid::Uuid::new_v4()),
            format!("5-{}", uuid::Uuid::new_v4()),
        ];
        for round in 1..=5 {
            for (i, (id, _)) in players.iter().enumerate() {
                assert!(
                    storage::join(
                        &pool,
                        *id,
                        QueueEntry {
                            mode: RoomMode::Arena,
                            primary: Some((i % 5 + 1) as u8),
                            party: Some(parties[i / 5].clone()),
                            max_ping_ms: 100,
                            region_ping_ms: BTreeMap::from([("local".into(), 25)]),
                            ..Default::default()
                        }
                    )
                    .await?
                );
                if i == 0 {
                    assert!(matches!(
                        storage::status(&pool, *id).await?,
                        QueueStatus::Party {
                            mode: RoomMode::Arena,
                            joined: 1
                        }
                    ));
                }
            }
            assert!(matches!(
                storage::status(&pool, players[0].0).await?,
                QueueStatus::Searching {
                    mode: RoomMode::Arena,
                    ..
                }
            ));
            let pairing = pairing::find(&storage::waiting(&pool).await?, storage::now()).unwrap();
            assert_eq!(pairing.mode, RoomMode::Arena);
            let room = storage::reserve(&pool, &pairing).await?.unwrap();
            assert!(matches!(
                storage::status(&pool, players[0].0).await?,
                QueueStatus::Ready {
                    mode: RoomMode::Arena,
                    ..
                }
            ));
            for (id, _) in &players {
                assert!(storage::answer(&pool, *id, room, true).await?);
            }
            assert!(matches!(
                storage::status(&pool, players[0].0).await?,
                QueueStatus::Starting {
                    mode: RoomMode::Arena
                }
            ));
            storage::publish(&pool, room, &vec![vec![42]; 10]).await?;
            assert!(matches!(
                storage::status(&pool, players[0].0).await?,
                crosswinds_protocol::matchmaking::QueueStatus::Assigned {
                    mode: RoomMode::Arena,
                    ..
                }
            ));
            let index = |player: usize| {
                pairing
                    .seats
                    .iter()
                    .position(|id| *id == players[player].0)
                    .unwrap() as u8
            };
            let (viewer, ally, rival) = (index(0), index(1), index(5));
            let combat = CampaignCombat {
                duration_seconds: 120,
                map_name: Some("The Bellring".into()),
                seats: std::array::from_fn(|seat| CombatRecord {
                    hero_name: (seat == usize::from(viewer)).then(|| "Sable".into()),
                    ..Default::default()
                }),
                pairs: vec![
                    CombatLink {
                        first: viewer.min(ally),
                        second: viewer.max(ally),
                        shared_assists: 1,
                        first_kills: 0,
                        second_kills: 0,
                    },
                    CombatLink {
                        first: viewer.min(rival),
                        second: viewer.max(rival),
                        shared_assists: 0,
                        first_kills: 1,
                        second_kills: 1,
                    },
                ],
            };
            assert!(storage::result_with_details(&pool, room, 0, None, Some(&combat)).await?);
            let profile: PublicPlayer = json(&endpoint, &profile_path, None).await;
            assert_eq!(profile.wins + profile.losses, 0);
            assert_eq!(profile.recent.tracked_matches, 0);
            assert_eq!(profile.matches.len(), round);
            let entry = profile
                .matches
                .iter()
                .find(|entry| entry.match_id == room.to_string())
                .unwrap();
            assert_eq!(entry.mode, RoomMode::Arena);
            assert_eq!(entry.season, None);
            assert_eq!(entry.player_won, Some(viewer < 5));
            assert_eq!(entry.map_name.as_deref(), Some("The Bellring"));
            assert_eq!(entry.hero_name.as_deref(), Some("Sable"));
            assert!(
                profile.relationships.besties.is_empty() && profile.relationships.haters.is_empty()
            );
            let arena = profile.arena_relationships.unwrap();
            if round < 5 {
                assert!(arena.besties.is_empty() && arena.haters.is_empty());
            } else {
                assert_eq!(arena.besties[0].public_tag, players[1].1);
                assert_eq!(
                    (
                        arena.besties[0].shared_assists,
                        arena.besties[0].party_occasions
                    ),
                    (5, 1)
                );
                assert_eq!(arena.haters[0].public_tag, players[5].1);
                assert_eq!(
                    (
                        arena.haters[0].opposing_matches,
                        arena.haters[0].kills,
                        arena.haters[0].deaths
                    ),
                    (5, 5, 5)
                );
                let result: PublicMatch =
                    json(&endpoint, &format!("/v1/matches/{room}"), None).await;
                assert_eq!(result.summary.mode, RoomMode::Arena);
                assert_eq!(result.summary.season, None);
                assert!(result.seats.iter().all(|seat| seat.score_after.is_none()));
            }
        }
        let client = db_exec::get_client(&pool).await?;
        let changed: i64 = test_queries::count_players_with_changed_rating()
            .bind(&client)
            .one()
            .await?;
        assert_eq!(changed, 0);
        server.abort();
        Ok(())
    })
    .await
    .unwrap();
}

async fn json<T: DeserializeOwned>(endpoint: &str, path: &str, token: Option<&str>) -> T {
    let (status, bytes) = get(endpoint, path, token).await;
    assert_eq!(status, StatusCode::OK, "{path}");
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn postgres_public_ladder_keeps_rank_handles_and_pending_results_consistent() {
    test_database::run(|pool| async move {
        let app = ladder_api::router(pool.clone());
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let endpoint = format!("http://{}", listener.local_addr()?);
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut players = Vec::new();
        for index in 0..10 {
            let session =
                accounts::issue_session(&pool, &format!("test-{index}"), None, storage::now())
                    .await?
                    .unwrap();
            let id = session.account.id;
            let profile = if index < 2 {
                accounts::rename(&pool, id, "Stormcrow")
                    .await?
                    .unwrap()
                    .profile()
            } else {
                session.account.profile()
            };
            assert!(
                storage::join(
                    &pool,
                    id,
                    QueueEntry {
                        mode: crosswinds_protocol::RoomMode::Campaign,
                        primary: Some(index % 5 + 1),
                        secondary: None,
                        max_ping_ms: 100,
                        region_ping_ms: BTreeMap::from([("local".into(), 25)]),
                        party: None,
                    }
                )
                .await?
            );
            players.push((id, profile, session.token));
        }
        let plan = pairing::find(&storage::waiting(&pool).await?, storage::now()).unwrap();
        let match_id = storage::reserve(&pool, &plan).await?.unwrap();
        for (id, _, _) in &players {
            assert!(storage::answer(&pool, *id, match_id, true).await?);
        }
        storage::publish(&pool, match_id, &vec![vec![42]; 10]).await?;
        let client = db_exec::get_client(&pool).await?;
        let season: i32 = test_queries::get_reservation_season()
            .bind(&client, &match_id)
            .one()
            .await?
            .unwrap();
        for (id, _, _) in &players {
            test_queries::insert_campaign_standing_seed()
                .bind(&client, &season, id)
                .await?;
        }
        drop(client);

        let path = format!("/v1/matches/{match_id}");
        assert_eq!(get(&endpoint, &path, None).await.0, StatusCode::NOT_FOUND);
        let outsider = accounts::issue_session(&pool, "test-outsider", None, storage::now())
            .await?
            .unwrap();
        assert_eq!(
            get(&endpoint, &path, Some(&outsider.token)).await.0,
            StatusCode::NOT_FOUND
        );
        let website_match = format!("/matches/{match_id}");
        assert_eq!(
            get(&endpoint, &website_match, None).await.0,
            StatusCode::NOT_FOUND
        );

        assert_eq!(
            get(&endpoint, &path, Some(&players[0].2)).await.0,
            StatusCode::ACCEPTED
        );
        let placing: StandingsPage = json(
            &endpoint,
            "/v1/standings?around_me=true",
            Some(&players[0].2),
        )
        .await;
        assert_eq!(placing.rows[0].rank, None);
        assert_eq!(placing.rows[0].wins + placing.rows[0].losses, 9);

        let story = [BridgeOpening {
            team: Team::Gale,
            opened: 300,
            closed: Some(800),
            closed_ordinal: Some(0),
            crossings: Vec::new(),
            towers: Vec::new(),
        }];
        let mut combat = CampaignCombat {
            duration_seconds: 925,
            map_name: Some("Gale Reach".into()),
            seats: std::array::from_fn(|_| CombatRecord::default()),
            pairs: Vec::new(),
        };
        let client = db_exec::get_client(&pool).await?;
        let ordered: Vec<uuid::Uuid> = test_queries::list_reservation_players_by_seat()
            .bind(&client, &match_id)
            .all()
            .await?;
        let seat = ordered.iter().position(|id| *id == players[0].0).unwrap();
        let ally = seat / 5 * 5 + (seat + 1) % 5;
        let rival = (1 - seat / 5) * 5;
        combat.pairs = vec![
            CombatLink {
                first: seat.min(ally) as u8,
                second: seat.max(ally) as u8,
                shared_assists: 3,
                first_kills: 0,
                second_kills: 0,
            },
            CombatLink {
                first: seat.min(rival) as u8,
                second: seat.max(rival) as u8,
                shared_assists: 0,
                first_kills: if seat < rival { 2 } else { 1 },
                second_kills: if seat < rival { 1 } else { 2 },
            },
        ];
        for _ in 0..3 {
            let occasion = uuid::Uuid::new_v4();
            let now = storage::now();
            test_queries::insert_party_occasion()
                .bind(&client, &occasion, &ordered[seat], &ordered[ally], &now)
                .await?;
        }
        drop(client);
        combat.seats[seat] = CombatRecord {
            kills: 5,
            deaths: 2,
            assists: 12,
            hero_name: Some("Sable".into()),
        };
        assert!(
            storage::result_with_details(&pool, match_id, 0, Some(&story), Some(&combat)).await?
        );
        assert!(!storage::result(&pool, match_id, 1).await?);
        assert_eq!(get(&endpoint, &website_match, None).await.0, StatusCode::OK);
        let published: PublicMatch = json(&endpoint, &path, None).await;
        assert_eq!(published.summary.winner, Team::Tide);
        assert_eq!(published.summary.season, Some(season));
        assert_eq!(published.bridge_story.unwrap(), story);
        assert_eq!(published.seats.len(), 10);
        assert_eq!(published.seats[0].role.as_deref(), Some("Top"));
        assert_eq!(published.seats[9].role.as_deref(), Some("ADC"));
        assert_eq!(published.seats[seat].kda.as_ref().unwrap().assists, 12);
        assert!(
            published
                .seats
                .iter()
                .all(|seat| seat.score_before == Some(1000) && seat.score_after.is_some())
        );

        let ranked: StandingsPage = json(&endpoint, "/v1/standings", None).await;
        let found: StandingsPage = json(&endpoint, "/v1/standings?search=sToRm", None).await;
        assert_eq!(found.rows.len(), 2);
        for row in &found.rows {
            assert_eq!(
                row.rank,
                ranked
                    .rows
                    .iter()
                    .find(|ranked| ranked.public_tag == row.public_tag)
                    .unwrap()
                    .rank
            );
        }
        let exact: StandingsPage = json(
            &endpoint,
            &format!(
                "/v1/standings?search={}",
                players[0].1.handle.replace('#', "%23")
            ),
            None,
        )
        .await;
        assert_eq!(exact.rows.len(), 1);
        assert_eq!(exact.rows[0].public_tag, players[0].1.public_tag);
        let old_icon_url = format!(
            "/standings/assets/icon/v3/Stormcrow%23{}/256",
            players[0].1.public_tag
        );
        let (status, old_icon) = get(&endpoint, &old_icon_url, None).await;
        assert_eq!(status, StatusCode::OK);
        accounts::rename(&pool, players[0].0, "Sunbird / \u{00c9}").await?;
        let profile: PublicPlayer = json(
            &endpoint,
            &format!("/v1/players/{}", players[0].1.public_tag),
            None,
        )
        .await;
        assert!(profile.handle.starts_with("Sunbird / \u{00c9}#"));
        let icon_url = format!(
            "/standings/assets/icon/v3/Sunbird%20%2F%20%C3%89%23{}/256",
            profile.public_tag
        );
        let (status, preview) = get(&endpoint, &icon_url, None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(preview.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(u32::from_be_bytes(preview[16..20].try_into().unwrap()), 256);
        assert_ne!(old_icon, preview);
        let mut png = png::Decoder::new(std::io::Cursor::new(preview))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; png.output_buffer_size().unwrap()];
        png.next_frame(&mut pixels).unwrap();
        assert_eq!(
            pixels,
            crosswinds_protocol::player_icon::generated_rgba(&profile.handle, 256, 256).unwrap()
        );
        assert_eq!(profile.matches[0].match_id, match_id.to_string());
        assert_eq!(profile.matches[0].player_won, Some(seat < 5));
        assert_eq!(profile.matches[0].hero_name.as_deref(), Some("Sable"));
        assert_eq!(profile.matches[0].map_name.as_deref(), Some("Gale Reach"));
        assert!(profile.relationships.besties.is_empty());
        assert!(profile.relationships.haters.is_empty());
        assert_eq!(published.seats[seat].hero_name.as_deref(), Some("Sable"));
        let opponent = published
            .seats
            .iter()
            .find(|opponent| opponent.team != published.seats[seat].team)
            .unwrap();
        let opponent: PublicPlayer = json(
            &endpoint,
            &format!("/v1/players/{}", opponent.player.as_deref().unwrap()),
            None,
        )
        .await;
        assert_eq!(opponent.matches[0].player_won, Some(seat >= 5));
        assert_eq!(profile.wins + profile.losses, 1);
        assert_eq!(profile.recent.wins, i64::from(seat < 5));
        assert_eq!(profile.recent.losses, i64::from(seat >= 5));
        assert_eq!(profile.recent.tracked_matches, 1);
        assert_eq!(
            (
                profile.recent.kills,
                profile.recent.deaths,
                profile.recent.assists
            ),
            (5, 2, 12)
        );
        assert_eq!(profile.recent.playtime_seconds, 925);
        let client = db_exec::get_client(&pool).await?;
        test_queries::set_match_result_age_days()
            .bind(&client, &31, &match_id)
            .await?;
        drop(client);
        let older: PublicPlayer = json(
            &endpoint,
            &format!("/v1/players/{}", players[0].1.public_tag),
            None,
        )
        .await;
        assert_eq!(older.matches.len(), 1);
        assert_eq!(older.wins + older.losses, 1);
        assert_eq!(older.recent.wins + older.recent.losses, 0);
        assert_eq!(older.recent.playtime_seconds, 0);
        let profile_path = format!("/v1/players/{}", players[0].1.public_tag);
        let client = db_exec::get_client(&pool).await?;
        test_queries::set_match_result_age_days()
            .bind(&client, &1, &match_id)
            .await?;
        drop(client);
        for step in 1..=9_i32 {
            let copy = uuid::Uuid::new_v4();
            let client = db_exec::get_client(&pool).await?;
            test_queries::copy_finished_reservation()
                .bind(&client, &copy, &match_id)
                .await?;
            test_queries::copy_match_result_offset_hours()
                .bind(&client, &copy, &step, &match_id)
                .await?;
            if step <= 4 {
                test_queries::copy_campaign_relationships()
                    .bind(&client, &copy, &match_id)
                    .await?;
            }
            if step == 7 {
                test_queries::set_match_result_age_days()
                    .bind(&client, &8, &match_id)
                    .await?;
            }
            drop(client);
            let connections = json::<PublicPlayer>(&endpoint, &profile_path, None)
                .await
                .relationships;
            if matches!(step, 4..=6 | 9) {
                let bestie = &connections.besties[0];
                let hater = &connections.haters[0];
                assert_eq!(
                    (
                        &bestie.public_tag,
                        bestie.shared_assists,
                        bestie.party_occasions
                    ),
                    (published.seats[ally].player.as_ref().unwrap(), 15, 3)
                );
                assert_eq!(
                    (
                        &hater.public_tag,
                        hater.opposing_matches,
                        hater.kills,
                        hater.deaths
                    ),
                    (
                        published.seats[rival].player.as_ref().unwrap(),
                        (step + 1) as u32,
                        10,
                        5
                    )
                );
            } else {
                assert!(connections.besties.is_empty());
                assert!(connections.haters.is_empty());
            }
        }
        assert_eq!(get(&endpoint, "/standings", None).await.0, StatusCode::OK);
        server.abort();
        Ok(())
    })
    .await
    .unwrap();
}
