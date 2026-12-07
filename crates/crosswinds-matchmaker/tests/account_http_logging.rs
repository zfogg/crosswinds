use std::sync::Mutex;

use axum::{Json, Router, http::HeaderMap, routing::post};
use log::{Level, LevelFilter, Log, Metadata, Record};
use serde_json::{Value, json};

struct Capture(Mutex<Vec<(Level, String)>>);

static CAPTURE: Capture = Capture(Mutex::new(Vec::new()));
const PASSWORD: &str = "fixture-password";
const SECRET: &str = "fixture-provider-secret";
const TICKET: &str = "fixture-provider-ticket";
const BEARER: &str = "fixture-crosswinds-bearer";
const SESSION: &str = "fixture-returned-session";

impl Log for Capture {
    fn enabled(&self, meta: &Metadata<'_>) -> bool {
        meta.target().starts_with("ureq")
    }

    fn log(&self, record: &Record<'_>) {
        if self.enabled(record.metadata()) {
            self.0
                .lock()
                .unwrap()
                .push((record.level(), record.args().to_string()));
        }
    }

    fn flush(&self) {}
}

#[tokio::test]
async fn trace_configuration_cannot_log_account_http_credentials() {
    log::set_logger(&CAPTURE).unwrap();
    log::set_max_level(LevelFilter::Trace);

    let route = post(async |headers: HeaderMap, Json(body): Json<Value>| {
        assert_eq!(headers["authorization"], format!("Bearer {BEARER}"));
        assert_eq!(headers["x-secretkey"], SECRET);
        assert_eq!(headers["x-authorization"], TICKET);
        assert_eq!(body, json!({"Password": PASSWORD, "SessionTicket": TICKET}));
        Json(json!({"access_token": SESSION}))
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().route("/", route);
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let data: Value = tokio::task::spawn_blocking(move || {
        ureq::post(format!("http://{address}/"))
            .header("Authorization", format!("Bearer {BEARER}"))
            .header("X-SecretKey", SECRET)
            .header("X-Authorization", TICKET)
            .send_json(json!({"Password": PASSWORD, "SessionTicket": TICKET}))
            .unwrap()
            .body_mut()
            .read_json()
            .unwrap()
    })
    .await
    .unwrap();
    server.abort();
    assert_eq!(data["access_token"], SESSION);

    let records = CAPTURE.0.lock().unwrap();
    assert!(records.iter().any(|(level, _)| *level == Level::Debug));
    for (level, message) in &*records {
        assert_ne!(*level, Level::Trace, "HTTP wire logging was enabled");
        assert!(
            ![PASSWORD, SECRET, TICKET, BEARER, SESSION]
                .iter()
                .any(|value| message.contains(value)),
            "HTTP logging exposed a credential fixture",
        );
    }
}
