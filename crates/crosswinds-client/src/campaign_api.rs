use std::{
    collections::BTreeMap,
    fs, io,
    path::PathBuf,
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};

use crosswinds_protocol::matchmaking::{QueueEntry, QueueRegion, QueueStatus, ReadyAnswer};
use gotel::{
    opentelemetry::{Context, trace::SpanKind},
    process::Span as Operation,
};
use uuid::Uuid;

pub(super) enum Request {
    Status,
    Join(QueueEntry),
    Cancel,
    LeaveAssignment(String),
    Answer(ReadyAnswer),
}

type QueueResponse = (Result<QueueStatus, QueueFailure>, Context);
type Completed = (Instant, QueueResponse);

pub(super) struct Connection {
    endpoint: String,
    credential: String,
    agent: ureq::Agent,
    pending: Option<Mutex<mpsc::Receiver<Completed>>>,
    apply_lag: Option<gotel::opentelemetry::metrics::Histogram<f64>>,
    changing_queue: bool,
}

pub(super) enum QueueFailure {
    Unauthorized,
    Message(String),
}

impl From<String> for QueueFailure {
    fn from(message: String) -> Self {
        Self::Message(message)
    }
}

impl From<&str> for QueueFailure {
    fn from(message: &str) -> Self {
        Self::Message(message.into())
    }
}

impl Connection {
    pub(super) fn configured(token: Option<&str>) -> Result<Option<Self>, String> {
        let Some(endpoint) = matchmaker_endpoint()? else {
            return Ok(None);
        };
        let Some(token) = token else {
            return Ok(None);
        };
        Ok(Some(Self {
            endpoint,
            credential: token.to_owned(),
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(5)))
                .max_redirects(0)
                .build()
                .into(),
            pending: None,
            apply_lag: gotel::process::meter("crosswinds").map(|meter| {
                meter
                    .f64_histogram("client.queue.apply_lag")
                    .with_unit("s")
                    .build()
            }),
            changing_queue: false,
        }))
    }

    pub(super) fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn uses_token(&self, token: &str) -> bool {
        self.credential == token
    }

    pub(super) fn changing_queue(&self) -> bool {
        self.changing_queue
    }

    pub(super) fn send(&mut self, request: Request) {
        if self.busy() {
            return;
        }
        let endpoint = self.endpoint.clone();
        let credential = self.credential.clone();
        let agent = self.agent.clone();
        self.changing_queue = !matches!(request, Request::Status);
        let (sender, receiver) = mpsc::channel();
        let parent = Context::current();
        let started = std::time::SystemTime::now();
        std::thread::spawn(move || {
            let result = exchange(&agent, &endpoint, &credential, request, &parent, started);
            let _ = sender.send((Instant::now(), result));
        });
        self.pending = Some(Mutex::new(receiver));
    }

    pub(super) fn receive(&mut self) -> Option<QueueResponse> {
        let result = match self
            .pending
            .as_mut()?
            .get_mut()
            .expect("queue receiver")
            .try_recv()
        {
            Ok((completed, result)) => {
                if let Some(lag) = &self.apply_lag {
                    lag.record(completed.elapsed().as_secs_f64(), &[]);
                }
                result
            }
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {
                (Err("Campaign request stopped.".into()), Context::new())
            }
        };
        self.pending = None;
        self.changing_queue = false;
        Some(result)
    }
}

pub(super) fn queue_state(status: &QueueStatus) -> &'static str {
    match status {
        QueueStatus::Idle => "idle",
        QueueStatus::Party { .. } => "party",
        QueueStatus::Searching { .. } => "searching",
        QueueStatus::Ready { .. } => "ready",
        QueueStatus::Starting { .. } => "starting",
        QueueStatus::Assigned { .. } => "assigned",
    }
}

pub(crate) fn parse_matchmaker_endpoint(raw: Option<&str>) -> Result<Option<String>, String> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let endpoint = raw.trim_end_matches('/').to_owned();
    let uri: ureq::http::Uri = endpoint
        .parse()
        .map_err(|_| "Campaign matchmaking address is invalid.".to_owned())?;
    let loopback = matches!(uri.host(), Some("127.0.0.1" | "[::1]"));
    if uri
        .authority()
        .is_none_or(|authority| authority.as_str().contains('@'))
        || !(uri.scheme_str() == Some("https") || (loopback && uri.scheme_str() == Some("http")))
        || uri.query().is_some()
    {
        return Err("Campaign needs an HTTPS matchmaking address.".into());
    }
    Ok(Some(endpoint))
}

