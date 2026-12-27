use std::{
    sync::{Arc, Mutex, PoisonError, mpsc},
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
const RELEASE_UNAVAILABLE_MESSAGE: &str = "Online services are unavailable in this build.";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum AuthStatus {
    #[default]
    SignedOut,
    Restoring,
    Offline,
    SignedIn,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StoreError {
    Unavailable,
    Failed,
}

pub(crate) trait SessionStore: Send + Sync {
    fn load(&self, endpoint: &str) -> Result<Option<String>, StoreError>;
    fn save(&self, endpoint: &str, token: &str) -> Result<(), StoreError>;
    fn clear(&self, endpoint: &str) -> Result<(), StoreError>;
    fn clear_if_matches(&self, endpoint: &str, expected_token: &str) -> Result<(), StoreError> {
        match self.load(endpoint)? {
            Some(current) if current == expected_token => self.clear(endpoint),
            _ => Ok(()),
        }
    }
}

#[derive(Clone)]
struct SessionStoreGuard {
    inner: Arc<SessionStoreInner>,
}

struct SessionStoreInner {
    store: Arc<dyn SessionStore>,
    generation: Mutex<u64>,
}

impl SessionStoreGuard {
    fn new(store: Arc<dyn SessionStore>) -> Self {
        Self {
            inner: Arc::new(SessionStoreInner {
                store,
                generation: Mutex::new(0),
            }),
        }
    }

    fn generation(&self) -> u64 {
        *self
            .inner
            .generation
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn advance_generation(&self) -> u64 {
        let mut generation = self
            .inner
            .generation
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *generation = generation.wrapping_add(1);
        *generation
    }

    fn load(&self, endpoint: &str) -> Result<Option<String>, StoreError> {
        let _guard = self
            .inner
            .generation
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.inner.store.load(endpoint)
    }

    fn save_if_generation(
        &self,
        endpoint: &str,
        token: &str,
        expected_generation: u64,
    ) -> Result<bool, StoreError> {
        let mut generation = self
            .inner
            .generation
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if *generation != expected_generation {
            return Ok(false);
        }
        self.inner.store.save(endpoint, token)?;
        *generation = generation.wrapping_add(1);
        Ok(true)
    }

    fn clear_if_matches(
        &self,
        endpoint: &str,
        expected_token: &str,
        expected_generation: u64,
    ) -> Result<(), StoreError> {
        let generation = self
            .inner
            .generation
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if *generation != expected_generation {
            return Ok(());
        }
        self.inner.store.clear_if_matches(endpoint, expected_token)
    }

    fn clear_if_generation(
        &self,
        endpoint: &str,
        expected_generation: u64,
    ) -> Result<(), StoreError> {
        let generation = self
            .inner
            .generation
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if *generation != expected_generation {
            return Ok(());
        }
        self.inner.store.clear(endpoint)
    }
}

struct KeyringSessionStore;

impl KeyringSessionStore {
    fn entry(endpoint: &str) -> Result<keyring::Entry, StoreError> {
        keyring::Entry::new(KEYRING_SERVICE, &format!("session:{endpoint}"))
            .map_err(map_keyring_error)
    }
}

fn map_keyring_error(error: keyring::Error) -> StoreError {
    match error {
        keyring::Error::NoDefaultStore
        | keyring::Error::NoStorageAccess(_)
        | keyring::Error::PlatformFailure(_)
        | keyring::Error::NotSupportedByStore(_) => StoreError::Unavailable,
        _ => StoreError::Failed,
    }
}

fn log_store_error(error: StoreError, message: &'static str) {
    match error {
        StoreError::Unavailable => {
            warn!(name: "account.secret_store_unavailable", "{message}");
        }
        StoreError::Failed => {
            warn!(name: "account.secret_store_failed", "{message}");
        }
    }
}

impl SessionStore for KeyringSessionStore {
    fn load(&self, endpoint: &str) -> Result<Option<String>, StoreError> {
        let entry = Self::entry(endpoint)?;
        match entry.get_password() {
            Ok(token) if !token.trim().is_empty() => Ok(Some(token)),
            Ok(_) | Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(map_keyring_error(error)),
        }
    }

    fn save(&self, endpoint: &str, token: &str) -> Result<(), StoreError> {
        let entry = Self::entry(endpoint)?;
        entry.set_password(token).map_err(map_keyring_error)
    }

    fn clear(&self, endpoint: &str) -> Result<(), StoreError> {
        let entry = Self::entry(endpoint)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(map_keyring_error(error)),
        }
    }
}

#[cfg(not(test))]
fn default_session_store() -> SessionStoreGuard {
    SessionStoreGuard::new(Arc::new(KeyringSessionStore))
}

#[cfg(test)]
fn default_session_store() -> SessionStoreGuard {
    SessionStoreGuard::new(Arc::new(tests::MemorySessionStore::default()))
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct EndpointConfig {
    playfab_title_id: String,
    matchmaker_endpoint: String,
}

impl EndpointConfig {
    fn from_env() -> Result<Self, String> {
        let runtime_title = std::env::var("CROSSWINDS_PLAYFAB_TITLE_ID").ok();
        let title = runtime_title
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .or(option_env!("CROSSWINDS_DEFAULT_PLAYFAB_TITLE_ID"));
        let runtime_endpoint = std::env::var("CROSSWINDS_MATCHMAKER").ok();
        let endpoint = runtime_endpoint
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .or(option_env!("CROSSWINDS_DEFAULT_MATCHMAKER"));
        Self::resolve(title, endpoint, cfg!(debug_assertions))
    }

    fn resolve(
        title: Option<&str>,
        endpoint: Option<&str>,
        debug_messages: bool,
    ) -> Result<Self, String> {
        let title = title.map(str::trim).unwrap_or_default();
        let has_title = valid_title(title);
        let endpoint = campaign_api::parse_matchmaker_endpoint(endpoint);
        match (has_title, endpoint) {
            (true, Ok(Some(matchmaker_endpoint))) => Ok(Self {
                playfab_title_id: title.to_owned(),
                matchmaker_endpoint,
            }),
            (_, Err(error)) => Err(if debug_messages {
                error
            } else {
                RELEASE_UNAVAILABLE_MESSAGE.into()
            }),
            (false, Ok(None)) => Err(if debug_messages {
                "Login is not configured. Set CROSSWINDS_PLAYFAB_TITLE_ID and CROSSWINDS_MATCHMAKER."
                    .into()
            } else {
                RELEASE_UNAVAILABLE_MESSAGE.into()
            }),
            (false, Ok(Some(_))) => Err(if debug_messages {
                "Login is not configured. Set a valid CROSSWINDS_PLAYFAB_TITLE_ID.".into()
            } else {
                RELEASE_UNAVAILABLE_MESSAGE.into()
            }),
            (true, Ok(None)) => Err(if debug_messages {
                "Login is not configured. Set CROSSWINDS_MATCHMAKER.".into()
            } else {
                RELEASE_UNAVAILABLE_MESSAGE.into()
            }),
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

enum ProviderAction {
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
    RecoverySent,
    #[cfg(feature = "steam")]
    SteamUnlinked,
    #[cfg(feature = "steam")]
    SteamSignedIn(AccountSession, String),
    #[cfg(feature = "steam")]
    StandaloneAdded,
}

enum ActionError {
    Unauthorized,
    Message(String),
}

struct ActionOutcome {
    result: Result<Update, ActionError>,
    store_unavailable: Option<bool>,
}

struct AccountResponse {
    result: Result<Update, ActionError>,
    store_unavailable: Option<bool>,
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
    store_unavailable: Option<bool>,
    context: Context,
}

#[derive(Resource)]
pub(crate) struct Identity {
    status: AuthStatus,
    session: Option<AccountSession>,
    pending: Option<Mutex<mpsc::Receiver<AccountResponse>>>,
    restore_pending: Option<Mutex<mpsc::Receiver<RestoreResponse>>>,
    restore_started: bool,
    store_unavailable: bool,
    store: SessionStoreGuard,
    #[cfg(test)]
    endpoint_override: Option<String>,
    #[cfg(test)]
    test_busy_tx: Option<Mutex<mpsc::Sender<AccountResponse>>>,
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
            status: AuthStatus::SignedOut,
            session: None,
            pending: None,
            restore_pending: None,
            restore_started: false,
            store_unavailable: false,
            store: default_session_store(),
            #[cfg(test)]
            endpoint_override: None,
            #[cfg(test)]
            test_busy_tx: None,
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
            status: AuthStatus::SignedIn,
            session: Some(session),
            restore_started: true,
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub(crate) fn with_test_status(status: AuthStatus) -> Self {
        Self {
            status,
            restore_started: true,
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub(crate) fn with_store_unavailable(mut self) -> Self {
        self.store_unavailable = true;
        self
    }

    #[cfg(test)]
    pub(crate) fn with_test_busy(mut self) -> Self {
        let (sender, receiver) = mpsc::channel();
        self.pending = Some(Mutex::new(receiver));
        self.test_busy_tx = Some(Mutex::new(sender));
        self
    }

    #[cfg(test)]
    pub(crate) fn with_test_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint_override = Some(endpoint.into());
        self
    }

    pub(crate) fn status(&self) -> AuthStatus {
        self.status
    }

    pub(crate) fn signed_in(&self) -> bool {
        self.status == AuthStatus::SignedIn
    }

    pub(crate) fn restoring(&self) -> bool {
        self.status == AuthStatus::Restoring
    }

    #[allow(dead_code)]
    pub(crate) fn offline(&self) -> bool {
        self.status == AuthStatus::Offline
    }

    pub(crate) fn store_unavailable(&self) -> bool {
        self.store_unavailable
    }

    pub(crate) fn configuration_error() -> Option<String> {
        EndpointConfig::from_env().err()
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

    fn configured_endpoint(&self) -> Result<Option<String>, String> {
        #[cfg(test)]
        if let Some(endpoint) = &self.endpoint_override {
            return Ok(Some(endpoint.clone()));
        }
        campaign_api::matchmaker_endpoint()
    }

    pub(crate) fn restore_saved_session(&mut self) {
        if self.restore_started || self.signed_in() {
            return;
        }
        self.restore_started = true;
        let Ok(Some(endpoint)) = self.configured_endpoint() else {
            return;
        };
        self.start_restore(endpoint);
    }

    pub(crate) fn retry_restore(&mut self) {
        if self.signed_in() || self.restoring() || self.busy() {
            return;
        }
        self.restore_started = true;
        let Ok(Some(endpoint)) = self.configured_endpoint() else {
            return;
        };
        self.start_restore(endpoint);
    }

    fn start_restore(&mut self, endpoint: String) {
        let store = self.store.clone();
        let generation = store.generation();
        let (sender, receiver) = mpsc::channel();
        self.status = AuthStatus::Restoring;
        self.restore_pending = Some(Mutex::new(receiver));
        std::thread::spawn(move || {
            let response = restore_from_store(&store, &endpoint, generation);
            let _ = sender.send(response);
        });
    }

    pub(crate) fn sign_out(&mut self) {
        let token = self.session.take().map(|session| session.access_token);
        let clear_generation = self.store.advance_generation();
        self.status = AuthStatus::SignedOut;
        self.restore_pending = None;
        self.pending = None;
        #[cfg(test)]
        {
            self.test_busy_tx = None;
        }
        self.opened = false;
        self.confirm_logout = false;
        self.notice.clear();
        #[cfg(feature = "steam")]
        {
            self.steam_session_ticket = None;
            self.steam_unlinked = false;
        }
        info!(name: "account.signed_out", "Campaign log-out completed");
        let Ok(Some(endpoint)) = self.configured_endpoint() else {
            return;
        };
        let store = self.store.clone();
        let request = Span::start("account.client_request");
        request.attribute("account.action", "sign_out");
        std::thread::spawn(move || {
            let _context = request.context().attach();
            let mut failed = false;
            let clear_result = match token.as_deref() {
                Some(token) => store.clear_if_matches(&endpoint, token, clear_generation),
                None => store.clear_if_generation(&endpoint, clear_generation),
            };
            if let Err(error) = clear_result {
                failed = true;
                log_store_error(error, "Could not remove session from OS credential store");
            }
            if let Some(token) = token.as_deref() {
                let client = AccountClient::for_endpoint(endpoint.clone());
                if client.revoke_session(token).is_err() {
                    failed = true;
                    warn!(
                        name: "account.session_revoke_failed",
                        "Could not reach matchmaker while revoking session; logged out locally"
                    );
                }
            }
            request.finish(if failed { "failed" } else { "completed" }, None);
        });
    }

    pub(crate) fn expire(&mut self) {
        let token = self.session.take().map(|session| session.access_token);
        if token.is_some() {
            info!(name: "account.session_expired", "Campaign session expired");
        }
        let clear_generation = self.store.advance_generation();
        self.status = AuthStatus::SignedOut;
        self.restore_pending = None;
        self.pending = None;
        #[cfg(test)]
        {
            self.test_busy_tx = None;
        }
        self.opened = false;
        self.confirm_logout = false;
        #[cfg(feature = "steam")]
        {
            self.steam_session_ticket = None;
            self.steam_unlinked = false;
        }
        if let Ok(Some(endpoint)) = self.configured_endpoint() {
            let store = self.store.clone();
            std::thread::spawn(move || {
                let clear_result = match token.as_deref() {
                    Some(token) => store.clear_if_matches(&endpoint, token, clear_generation),
                    None => store.clear_if_generation(&endpoint, clear_generation),
                };
                if let Err(error) = clear_result {
                    log_store_error(
                        error,
                        "Could not clear expired session from OS credential store",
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
        let store = self.store.clone();
        let store_generation = store.generation();
        let rename_endpoint =
            matches!(action, Action::Rename(_)).then(|| self.configured_endpoint());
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
            let outcome = {
                let _context = request.context().attach();
                run_action(
                    action,
                    token,
                    rename_endpoint,
                    &store,
                    store_generation,
                    #[cfg(feature = "steam")]
                    steam_session_ticket,
                )
            };
            let failed = outcome.result.is_err();
            if sender
                .send(AccountResponse {
                    result: outcome.result,
                    store_unavailable: outcome.store_unavailable,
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
            match receiver
                .get_mut()
                .unwrap_or_else(PoisonError::into_inner)
                .try_recv()
            {
                Ok(response) => {
                    self.restore_pending = None;
                    if let Some(unavailable) = response.store_unavailable {
                        self.store_unavailable = unavailable;
                    }
                    let _context = response.context.attach();
                    match response.outcome {
                        RestoreOutcome::Restored(session) => {
                            if self.session.is_none() {
                                info!(
                                    name: "account.session_restored",
                                    "Restored saved Campaign session"
                                );
                                self.session = Some(session);
                                self.status = AuthStatus::SignedIn;
                            }
                        }
                        RestoreOutcome::Expired => {
                            if self.session.is_none() {
                                self.status = AuthStatus::SignedOut;
                            }
                            info!(
                                name: "account.session_restore_expired",
                                "Saved Campaign session expired"
                            );
                        }
                        RestoreOutcome::Failed => {
                            if self.session.is_none() {
                                self.status = AuthStatus::Offline;
                            }
                            warn!(
                                name: "account.session_restore_failed",
                                "Could not restore saved Campaign session"
                            );
                        }
                        RestoreOutcome::None => {
                            if self.session.is_none() {
                                self.status = AuthStatus::SignedOut;
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.restore_pending = None;
                    if self.session.is_none() {
                        self.status = AuthStatus::SignedOut;
                    }
                }
            }
        }
        let Some(receiver) = &mut self.pending else {
            return;
        };
        let response = match receiver
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .try_recv()
        {
            Ok(response) => response,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                warn!(name: "account.worker_stopped", "Campaign account worker stopped before responding");
                AccountResponse {
                    result: Err(ActionError::Message(
                        "Campaign account request stopped.".into(),
                    )),
                    store_unavailable: None,
                    context: Context::current(),
                }
            }
        };
        self.pending = None;
        self.notice.clear();
        if let Some(unavailable) = response.store_unavailable {
            self.store_unavailable = unavailable;
        }
        let _context = response.context.attach();
        match response.result {
            Ok(Update::SignedIn(session)) => {
                info!(name: "account.signed_in", "Campaign log-in completed");
                self.restore_pending = None;
                self.session = Some(session);
                self.status = AuthStatus::SignedIn;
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
                self.restore_pending = None;
                self.session = Some(session);
                self.status = AuthStatus::SignedIn;
                self.steam_session_ticket = Some(ticket);
                self.steam_unlinked = false;
                self.opened = false;
                self.confirm_logout = false;
            }
            #[cfg(feature = "steam")]
            Ok(Update::StandaloneAdded) => {
                self.steam_session_ticket = None;
                self.notice = "You can now log in with your email and password.".into();
            }
            Err(ActionError::Unauthorized) => self.expire(),
            Err(ActionError::Message(message)) => self.notice = message,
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

fn restore_from_store(
    store: &SessionStoreGuard,
    endpoint: &str,
    generation: u64,
) -> RestoreResponse {
    let token = match store.load(endpoint) {
        Ok(Some(token)) => token,
        Ok(None) => {
            return RestoreResponse {
                outcome: RestoreOutcome::None,
                store_unavailable: Some(false),
                context: Context::current(),
            };
        }
        Err(error) => {
            log_store_error(
                error,
                "Could not access OS credential store for saved session",
            );
            return RestoreResponse {
                outcome: RestoreOutcome::None,
                store_unavailable: (error == StoreError::Unavailable).then_some(true),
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
    let mut store_unavailable = Some(false);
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
            if let Err(error) = store.clear_if_matches(endpoint, &token, generation) {
                let _guard = context.clone().attach();
                log_store_error(
                    error,
                    "Could not clear expired session from OS credential store",
                );
                store_unavailable = (error == StoreError::Unavailable).then_some(true);
            }
            (RestoreOutcome::Expired, "expired", None)
        }
        Ok(_) => (RestoreOutcome::Failed, "failed", Some("http.status")),
        Err(_) => (RestoreOutcome::Failed, "failed", Some("http.transport")),
    };
    span.finish(span_outcome, span_error);
    RestoreResponse {
        outcome,
        store_unavailable,
        context,
    }
}

fn rename_profile(
    endpoint: Result<Option<String>, String>,
    display_name: String,
    token: Option<String>,
) -> Result<Update, ActionError> {
    let endpoint = endpoint
        .map_err(ActionError::Message)?
        .ok_or_else(|| ActionError::Message("Crosswinds matchmaking is unavailable.".to_owned()))?;
    let token = token.ok_or_else(|| {
        ActionError::Message("Log in again to update your display name.".to_owned())
    })?;
    let client = AccountClient::for_endpoint(endpoint);
    let response = inject(
        client.agent.patch(format!("{}/v1/me", client.endpoint)),
        &Context::current(),
    )
    .header("Authorization", format!("Bearer {token}"))
    .send_json(RenameProfile { display_name })
    .map_err(|_| ActionError::Message("Could not reach Crosswinds accounts.".to_owned()))?;
    if response.status() == 401 {
        return Err(ActionError::Unauthorized);
    }
    decode(response)
        .map(Update::Renamed)
        .map_err(ActionError::Message)
}

fn run_action(
    action: Action,
    token: Option<String>,
    rename_endpoint: Option<Result<Option<String>, String>>,
    store: &SessionStoreGuard,
    store_generation: u64,
    #[cfg(feature = "steam")] steam_session_ticket: Option<String>,
) -> ActionOutcome {
    let provider_action = match action {
        Action::Rename(display_name) => {
            let endpoint = rename_endpoint.unwrap_or_else(campaign_api::matchmaker_endpoint);
            return ActionOutcome {
                result: rename_profile(endpoint, display_name, token),
                store_unavailable: None,
            };
        }
        Action::SignIn {
            email,
            password,
            claim,
        } => ProviderAction::SignIn {
            email,
            password,
            claim,
        },
        Action::Register {
            email,
            password,
            claim,
        } => ProviderAction::Register {
            email,
            password,
            claim,
        },
        Action::Recover { email } => ProviderAction::Recover { email },
        #[cfg(feature = "steam")]
        Action::SteamSignIn { create, claim } => ProviderAction::SteamSignIn { create, claim },
        #[cfg(feature = "steam")]
        Action::LinkSteam {
            email,
            password,
            claim,
        } => ProviderAction::LinkSteam {
            email,
            password,
            claim,
        },
        #[cfg(feature = "steam")]
        Action::AddStandalone { email, password } => {
            ProviderAction::AddStandalone { email, password }
        }
    };
    let client = match AccountClient::configured() {
        Ok(client) => client,
        Err(error) => {
            return ActionOutcome {
                result: Err(ActionError::Message(error)),
                store_unavailable: None,
            };
        }
    };
    let update = match client.run(
        provider_action,
        #[cfg(feature = "steam")]
        steam_session_ticket,
    ) {
        Ok(update) => update,
        Err(error) => {
            return ActionOutcome {
                result: Err(ActionError::Message(error)),
                store_unavailable: None,
            };
        }
    };
    let new_token = match &update {
        Update::SignedIn(session) => Some(session.access_token.as_str()),
        #[cfg(feature = "steam")]
        Update::SteamSignedIn(session, _) => Some(session.access_token.as_str()),
        _ => None,
    };
    let store_unavailable = new_token.and_then(|token| {
        match store.save_if_generation(&client.endpoint, token, store_generation) {
            Ok(true) => Some(false),
            Ok(false) => None,
            Err(StoreError::Unavailable) => {
                log_store_error(
                    StoreError::Unavailable,
                    "Could not persist session token in OS credential store",
                );
                Some(true)
            }
            Err(StoreError::Failed) => {
                log_store_error(
                    StoreError::Failed,
                    "Could not persist session token in OS credential store",
                );
                None
            }
        }
    });
    ActionOutcome {
        result: Ok(update),
        store_unavailable,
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
        let config = EndpointConfig::from_env()?;
        Ok(Self {
            title: config.playfab_title_id,
            endpoint: config.matchmaker_endpoint,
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
        action: ProviderAction,
        #[cfg(feature = "steam")] steam_session_ticket: Option<String>,
    ) -> Result<Update, String> {
        match action {
            ProviderAction::SignIn {
                email,
                password,
                claim,
            } => self.sign_in(email, password, claim, false),
            ProviderAction::Register {
                email,
                password,
                claim,
            } => self.sign_in(email, password, claim, true),
            ProviderAction::Recover { email } => {
                self.playfab(
                    "SendAccountRecoveryEmail",
                    json!({"TitleId": self.title, "Email": email.trim()}),
                )?;
                Ok(Update::RecoverySent)
            }
            #[cfg(feature = "steam")]
            ProviderAction::SteamSignIn { create, claim } => self.steam_sign_in(create, claim),
            #[cfg(feature = "steam")]
            ProviderAction::LinkSteam {
                email,
                password,
                claim,
            } => self.link_steam(&email, &password, claim),
            #[cfg(feature = "steam")]
            ProviderAction::AddStandalone { email, password } => {
                let ticket = steam_session_ticket
                    .ok_or_else(|| "Log in with Steam to add an email address.".to_owned())?;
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
            .ok_or_else(|| "PlayFab did not return a login ticket.".to_owned())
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
            "That email is already registered. Log in or recover your account."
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
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread,
        time::Instant,
    };

    use super::*;

    #[derive(Default)]
    pub(super) struct MemorySessionStore {
        tokens: Mutex<HashMap<String, String>>,
    }

    impl SessionStore for MemorySessionStore {
        fn load(&self, endpoint: &str) -> Result<Option<String>, StoreError> {
            Ok(self.tokens.lock().unwrap().get(endpoint).cloned())
        }

        fn save(&self, endpoint: &str, token: &str) -> Result<(), StoreError> {
            self.tokens
                .lock()
                .unwrap()
                .insert(endpoint.to_owned(), token.to_owned());
            Ok(())
        }

        fn clear(&self, endpoint: &str) -> Result<(), StoreError> {
            self.tokens.lock().unwrap().remove(endpoint);
            Ok(())
        }
    }

    struct FailingSessionStore {
        error: StoreError,
    }

    impl SessionStore for FailingSessionStore {
        fn load(&self, _endpoint: &str) -> Result<Option<String>, StoreError> {
            Err(self.error)
        }

        fn save(&self, _endpoint: &str, _token: &str) -> Result<(), StoreError> {
            Err(self.error)
        }

        fn clear(&self, _endpoint: &str) -> Result<(), StoreError> {
            Err(self.error)
        }
    }

    fn serve_requests(
        responses: Vec<(&'static str, String)>,
    ) -> (String, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let handle = thread::spawn(move || {
            let mut recorded = Vec::new();
            for (status, body) in responses {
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
                let content_length = headers
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                if content_length > 0 {
                    let mut request_body = vec![0; content_length];
                    reader.read_exact(&mut request_body).unwrap();
                }
                write!(
                    socket,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
                recorded.push(headers);
            }
            recorded
        });
        (endpoint, handle)
    }

    fn serve_me(status: &'static str, body: String) -> (String, thread::JoinHandle<String>) {
        let (endpoint, handle) = serve_requests(vec![(status, body)]);
        let single = thread::spawn(move || handle.join().unwrap().into_iter().next().unwrap());
        (endpoint, single)
    }

    fn sample_session(token: &str) -> AccountSession {
        AccountSession {
            access_token: token.into(),
            expires_at: "2026-12-06T12:00:00Z".into(),
            player: PlayerProfile::new("player-1".into(), "Gale".into(), 42),
        }
    }

    fn poll_until(identity: &mut Identity, predicate: impl Fn(&Identity) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while !predicate(identity) {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for auth state transition (status: {:?})",
                identity.status()
            );
            identity.poll();
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn wait_for(predicate: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while !predicate() {
            assert!(Instant::now() < deadline, "timed out waiting for condition");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn keyring_error_mapping_classifies_unavailable_vs_failed() {
        let _store: Arc<dyn SessionStore> = Arc::new(KeyringSessionStore);
        assert_eq!(
            map_keyring_error(keyring::Error::NoDefaultStore),
            StoreError::Unavailable
        );
        assert_eq!(
            map_keyring_error(keyring::Error::NotSupportedByStore("unsupported".into())),
            StoreError::Unavailable
        );
        assert_eq!(
            map_keyring_error(keyring::Error::NoStorageAccess(Box::new(
                std::io::Error::other("locked")
            ))),
            StoreError::Unavailable
        );
        assert_eq!(
            map_keyring_error(keyring::Error::PlatformFailure(Box::new(
                std::io::Error::other("daemon unavailable")
            ))),
            StoreError::Unavailable
        );
        assert_eq!(
            map_keyring_error(keyring::Error::BadEncoding(vec![0xff])),
            StoreError::Failed
        );
        assert_eq!(
            map_keyring_error(keyring::Error::TooLong("token".into(), 64)),
            StoreError::Failed
        );
    }

    #[test]
    fn provider_title_cannot_change_the_playfab_host() {
        assert!(valid_title("A0B42"));
        for invalid in ["", "evil.com", "foo/bar", "bad@title", "not-a-title"] {
            assert!(!valid_title(invalid));
        }
    }

    #[test]
    fn endpoint_config_validation_distinguishes_debug_and_release_errors() {
        let config =
            EndpointConfig::resolve(Some(" A0B42 "), Some("https://play.crosswinds.gg/"), true)
                .unwrap();
        assert_eq!(config.playfab_title_id, "A0B42");
        assert_eq!(config.matchmaker_endpoint, "https://play.crosswinds.gg");

        let both_missing = EndpointConfig::resolve(None, None, true).unwrap_err();
        assert!(both_missing.contains("CROSSWINDS_PLAYFAB_TITLE_ID"));
        assert!(both_missing.contains("CROSSWINDS_MATCHMAKER"));

        let missing_title =
            EndpointConfig::resolve(Some("bad-title"), Some("https://play.crosswinds.gg"), true)
                .unwrap_err();
        assert!(missing_title.contains("CROSSWINDS_PLAYFAB_TITLE_ID"));
        assert!(!missing_title.contains("CROSSWINDS_MATCHMAKER"));

        let missing_endpoint = EndpointConfig::resolve(Some("A0B42"), None, true).unwrap_err();
        assert!(missing_endpoint.contains("CROSSWINDS_MATCHMAKER"));
        assert!(!missing_endpoint.contains("CROSSWINDS_PLAYFAB_TITLE_ID"));

        let insecure_endpoint =
            EndpointConfig::resolve(Some("A0B42"), Some("http://play.crosswinds.gg"), true)
                .unwrap_err();
        assert!(insecure_endpoint.contains("HTTPS"));

        for (title, endpoint) in [
            (None, None),
            (Some("bad-title"), Some("https://play.crosswinds.gg")),
            (Some("A0B42"), None),
            (Some("A0B42"), Some("http://play.crosswinds.gg")),
        ] {
            assert_eq!(
                EndpointConfig::resolve(title, endpoint, false).unwrap_err(),
                RELEASE_UNAVAILABLE_MESSAGE
            );
        }
    }

    #[test]
    fn identity_expires_without_retaining_credentials_and_clears_store() {
        let store = Arc::new(MemorySessionStore::default());
        let endpoint = "http://127.0.0.1:1".to_owned();
        store.save(&endpoint, "token").unwrap();

        let mut identity = Identity {
            status: AuthStatus::SignedIn,
            session: Some(sample_session("token")),
            store: SessionStoreGuard::new(store.clone()),
            endpoint_override: Some(endpoint.clone()),
            opened: true,
            confirm_logout: true,
            ..Default::default()
        };
        assert!(identity.signed_in());
        assert_eq!(identity.token(), Some("token"));

        identity.expire();
        assert_eq!(identity.status(), AuthStatus::SignedOut);
        assert!(!identity.signed_in());
        assert!(identity.token().is_none());
        assert!(identity.profile().is_none());
        assert!(!identity.opened);
        assert!(!identity.confirm_logout);
        assert!(identity.notice.contains("Log in again"));

        wait_for(|| store.load(&endpoint).unwrap().is_none());
    }

    #[test]
    fn restore_transitions_from_restoring_to_signed_in() {
        let profile = PlayerProfile::new("player-1".into(), "Gale".into(), 42);
        let (endpoint, server) = serve_me("200 OK", serde_json::to_string(&profile).unwrap());
        let store = Arc::new(MemorySessionStore::default());
        store.save(&endpoint, "secret-token").unwrap();

        let mut identity = Identity {
            store: SessionStoreGuard::new(store.clone()),
            endpoint_override: Some(endpoint.clone()),
            ..Default::default()
        };
        assert_eq!(identity.status(), AuthStatus::SignedOut);

        identity.restore_saved_session();
        assert_eq!(identity.status(), AuthStatus::Restoring);
        assert!(identity.restoring());
        assert!(!identity.signed_in());

        poll_until(&mut identity, Identity::signed_in);
        let headers = server.join().unwrap();
        assert!(
            headers
                .to_ascii_lowercase()
                .contains("authorization: bearer secret-token")
        );
        assert_eq!(identity.status(), AuthStatus::SignedIn);
        assert_eq!(identity.token(), Some("secret-token"));
        assert_eq!(identity.profile(), Some(&profile));
        assert!(!identity.store_unavailable());
        assert_eq!(
            store.load(&endpoint).unwrap().as_deref(),
            Some("secret-token")
        );
    }

    #[test]
    fn restore_enters_offline_keeps_token_and_retry_restore_signs_in() {
        let profile = PlayerProfile::new("player-1".into(), "Gale".into(), 42);
        let (endpoint, server) = serve_requests(vec![
            ("503 Service Unavailable", "{}".into()),
            ("200 OK", serde_json::to_string(&profile).unwrap()),
        ]);
        let store = Arc::new(MemorySessionStore::default());
        store.save(&endpoint, "kept-token").unwrap();

        let mut identity = Identity {
            store: SessionStoreGuard::new(store.clone()),
            endpoint_override: Some(endpoint.clone()),
            ..Default::default()
        };

        identity.restore_saved_session();
        assert!(identity.restoring());
        poll_until(&mut identity, Identity::offline);
        assert_eq!(identity.status(), AuthStatus::Offline);
        assert!(identity.token().is_none());
        assert_eq!(
            store.load(&endpoint).unwrap().as_deref(),
            Some("kept-token")
        );

        identity.retry_restore();
        assert!(identity.restoring());
        poll_until(&mut identity, Identity::signed_in);
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(identity.status(), AuthStatus::SignedIn);
        assert_eq!(identity.token(), Some("kept-token"));
        assert_eq!(identity.profile(), Some(&profile));
    }

    #[test]
    fn store_unavailable_sets_flag_on_identity() {
        let store = Arc::new(FailingSessionStore {
            error: StoreError::Unavailable,
        });
        let mut identity = Identity {
            store: SessionStoreGuard::new(store),
            endpoint_override: Some("http://127.0.0.1:1".into()),
            ..Default::default()
        };
        assert!(!identity.store_unavailable());

        identity.restore_saved_session();
        poll_until(&mut identity, |id| !id.restoring());
        assert_eq!(identity.status(), AuthStatus::SignedOut);
        assert!(identity.store_unavailable());

        let helper = Identity::with_test_status(AuthStatus::Offline)
            .with_store_unavailable()
            .with_test_busy()
            .with_test_endpoint("http://127.0.0.1:1");
        assert!(helper.offline());
        assert!(helper.store_unavailable());
        assert!(helper.busy());
    }

    #[test]
    fn sign_out_clears_local_state_immediately_and_revokes_and_clears_store_async() {
        let (endpoint, server) = serve_me("204 No Content", String::new());
        let store = Arc::new(MemorySessionStore::default());
        store.save(&endpoint, "active-token").unwrap();

        let mut identity = Identity {
            status: AuthStatus::SignedIn,
            session: Some(sample_session("active-token")),
            store: SessionStoreGuard::new(store.clone()),
            endpoint_override: Some(endpoint.clone()),
            opened: true,
            confirm_logout: true,
            notice: "Working".into(),
            ..Default::default()
        };

        identity.sign_out();
        assert_eq!(identity.status(), AuthStatus::SignedOut);
        assert!(!identity.signed_in());
        assert!(identity.token().is_none());
        assert!(identity.profile().is_none());
        assert!(!identity.opened);
        assert!(!identity.confirm_logout);
        assert!(identity.notice.is_empty());
        assert!(!identity.busy());

        let headers = server.join().unwrap();
        assert!(headers.starts_with("DELETE /v1/auth/session "));
        assert!(
            headers
                .to_ascii_lowercase()
                .contains("authorization: bearer active-token")
        );
        wait_for(|| store.load(&endpoint).unwrap().is_none());
    }

    #[test]
    fn manual_sign_in_ignores_stale_in_flight_restore() {
        let (restore_tx, restore_rx) = mpsc::channel();
        let (action_tx, action_rx) = mpsc::channel();
        let mut identity = Identity {
            status: AuthStatus::Restoring,
            restore_pending: Some(Mutex::new(restore_rx)),
            pending: Some(Mutex::new(action_rx)),
            restore_started: true,
            ..Default::default()
        };

        action_tx
            .send(AccountResponse {
                result: Ok(Update::SignedIn(sample_session("fresh-token"))),
                store_unavailable: Some(false),
                context: Context::current(),
            })
            .unwrap();
        identity.poll();
        assert_eq!(identity.status(), AuthStatus::SignedIn);
        assert_eq!(identity.token(), Some("fresh-token"));
        assert!(identity.restore_pending.is_none());

        // Sending a late restore failure must fail to deliver because the receiver was dropped.
        assert!(
            restore_tx
                .send(RestoreResponse {
                    outcome: RestoreOutcome::Failed,
                    store_unavailable: None,
                    context: Context::current(),
                })
                .is_err()
        );
        identity.poll();
        assert_eq!(identity.status(), AuthStatus::SignedIn);
        assert_eq!(identity.token(), Some("fresh-token"));
    }

    #[test]
    fn restore_from_store_restores_valid_profile() {
        let profile = PlayerProfile::new("player-1".into(), "Gale".into(), 42);
        let (endpoint, server) = serve_me("200 OK", serde_json::to_string(&profile).unwrap());
        let backing = Arc::new(MemorySessionStore::default());
        backing.save(&endpoint, "secret-token").unwrap();
        let store = SessionStoreGuard::new(backing.clone());

        let response = restore_from_store(&store, &endpoint, store.generation());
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
        assert_eq!(response.store_unavailable, Some(false));
        assert_eq!(
            backing.load(&endpoint).unwrap().as_deref(),
            Some("secret-token")
        );
    }

    #[test]
    fn restore_from_store_clears_expired_token_on_401() {
        let (endpoint, server) = serve_me(
            "401 Unauthorized",
            r#"{"code":"invalid_session","message":"expired"}"#.into(),
        );
        let backing = Arc::new(MemorySessionStore::default());
        backing.save(&endpoint, "expired-token").unwrap();
        let store = SessionStoreGuard::new(backing.clone());

        let response = restore_from_store(&store, &endpoint, store.generation());
        server.join().unwrap();
        assert!(matches!(response.outcome, RestoreOutcome::Expired));
        assert!(backing.load(&endpoint).unwrap().is_none());
    }

    #[test]
    fn restore_from_store_preserves_token_on_server_error() {
        let (endpoint, server) = serve_me("503 Service Unavailable", "{}".into());
        let backing = Arc::new(MemorySessionStore::default());
        backing.save(&endpoint, "kept-token").unwrap();
        let store = SessionStoreGuard::new(backing.clone());

        let response = restore_from_store(&store, &endpoint, store.generation());
        server.join().unwrap();
        assert!(matches!(response.outcome, RestoreOutcome::Failed));
        assert_eq!(
            backing.load(&endpoint).unwrap().as_deref(),
            Some("kept-token")
        );
    }

    #[test]
    fn stale_background_clear_does_not_wipe_newer_saved_token() {
        // 1. In-flight restore GET /v1/me returns 401 AFTER a newer login saves a fresh token.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let (got_request_tx, got_request_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&mut socket);
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
            }
            got_request_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            let body = r#"{"code":"invalid_session","message":"expired"}"#;
            write!(
                socket,
                "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });

        let backing = Arc::new(MemorySessionStore::default());
        backing.save(&endpoint, "old-token").unwrap();
        let guard = SessionStoreGuard::new(backing.clone());
        let restore_gen = guard.generation();
        let worker_guard = guard.clone();
        let worker_endpoint = endpoint.clone();
        let restore_thread =
            thread::spawn(move || restore_from_store(&worker_guard, &worker_endpoint, restore_gen));

        // Wait until the restore worker has loaded "old-token" and sent GET /v1/me.
        got_request_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        // Simulate manual login succeeding and saving a new token while restore is still in flight.
        assert!(
            guard
                .save_if_generation(&endpoint, "new-token", restore_gen)
                .unwrap()
        );
        // Release the 401 response for the stale restore.
        release_tx.send(()).unwrap();
        let response = restore_thread.join().unwrap();
        server.join().unwrap();
        assert!(matches!(response.outcome, RestoreOutcome::Expired));
        assert_eq!(
            backing.load(&endpoint).unwrap().as_deref(),
            Some("new-token")
        );

        // 2. Stale sign_out/expire clear cannot wipe a token written by a subsequent login.
        let sign_out_gen = guard.advance_generation();
        assert!(
            guard
                .save_if_generation(&endpoint, "newest-token", sign_out_gen)
                .unwrap()
        );
        guard
            .clear_if_matches(&endpoint, "new-token", sign_out_gen)
            .unwrap();
        guard.clear_if_generation(&endpoint, sign_out_gen).unwrap();
        assert_eq!(
            backing.load(&endpoint).unwrap().as_deref(),
            Some("newest-token")
        );

        // 3. Direct clear_if_matches only removes when the token matches.
        backing.clear_if_matches(&endpoint, "wrong-token").unwrap();
        assert_eq!(
            backing.load(&endpoint).unwrap().as_deref(),
            Some("newest-token")
        );
        backing.clear_if_matches(&endpoint, "newest-token").unwrap();
        assert!(backing.load(&endpoint).unwrap().is_none());

        // 4. An interrupted login save with an outdated generation cannot overwrite after logout.
        let stale_login_gen = guard.generation();
        guard.advance_generation();
        assert!(
            !guard
                .save_if_generation(&endpoint, "zombie-token", stale_login_gen)
                .unwrap()
        );
        assert!(backing.load(&endpoint).unwrap().is_none());
    }

    #[test]
    fn rename_profile_401_expires_session_and_clears_store() {
        let (endpoint, server) = serve_me(
            "401 Unauthorized",
            r#"{"code":"invalid_session","message":"expired"}"#.into(),
        );
        let backing = Arc::new(MemorySessionStore::default());
        backing.save(&endpoint, "expired-token").unwrap();

        let mut identity = Identity {
            status: AuthStatus::SignedIn,
            session: Some(sample_session("expired-token")),
            store: SessionStoreGuard::new(backing.clone()),
            endpoint_override: Some(endpoint.clone()),
            opened: true,
            ..Default::default()
        };

        identity.start(Action::Rename("Stormcrow".into()));
        assert!(identity.busy());
        poll_until(&mut identity, |id| !id.busy());

        let headers = server.join().unwrap();
        assert!(headers.starts_with("PATCH /v1/me "));
        assert!(
            headers
                .to_ascii_lowercase()
                .contains("authorization: bearer expired-token")
        );
        assert_eq!(identity.status(), AuthStatus::SignedOut);
        assert!(!identity.signed_in());
        assert!(identity.token().is_none());
        assert!(identity.profile().is_none());
        assert!(!identity.opened);
        assert!(identity.notice.contains("Log in again"));
        wait_for(|| backing.load(&endpoint).unwrap().is_none());
    }
}
