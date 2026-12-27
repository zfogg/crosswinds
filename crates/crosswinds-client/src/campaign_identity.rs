use std::{
    sync::{Arc, Mutex, mpsc},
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

use crate::{campaign_api, menu::Screen};

const _: () = assert!(
    (log::STATIC_MAX_LEVEL as usize) <= (log::LevelFilter::Debug as usize),
    "raw HTTP wire logging must stay disabled for Campaign credentials",
);

const KEYRING_SERVICE: &str = "crosswinds";

pub(crate) trait SessionStore: Send + Sync {
    fn load(&self, endpoint: &str) -> Result<Option<String>, ()>;
    fn save(&self, endpoint: &str, token: &str) -> Result<(), ()>;
    fn clear(&self, endpoint: &str) -> Result<(), ()>;
}

struct KeyringSessionStore;

impl KeyringSessionStore {
    fn entry(endpoint: &str) -> Result<keyring::Entry, keyring::Error> {
        keyring::Entry::new(KEYRING_SERVICE, &format!("session:{endpoint}"))
    }
}

impl SessionStore for KeyringSessionStore {
    fn load(&self, endpoint: &str) -> Result<Option<String>, ()> {
        let entry = Self::entry(endpoint).map_err(|_| ())?;
        match entry.get_password() {
            Ok(token) if !token.trim().is_empty() => Ok(Some(token)),
            Ok(_) | Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(()),
        }
    }

    fn save(&self, endpoint: &str, token: &str) -> Result<(), ()> {
        let entry = Self::entry(endpoint).map_err(|_| ())?;
        entry.set_password(token).map_err(|_| ())
    }

    fn clear(&self, endpoint: &str) -> Result<(), ()> {
        let entry = Self::entry(endpoint).map_err(|_| ())?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(()),
        }
    }
}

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

enum RestoreOutcome {
    Restored(AccountSession),
    Expired,
    Failed,
    None,
}

struct RestoreResponse {
    outcome: RestoreOutcome,
    context: Context,
}

#[derive(Resource)]
pub(crate) struct Identity {
    session: Option<AccountSession>,
    pending: Option<Mutex<mpsc::Receiver<AccountResponse>>>,
    restore_pending: Option<Mutex<mpsc::Receiver<RestoreResponse>>>,
    restore_started: bool,
    store: Arc<dyn SessionStore>,
    pub(crate) opened: bool,
    pub(crate) confirm_logout: bool,
    pub(crate) notice: String,
    #[cfg(feature = "steam")]
    pub(crate) steam_unlinked: bool,
    #[cfg(feature = "steam")]
    steam_session_ticket: Option<String>,
}

impl Default for Identity {
    fn default() -> Self {
        Self {
            session: None,
            pending: None,
            restore_pending: None,
            restore_started: false,
            store: Arc::new(KeyringSessionStore),
            opened: false,
            confirm_logout: false,
            notice: String::new(),
            #[cfg(feature = "steam")]
            steam_unlinked: false,
            #[cfg(feature = "steam")]
            steam_session_ticket: None,
        }
    }
}

impl Identity {
    #[cfg(test)]
    pub(crate) fn with_test_session(session: AccountSession) -> Self {
        Self {
            session: Some(session),
            restore_started: true,
            ..Self::default()
        }
    }

    pub(crate) fn signed_in(&self) -> bool {
        self.session.is_some()
    }

    pub(crate) fn configuration_error() -> Option<String> {
        let title = std::env::var("CROSSWINDS_PLAYFAB_TITLE_ID").unwrap_or_default();
        let has_title = valid_title(&title);
        let endpoint = campaign_api::matchmaker_endpoint();
        match (has_title, endpoint) {
            (true, Ok(Some(_))) => None,
            (_, Err(error)) => Some(error),
            (false, Ok(None)) => Some(
                "Sign-in is not configured. Set CROSSWINDS_PLAYFAB_TITLE_ID and CROSSWINDS_MATCHMAKER."
                    .into(),
            ),
            (false, Ok(Some(_))) => {
                Some("Sign-in is not configured. Set a valid CROSSWINDS_PLAYFAB_TITLE_ID.".into())
            }
            (true, Ok(None)) => {
                Some("Sign-in is not configured. Set CROSSWINDS_MATCHMAKER.".into())
            }
        }
    }