pub(crate) fn matchmaker_endpoint() -> Result<Option<String>, String> {
    let runtime = std::env::var("CROSSWINDS_MATCHMAKER").ok();
    let raw = runtime
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .or(option_env!("CROSSWINDS_DEFAULT_MATCHMAKER"));
    parse_matchmaker_endpoint(raw)
}

fn exchange(
    agent: &ureq::Agent,
    endpoint: &str,
    credential: &str,
    request: Request,
    parent: &Context,
    started: std::time::SystemTime,
) -> QueueResponse {
    let (method, route, action) = match &request {
        Request::Status => ("GET", "/v1/queue", "poll"),
        Request::Join(_) => ("POST", "/v1/queue", "join"),
        Request::Cancel => ("DELETE", "/v1/queue", "cancel"),
        Request::LeaveAssignment(_) => ("POST", "/v1/queue/{match_id}/leave", "leave_assignment"),
        Request::Answer(answer) => (
            "POST",
            "/v1/ready",
            if answer.accept { "accept" } else { "decline" },
        ),
    };
    let operation = Operation::at("queue.request", SpanKind::Client, parent, started);
    operation.attribute("http.request.method", method);
    operation.attribute("http.route", route);
    operation.attribute("queue.action", action);
    let context = operation.context();
    let result = request_queue(agent, endpoint, credential, request, &context);
    match &result {
        Ok((status, queue)) => {
            operation.attribute("http.response.status_code", i64::from(*status));
            operation.attribute("queue.state", queue_state(queue));
            operation.finish("ok", None);
        }
        Err((status, _, reason)) => {
            if let Some(status) = status {
                operation.attribute("http.response.status_code", i64::from(*status));
            }
            if reason.is_none() {
                let reason = match status {
                    Some(400) => "invalid_request",
                    Some(401 | 403) => "unauthorized",
                    Some(409) => "conflict",
                    _ => "http_rejection",
                };
                operation.attribute("queue.reason", reason);
            }
            crate::finish_span!(
                operation,
                "queue.request",
                if reason.is_some() {
                    "failed"
                } else {
                    "rejected"
                },
                *reason,
            );
        }
    }
    (
        result
            .map(|(_, status)| status)
            .map_err(|(_, message, _)| message),
        context,
    )
}

