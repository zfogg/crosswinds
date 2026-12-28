use crate::{
    campaign_api::matchmaker_endpoint,
    devices::{DeviceSelection, open_output_sink},
    party_voice_audio as audio,
};
use bevy::prelude::Resource;
use gotel::process::Span;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::ErrorKind,
    net::{TcpStream, ToSocketAddrs},
    num::{NonZeroU16, NonZeroU32},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use tungstenite::{
    Message, client::IntoClientRequest, protocol::WebSocketConfig, stream::MaybeTlsStream,
};

#[derive(Resource, Default)]
pub(crate) struct Voice {
    connection: Option<Connection>,
    status: Option<&'static str>,
}

#[derive(Default)]
struct Controls {
    stop: AtomicBool,
    talking: AtomicBool,
    muted: Mutex<BTreeSet<i64>>,
}

struct Connection {
    controls: Arc<Controls>,
    notifications: Mutex<mpsc::Receiver<Result<(), &'static str>>>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.controls.stop.store(true, Ordering::Release);
        self.controls.talking.store(false, Ordering::Release);
    }
}

impl Voice {
    pub(crate) fn active(&self) -> bool {
        self.connection.is_some()
    }
    pub(crate) fn status(&self) -> Option<&'static str> {
        self.status
    }

    pub(crate) fn toggle(
        &mut self,
        token: &str,
        speakers: Option<DeviceSelection>,
        speakers_cli: Option<String>,
        microphone: Option<DeviceSelection>,
        microphone_cli: Option<String>,
    ) {
        if self.active() {
            self.stop();
            return;
        }
        let controls = Arc::new(Controls::default());
        let worker = controls.clone();
        let token = token.to_owned();
        let (send, receive) = mpsc::channel();
        self.status = Some("Joining party voice…");
        self.connection = Some(Connection {
            controls,
            notifications: Mutex::new(receive),
        });
        std::thread::spawn(move || {
            let span = Span::start("party.voice_client");
            let result = run(
                &token,
                &worker,
                &send,
                speakers.as_ref(),
                speakers_cli.as_deref(),
                microphone.as_ref(),
                microphone_cli.as_deref(),
            );
            span.finish(
                if result.is_ok() { "closed" } else { "failed" },
                result.err().map(|_| "voice.client"),
            );
            if let Err(error) = result {
                let _ = send.send(Err(error));
            }
        });
    }

    pub(crate) fn stop(&mut self) {
        self.connection = None;
        self.status = None;
    }

    pub(crate) fn update(&mut self, talking: bool, muted: &BTreeSet<String>) {
        let Some(connection) = &self.connection else {
            return;
        };
        connection
            .controls
            .talking
            .store(talking, Ordering::Release);
        if let Ok(mut current) = connection.controls.muted.lock() {
            *current = muted.iter().filter_map(|tag| tag.parse().ok()).collect();
        }
        let event =
            connection
                .notifications
                .lock()
                .ok()
                .and_then(|receiver| match receiver.try_recv() {
                    Ok(event) => Some(event),
                    Err(mpsc::TryRecvError::Disconnected) => Some(Err("Party voice disconnected.")),
                    Err(mpsc::TryRecvError::Empty) => None,
                });
        match event {
            Some(Ok(())) => self.status = Some("Hold B to talk"),
            Some(Err(error)) => {
                self.connection = None;
                self.status = Some(error);
            }
            None => {}
        }
    }
}

