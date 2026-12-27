use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
    response::Response,
};
use crosswinds_db_test::queries::accounts::*;
use crosswinds_matchmaker::auth_api::{self, TicketVerifier, Verification, VerificationError};
use crosswinds_matchmaker::{accounts, db_exec, storage};
use crosswinds_protocol::accounts::{AccountError, AccountSession, PlayerProfile};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

#[path = "support/postgres.rs"]
mod test_database;

#[tokio::test]
async fn postgres_room_snapshot_contains_only_public_identity_in_the_correct_seat() {
    test_database::run(|pool| async move {
        let session = accounts::issue_session(&pool, "profile-test", None, 10)
            .await?
            .unwrap();
        let account = accounts::rename(&pool, session.account.id, "Sunrise")
            .await?
            .unwrap()
            .profile();
        let other = storage::identify(&pool, Uuid::new_v4()).await?;
        let reservation = Uuid::new_v4();
        let client = db_exec::get_client(&pool).await?;
        insert_starting_reservation()
            .bind(&client, &reservation)
            .await?;
        for (id, seat) in [(other, 1_i16), (session.account.id, 8)] {
            let ticket = Uuid::new_v4();
            insert_ticket().bind(&client, &ticket).await?;
            insert_queue_player()
                .bind(&client, &id, &ticket, &reservation, &seat)
                .await?;
        }
        drop(client);
        let snapshot = accounts::room_profiles(&pool, reservation).await?;
        assert_eq!(snapshot.iter().flatten().count(), 1);
        assert!(snapshot[1].is_none());
        assert_eq!(snapshot[8].as_ref().unwrap().handle(), account.handle);
        let wire = serde_json::to_string(&snapshot).unwrap();
        assert!(!wire.contains(&account.player_id));
        assert!(!wire.contains("profile-test"));
        assert!(!wire.contains(&session.token));
        Ok(())
    })
    .await
    .unwrap();
}

struct StubPlayFab;

impl TicketVerifier for StubPlayFab {
    fn verify(&self, ticket: String) -> Verification<'_> {
        Box::pin(async move {
            match ticket.as_str() {
                "ok" => Ok("VerifiedPlayer".into()),
                "offline" => Err(VerificationError::Unavailable),
                "busy" => Err(VerificationError::Throttled),
                _ => Err(VerificationError::InvalidTicket),
            }
        })
    }
}

