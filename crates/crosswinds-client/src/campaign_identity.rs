use std::{
    sync::{Mutex, mpsc},
    time::Duration,
};

use bevy::prelude::Resource;
use crosswinds_protocol::accounts::{
    AccountError, AccountSession, PlayerProfile, RenameProfile, SessionRequest,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::campaign_api;

pub(crate) enum Action {
    SignIn {
        email: String,
        password: String,
        claim: bool,
    },
    Register {
        email: String,
        password: String,
        claim: bool,
    },
    Recover {
        email: String,
    },
    Rename(String),
    SignOut,
}

enum Update {
    SignedIn(AccountSession),
    Renamed(PlayerProfile),
    SignedOut,
    RecoverySent,
}

#[derive(Resource, Default)]
pub(crate) struct Identity {
    session: Option<AccountSession>,
    pending: Option<Mutex<mpsc::Receiver<Result<Update, String>>>>,
    pub(crate) opened: bool,
    pub(crate) notice: String,
}

impl Identity {
    pub(crate) fn required() -> bool {
        std::env::var_os("CROSSWINDS_PLAYFAB_TITLE_ID").is_some()
    }

    pub(crate) fn token(&self) -> Option<&str> {
        self.session
            .as_ref()
            .map(|session| session.access_token.as_str())
    }

    pub(crate) fn profile(&self) -> Option<&PlayerProfile> {
        self.session.as_ref().map(|session| &session.player)
    }

    pub(crate) fn visible(&self) -> bool {
        Self::required() && (self.session.is_none() || self.opened)
    }

    pub(crate) fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub(crate) fn expire(&mut self) {
        self.session = None;
        self.opened = false;
        self.notice = "Your Campaign session expired. Sign in again.".into();
    }

    pub(crate) fn start(&mut self, action: Action) {
        if self.busy() {
            return;
        }
        let token = self.token().map(str::to_owned);
        let (sender, receiver) = mpsc::channel();
        self.pending = Some(Mutex::new(receiver));
        self.notice = "Contacting Campaign accounts…".into();
        std::thread::spawn(move || {
            let result = AccountClient::configured().and_then(|client| client.run(action, token));
            let _ = sender.send(result);
        });
    }

    pub(crate) fn poll(&mut self) {
        let Some(receiver) = &mut self.pending else {
            return;
        };
        let result = match receiver.get_mut().expect("account receiver").try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("Campaign account request stopped.".into())
            }
        };
        self.pending = None;
        self.notice.clear();
        match result {
            Ok(Update::SignedIn(session)) => {
                self.session = Some(session);
                self.opened = false;
            }
            Ok(Update::Renamed(profile)) => {
                if let Some(session) = &mut self.session {
                    session.player = profile;
                }
                self.notice = "Display name updated.".into();
            }
            Ok(Update::SignedOut) => {
                self.session = None;
                self.opened = false;
            }
            Ok(Update::RecoverySent) => {
                self.notice = "Check your inbox for recovery instructions.".into();
            }
            Err(message) => self.notice = message,
        }
    }
}

struct AccountClient {
    title: String,
    endpoint: String,
    agent: ureq::Agent,
}

