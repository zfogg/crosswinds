use axum::{
    extract::{
        State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode},
    response::Response,
};
use crosswinds_matchmaker::{
    accounts, auth_api,
    db_exec::{DbResult, get_client, traced_opt},
    storage,
};
use gotel::{
    opentelemetry::{KeyValue, metrics::Counter},
    process::Span,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock, Weak},
    time::{Duration, Instant},
};
use tokio::sync::{broadcast, watch};
use uuid::Uuid;

use crate::{Service, database_error};

const PCM_BYTES: usize = 640;
type Channel = broadcast::Sender<Frame>;

#[derive(Clone)]
struct Frame {
    sender: Uuid,
    payload: axum::body::Bytes,
}

#[derive(Default)]
pub(super) struct VoiceHub {
    parties: Mutex<HashMap<Uuid, Weak<Channel>>>,
    revision: watch::Sender<u64>,
}

impl VoiceHub {
    pub(super) fn membership_changed(&self) {
        self.revision
            .send_modify(|revision| *revision = revision.wrapping_add(1));
    }

    fn channel(&self, party: Uuid) -> Arc<Channel> {
        let mut parties = self.parties.lock().expect("voice hub lock");
        parties.retain(|_, channel| channel.strong_count() != 0);
        if let Some(channel) = parties.get(&party).and_then(Weak::upgrade) {
            return channel;
        }
        let channel = Arc::new(broadcast::channel(24).0);
        parties.insert(party, Arc::downgrade(&channel));
        channel
    }
}

async fn access(service: &Service, token: &str) -> DbResult<Option<(Uuid, Uuid, i64, Vec<Uuid>)>> {
    let Some(account) = accounts::authenticate(&service.pool, token, storage::now()).await? else {
        return Ok(None);
    };
    let client = get_client(&service.pool).await?;
    let row = traced_opt(
        "get_voice_access",
        "SELECT m.party_id, p.public_tag, ARRAY(...)::uuid[] AS blocks FROM social_members m JOIN players p ON p.id = m.player_id WHERE m.player_id = $1",
        1,
        || async {
            let stmt = crosswinds_db::queries::rooms::get_voice_access();
            stmt.bind(&client, &account.id).opt().await
        },
    )
    .await?;
    Ok(row.and_then(|row| Some((row.party_id, account.id, row.public_tag?, row.blocks))))
}

pub(super) async fn upgrade(
    State(service): State<Arc<Service>>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, (StatusCode, &'static str)> {
    let denied = (StatusCode::FORBIDDEN, "Join a party to use voice");
    let token = auth_api::bearer(&headers).ok_or(denied)?.to_owned();
    let revision = service.voice.revision.subscribe();
    let (party, player, tag, blocks) = access(&service, &token)
        .await
        .map_err(database_error)?
        .ok_or(denied)?;
    Ok(ws
        .max_message_size(1024)
        .max_frame_size(1024)
        .on_upgrade(move |socket| async move {
            let span = Span::start("party.voice");
            let outcome = relay(
                socket,
                &service,
                token,
                (party, player, tag, blocks),
                revision,
            )
            .await;
            static SESSIONS: OnceLock<Counter<u64>> = OnceLock::new();
            if let Some(meter) = gotel::process::meter("crosswinds") {
                SESSIONS
                    .get_or_init(|| meter.u64_counter("party.voice_sessions").build())
                    .add(1, &[KeyValue::new("outcome", outcome)]);
            }
            span.finish(outcome, (outcome == "failed").then_some("voice.relay"));
        }))
}

async fn relay(
    mut socket: WebSocket,
    service: &Service,
    token: String,
    initial: (Uuid, Uuid, i64, Vec<Uuid>),
    mut revision: watch::Receiver<u64>,
) -> &'static str {
    let (party, player, tag, mut blocked) = initial;
    let channel = service.voice.channel(party);
    let mut received = channel.subscribe();
    let interval = Duration::from_secs(4);
    let mut recheck = tokio::time::interval_at(tokio::time::Instant::now() + interval, interval);
    if socket.send(Message::Text("ready".into())).await.is_err() {
        return "failed";
    }
    let mut next_frame = Instant::now();
    let mut keepalive = tokio::time::interval_at(
        tokio::time::Instant::now() + Duration::from_secs(15),
        Duration::from_secs(15),
    );
    loop {
        tokio::select! {
            biased;
            _ = revision.changed() => {
                match access(service, &token).await {
                    Ok(Some((current, _, _, blocks))) if current == party => blocked = blocks,
                    Ok(_) => return "membership_ended",
                    Err(_) => return "failed",
                }
            }
            _ = recheck.tick() => {
                match access(service, &token).await {
                    Ok(Some((current, _, _, blocks))) if current == party => blocked = blocks,
                    Ok(_) => return "membership_ended",
                    Err(_) => return "failed",
                }
            }
            _ = keepalive.tick() => {
                if !matches!(tokio::time::timeout(Duration::from_millis(150), socket.send(Message::Ping(Default::default()))).await, Ok(Ok(()))) {
                    return "failed";
                }
            }
            frame = socket.recv() => match frame {
                Some(Ok(Message::Binary(audio))) if audio.len() == PCM_BYTES && Instant::now() >= next_frame => {
                    next_frame = Instant::now() + Duration::from_millis(12);
                    let mut payload = Vec::with_capacity(8 + PCM_BYTES);
                    payload.extend_from_slice(&tag.to_le_bytes());
                    payload.extend_from_slice(&audio);
                    let _ = channel.send(Frame { sender: player, payload: payload.into() });
                }
                Some(Ok(Message::Close(_))) | None => return "closed",
                Some(Err(_)) => return "failed",
                _ => {}
            },
            frame = received.recv() => {
                if let Ok(frame) = frame && frame.sender != player && !blocked.contains(&frame.sender) {
                    match tokio::time::timeout(Duration::from_millis(150), socket.send(Message::Binary(frame.payload))).await {
                        Ok(Ok(())) => {}
                        _ => return "failed",
                    }
                }
            }
        }
    }
}
