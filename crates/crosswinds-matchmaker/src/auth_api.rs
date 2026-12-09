use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State, rejection::JsonRejection},
    http::{
        HeaderMap, StatusCode,
        header::{AUTHORIZATION, CACHE_CONTROL},
    },
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{DateTime, SecondsFormat, Utc};
use crosswinds_protocol::accounts::{
    AccountError, AccountSession, PlayerProfile, RenameProfile, SessionRequest,
};
use gotel::{opentelemetry::trace::FutureExt, process::Span};
use serde::Deserialize;
use sqlx::PgPool;
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::{accounts, storage};

const _: () = assert!(
    (log::STATIC_MAX_LEVEL as usize) <= (log::LevelFilter::Debug as usize),
    "raw HTTP wire logging must stay disabled for Campaign credentials",
);

pub enum VerificationError {
    InvalidTicket,
    Unavailable,
    Throttled,
}

pub type Verification<'a> =
    Pin<Box<dyn Future<Output = Result<String, VerificationError>> + Send + 'a>>;

pub trait TicketVerifier: Send + Sync {
    fn verify(&self, ticket: String) -> Verification<'_>;
}

pub struct PlayFabVerifier {
    provider: Option<PlayFab>,
    verifying: Arc<Semaphore>,
}

#[derive(Clone)]
struct PlayFab {
    url: String,
    secret: Arc<str>,
    agent: ureq::Agent,
}

impl PlayFabVerifier {
    pub fn new(title: Option<String>, secret: Option<String>) -> Result<Self, &'static str> {
        let provider = match (title, secret) {
            (None, None) => None,
            (Some(title), Some(secret))
                if (1..=16).contains(&title.len())
                    && title.bytes().all(|byte| byte.is_ascii_alphanumeric())
                    && !secret.is_empty() =>
            {
                Some(PlayFab {
                    url: format!("https://{title}.playfabapi.com/Server/AuthenticateSessionTicket"),
                    secret: secret.into(),
                    agent: ureq::Agent::config_builder()
                        .timeout_global(Some(Duration::from_secs(5)))
                        .max_redirects(0)
                        .http_status_as_error(false)
                        .build()
                        .into(),
                })
            }
            _ => return Err("Configure both a valid PlayFab title ID and its server secret"),
        };
        Ok(Self {
            provider,
            verifying: Arc::new(Semaphore::new(16)),
        })
    }
}

