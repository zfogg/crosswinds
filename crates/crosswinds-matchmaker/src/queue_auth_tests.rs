use axum::{
    body::{Body, to_bytes},
    http::{Method, Request},
    response::Response,
};
use crosswinds_protocol::accounts::{AccountSession, PlayerProfile};
use serde_json::{Value, json};
use tower::ServiceExt;

use super::*;

struct StubVerifier;

impl auth_api::TicketVerifier for StubVerifier {
    fn verify(&self, ticket: String) -> auth_api::Verification<'_> {
        Box::pin(async move {
            match ticket.as_str() {
                "standalone" | "linked-steam" => Ok("SamePlayFabAccount".into()),
                "second-steam" => Ok("OtherPlayFabAccount".into()),
                guest if guest.starts_with("Guest") => Ok(guest.to_owned()),
                _ => Err(auth_api::VerificationError::InvalidTicket),
            }
        })
    }
}

fn app(pool: DbPool, allow_legacy_credentials: bool) -> Router {
    campaign_router(
        Arc::new(Service {
            pool,
            regions: vec![Region {
                name: "test".into(),
                probe: "http://127.0.0.1/v1/ping".into(),
                bind_ip: "127.0.0.1".parse().unwrap(),
                public_ip: "127.0.0.1".parse().unwrap(),
                first_port: 6000,
                last_port: 6000,
            }],
            server: PathBuf::new(),
            room_dir: PathBuf::new(),
            allow_legacy_credentials,
            voice: voice::VoiceHub::default(),
            pairing_mode: crate::PairingMode::Role,
            quality_limits: pairing::QualityLimits::default(),
        }),
        StubVerifier,
    )
}

async fn request(
    app: &Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
    json: Option<Value>,
) -> Response {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let body = if let Some(json) = json {
        builder = builder.header("content-type", "application/json");
        Body::from(json.to_string())
    } else {
        Body::empty()
    };
    app.clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap()
}

async fn decode<T: serde::de::DeserializeOwned>(response: Response) -> T {
    assert_eq!(response.status(), StatusCode::OK);
    serde_json::from_slice(&to_bytes(response.into_body(), 16 * 1024).await.unwrap()).unwrap()
}

async fn sign_in(app: &Router, ticket: &str) -> AccountSession {
    decode(
        request(
            app,
            Method::POST,
            "/v1/auth/session",
            None,
            Some(json!({"playfab_session_ticket": ticket})),
        )
        .await,
    )
    .await
}

fn entry(party: Option<&str>) -> Value {
    json!({"primary": 3, "max_ping_ms": 100, "region_ping_ms": {"test": 25}, "party": party})
}