async fn request(
    app: &Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> Response {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let body = match body {
        Some(value) => {
            request = request.header(header::CONTENT_TYPE, "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    app.clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap()
}

async fn response_json<T: DeserializeOwned>(response: Response) -> T {
    serde_json::from_slice(&to_bytes(response.into_body(), 16 * 1024).await.unwrap()).unwrap()
}

#[tokio::test]
async fn postgres_session_cleanup_removes_expired_rows_and_keeps_current_sessions() {
    test_database::run(|pool| async move {
        let expired = accounts::issue_session(&pool, "same-account", None, 100)
            .await?
            .unwrap();
        let boundary = accounts::issue_session(&pool, "other-account", None, 160)
            .await?
            .unwrap();
        let current = accounts::issue_session(&pool, "same-account", None, 165)
            .await?
            .unwrap();
        assert_eq!(
            accounts::expire_sessions(&pool, boundary.expires_at).await?,
            2
        );
        assert_eq!(
            accounts::expire_sessions(&pool, boundary.expires_at).await?,
            0
        );
        assert!(
            accounts::authenticate(&pool, &expired.token, 100)
                .await?
                .is_none()
        );
        assert!(
            accounts::authenticate(&pool, &boundary.token, 160)
                .await?
                .is_none()
        );
        assert_eq!(
            accounts::authenticate(&pool, &current.token, boundary.expires_at)
                .await?
                .unwrap()
                .id,
            expired.account.id
        );
        let client = db_exec::get_client(&pool).await?;
        let players = count_players().bind(&client).one().await?;
        assert_eq!(players, 2);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "requires a PlayFab title key and two live tickets for the same disposable player"]
async fn postgres_live_playfab_tickets_issue_sessions_for_one_profile() {
    let get = |name| std::env::var(name).unwrap_or_else(|_| panic!("Set {name} for the live test"));
    let title = get("CROSSWINDS_PLAYFAB_TITLE_ID");
    let secret = get("CROSSWINDS_PLAYFAB_SECRET_KEY");
    let tickets = [
        get("CROSSWINDS_PLAYFAB_TEST_REGISTRATION_TICKET"),
        get("CROSSWINDS_PLAYFAB_TEST_SIGN_IN_TICKET"),
    ];
    let verifier = auth_api::PlayFabVerifier::new(Some(title), Some(secret)).unwrap();
    test_database::run(|pool| async move {
        let app = auth_api::router(pool.clone(), verifier);
        let response = request(
            &app,
            Method::POST,
            "/v1/auth/session",
            None,
            Some(json!({"playfab_session_ticket": "crosswinds-invalid-live-test-ticket"})),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            response_json::<AccountError>(response).await.code,
            "invalid_session"
        );

        let mut sessions: Vec<AccountSession> = Vec::new();
        for ticket in tickets {
            let response = request(
                &app,
                Method::POST,
                "/v1/auth/session",
                None,
                Some(json!({"playfab_session_ticket": ticket})),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            sessions.push(response_json(response).await);
        }
        assert_eq!(sessions[0].player, sessions[1].player);
        assert!(sessions[0].access_token != sessions[1].access_token);
        let client = db_exec::get_client(&pool).await?;
        let players = count_players().bind(&client).one().await?;
        assert_eq!(players, 1);

        let revoked = Some(sessions[0].access_token.as_str());
        let current = Some(sessions[1].access_token.as_str());
        assert_eq!(
            request(&app, Method::DELETE, "/v1/auth/session", revoked, None)
                .await
                .status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            request(&app, Method::GET, "/v1/me", revoked, None)
                .await
                .status(),
            StatusCode::UNAUTHORIZED
        );
        let response = request(&app, Method::GET, "/v1/me", current, None).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response_json::<PlayerProfile>(response).await,
            sessions[1].player
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn malformed_and_rejected_tickets_return_structured_errors_without_opening_a_database() {
    let pool = db_exec::pool_from_url("postgres://127.0.0.1:1/unused").unwrap();
    let app = auth_api::router(pool, StubPlayFab);
    for (payload, status, code) in [
        (json!({}), StatusCode::BAD_REQUEST, "invalid_input"),
        (
            json!({"playfab_session_ticket": ""}),
            StatusCode::BAD_REQUEST,
            "invalid_input",
        ),
        (
            json!({"playfab_session_ticket": "ok", "legacy_credential": "invalid"}),
            StatusCode::BAD_REQUEST,
            "invalid_input",
        ),
        (
            json!({"playfab_session_ticket": "denied"}),
            StatusCode::UNAUTHORIZED,
            "invalid_session",
        ),
        (
            json!({"playfab_session_ticket": "offline"}),
            StatusCode::SERVICE_UNAVAILABLE,
            "account_unavailable",
        ),
        (
            json!({"playfab_session_ticket": "busy"}),
            StatusCode::TOO_MANY_REQUESTS,
            "throttled",
        ),
    ] {
        let response = request(&app, Method::POST, "/v1/auth/session", None, Some(payload)).await;
        assert_eq!(response.status(), status);
        assert_eq!(response_json::<AccountError>(response).await.code, code);
    }
    let response = request(&app, Method::GET, "/v1/me", None, None).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn postgres_account_api_claims_renames_revokes_and_rejects_expired_sessions() {
    test_database::run(|pool| async move {
        let legacy = Uuid::new_v4();
        let claimed = storage::identify(&pool, legacy).await?;
        let app = auth_api::router(pool.clone(), StubPlayFab);
        let response = request(
            &app,
            Method::POST,
            "/v1/auth/session",
            None,
            Some(json!({"playfab_session_ticket": "ok", "legacy_credential": legacy})),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let session: AccountSession = response_json(response).await;
        assert_eq!(session.player.player_id, claimed.to_string());
        assert!(session.expires_at.ends_with('Z'));
        let token = Some(session.access_token.as_str());
        let response = request(&app, Method::GET, "/v1/me", token, None).await;
        assert_eq!(
            session.player,
            response_json::<PlayerProfile>(response).await
        );
        let response = request(
            &app,
            Method::PATCH,
            "/v1/me",
            token,
            Some(json!({"display_name": "Gale#9"})),
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let response = request(
            &app,
            Method::PATCH,
            "/v1/me",
            token,
            Some(json!({"display_name": "Gale"})),
        )
        .await;
        let updated: PlayerProfile = response_json(response).await;
        assert_eq!(updated.public_tag, session.player.public_tag);
        assert_eq!(
            updated.handle,
            format!("Gale#{}", session.player.public_tag)
        );
        assert_eq!(
            request(&app, Method::DELETE, "/v1/auth/session", token, None)
                .await
                .status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            request(&app, Method::GET, "/v1/me", token, None)
                .await
                .status(),
            StatusCode::UNAUTHORIZED
        );

        let expired = accounts::issue_session(&pool, "VerifiedPlayer", None, 0)
            .await?
            .unwrap();
        let response = request(&app, Method::GET, "/v1/me", Some(&expired.token), None).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_claim_preserves_rating_and_match_history_and_rejects_other_owners() {
    test_database::run(|pool| async move {
        let legacy = Uuid::new_v4();
        let id = storage::identify(&pool, legacy).await?;
        let client = db_exec::get_client(&pool).await?;
        set_player_rating().bind(&client, &id).await?;

        let match_id = Uuid::new_v4();
        let mut seats = std::array::from_fn::<_, 10, _>(|_| Uuid::new_v4());
        seats[0] = id;
        let seats_slice = seats.as_slice();
        insert_finished_reservation()
            .bind(&client, &match_id)
            .await?;
        insert_match_result()
            .bind(&client, &match_id, &seats_slice)
            .await?;
        drop(client);

        let (first, retry) = tokio::join!(
            accounts::issue_session(&pool, "original", Some(legacy), 10),
            accounts::issue_session(&pool, "original", Some(legacy), 10)
        );
        let first = first?.unwrap();
        let retry = retry?.unwrap();
        assert_eq!(first.account.id, id);
        assert_eq!(retry.account.id, id);
        assert_eq!(first.account.profile(), retry.account.profile());
        assert_ne!(first.token, retry.token);
        assert!(
            accounts::issue_session(&pool, "different", Some(legacy), 10)
                .await?
                .is_none()
        );
        assert!(
            accounts::issue_session(&pool, "unknown", Some(Uuid::new_v4()), 10)
                .await?
                .is_none()
        );
        let other = Uuid::new_v4();
        storage::identify(&pool, other).await?;
        assert!(
            accounts::issue_session(&pool, "original", Some(other), 10)
                .await?
                .is_none()
        );

        let client = db_exec::get_client(&pool).await?;
        let rating = get_player_rating().bind(&client, &id).one().await?;
        assert_eq!(rating, 32.5);
        let recorded = get_match_result_seats()
            .bind(&client, &match_id)
            .one()
            .await?;
        assert_eq!(recorded, seats);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_two_playfab_accounts_racing_one_installation_have_one_owner() {
    test_database::run(|pool| async move {
        let legacy = Uuid::new_v4();
        let player = storage::identify(&pool, legacy).await?;
        let (alpha, beta) = tokio::join!(
            accounts::issue_session(&pool, "Alpha", Some(legacy), 100),
            accounts::issue_session(&pool, "Beta", Some(legacy), 100),
        );
        let (winner, loser, session) = match (alpha?, beta?) {
            (Some(session), None) => ("Alpha", "Beta", session),
            (None, Some(session)) => ("Beta", "Alpha", session),
            _ => panic!("exactly one PlayFab account must claim the installation"),
        };
        assert_eq!(session.account.id, player);
        assert!(
            accounts::issue_session(&pool, loser, Some(legacy), 101)
                .await?
                .is_none()
        );
        let client = db_exec::get_client(&pool).await?;
        let row = get_claim_race_state().bind(&client, &player).one().await?;
        assert_eq!(
            (
                row.playfab_id.as_deref(),
                row.total_players,
                row.total_sessions,
            ),
            (Some(winner), 1, 1)
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_racing_first_sign_ins_keep_one_profile_and_independent_sessions() {
    test_database::run(|pool| async move {
        let (first, concurrent) = tokio::join!(
            accounts::issue_session(&pool, "same-player", None, 100),
            accounts::issue_session(&pool, "same-player", None, 100)
        );
        let first = first?.unwrap();
        let concurrent = concurrent?.unwrap();
        let id = first.account.id;
        assert_eq!(id, concurrent.account.id);
        assert_eq!(first.expires_at, 100 + accounts::SESSION_SECONDS);
        assert_eq!(
            accounts::authenticate(&pool, &first.token, first.expires_at - 1)
                .await?
                .unwrap()
                .id,
            id
        );
        assert!(
            accounts::authenticate(&pool, &concurrent.token, concurrent.expires_at)
                .await?
                .is_none()
        );
        assert!(
            accounts::authenticate(&pool, "not-a-session", 101)
                .await?
                .is_none()
        );

        let before = first.account.profile();
        let renamed = accounts::rename(&pool, id, "  Stormcrow  ")
            .await?
            .unwrap()
            .profile();
        assert_eq!(renamed.public_tag, before.public_tag);
        assert_eq!(renamed.handle, format!("Stormcrow#{}", before.public_tag));
        let someone_else = accounts::issue_session(&pool, "other", None, 100)
            .await?
            .unwrap();
        let duplicate = accounts::rename(&pool, someone_else.account.id, "Stormcrow")
            .await?
            .unwrap()
            .profile();
        assert_ne!(duplicate.handle, renamed.handle);
        assert!(accounts::rename(&pool, id, "invalid#name").await?.is_none());

        assert!(accounts::revoke(&pool, &first.token, 101).await?);
        assert!(!accounts::revoke(&pool, &first.token, 101).await?);
        assert!(
            accounts::authenticate(&pool, &first.token, 101)
                .await?
                .is_none()
        );
        assert_eq!(
            accounts::authenticate(&pool, &concurrent.token, 101)
                .await?
                .unwrap()
                .profile(),
            renamed
        );
        Ok(())
    })
    .await
    .unwrap();
}

async fn session_expires_at(pool: &db_exec::DbPool, token: &str) -> db_exec::DbResult<Option<i64>> {
    let client = db_exec::get_client(pool).await?;
    let digest = blake3::hash(token.as_bytes());
    let digest_slice = digest.as_bytes().as_slice();
    Ok(get_session_expires_at()
        .bind(&client, &digest_slice)
        .opt()
        .await?)
}

#[tokio::test]
async fn postgres_sliding_session_ttl_and_renewal() {
    test_database::run(|pool| async move {
        let issued_at = 1_000_i64;
        let session = accounts::issue_session(&pool, "sliding-player", None, issued_at)
            .await?
            .unwrap();
        let initial_expiry = issued_at + accounts::SESSION_SECONDS;
        assert_eq!(accounts::SESSION_SECONDS, 30 * 24 * 60 * 60);
        assert_eq!(accounts::RENEW_THRESHOLD_SECONDS, 15 * 24 * 60 * 60);
        assert_eq!(session.expires_at, initial_expiry);
        assert_eq!(
            session_expires_at(&pool, &session.token).await?,
            Some(initial_expiry)
        );

        // Authenticating with >15 days remaining does not write a new expiry.
        let plenty_remaining = issued_at + 10 * 24 * 60 * 60;
        assert_eq!(
            accounts::authenticate(&pool, &session.token, plenty_remaining)
                .await?
                .unwrap()
                .id,
            session.account.id
        );
        assert_eq!(
            session_expires_at(&pool, &session.token).await?,
            Some(initial_expiry)
        );

        // Exactly at the 15-day remaining boundary still does not renew.
        let at_threshold = initial_expiry - accounts::RENEW_THRESHOLD_SECONDS;
        assert_eq!(
            accounts::authenticate(&pool, &session.token, at_threshold)
                .await?
                .unwrap()
                .id,
            session.account.id
        );
        assert_eq!(
            session_expires_at(&pool, &session.token).await?,
            Some(initial_expiry)
        );

        // Below 15 days remaining extends expires_at to now + 30 days.
        let below_threshold = at_threshold + 1;
        let expected_renewed = below_threshold + accounts::SESSION_SECONDS;
        assert_eq!(
            accounts::authenticate(&pool, &session.token, below_threshold)
                .await?
                .unwrap()
                .id,
            session.account.id
        );
        assert_eq!(
            session_expires_at(&pool, &session.token).await?,
            Some(expected_renewed)
        );

        // Normal poll immediately after renewal does not extend expires_at again.
        assert_eq!(
            accounts::authenticate(&pool, &session.token, below_threshold + 60)
                .await?
                .unwrap()
                .id,
            session.account.id
        );
        assert_eq!(
            session_expires_at(&pool, &session.token).await?,
            Some(expected_renewed)
        );

        // Expired sessions are rejected and never renewed.
        assert!(
            accounts::authenticate(&pool, &session.token, expected_renewed)
                .await?
                .is_none()
        );
        assert_eq!(
            session_expires_at(&pool, &session.token).await?,
            Some(expected_renewed)
        );

        // Revoked sessions are rejected and never renewed even within the renewal window.
        let revocable = accounts::issue_session(&pool, "sliding-player", None, issued_at)
            .await?
            .unwrap();
        assert!(accounts::revoke(&pool, &revocable.token, issued_at + 1).await?);
        assert!(
            accounts::authenticate(&pool, &revocable.token, below_threshold)
                .await?
                .is_none()
        );
        assert_eq!(session_expires_at(&pool, &revocable.token).await?, None);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn postgres_me_endpoint_renews_session_within_threshold() {
    test_database::run(|pool| async move {
        let app = auth_api::router(pool.clone(), StubPlayFab);

        // Fresh session issued via POST /v1/auth/session lasts 30 days and is not extended on immediate /v1/me.
        let before = storage::now();
        let response = request(
            &app,
            Method::POST,
            "/v1/auth/session",
            None,
            Some(json!({"playfab_session_ticket": "ok"})),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let fresh: AccountSession = response_json(response).await;
        let fresh_expiry = session_expires_at(&pool, &fresh.access_token)
            .await?
            .unwrap();
        assert!(fresh_expiry >= before + accounts::SESSION_SECONDS);
        let response = request(&app, Method::GET, "/v1/me", Some(&fresh.access_token), None).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            session_expires_at(&pool, &fresh.access_token).await?,
            Some(fresh_expiry)
        );

        // Session with <15 days remaining is renewed automatically by GET /v1/me.
        let now = storage::now();
        let aged_issued_at =
            now - (accounts::SESSION_SECONDS - accounts::RENEW_THRESHOLD_SECONDS) - 60;
        let aged = accounts::issue_session(&pool, "VerifiedPlayer", None, aged_issued_at)
            .await?
            .unwrap();
        assert!(aged.expires_at - now < accounts::RENEW_THRESHOLD_SECONDS);
        let response = request(&app, Method::GET, "/v1/me", Some(&aged.token), None).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response_json::<PlayerProfile>(response).await,
            aged.account.profile()
        );
        let renewed_expiry = session_expires_at(&pool, &aged.token).await?.unwrap();
        assert!(renewed_expiry >= now + accounts::SESSION_SECONDS);
        assert!(renewed_expiry > aged.expires_at);
        Ok(())
    })
    .await
    .unwrap();
}
