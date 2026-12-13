use std::{
    sync::{Mutex, mpsc},
    time::Duration,
};

use bevy::{
    log::{info, warn},
    prelude::Resource,
};
use crosswinds_protocol::accounts::{
    AccountError, AccountSession, PlayerProfile, RenameProfile, SessionRequest,
};
use gotel::{opentelemetry::Context, process::Span, tracers::ureq::inject};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::campaign_api;

const _: () = assert!(
    (log::STATIC_MAX_LEVEL as usize) <= (log::LevelFilter::Debug as usize),
    "raw HTTP wire logging must stay disabled for Campaign credentials",
);

#[cfg(feature = "steam")]
mod steam;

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
    #[cfg(feature = "steam")]
    SteamSignIn {
        create: bool,
        claim: bool,
    },
    #[cfg(feature = "steam")]
    LinkSteam {
        email: String,
        password: String,
        claim: bool,
    },
    #[cfg(feature = "steam")]
    AddStandalone {
        email: String,
        password: String,
    },
}

enum Update {
    SignedIn(AccountSession),
    Renamed(PlayerProfile),
    SignedOut,
    RecoverySent,
    #[cfg(feature = "steam")]
    SteamUnlinked,
    #[cfg(feature = "steam")]
    SteamSignedIn(AccountSession, String),
    #[cfg(feature = "steam")]
    StandaloneAdded,
}

struct AccountResponse {
    result: Result<Update, String>,
    context: Context,
}

#[derive(Resource, Default)]
pub(crate) struct Identity {
    session: Option<AccountSession>,
    pending: Option<Mutex<mpsc::Receiver<AccountResponse>>>,
    pub(crate) opened: bool,
    pub(crate) notice: String,
    #[cfg(feature = "steam")]
    pub(crate) steam_unlinked: bool,
    #[cfg(feature = "steam")]
    steam_session_ticket: Option<String>,
}

impl Identity {
    #[cfg(test)]
    pub(crate) fn with_test_session(session: AccountSession) -> Self {
        Self {
            session: Some(session),
            ..Self::default()
        }
    }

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

    #[cfg(feature = "steam")]
    pub(crate) fn can_add_standalone(&self) -> bool {
        self.steam_session_ticket.is_some()
    }

    pub(crate) fn expire(&mut self) {
        if self.session.take().is_some() {
            info!(name: "account.session_expired", "Campaign session expired");
        }
        self.opened = false;
        #[cfg(feature = "steam")]
        {
            self.steam_session_ticket = None;
            self.steam_unlinked = false;
        }
        self.notice = "Your Campaign session expired. Sign in again.".into();
    }

    pub(crate) fn start(&mut self, action: Action) {
        if self.busy() {
            return;
        }
        let token = self.token().map(str::to_owned);
        #[cfg(feature = "steam")]
        let steam_session_ticket = if matches!(action, Action::AddStandalone { .. }) {
            self.steam_session_ticket.clone()
        } else {
            None
        };
        let request = Span::start("account.client_request");
        request.attribute(
            "account.action",
            match &action {
                Action::SignIn { .. } => "sign_in",
                Action::Register { .. } => "register",
                Action::Recover { .. } => "recover",
                Action::Rename(_) => "rename",
                Action::SignOut => "sign_out",
                #[cfg(feature = "steam")]
                Action::SteamSignIn { .. } => "steam_sign_in",
                #[cfg(feature = "steam")]
                Action::LinkSteam { .. } => "link_steam",
                #[cfg(feature = "steam")]
                Action::AddStandalone { .. } => "add_standalone",
            },
        );
        let (sender, receiver) = mpsc::channel();
        self.pending = Some(Mutex::new(receiver));
        self.notice = "Contacting Campaign accounts…".into();
        std::thread::spawn(move || {
            let result = {
                let _context = request.context().attach();
                AccountClient::configured().and_then(|client| {
                    client.run(
                        action,
                        token,
                        #[cfg(feature = "steam")]
                        steam_session_ticket,
                    )
                })
            };
            let failed = result.is_err();
            if sender
                .send(AccountResponse {
                    result,
                    context: request.context(),
                })
                .is_ok()
            {
                if failed {
                    let _context = request.context().attach();
                    warn!(name: "account.client_request_failed", "Campaign account request failed");
                }
                request.finish(if failed { "failed" } else { "completed" }, None);
            }
        });
    }