fn run(
    token: &str,
    controls: &Controls,
    notify: &mpsc::Sender<Result<(), &'static str>>,
    speakers: Option<&DeviceSelection>,
    speakers_cli: Option<&str>,
    microphone: Option<&DeviceSelection>,
    microphone_cli: Option<&str>,
) -> Result<(), &'static str> {
    let endpoint = matchmaker_endpoint()
        .map_err(|_| "The matchmaking address is invalid.")?
        .ok_or("Campaign matchmaking is not configured.")?;
    let address = endpoint
        .replacen("https://", "wss://", 1)
        .replacen("http://", "ws://", 1);
    let mut request = format!("{address}/v1/social/voice")
        .into_client_request()
        .map_err(|_| "The voice address is invalid.")?;
    request.headers_mut().insert(
        tungstenite::http::header::AUTHORIZATION,
        format!("Bearer {token}")
            .parse()
            .map_err(|_| "Sign in to use party voice.")?,
    );
    let host = request
        .uri()
        .host()
        .ok_or("The voice address is invalid.")?
        .trim_matches(['[', ']']);
    let port = request
        .uri()
        .port_u16()
        .unwrap_or(if request.uri().scheme_str() == Some("wss") {
            443
        } else {
            80
        });
    let tcp = (host, port)
        .to_socket_addrs()
        .map_err(|_| "Could not resolve the voice server.")?
        .find_map(|target| TcpStream::connect_timeout(&target, Duration::from_secs(3)).ok())
        .ok_or("Could not reach party voice.")?;
    tcp.set_read_timeout(Some(Duration::from_secs(3))).ok();
    tcp.set_write_timeout(Some(Duration::from_secs(3))).ok();
    let (mut socket, _) = tungstenite::client_tls_with_config(
        request,
        tcp,
        Some(
            WebSocketConfig::default()
                .max_message_size(Some(1024))
                .max_frame_size(Some(1024)),
        ),
        None,
    )
    .map_err(|_| "Could not join party voice.")?;
    let sock = match socket.get_mut() {
        MaybeTlsStream::Plain(sock) => sock,
        MaybeTlsStream::Rustls(sock) => &mut sock.sock,
        _ => return Err("Unsupported voice connection."),
    };
    sock.set_nodelay(true).ok();
    sock.set_read_timeout(Some(Duration::from_millis(15))).ok();
    sock.set_write_timeout(Some(Duration::from_millis(200)))
        .ok();
    if controls.stop.load(Ordering::Acquire) {
        return Ok(());
    }
    let (output, _speaker_fallback) =
        open_output_sink(speakers, speakers_cli).map_err(|_| "Could not open the audio output.")?;
    let mut players = BTreeMap::<i64, rodio::Player>::new();
    let talking = Arc::new(AtomicBool::new(false));
    let microphone_failed = Arc::new(AtomicBool::new(false));
    let (send, receive) = mpsc::sync_channel(8);
    let _input = audio::input(
        talking.clone(),
        send,
        microphone_failed.clone(),
        microphone,
        microphone_cli,
    )?;
    let _ = notify.send(Ok(()));
    while !controls.stop.load(Ordering::Acquire) {
        if microphone_failed.load(Ordering::Acquire) {
            return Err("The microphone disconnected.");
        }
        let pressed = controls.talking.load(Ordering::Acquire);
        talking.store(pressed, Ordering::Release);
        while let Ok(frame) = receive.try_recv() {
            if pressed {
                socket
                    .send(Message::Binary(frame.to_vec().into()))
                    .map_err(|_| "Party voice disconnected.")?;
            }
        }
        if let Ok(muted) = controls.muted.lock() {
            players.retain(|tag, _| !muted.contains(tag));
        }
        match socket.read() {
            Ok(Message::Binary(packet)) if packet.len() == 8 + audio::FRAME_BYTES => {
                let tag = i64::from_le_bytes(packet[..8].try_into().expect("tag header"));
                if controls
                    .muted
                    .lock()
                    .is_ok_and(|muted| muted.contains(&tag))
                {
                    players.remove(&tag);
                    continue;
                }
                if players.len() >= 12 && !players.contains_key(&tag) {
                    players.retain(|_, player| !player.empty());
                }
                if players.len() >= 12 && !players.contains_key(&tag) {
                    continue;
                }
                let player = players
                    .entry(tag)
                    .or_insert_with(|| rodio::Player::connect_new(output.mixer()));
                if player.len() < 6 {
                    let samples: Vec<_> = packet[8..]
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|sample| f32::from(i16::from_le_bytes(*sample)) / 32768.0)
                        .collect();
                    player.append(rodio::buffer::SamplesBuffer::new(
                        NonZeroU16::MIN,
                        NonZeroU32::new(audio::SAMPLE_RATE).expect("nonzero sample rate"),
                        samples,
                    ));
                }
            }
            Ok(Message::Close(_)) => return Err("Party voice disconnected."),
            Err(tungstenite::Error::Io(error))
                if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return Err("Party voice disconnected."),
            _ => {}
        }
    }
    let _ = socket.close(None);
    Ok(())
}