impl TicketVerifier for PlayFabVerifier {
    fn verify(&self, ticket: String) -> Verification<'_> {
        Box::pin(async move {
            let provider = self
                .provider
                .clone()
                .ok_or(VerificationError::Unavailable)?;
            let permit = self
                .verifying
                .clone()
                .try_acquire_owned()
                .map_err(|_| VerificationError::Throttled)?;
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                provider.verify(&ticket)
            })
            .await
            .map_err(|_| VerificationError::Unavailable)?
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlayFabResponse {
    data: Option<PlayFabData>,
    error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PlayFabData {
    user_info: PlayFabUser,
    is_session_ticket_expired: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PlayFabUser {
    play_fab_id: String,
}

impl PlayFab {
    fn verify(&self, ticket: &str) -> Result<String, VerificationError> {
        let mut response = self
            .agent
            .post(&self.url)
            .header("X-SecretKey", self.secret.as_ref())
            .send_json(serde_json::json!({ "SessionTicket": ticket }))
            .map_err(|_| VerificationError::Unavailable)?;
        let status = response.status();
        if status == StatusCode::TOO_MANY_REQUESTS {
            return Err(VerificationError::Throttled);
        }
        let body: PlayFabResponse = response
            .body_mut()
            .with_config()
            .limit(64 * 1024)
            .read_json()
            .map_err(|_| VerificationError::Unavailable)?;
        verified_player(status, body)
    }
}

fn verified_player(
    status: StatusCode,
    response: PlayFabResponse,
) -> Result<String, VerificationError> {
    if status.is_success()
        && let Some(data) = response.data
    {
        if data.is_session_ticket_expired {
            return Err(VerificationError::InvalidTicket);
        }
        let id = data.user_info.play_fab_id;
        if !id.is_empty() && id.len() <= 64 && id.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return Ok(id);
        }
    }
    match response.error.as_deref() {
        Some(
            "InvalidSessionTicket" | "SessionTicketExpired" | "NotAuthenticated" | "AccountBanned",
        ) if status.is_client_error() => Err(VerificationError::InvalidTicket),
        Some("APIClientRequestRateLimitExceeded") if status.is_client_error() => {
            Err(VerificationError::Throttled)
        }
        _ => Err(VerificationError::Unavailable),
    }
}

#[derive(Clone)]
struct AuthState {
    pool: PgPool,
    verifier: Arc<dyn TicketVerifier>,
}

pub fn router(pool: PgPool, verifier: impl TicketVerifier + 'static) -> Router {
    Router::new()
        .route(
            "/v1/auth/session",
            post(create_session).delete(revoke_session),
        )
        .route("/v1/me", get(me).patch(rename))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .with_state(AuthState {
            pool,
            verifier: Arc::new(verifier),
        })
}

type Error = (StatusCode, Json<AccountError>);

fn error(status: StatusCode, code: &str, message: &str) -> Error {
    (
        status,
        Json(AccountError {
            code: code.into(),
            message: message.into(),
        }),
    )
}

fn unauthorized() -> Error {
    error(
        StatusCode::UNAUTHORIZED,
        "invalid_session",
        "Sign in to Campaign again",
    )
}

fn invalid_input() -> Error {
    error(
        StatusCode::BAD_REQUEST,
        "invalid_input",
        "Check the account request",
    )
}

fn unavailable() -> Error {
    error(
        StatusCode::SERVICE_UNAVAILABLE,
        "account_unavailable",
        "Campaign sign-in is temporarily unavailable",
    )
}

fn throttled() -> Error {
    error(
        StatusCode::TOO_MANY_REQUESTS,
        "throttled",
        "Too many sign-in requests. Try again shortly",
    )
}

pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    let (scheme, token) = headers.get(AUTHORIZATION)?.to_str().ok()?.split_once(' ')?;
    scheme.eq_ignore_ascii_case("Bearer").then_some(token)
}

async fn create_session(
    State(state): State<AuthState>,
    request: Result<Json<SessionRequest>, JsonRejection>,
) -> Result<impl IntoResponse, Error> {
    let Json(request) = request.map_err(|_| invalid_input())?;
    if request.playfab_session_ticket.is_empty() || request.playfab_session_ticket.len() > 8192 {
        return Err(invalid_input());
    }
    let legacy = request
        .legacy_credential
        .as_deref()
        .map(|value| {
            Uuid::parse_str(value)
                .ok()
                .filter(|uuid| uuid.get_version_num() == 4)
                .ok_or_else(invalid_input)
        })
        .transpose()?;
    let verification = Span::start("account.verify");
    let verified = state
        .verifier
        .verify(request.playfab_session_ticket)
        .with_context(verification.context())
        .await;
    verification.finish(
        match &verified {
            Ok(_) => "verified",
            Err(VerificationError::InvalidTicket) => "invalid_ticket",
            Err(VerificationError::Unavailable) => "unavailable",
            Err(VerificationError::Throttled) => "throttled",
        },
        None,
    );
    let id = verified.map_err(|failure| match failure {
        VerificationError::InvalidTicket => unauthorized(),
        VerificationError::Unavailable => unavailable(),
        VerificationError::Throttled => throttled(),
    })?;

    let issue = Span::start("account.session_issue");
    issue.attribute("account.claim_requested", legacy.is_some());
    let session = accounts::issue_session(&state.pool, &id, legacy, storage::now())
        .with_context(issue.context())
        .await;
    let session = match session {
        Ok(Some(session)) => session,
        Ok(None) => {
            let _context = issue.context().attach();
            bevy_log::info!(name: "account.claim_conflict", "Campaign installation claim was declined");
            issue.finish("conflict", None);
            return Err(error(
                StatusCode::CONFLICT,
                "claim_conflict",
                "This installation cannot be linked to that account",
            ));
        }
        Err(_) => {
            issue.finish("unavailable", None);
            return Err(unavailable());
        }
    };
    let Some(expires_at) = DateTime::<Utc>::from_timestamp(session.expires_at, 0) else {
        issue.finish("invalid_expiration", None);
        return Err(unavailable());
    };
    let expires_at = expires_at.to_rfc3339_opts(SecondsFormat::Secs, true);
    {
        let _context = issue.context().attach();
        bevy_log::info!(name: "account.session_issued", "Campaign account session issued");
    }
    issue.finish("issued", None);
    Ok((
        [(CACHE_CONTROL, "no-store")],
        Json(AccountSession {
            access_token: session.token,
            expires_at,
            player: session.account.profile(),
        }),
    ))
}

async fn current(state: &AuthState, headers: &HeaderMap) -> Result<accounts::Account, Error> {
    accounts::authenticate(
        &state.pool,
        bearer(headers).ok_or_else(unauthorized)?,
        storage::now(),
    )
    .await
    .map_err(|_| unavailable())?
    .ok_or_else(unauthorized)
}

async fn me(
    State(state): State<AuthState>,
    headers: HeaderMap,
) -> Result<Json<PlayerProfile>, Error> {
    Ok(Json(current(&state, &headers).await?.profile()))
}

async fn rename(
    State(state): State<AuthState>,
    headers: HeaderMap,
    request: Result<Json<RenameProfile>, JsonRejection>,
) -> Result<Json<PlayerProfile>, Error> {
    let account = current(&state, &headers).await?;
    let Json(request) = request.map_err(|_| invalid_input())?;
    let update = Span::start("account.profile_update");
    let renamed = accounts::rename(&state.pool, account.id, &request.display_name)
        .with_context(update.context())
        .await;
    match renamed {
        Ok(Some(account)) => {
            let _context = update.context().attach();
            bevy_log::info!(name: "account.profile_saved", "Campaign profile update saved");
            update.finish("saved", None);
            Ok(Json(account.profile()))
        }
        Ok(None) => {
            update.finish("rejected", None);
            Err(invalid_input())
        }
        Err(_) => {
            update.finish("unavailable", None);
            Err(unavailable())
        }
    }
}

async fn revoke_session(
    State(state): State<AuthState>,
    headers: HeaderMap,
) -> Result<StatusCode, Error> {
    let token = bearer(&headers).ok_or_else(unauthorized)?;
    let revoke = Span::start("account.session_revoke");
    let revoked = accounts::revoke(&state.pool, token, storage::now())
        .with_context(revoke.context())
        .await;
    match revoked {
        Ok(true) => {
            let _context = revoke.context().attach();
            bevy_log::info!(name: "account.session_revoked", "Campaign account session revoked");
            revoke.finish("revoked", None);
            Ok(StatusCode::NO_CONTENT)
        }
        Ok(false) => {
            revoke.finish("invalid_session", None);
            Err(unauthorized())
        }
        Err(_) => {
            revoke.finish("unavailable", None);
            Err(unavailable())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playfab_success_uses_the_verified_id_and_rejects_expired_or_malformed_data() {
        let response = |expired: bool, id: &str| {
            serde_json::from_value(serde_json::json!({
                "data": {
                    "UserInfo": {"PlayFabId": id, "PrivateInfo": {"Email": "ignored@example.test"}},
                    "IsSessionTicketExpired": expired
                }
            }))
            .unwrap()
        };
        assert!(
            matches!(verified_player(StatusCode::OK, response(false, "ABC123")), Ok(id) if id == "ABC123")
        );
        assert!(matches!(
            verified_player(StatusCode::OK, response(true, "ABC123")),
            Err(VerificationError::InvalidTicket)
        ));
        assert!(matches!(
            verified_player(StatusCode::OK, response(false, "")),
            Err(VerificationError::Unavailable)
        ));
        assert!(matches!(
            verified_player(StatusCode::INTERNAL_SERVER_ERROR, response(false, "ABC123")),
            Err(VerificationError::Unavailable)
        ));
    }

    #[test]
    fn playfab_title_configuration_cannot_change_the_verifier_host() {
        assert!(PlayFabVerifier::new(Some("A42".into()), Some("test".into())).is_ok());
        assert!(PlayFabVerifier::new(None, None).is_ok());
        assert!(PlayFabVerifier::new(Some("A42".into()), None).is_err());
        assert!(PlayFabVerifier::new(Some("evil.invalid/".into()), Some("test".into())).is_err());
    }
}