    pub(crate) fn token(&self) -> Option<&str> {
        self.session
            .as_ref()
            .map(|session| session.access_token.as_str())
    }

    pub(crate) fn profile(&self) -> Option<&PlayerProfile> {
        self.session.as_ref().map(|session| &session.player)
    }

    pub(crate) fn open(&mut self) {
        self.opened = true;
        self.confirm_logout = false;
        self.notice.clear();
    }

    pub(crate) fn close(&mut self) {
        self.opened = false;
    }

    pub(crate) fn visible_on(&self, screen: Screen) -> bool {
        match screen {
            Screen::Title => self.opened,
            Screen::CampaignQueue => self.opened || !self.signed_in(),
            _ => false,
        }
    }

    pub(crate) fn busy(&self) -> bool {
        self.pending.is_some()
    }

    #[cfg(feature = "steam")]
    pub(crate) fn can_add_standalone(&self) -> bool {
        self.steam_session_ticket.is_some()
    }

    pub(crate) fn restore_saved_session(&mut self) {
        if self.restore_started || self.signed_in() {
            return;
        }
        self.restore_started = true;
        let Ok(Some(endpoint)) = campaign_api::matchmaker_endpoint() else {
            return;
        };
        self.start_restore(endpoint);
    }

    fn start_restore(&mut self, endpoint: String) {
        let store = Arc::clone(&self.store);
        let (sender, receiver) = mpsc::channel();
        self.restore_pending = Some(Mutex::new(receiver));
        std::thread::spawn(move || {
            let response = restore_from_store(&*store, &endpoint);
            let _ = sender.send(response);
        });
    }

    pub(crate) fn expire(&mut self) {
        if self.session.take().is_some() {
            info!(name: "account.session_expired", "Campaign session expired");
        }
        self.opened = false;
        self.confirm_logout = false;
        #[cfg(feature = "steam")]
        {
            self.steam_session_ticket = None;
            self.steam_unlinked = false;
        }
        if let Ok(Some(endpoint)) = campaign_api::matchmaker_endpoint() {
            let store = Arc::clone(&self.store);
            std::thread::spawn(move || {
                if store.clear(&endpoint).is_err() {
                    warn!(
                        name: "account.secret_store_unavailable",
                        "Could not clear expired session from OS credential store"
                    );
                }
            });
        }
        self.notice = "Your Campaign session expired. Log in again.".into();
    }