type QueueError = (Option<u16>, QueueFailure, Option<&'static str>);

fn request_queue(
    agent: &ureq::Agent,
    endpoint: &str,
    credential: &str,
    request: Request,
    context: &Context,
) -> Result<(u16, QueueStatus), QueueError> {
    let authorization = format!("Bearer {credential}");
    let url = format!("{endpoint}/v1/queue");
    let response = match request {
        Request::Status => gotel::tracers::ureq::inject(agent.get(&url), context)
            .header("Authorization", &authorization)
            .call(),
        Request::Cancel => gotel::tracers::ureq::inject(agent.delete(&url), context)
            .header("Authorization", &authorization)
            .call(),
        Request::LeaveAssignment(id) => {
            let id = Uuid::parse_str(&id)
                .map_err(|_| (None, "Invalid Campaign assignment".into(), None))?;
            gotel::tracers::ureq::inject(agent.post(format!("{url}/{id}/leave")), context)
                .header("Authorization", &authorization)
                .send_empty()
        }
        Request::Answer(answer) => {
            gotel::tracers::ureq::inject(agent.post(format!("{endpoint}/v1/ready")), context)
                .header("Authorization", &authorization)
                .send_json(answer)
        }
        Request::Join(mut entry) => {
            entry.region_ping_ms =
                measure_regions(agent, endpoint, entry.max_ping_ms).map_err(|message| {
                    (
                        None,
                        QueueFailure::Message(message),
                        Some("queue.region_probe"),
                    )
                })?;
            gotel::tracers::ureq::inject(agent.post(&url), context)
                .header("Authorization", &authorization)
                .send_json(entry)
        }
    };
    match response {
        Ok(mut response) => {
            let code = response.status().as_u16();
            response
                .body_mut()
                .read_json()
                .map(|status| (code, status))
                .map_err(|_| {
                    (
                        Some(code),
                        "Campaign returned an invalid queue response.".into(),
                        Some("http.body"),
                    )
                })
        }
        Err(ureq::Error::StatusCode(409)) => Err((
            Some(409),
            "That party is full or its invite is invalid.".into(),
            None,
        )),
        Err(ureq::Error::StatusCode(401)) => Err((Some(401), QueueFailure::Unauthorized, None)),
        Err(ureq::Error::StatusCode(400)) => Err((
            Some(400),
            "Check your role choices, party invite, and ping limit.".into(),
            None,
        )),
        Err(error) => {
            let (status, reason) = match error {
                ureq::Error::StatusCode(code) => {
                    (Some(code), (code >= 500).then_some("http.status"))
                }
                _ => (None, Some("http.transport")),
            };
            Err((
                status,
                "Could not reach Campaign matchmaking. Try again.".into(),
                reason,
            ))
        }
    }
}

pub(super) fn measure_regions(
    agent: &ureq::Agent,
    endpoint: &str,
    cap: u16,
) -> Result<BTreeMap<String, u16>, String> {
    let regions: Vec<QueueRegion> = agent
        .get(format!("{endpoint}/v1/regions"))
        .call()
        .and_then(|mut response| response.body_mut().read_json())
        .map_err(|_| "Could not find Campaign regions.".to_owned())?;
    let mut reachable = BTreeMap::new();
    std::thread::scope(|scope| {
        let probes: Vec<_> = regions
            .into_iter()
            .map(|region| {
                scope.spawn(move || {
                    let mut samples = Vec::new();
                    for _ in 0..3 {
                        let start = Instant::now();
                        if agent.get(&region.probe).call().is_ok() {
                            samples
                                .push(start.elapsed().as_millis().clamp(1, u128::from(u16::MAX))
                                    as u16);
                        }
                    }
                    samples.sort_unstable();
                    samples
                        .get(samples.len() / 2)
                        .map(|&ping| (region.name, ping))
                })
            })
            .collect();
        for probe in probes {
            if let Ok(Some((region, ping))) = probe.join() {
                reachable.insert(region, ping);
            }
        }
    });
    if reachable.values().any(|&ping| ping <= cap) {
        Ok(reachable)
    } else {
        Err(format!("No Campaign region answered within {cap} ms."))
    }
}

fn credential_path() -> io::Result<PathBuf> {
    std::env::var_os("CROSSWINDS_QUEUE_IDENTITY")
        .map(PathBuf::from)
        .or_else(|| {
            dirs::data_local_dir().map(|dir| dir.join("crosswinds").join("campaign-player"))
        })
        .ok_or_else(|| io::Error::other("App data directory unavailable"))
}

pub(super) fn existing_credential() -> io::Result<Option<Uuid>> {
    let path = credential_path()?;
    match fs::read_to_string(path) {
        Ok(value) => Uuid::parse_str(value.trim())
            .map(Some)
            .map_err(io::Error::other),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_matchmaker_endpoint_accepts_https_and_loopback_http() {
        assert_eq!(parse_matchmaker_endpoint(None).unwrap(), None);
        assert_eq!(parse_matchmaker_endpoint(Some("   ")).unwrap(), None);
        assert_eq!(
            parse_matchmaker_endpoint(Some("https://play.crosswinds.gg/")).unwrap(),
            Some("https://play.crosswinds.gg".into())
        );
        assert_eq!(
            parse_matchmaker_endpoint(Some("http://127.0.0.1:5808/")).unwrap(),
            Some("http://127.0.0.1:5808".into())
        );
        assert_eq!(
            parse_matchmaker_endpoint(Some("http://[::1]:5808")).unwrap(),
            Some("http://[::1]:5808".into())
        );
    }

    #[test]
    fn parse_matchmaker_endpoint_rejects_insecure_and_malformed_addresses() {
        for invalid in [
            "http://play.crosswinds.gg",
            "https://user@play.crosswinds.gg",
            "https://play.crosswinds.gg?token=1",
            "not a url",
        ] {
            assert!(
                parse_matchmaker_endpoint(Some(invalid)).is_err(),
                "expected {invalid} to fail validation"
            );
        }
    }
}