    pub(crate) fn poll(&mut self) {
        let Some(receiver) = &mut self.pending else {
            return;
        };
        let response = match receiver.get_mut().expect("account receiver").try_recv() {
            Ok(response) => response,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                warn!(name: "account.worker_stopped", "Campaign account worker stopped before responding");
                AccountResponse {
                    result: Err("Campaign account request stopped.".into()),
                    context: Context::current(),
                }
            }
        };
        self.pending = None;
        self.notice.clear();
        let _context = response.context.attach();
        match response.result {
            Ok(Update::SignedIn(session)) => {
                info!(name: "account.signed_in", "Campaign sign-in completed");
                self.session = Some(session);
                self.opened = false;
                #[cfg(feature = "steam")]
                {
                    self.steam_session_ticket = None;
                    self.steam_unlinked = false;
                }
            }
            Ok(Update::Renamed(profile)) => {
                if let Some(session) = &mut self.session {
                    session.player = profile;
                    info!(name: "account.profile_updated", "Campaign profile updated locally");
                }
                self.notice = "Display name updated.".into();
            }
            Ok(Update::SignedOut) => {
                info!(name: "account.signed_out", "Campaign sign-out completed");
                self.session = None;
                self.opened = false;
                #[cfg(feature = "steam")]
                {
                    self.steam_session_ticket = None;
                    self.steam_unlinked = false;
                }
            }
            Ok(Update::RecoverySent) => {
                info!(name: "account.recovery_requested", "Campaign account recovery request completed");
                self.notice = "Check your inbox for recovery instructions.".into();
            }
            #[cfg(feature = "steam")]
            Ok(Update::SteamUnlinked) => {
                self.steam_unlinked = true;
                self.notice =
                    "Link an existing Crosswinds account or create one with Steam.".into();
            }
            #[cfg(feature = "steam")]
            Ok(Update::SteamSignedIn(session, ticket)) => {
                self.session = Some(session);
                self.steam_session_ticket = Some(ticket);
                self.steam_unlinked = false;
                self.opened = false;
            }
            #[cfg(feature = "steam")]
            Ok(Update::StandaloneAdded) => {
                self.steam_session_ticket = None;
                self.notice = "You can now sign in with your email and password.".into();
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

enum ProviderFailure {
    Transport,
    Response,
    Rejected(Option<String>),
}

impl ProviderFailure {
    fn message(self) -> String {
        match self {
            Self::Transport => "Could not reach PlayFab. Try again.",
            Self::Response => "PlayFab returned an invalid response.",
            Self::Rejected(code) => provider_message(code.as_deref()),
        }
        .into()
    }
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
        self.provider_request(operation, data, None)
            .map_err(ProviderFailure::message)
    }

    fn provider_request(
        &self,
        operation: &str,
        data: Value,
        ticket: Option<&str>,
    ) -> Result<PlayFabData, ProviderFailure> {
        let mut request = self.agent.post(format!(
            "https://{}.playfabapi.com/Client/{operation}",
            self.title
        ));
        if let Some(ticket) = ticket {
            request = request.header("X-Authorization", ticket);
        }
        let mut response = request
            .send_json(data)
            .map_err(|_| ProviderFailure::Transport)?;
        let status = response.status();
        let reply: PlayFabReply = response
            .body_mut()
            .with_config()
            .limit(64 * 1024)
            .read_json()
            .map_err(|_| ProviderFailure::Response)?;
        if status.is_success()
            && let Some(data) = reply.data
        {
            return Ok(data);
        }
        Err(ProviderFailure::Rejected(reply.error))
    }

    fn run(
        &self,
        action: Action,
        token: Option<String>,
        #[cfg(feature = "steam")] steam_session_ticket: Option<String>,
    ) -> Result<Update, String> {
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
                let response = inject(
                    self.agent.patch(format!("{}/v1/me", self.endpoint)),
                    &Context::current(),
                )
                .header("Authorization", format!("Bearer {token}"))
                .send_json(RenameProfile { display_name })
                .map_err(|_| "Could not reach Campaign accounts.".to_owned())?;
                decode(response).map(Update::Renamed)
            }
            Action::SignOut => {
                let token = token.ok_or_else(|| "Sign in to Campaign again.".to_owned())?;
                self.revoke_session(&token)?;
                Ok(Update::SignedOut)
            }
            #[cfg(feature = "steam")]
            Action::SteamSignIn { create, claim } => self.steam_sign_in(create, claim),
            #[cfg(feature = "steam")]
            Action::LinkSteam {
                email,
                password,
                claim,
            } => self.link_steam(&email, &password, claim),
            #[cfg(feature = "steam")]
            Action::AddStandalone { email, password } => {
                let ticket = steam_session_ticket
                    .ok_or_else(|| "Sign in with Steam to add an email address.".to_owned())?;
                self.add_standalone(&email, &password, &ticket)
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
        let ticket = self.email_ticket(&email, &password, register)?;
        self.exchange(ticket, requested_claim(claim)?)
            .map(Update::SignedIn)
    }

    fn email_ticket(&self, email: &str, password: &str, register: bool) -> Result<String, String> {
        let mut data = json!({"TitleId": self.title, "Email": email.trim(), "Password": password});
        let operation = if register {
            data["RequireBothUsernameAndEmail"] = false.into();
            "RegisterPlayFabUser"
        } else {
            "LoginWithEmailAddress"
        };
        self.playfab(operation, data)?.ticket()
    }

    fn exchange(
        &self,
        ticket: String,
        legacy_credential: Option<String>,
    ) -> Result<AccountSession, String> {
        let response = inject(
            self.agent
                .post(format!("{}/v1/auth/session", self.endpoint)),
            &Context::current(),
        )
        .send_json(SessionRequest {
            playfab_session_ticket: ticket,
            legacy_credential,
        })
        .map_err(|_| "Could not reach Campaign accounts.".to_owned())?;
        decode(response)
    }

    fn revoke_session(&self, token: &str) -> Result<(), String> {
        let response = inject(
            self.agent
                .delete(format!("{}/v1/auth/session", self.endpoint)),
            &Context::current(),
        )
        .header("Authorization", format!("Bearer {token}"))
        .call()
        .map_err(|_| "Could not reach Campaign accounts.".to_owned())?;
        if response.status().is_success() || response.status() == 401 {
            Ok(())
        } else {
            Err(account_failure(response))
        }
    }
}

fn requested_claim(claim: bool) -> Result<Option<String>, String> {
    if !claim {
        return Ok(None);
    }
    let credential = campaign_api::existing_credential()
        .map_err(|_| "Could not read the existing Campaign installation.".to_owned())?
        .ok_or_else(|| "This installation has no existing Campaign credential.".to_owned())?;
    Ok(Some(credential.to_string()))
}

impl PlayFabData {
    fn ticket(self) -> Result<String, String> {
        self.session_ticket
            .filter(|ticket| !ticket.is_empty())
            .ok_or_else(|| "PlayFab did not return a sign-in ticket.".to_owned())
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