#[derive(Deserialize)]
struct PlayFabReply {
    data: Option<PlayFabData>,
    error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PlayFabData {
    session_ticket: Option<String>,
}

impl AccountClient {
    fn configured() -> Result<Self, String> {
        let title = std::env::var("CROSSWINDS_PLAYFAB_TITLE_ID").unwrap_or_default();
        if !valid_title(&title) {
            return Err("Campaign needs a valid PlayFab title ID.".into());
        }
        let endpoint = campaign_api::matchmaker_endpoint()?
            .ok_or_else(|| "Campaign matchmaking is unavailable.".to_owned())?;
        Ok(Self {
            title,
            endpoint,
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(6)))
                .max_redirects(0)
                .http_status_as_error(false)
                .build()
                .into(),
        })
    }

    fn playfab(&self, operation: &str, data: Value) -> Result<PlayFabData, String> {
        let mut response = self
            .agent
            .post(format!(
                "https://{}.playfabapi.com/Client/{operation}",
                self.title
            ))
            .send_json(data)
            .map_err(|_| "Could not reach PlayFab. Try again.".to_owned())?;
        let status = response.status();
        let reply: PlayFabReply = response
            .body_mut()
            .with_config()
            .limit(64 * 1024)
            .read_json()
            .map_err(|_| "PlayFab returned an invalid response.".to_owned())?;
        if status.is_success()
            && let Some(data) = reply.data
        {
            return Ok(data);
        }
        Err(provider_message(reply.error.as_deref()).into())
    }

    fn run(&self, action: Action, token: Option<String>) -> Result<Update, String> {
        match action {
            Action::SignIn {
                email,
                password,
                claim,
            } => self.sign_in(email, password, claim, false),
            Action::Register {
                email,
                password,
                claim,
            } => self.sign_in(email, password, claim, true),
            Action::Recover { email } => {
                self.playfab(
                    "SendAccountRecoveryEmail",
                    json!({"TitleId": self.title, "Email": email.trim()}),
                )?;
                Ok(Update::RecoverySent)
            }
            Action::Rename(display_name) => {
                let token = token.ok_or_else(|| "Sign in to Campaign again.".to_owned())?;
                let response = self
                    .agent
                    .patch(format!("{}/v1/me", self.endpoint))
                    .header("Authorization", format!("Bearer {token}"))
                    .send_json(RenameProfile { display_name })
                    .map_err(|_| "Could not reach Campaign accounts.".to_owned())?;
                decode(response).map(Update::Renamed)
            }
            Action::SignOut => {
                let token = token.ok_or_else(|| "Sign in to Campaign again.".to_owned())?;
                let response = self
                    .agent
                    .delete(format!("{}/v1/auth/session", self.endpoint))
                    .header("Authorization", format!("Bearer {token}"))
                    .call()
                    .map_err(|_| "Could not reach Campaign accounts.".to_owned())?;
                if response.status().is_success() || response.status() == 401 {
                    Ok(Update::SignedOut)
                } else {
                    Err(account_failure(response))
                }
            }
        }
    }

    fn sign_in(
        &self,
        email: String,
        password: String,
        claim: bool,
        register: bool,
    ) -> Result<Update, String> {
        let mut data = json!({"TitleId": self.title, "Email": email.trim(), "Password": password});
        let operation = if register {
            data["RequireBothUsernameAndEmail"] = false.into();
            "RegisterPlayFabUser"
        } else {
            "LoginWithEmailAddress"
        };
        let ticket = self
            .playfab(operation, data)?
            .session_ticket
            .ok_or_else(|| "PlayFab did not return a sign-in ticket.".to_owned())?;
        self.exchange(ticket, claim)
    }

    fn exchange(&self, ticket: String, claim: bool) -> Result<Update, String> {
        let legacy_credential = if claim {
            Some(
                campaign_api::existing_credential()
                    .map_err(|_| "Could not read the existing Campaign installation.".to_owned())?
                    .ok_or_else(|| {
                        "This installation has no existing Campaign credential.".to_owned()
                    })?
                    .to_string(),
            )
        } else {
            None
        };
        let response = self
            .agent
            .post(format!("{}/v1/auth/session", self.endpoint))
            .send_json(SessionRequest {
                playfab_session_ticket: ticket,
                legacy_credential,
            })
            .map_err(|_| "Could not reach Campaign accounts.".to_owned())?;
        decode(response).map(Update::SignedIn)
    }
}

fn valid_title(title: &str) -> bool {
    (1..=16).contains(&title.len()) && title.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn decode<T: serde::de::DeserializeOwned>(
    mut response: ureq::http::Response<ureq::Body>,
) -> Result<T, String> {
    if !response.status().is_success() {
        return Err(account_failure(response));
    }
    response
        .body_mut()
        .with_config()
        .limit(16 * 1024)
        .read_json()
        .map_err(|_| "Campaign accounts returned an invalid response.".into())
}

fn account_failure(mut response: ureq::http::Response<ureq::Body>) -> String {
    response
        .body_mut()
        .with_config()
        .limit(16 * 1024)
        .read_json::<AccountError>()
        .map_or_else(
            |_| "Campaign account request failed.".into(),
            |error| error.message,
        )
}

fn provider_message(code: Option<&str>) -> &'static str {
    match code {
        Some("EmailAddressNotAvailable" | "EmailAlreadyExists") => {
            "That email is already registered. Sign in or recover your account."
        }
        Some(
            "InvalidEmailAddress"
            | "InvalidPassword"
            | "InvalidEmailOrPassword"
            | "AccountNotFound",
        ) => "Check your email and password.",
        Some("APIClientRequestRateLimitExceeded") => "Too many requests. Try again shortly.",
        _ => "PlayFab could not complete the request. Try again.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_title_cannot_change_the_playfab_host() {
        assert!(valid_title("A0B42"));
        for invalid in ["", "evil.com", "foo/bar", "bad@title", "not-a-title"] {
            assert!(!valid_title(invalid));
        }
    }

    #[test]
    fn identity_expires_without_retaining_credentials() {
        let mut identity = Identity {
            session: Some(AccountSession {
                access_token: "token".into(),
                expires_at: "2026-12-06T12:00:00Z".into(),
                player: PlayerProfile::new("player".into(), "Gale".into(), 42),
            }),
            opened: true,
            ..Default::default()
        };
        assert_eq!(identity.token(), Some("token"));
        identity.expire();
        assert!(identity.token().is_none());
        assert!(identity.profile().is_none());
        assert!(!identity.opened);
    }
}