    pub(crate) fn start(&mut self, action: Action) {
        if self.busy() {
            return;
        }
        let token = self.token().map(str::to_owned);
        let store = Arc::clone(&self.store);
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
        self.notice = "Contacting Crosswinds accounts…".into();
        std::thread::spawn(move || {
            let result = {
                let _context = request.context().attach();
                run_action(
                    action,
                    token,
                    &*store,
                    #[cfg(feature = "steam")]
                    steam_session_ticket,
                )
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
        if let Some(receiver) = &mut self.restore_pending {
            match receiver.get_mut().expect("restore receiver").try_recv() {
                Ok(response) => {
                    self.restore_pending = None;
                    let _context = response.context.attach();
                    match response.outcome {
                        RestoreOutcome::Restored(session) => {
                            if self.session.is_none() {
                                info!(
                                    name: "account.session_restored",
                                    "Restored saved Campaign session"
                                );
                                self.session = Some(session);
                            }
                        }
                        RestoreOutcome::Expired => {
                            info!(
                                name: "account.session_restore_expired",
                                "Saved Campaign session expired"
                            );
                        }
                        RestoreOutcome::Failed => {
                            warn!(
                                name: "account.session_restore_failed",
                                "Could not restore saved Campaign session"
                            );
                        }
                        RestoreOutcome::None => {}
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.restore_pending = None;
                }
            }
        }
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
                self.confirm_logout = false;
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
                self.confirm_logout = false;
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
                self.confirm_logout = false;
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

fn http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(6)))
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .into()
}

fn restore_from_store(store: &dyn SessionStore, endpoint: &str) -> RestoreResponse {
    let token = match store.load(endpoint) {
        Ok(Some(token)) => token,
        Ok(None) => {
            return RestoreResponse {
                outcome: RestoreOutcome::None,
                context: Context::current(),
            };
        }
        Err(()) => {
            warn!(
                name: "account.secret_store_unavailable",
                "Could not access OS credential store for saved session"
            );
            return RestoreResponse {
                outcome: RestoreOutcome::None,
                context: Context::current(),
            };
        }
    };
    let span = Span::start("account.session_restore");
    let context = span.context();
    let agent = http_agent();
    let response = inject(agent.get(format!("{endpoint}/v1/me")), &context)
        .header("Authorization", format!("Bearer {token}"))
        .call();
    let (outcome, span_outcome, span_error) = match response {
        Ok(mut response) if response.status().is_success() => {
            match response
                .body_mut()
                .with_config()
                .limit(16 * 1024)
                .read_json::<PlayerProfile>()
            {
                Ok(player) => (
                    RestoreOutcome::Restored(AccountSession {
                        access_token: token,
                        expires_at: String::new(),
                        player,
                    }),
                    "restored",
                    None,
                ),
                Err(_) => (RestoreOutcome::Failed, "failed", Some("http.body")),
            }
        }
        Ok(response) if response.status() == 401 => {
            if store.clear(endpoint).is_err() {
                let _guard = context.clone().attach();
                warn!(
                    name: "account.secret_store_unavailable",
                    "Could not clear expired session from OS credential store"
                );
            }
            (RestoreOutcome::Expired, "expired", None)
        }
        Ok(_) => (RestoreOutcome::Failed, "failed", Some("http.status")),
        Err(_) => (RestoreOutcome::Failed, "failed", Some("http.transport")),
    };
    span.finish(span_outcome, span_error);
    RestoreResponse { outcome, context }
}

fn run_action(
    action: Action,
    token: Option<String>,
    store: &dyn SessionStore,
    #[cfg(feature = "steam")] steam_session_ticket: Option<String>,
) -> Result<Update, String> {
    match action {
        Action::SignOut => {
            if let Ok(Some(endpoint)) = campaign_api::matchmaker_endpoint() {
                if let Some(token) = token.as_deref() {
                    let client = AccountClient::for_endpoint(endpoint.clone());
                    if client.revoke_session(token).is_err() {
                        warn!(
                            name: "account.session_revoke_failed",
                            "Could not reach matchmaker while revoking session; signing out locally"
                        );
                    }
                }
                if store.clear(&endpoint).is_err() {
                    warn!(
                        name: "account.secret_store_unavailable",
                        "Could not remove session from OS credential store"
                    );
                }
            }
            Ok(Update::SignedOut)
        }
        Action::Rename(display_name) => {
            let endpoint = campaign_api::matchmaker_endpoint()?
                .ok_or_else(|| "Crosswinds matchmaking is unavailable.".to_owned())?;
            let token =
                token.ok_or_else(|| "Log in again to update your display name.".to_owned())?;
            let client = AccountClient::for_endpoint(endpoint);
            let response = inject(
                client.agent.patch(format!("{}/v1/me", client.endpoint)),
                &Context::current(),
            )
            .header("Authorization", format!("Bearer {token}"))
            .send_json(RenameProfile { display_name })
            .map_err(|_| "Could not reach Crosswinds accounts.".to_owned())?;
            decode(response).map(Update::Renamed)
        }
        other => {
            let client = AccountClient::configured()?;
            let update = client.run(
                other,
                token,
                #[cfg(feature = "steam")]
                steam_session_ticket,
            )?;
            let new_token = match &update {
                Update::SignedIn(session) => Some(session.access_token.as_str()),
                #[cfg(feature = "steam")]
                Update::SteamSignedIn(session, _) => Some(session.access_token.as_str()),
                _ => None,
            };
            if let Some(token) = new_token
                && store.save(&client.endpoint, token).is_err()
            {
                warn!(
                    name: "account.secret_store_unavailable",
                    "Could not persist session token in OS credential store"
                );
            }
            Ok(update)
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
    fn for_endpoint(endpoint: String) -> Self {
        Self {
            title: String::new(),
            endpoint,
            agent: http_agent(),
        }
    }

    fn configured() -> Result<Self, String> {
        if let Some(error) = Identity::configuration_error() {
            return Err(error);
        }
        let title = std::env::var("CROSSWINDS_PLAYFAB_TITLE_ID").unwrap_or_default();
        let endpoint = campaign_api::matchmaker_endpoint()?
            .ok_or_else(|| "Crosswinds matchmaking is unavailable.".to_owned())?;
        Ok(Self {
            title,
            endpoint,
            agent: http_agent(),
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
    use std::{
        collections::HashMap,
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
    };

    use super::*;

    #[derive(Default)]
    struct MemorySessionStore {
        tokens: Mutex<HashMap<String, String>>,
    }

    impl SessionStore for MemorySessionStore {
        fn load(&self, endpoint: &str) -> Result<Option<String>, ()> {
            Ok(self.tokens.lock().unwrap().get(endpoint).cloned())
        }

        fn save(&self, endpoint: &str, token: &str) -> Result<(), ()> {
            self.tokens
                .lock()
                .unwrap()
                .insert(endpoint.to_owned(), token.to_owned());
            Ok(())
        }

        fn clear(&self, endpoint: &str) -> Result<(), ()> {
            self.tokens.lock().unwrap().remove(endpoint);
            Ok(())
        }
    }

    fn serve_me(status: &'static str, body: String) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let handle = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&mut socket);
            let mut headers = String::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
                headers.push_str(&line);
            }
            write!(
                socket,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            headers
        });
        (endpoint, handle)
    }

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

    #[test]
    fn restore_from_store_restores_valid_profile() {
        let profile = PlayerProfile::new("player-1".into(), "Gale".into(), 42);
        let (endpoint, server) = serve_me("200 OK", serde_json::to_string(&profile).unwrap());
        let store = MemorySessionStore::default();
        store.save(&endpoint, "secret-token").unwrap();

        let response = restore_from_store(&store, &endpoint);
        let headers = server.join().unwrap();
        assert!(
            headers
                .to_ascii_lowercase()
                .contains("authorization: bearer secret-token")
        );
        match response.outcome {
            RestoreOutcome::Restored(session) => {
                assert_eq!(session.access_token, "secret-token");
                assert_eq!(session.player, profile);
            }
            _ => panic!("expected restored session"),
        }
        assert_eq!(
            store.load(&endpoint).unwrap().as_deref(),
            Some("secret-token")
        );
    }

    #[test]
    fn restore_from_store_clears_expired_token_on_401() {
        let (endpoint, server) = serve_me(
            "401 Unauthorized",
            r#"{"code":"invalid_session","message":"expired"}"#.into(),
        );
        let store = MemorySessionStore::default();
        store.save(&endpoint, "expired-token").unwrap();

        let response = restore_from_store(&store, &endpoint);
        server.join().unwrap();
        assert!(matches!(response.outcome, RestoreOutcome::Expired));
        assert!(store.load(&endpoint).unwrap().is_none());
    }

    #[test]
    fn restore_from_store_preserves_token_on_server_error() {
        let (endpoint, server) = serve_me("503 Service Unavailable", "{}".into());
        let store = MemorySessionStore::default();
        store.save(&endpoint, "kept-token").unwrap();

        let response = restore_from_store(&store, &endpoint);
        server.join().unwrap();
        assert!(matches!(response.outcome, RestoreOutcome::Failed));
        assert_eq!(
            store.load(&endpoint).unwrap().as_deref(),
            Some("kept-token")
        );
    }
}
