use std::collections::BTreeMap;

use axum::http::StatusCode;
use crosswinds_matchmaker::{accounts, ladder_api, pairing, storage};
use crosswinds_protocol::{
    Team,
    campaign_result::{BridgeOpening, PublicMatch, PublicPlayer, StandingsPage},
    matchmaking::QueueEntry,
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
            let session = accounts::issue_session(&pool, &format!("test-{index}"), None, storage::now())
                .await?.unwrap();
            let id = session.account.id;
            let profile = if index < 2 {
                accounts::rename(&pool, id, "Stormcrow").await?.unwrap().profile()
            } else {
                session.account.profile()
            };
            assert!(storage::join(&pool, id, QueueEntry {
                primary: Some(index % 5 + 1), secondary: None, max_ping_ms: 100,
                region_ping_ms: BTreeMap::from([("local".into(), 25)]), party: None,
            }).await?);
            players.push((id, profile, session.token));
        }
        let plan = pairing::find(&storage::waiting(&pool).await?, storage::now()).unwrap();
        let match_id = storage::reserve(&pool, &plan).await?.unwrap();
        for (id, _, _) in &players {
            assert!(storage::answer(&pool, *id, match_id, true).await?);
        }
        storage::publish(&pool, match_id, &vec![vec![42]; 10]).await?;
        let season: i32 = sqlx::query_scalar("SELECT season_id FROM reservations WHERE id=$1")
            .bind(match_id).fetch_one(&pool).await?;
        for (id, _, _) in &players {
            sqlx::query(
                "INSERT INTO campaign_standings (season_id, player_id, rating, uncertainty, score, wins, losses)
                 VALUES ($1,$2,25,5,1000,9,0)",
            ).bind(season).bind(id).execute(&pool).await?;
        }

        let path = format!("/v1/matches/{match_id}");
        assert_eq!(get(&endpoint, &path, None).await.0, StatusCode::NOT_FOUND);
        let outsider = accounts::issue_session(&pool, "test-outsider", None, storage::now())
            .await?
            .unwrap();
        assert_eq!(get(&endpoint, &path, Some(&outsider.token)).await.0, StatusCode::NOT_FOUND);
        let website_match = format!("/matches/{match_id}");
        assert_eq!(get(&endpoint, &website_match, None).await.0, StatusCode::NOT_FOUND);

        assert_eq!(get(&endpoint, &path, Some(&players[0].2)).await.0, StatusCode::ACCEPTED);
        let placing: StandingsPage = json(&endpoint, "/v1/standings?around_me=true", Some(&players[0].2)).await;
        assert_eq!(placing.rows[0].rank, None);
        assert_eq!(placing.rows[0].wins + placing.rows[0].losses, 9);

        let story = [BridgeOpening {
            team: Team::Gale, opened: 300, closed: Some(800), closed_ordinal: Some(0),
            crossings: Vec::new(), towers: Vec::new(),
        }];
        assert!(storage::result_with_story(&pool, match_id, 0, Some(&story)).await?);
        assert!(!storage::result(&pool, match_id, 1).await?);
        assert_eq!(get(&endpoint, &website_match, None).await.0, StatusCode::OK);
        let published: PublicMatch = json(&endpoint, &path, None).await;
        assert_eq!(published.summary.winner, Team::Tide);
        assert_eq!(published.summary.season, Some(season));
        assert_eq!(published.bridge_story.unwrap(), story);
        assert_eq!(published.seats.len(), 10);
        assert!(published.seats.iter().all(|seat| seat.score_before == Some(1000) && seat.score_after.is_some()));

        let ranked: StandingsPage = json(&endpoint, "/v1/standings", None).await;
        let found: StandingsPage = json(&endpoint, "/v1/standings?search=sToRm", None).await;
        assert_eq!(found.rows.len(), 2);
        for row in &found.rows {
            assert_eq!(row.rank, ranked.rows.iter().find(|ranked| ranked.public_tag == row.public_tag).unwrap().rank);
        }
        let exact: StandingsPage = json(&endpoint, &format!("/v1/standings?search={}", players[0].1.handle.replace('#', "%23")), None).await;
        assert_eq!(exact.rows.len(), 1);
        assert_eq!(exact.rows[0].public_tag, players[0].1.public_tag);
        accounts::rename(&pool, players[0].0, "Sunbird").await?;
        let profile: PublicPlayer = json(&endpoint, &format!("/v1/players/{}", players[0].1.public_tag), None).await;
        assert!(profile.handle.starts_with("Sunbird#"));
        assert_eq!(profile.matches[0].match_id, match_id.to_string());
        assert_eq!(profile.wins + profile.losses, 1);
        assert_eq!(get(&endpoint, "/standings", None).await.0, StatusCode::OK);
        server.abort();
        Ok(())
    }).await.unwrap();
}