#[tokio::test]
async fn postgres_queue_linked_sign_ins_share_one_seat_and_play_a_rated_party_match() {
    test_database::run(|pool| async move {
        let app = app(pool.clone(), false);
        let standalone = sign_in(&app, "standalone").await;
        let linked = sign_in(&app, "linked-steam").await;
        let other = sign_in(&app, "second-steam").await;
        assert_eq!(standalone.player, linked.player);
        assert_ne!(standalone.access_token, linked.access_token);
        assert_ne!(standalone.player.player_id, other.player.player_id);
        let mut same_name = Vec::new();
        for token in [&standalone.access_token, &other.access_token] {
            let profile: PlayerProfile = decode(
                request(
                    &app,
                    Method::PATCH,
                    "/v1/me",
                    Some(token),
                    Some(json!({"display_name": "Stormcrow"})),
                )
                .await,
            )
            .await;
            same_name.push(profile);
        }
        assert_ne!(same_name[0].handle, same_name[1].handle);

        let code = format!("2-{}", Uuid::new_v4());
        let status: QueueStatus = decode(
            request(
                &app,
                Method::POST,
                "/v1/queue",
                Some(&standalone.access_token),
                Some(entry(Some(&code))),
            )
            .await,
        )
        .await;
        assert!(matches!(status, QueueStatus::Party { joined: 1, .. }));
        let status: QueueStatus = decode(
            request(
                &app,
                Method::POST,
                "/v1/queue",
                Some(&linked.access_token),
                Some(entry(Some(&code))),
            )
            .await,
        )
        .await;
        assert!(matches!(status, QueueStatus::Party { joined: 1, .. }));
        let status: QueueStatus = decode(
            request(
                &app,
                Method::POST,
                "/v1/queue",
                Some(&other.access_token),
                Some(entry(Some(&code))),
            )
            .await,
        )
        .await;
        assert!(matches!(status, QueueStatus::Searching { .. }));
        let row = pool
            .get()
            .await?
            .query_one(
                "SELECT COUNT(*), COUNT(DISTINCT ticket_id) FROM queue_players",
                &[],
            )
            .await?;
        let counts: (i64, i64) = (row.get(0), row.get(1));
        assert_eq!(counts, (2, 1));

        let mut guests = Vec::new();
        for number in 0..8 {
            let guest = sign_in(&app, &format!("Guest{number}")).await;
            let response = request(
                &app,
                Method::POST,
                "/v1/queue",
                Some(&guest.access_token),
                Some(entry(None)),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            guests.push(guest);
        }
        let waiting = storage::waiting(&pool).await?;
        let pair = pairing::find(&waiting, storage::now()).unwrap();
        let room = storage::reserve(&pool, &pair).await?.unwrap();
        let answer = json!({"match_id": room, "accept": true});
        for token in [&standalone.access_token, &linked.access_token] {
            let ready: QueueStatus = decode(
                request(
                    &app,
                    Method::POST,
                    "/v1/ready",
                    Some(token),
                    Some(answer.clone()),
                )
                .await,
            )
            .await;
            assert!(matches!(
                ready,
                QueueStatus::Ready {
                    accepted: 1,
                    you_accepted: true,
                    ..
                }
            ));
        }
        for participant in std::iter::once(&other).chain(guests.iter()) {
            let response = request(
                &app,
                Method::POST,
                "/v1/ready",
                Some(&participant.access_token),
                Some(answer.clone()),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
        }
        let profiles = accounts::room_profiles(&pool, room).await?;
        let invitations = (0..10).map(|seat| vec![seat]).collect::<Vec<_>>();
        storage::publish(&pool, room, &invitations).await?;
        let mut seats = Vec::new();
        for (profile, token) in [
            (&same_name[0], &standalone.access_token),
            (&same_name[0], &linked.access_token),
            (&same_name[1], &other.access_token),
        ] {
            let status: QueueStatus =
                decode(request(&app, Method::GET, "/v1/queue", Some(token), None).await).await;
            let QueueStatus::Assigned {
                match_id,
                seat,
                invitation,
                ..
            } = status
            else {
                panic!("account did not receive a room assignment");
            };
            assert_eq!(match_id, room.to_string());
            assert_eq!(invitation, invitations[usize::from(seat)]);
            assert_eq!(
                profiles[usize::from(seat)].as_ref().unwrap().handle(),
                profile.handle
            );
            seats.push(seat);
        }
        assert_eq!(seats[0], seats[1]);
        assert_ne!(seats[0], seats[2]);
        assert_eq!(seats[0] / 5, seats[2] / 5);
        assert!(storage::result(&pool, room, i16::from(seats[0] / 5)).await?);
        assert!(!storage::result(&pool, room, i16::from(seats[0] / 5)).await?);
        let history: Vec<Uuid> = pool
            .get()
            .await?
            .query_one(
                "SELECT seats FROM match_results WHERE match_id=$1",
                &[&room],
            )
            .await?
            .get(0);
        assert_eq!(history.len(), 10);
        for (profile, seat) in same_name.iter().zip([seats[0], seats[2]]) {
            assert_eq!(history[usize::from(seat)].to_string(), profile.player_id);
        }
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_queue_rejects_missing_revoked_and_expired_sessions_on_every_route() {
    test_database::run(|pool| async move {
        let app = app(pool.clone(), false);
        let revoked = sign_in(&app, "standalone").await;
        let expired = accounts::issue_session(&pool, "ExpiredAccount", None, 1)
            .await?
            .unwrap();
        assert_eq!(
            request(
                &app,
                Method::DELETE,
                "/v1/auth/session",
                Some(&revoked.access_token),
                None
            )
            .await
            .status(),
            StatusCode::NO_CONTENT
        );
        let legacy = Uuid::new_v4().to_string();
        let match_id = Uuid::new_v4();
        let leave = format!("/v1/queue/{match_id}/leave");
        for token in [
            None,
            Some(revoked.access_token.as_str()),
            Some(expired.token.as_str()),
            Some(legacy.as_str()),
        ] {
            for (method, url, body) in [
                (Method::GET, "/v1/queue", None),
                (Method::POST, "/v1/queue", Some(entry(None))),
                (Method::DELETE, "/v1/queue", None),
                (
                    Method::POST,
                    "/v1/ready",
                    Some(json!({"match_id": match_id, "accept": true})),
                ),
                (Method::POST, leave.as_str(), None),
            ] {
                assert_eq!(
                    request(&app, method, url, token, body).await.status(),
                    StatusCode::UNAUTHORIZED
                );
            }
        }
        assert_eq!(
            request(&app, Method::GET, "/v1/ping", None, None)
                .await
                .status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            request(&app, Method::GET, "/v1/regions", None, None)
                .await
                .status(),
            StatusCode::OK
        );
        let entries: i64 = pool
            .get()
            .await?
            .query_one("SELECT COUNT(*) FROM queue_players", &[])
            .await?
            .get(0);
        assert_eq!(entries, 0);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_queue_explicit_rollout_compatibility_preserves_claimed_identity() {
    test_database::run(|pool| async move {
        let old_app = app(pool.clone(), true);
        let legacy = Uuid::new_v4().to_string();
        let mut arena = entry(None);
        arena["mode"] = json!("Arena");
        assert_eq!(
            request(
                &old_app,
                Method::POST,
                "/v1/queue",
                Some(&legacy),
                Some(arena)
            )
            .await
            .status(),
            StatusCode::UNAUTHORIZED,
        );
        let old_status: QueueStatus = decode(
            request(
                &old_app,
                Method::POST,
                "/v1/queue",
                Some(&legacy),
                Some(entry(None)),
            )
            .await,
        )
        .await;
        assert!(matches!(old_status, QueueStatus::Searching { .. }));
        let old_id: Uuid = pool
            .get()
            .await?
            .query_one("SELECT player_id FROM queue_players", &[])
            .await?
            .get(0);
        let strict = app(pool.clone(), false);
        let claim: AccountSession = decode(
            request(
                &strict,
                Method::POST,
                "/v1/auth/session",
                None,
                Some(json!({"playfab_session_ticket": "standalone", "legacy_credential": legacy})),
            )
            .await,
        )
        .await;
        assert_eq!(claim.player.player_id, old_id.to_string());
        let status: QueueStatus = decode(
            request(
                &strict,
                Method::GET,
                "/v1/queue",
                Some(&claim.access_token),
                None,
            )
            .await,
        )
        .await;
        assert!(matches!(status, QueueStatus::Searching { .. }));
        assert_eq!(
            request(&strict, Method::GET, "/v1/queue", Some(&legacy), None)
                .await
                .status(),
            StatusCode::UNAUTHORIZED
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_social_http_requires_account_and_reports_ready_check_conflicts() {
    let _telemetry = std::env::var_os("OTEL_EXPORTER_OTLP_ENDPOINT")
        .map(|_| telemetry_config::Telemetry::start("crosswinds-matchmaker"));
    test_database::run(|pool| async move {
        use crosswinds_protocol::social::SocialState;

        let app = app(pool, true);
        let unauthenticated = request(&app, Method::GET, "/v1/social", None, None).await;
        assert_eq!(unauthenticated.status(), StatusCode::UNAUTHORIZED);
        let session = sign_in(&app, "standalone").await;
        let token = Some(session.access_token.as_str());
        let post = |body| request(&app, Method::POST, "/v1/social", token, Some(body));
        assert_eq!(
            post(json!({"action":"start_check"})).await.status(),
            StatusCode::CONFLICT
        );
        let created: SocialState = decode(post(json!({"action":"create_party"})).await).await;
        assert_eq!(created.party.unwrap().members[0].role, 1);
        let running: SocialState = decode(post(json!({"action":"start_check"})).await).await;
        let check = running.party.unwrap().check.unwrap();
        let cancelled: SocialState =
            decode(post(json!({"action":"cancel_check","check":check})).await).await;
        assert!(cancelled.party.unwrap().check.is_none());
        assert_eq!(
            post(json!({"action":"launch","check":check}))
                .await
                .status(),
            StatusCode::CONFLICT
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_party_voice_relays_only_to_party_members_and_honors_blocks() {
    let _telemetry = std::env::var_os("CROSSWINDS_TRACE_VOICE_TEST")
        .map(|_| telemetry_config::Telemetry::start("crosswinds-matchmaker"));
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};
    test_database::run(|pool| async move {
        let app = app(pool, false);
        let alice = sign_in(&app, "standalone").await;
        let bob = sign_in(&app, "GuestBob").await;
        let outsider = sign_in(&app, "GuestOutsider").await;
        let act = |token, body| request(&app, Method::POST, "/v1/social", Some(token), Some(body));
        for (token, body) in [
            (&alice.access_token, json!({"action":"create_party"})),
            (&alice.access_token, json!({"action":"request_friend","handle":bob.player.handle})),
            (&bob.access_token, json!({"action":"accept_friend","tag":alice.player.public_tag})),
            (&alice.access_token, json!({"action":"invite","tag":bob.player.public_tag})),
            (&bob.access_token, json!({"action":"accept_invite","tag":alice.player.public_tag})),
        ] {
            assert_eq!(act(token, body).await.status(), StatusCode::OK);
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let socket_request = |token: &str| {
            let mut request = format!("ws://{address}/v1/social/voice").into_client_request().unwrap();
            request.headers_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
            request
        };
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap(); });
        assert!(matches!(tokio_tungstenite::connect_async(socket_request(&outsider.access_token)).await,
            Err(tokio_tungstenite::tungstenite::Error::Http(response)) if response.status() == StatusCode::FORBIDDEN));
        let (mut from, _) = tokio_tungstenite::connect_async(socket_request(&alice.access_token)).await.unwrap();
        let (mut to, _) = tokio_tungstenite::connect_async(socket_request(&bob.access_token)).await.unwrap();
        assert!(matches!(to.next().await.unwrap().unwrap(), Message::Text(ready) if ready.as_str() == "ready"));
        from.send(Message::Binary(vec![42; 640].into())).await.unwrap();
        let packet = tokio::time::timeout(Duration::from_secs(3), to.next()).await.unwrap().unwrap().unwrap();
        assert!(matches!(packet, Message::Binary(data) if data.len() == 648 && data[8..] == [42; 640]));
        // Reconnect after the block so the test does not depend on scheduling of the refresh.
        to.close(None).await.unwrap();
        let client = ureq::Agent::new_with_defaults();
        let token = bob.access_token.clone();
        let tag = alice.player.public_tag.clone();
        tokio::task::spawn_blocking(move || {
            client.post(format!("http://{address}/v1/social"))
                .header("Authorization", format!("Bearer {token}"))
                .send_json(json!({"action":"set_chat_block","tag":tag,"blocked":true})).unwrap();
        }).await.unwrap();
        let (mut blocked, _) = tokio_tungstenite::connect_async(socket_request(&bob.access_token)).await.unwrap();
        assert!(matches!(blocked.next().await.unwrap().unwrap(), Message::Text(ready) if ready.as_str() == "ready"));
        from.send(Message::Binary(vec![43; 640].into())).await.unwrap();
        assert!(tokio::time::timeout(Duration::from_millis(300), blocked.next()).await.is_err());
        let _ = from.close(None).await;
        let _ = blocked.close(None).await;
        let _ = tokio::time::timeout(Duration::from_secs(1), from.next()).await;
        let _ = tokio::time::timeout(Duration::from_secs(1), blocked.next()).await;
        server.abort();
        Ok(())
    }).await.unwrap();
}
