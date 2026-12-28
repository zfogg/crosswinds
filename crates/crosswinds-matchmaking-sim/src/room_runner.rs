use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use bevy_app::{App, Update};
use bevy_ecs::prelude::*;
use crosswinds_protocol::{
    Baseline, CampaignProtocol, ClientRoomMessage, Compatibility, HeroPick, InputChannel,
    InputFrame, MatchId, PlayerId, RoomChannel, RoomMode, RoomPhase, ServerRoomMessage, ServerTick,
    Snapshot, Team,
};
use gotel::process::Span as Operation;
use lightyear::{
    netcode::ConnectToken,
    prelude::{
        Authentication, Connect, Connected, Disconnect, LocalAddr, MessageReceiver, MessageSender,
        PeerAddr, UdpIo,
        client::{ClientPlugins, NetcodeClient, NetcodeConfig},
    },
};
use tokio::sync::{Mutex, mpsc, watch};

use crate::driver::{LiveMatchDriver, SEAT_COUNT, hero_for_seat};

#[derive(Clone, Debug)]
pub struct SeatAssignment {
    pub seat: u8,
    pub invitation: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct MatchOutcome {
    pub wall_secs: f64,
    pub reason: &'static str,
}

#[derive(Clone)]
struct ActiveMatch {
    seat_tx: mpsc::UnboundedSender<SeatAssignment>,
    done_rx: watch::Receiver<Option<MatchOutcome>>,
}

pub struct RoomCoordinator {
    min_skirmish_secs: u64,
    max_match_secs: u64,
    matches: Mutex<HashMap<String, ActiveMatch>>,
    completed_matches: AtomicU64,
    total_match_secs_ms: AtomicU64,
    metrics: Option<SimRoomMetrics>,
}

struct SimRoomMetrics {
    active_matches: gotel::opentelemetry::metrics::UpDownCounter<i64>,
    completed_matches: gotel::opentelemetry::metrics::Counter<u64>,
    match_duration: gotel::opentelemetry::metrics::Histogram<f64>,
}

impl SimRoomMetrics {
    fn new() -> Option<Self> {
        let meter = gotel::process::meter("crosswinds")?;
        Some(Self {
            active_matches: meter
                .i64_up_down_counter("sim.matches.active")
                .with_unit("{match}")
                .build(),
            completed_matches: meter
                .u64_counter("sim.matches.completed")
                .with_unit("{match}")
                .build(),
            match_duration: meter
                .f64_histogram("sim.match.duration")
                .with_unit("s")
                .build(),
        })
    }
}

impl RoomCoordinator {
    pub fn new(min_skirmish_secs: u64, max_match_secs: u64) -> Arc<Self> {
        Arc::new(Self {
            min_skirmish_secs,
            max_match_secs,
            matches: Mutex::new(HashMap::new()),
            completed_matches: AtomicU64::new(0),
            total_match_secs_ms: AtomicU64::new(0),
            metrics: SimRoomMetrics::new(),
        })
    }

    pub async fn active_match_count(&self) -> usize {
        self.matches.lock().await.len()
    }

    pub fn completed_stats(&self) -> (u64, f64) {
        let completed = self.completed_matches.load(Ordering::Relaxed);
        let avg_secs = if completed > 0 {
            (self.total_match_secs_ms.load(Ordering::Relaxed) as f64 / 1000.0) / completed as f64
        } else {
            0.0
        };
        (completed, avg_secs)
    }

    pub async fn join_assigned_match(
        self: &Arc<Self>,
        match_id: String,
        mode: RoomMode,
        assignment: SeatAssignment,
    ) -> watch::Receiver<Option<MatchOutcome>> {
        let mut guard = self.matches.lock().await;
        if let Some(active) = guard.get(&match_id) {
            let _ = active.seat_tx.send(assignment);
            return active.done_rx.clone();
        }

        let (seat_tx, seat_rx) = mpsc::unbounded_channel();
        let (done_tx, done_rx) = watch::channel(None);
        let _ = seat_tx.send(assignment);
        guard.insert(
            match_id.clone(),
            ActiveMatch {
                seat_tx,
                done_rx: done_rx.clone(),
            },
        );
        drop(guard);

        if let Some(metrics) = &self.metrics {
            metrics.active_matches.add(1, &[]);
        }

        let coordinator = Arc::clone(self);
        let run_match_id = match_id.clone();
        let min_skirmish = self.min_skirmish_secs;
        let max_match = self.max_match_secs;

        tokio::spawn(async move {
            let outcome = tokio::task::spawn_blocking(move || {
                run_match_thread(run_match_id, mode, seat_rx, min_skirmish, max_match)
            })
            .await
            .unwrap_or(MatchOutcome {
                wall_secs: 0.0,
                reason: "runner_panicked",
            });

            coordinator
                .completed_matches
                .fetch_add(1, Ordering::Relaxed);
            coordinator
                .total_match_secs_ms
                .fetch_add((outcome.wall_secs * 1000.0) as u64, Ordering::Relaxed);
            if let Some(metrics) = &coordinator.metrics {
                metrics.active_matches.add(-1, &[]);
                metrics.completed_matches.add(
                    1,
                    &[gotel::opentelemetry::KeyValue::new(
                        "reason",
                        outcome.reason,
                    )],
                );
                metrics.match_duration.record(outcome.wall_secs, &[]);
            }
            let _ = done_tx.send(Some(outcome));
            coordinator.matches.lock().await.remove(&match_id);
        });

        done_rx
    }
}

#[derive(Default, Resource)]
struct SeatInbox {
    messages: Vec<ServerRoomMessage>,
    snapshot: Option<Snapshot>,
}

type PendingSockets<'w, 's> =
    Query<'w, 's, (Entity, &'static PeerAddr), (With<NetcodeClient>, Without<LocalAddr>)>;

type RoomMessages<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut MessageReceiver<ServerRoomMessage>,
        &'static mut MessageSender<ClientRoomMessage>,
    ),
>;

fn attach_local_addr(mut commands: Commands, peers: PendingSockets) {
    for (entity, addr) in &peers {
        let local = if addr.0.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        };
        commands
            .entity(entity)
            .insert(LocalAddr(local.parse().expect("wildcard socket address")));
        commands.trigger(Connect { entity });
    }
}

fn collect_room_messages(
    mut inbox: ResMut<SeatInbox>,
    mut messages: RoomMessages,
    mut baselines: Query<&mut MessageReceiver<Baseline>>,
    mut snapshots: Query<&mut MessageReceiver<Snapshot>>,
) {
    for (mut receiver, mut sender) in &mut messages {
        for message in receiver.receive() {
            if let ServerRoomMessage::Welcome { reconnect, .. } = &message {
                sender.send::<RoomChannel>(ClientRoomMessage::ConfirmReconnect(*reconnect));
            }
            inbox.messages.push(message);
        }
    }
    for mut receiver in &mut baselines {
        for Baseline(snapshot) in receiver.receive() {
            inbox.snapshot = Some(snapshot);
        }
    }
    for mut receiver in &mut snapshots {
        for snapshot in receiver.receive() {
            if inbox.snapshot.as_ref().is_none_or(|latest| {
                (snapshot.match_id, snapshot.tick) > (latest.match_id, latest.tick)
            }) {
                inbox.snapshot = Some(snapshot);
            }
        }
    }
}

struct SeatRuntime {
    app: App,
    entity: Entity,
    hero: HeroPick,
    sent_hello: bool,
    player: Option<PlayerId>,
    phase: Option<RoomPhase>,
    loaded: Option<MatchId>,
    latest_seen: ServerTick,
    last_received: Option<Instant>,
    last_sent: ServerTick,
    recent_inputs: [Option<InputFrame>; 2],
    sequence: u32,
}

impl SeatRuntime {
    fn connect(seat: u8, invitation: &[u8]) -> Option<Self> {
        let Ok(token) = ConnectToken::try_from_bytes(invitation) else {
            bevy_log::warn!("Simulated seat {seat} received invalid ConnectToken");
            return None;
        };
        let Ok(netcode) =
            NetcodeClient::new(Authentication::Token(token), NetcodeConfig::default())
        else {
            bevy_log::warn!("Simulated seat {seat} failed to initialize NetcodeClient");
            return None;
        };
        let mut app = App::new();
        app.add_plugins((
            ClientPlugins {
                tick_duration: Duration::from_secs_f64(1.0 / 60.0),
            },
            CampaignProtocol,
        ))
        .init_resource::<SeatInbox>()
        .add_systems(Update, (attach_local_addr, collect_room_messages));
        app.finish();
        app.cleanup();

        let entity = app.world_mut().spawn((netcode, UdpIo::default())).id();
        Some(Self {
            app,
            entity,
            hero: hero_for_seat(seat),
            sent_hello: false,
            player: None,
            phase: None,
            loaded: None,
            latest_seen: 0,
            last_received: None,
            last_sent: 0,
            recent_inputs: [None; 2],
            sequence: 0,
        })
    }
}

fn match_seed(match_id: &str) -> u64 {
    let hash = blake3::hash(match_id.as_bytes());
    u64::from_le_bytes(hash.as_bytes()[..8].try_into().expect("8-byte slice"))
}

fn run_match_thread(
    match_id: String,
    mode: RoomMode,
    mut seat_rx: mpsc::UnboundedReceiver<SeatAssignment>,
    min_skirmish_secs: u64,
    max_match_secs: u64,
) -> MatchOutcome {
    let span = Operation::start("sim.match.run");
    span.attribute("game.mode", mode.name());

    let seed = match_seed(&match_id);
    let push_team = if seed.is_multiple_of(2) {
        Team::Tide
    } else {
        Team::Gale
    };
    let skirmish_secs = (min_skirmish_secs + (seed % 16)) as f32;
    let mut driver = LiveMatchDriver::new(push_team, skirmish_secs);

    let mut seats: [Option<SeatRuntime>; SEAT_COUNT] = std::array::from_fn(|_| None);
    let launched = Instant::now();
    let mut play_started: Option<Instant> = None;
    let mut result_seen: Option<(Instant, Team)> = None;
    let mut latest_sim_secs = 0.0f32;
    let mut reason = "completed";

    bevy_log::info!(
        name: "sim.match_started",
        {
            game.mode = mode.name(),
            sim.target_winner = if push_team == Team::Tide { "tide" } else { "gale" },
            sim.skirmish_secs = f64::from(skirmish_secs),
        },
        "Live simulated match runner started"
    );

    loop {
        while let Ok(assignment) = seat_rx.try_recv() {
            let idx = usize::from(assignment.seat);
            if idx >= SEAT_COUNT || seats[idx].is_some() {
                continue;
            }
            seats[idx] = SeatRuntime::connect(assignment.seat, &assignment.invitation);
        }

        for (idx, seat_slot) in seats.iter_mut().enumerate() {
            let Some(seat) = seat_slot.as_mut() else {
                continue;
            };
            seat.app.update();
            if seat.app.world().get::<Connected>(seat.entity).is_none() {
                continue;
            }

            let mut outbound = Vec::new();
            if !seat.sent_hello {
                seat.sent_hello = true;
                outbound.push(ClientRoomMessage::Hello {
                    compatibility: Compatibility::current(),
                    reconnect: None,
                });
            }

            let incoming =
                std::mem::take(&mut seat.app.world_mut().resource_mut::<SeatInbox>().messages);
            for msg in incoming {
                match msg {
                    ServerRoomMessage::Welcome { player, .. } => {
                        seat.player = Some(player);
                    }
                    ServerRoomMessage::Roster(roster) => {
                        let prev = seat.phase;
                        seat.phase = Some(roster.phase);
                        match roster.phase {
                            RoomPhase::ReadyUp if prev != Some(RoomPhase::ReadyUp) => {
                                outbound.push(ClientRoomMessage::Pick(seat.hero));
                                outbound.push(ClientRoomMessage::Ready(true));
                            }
                            RoomPhase::Draft {
                                stage: crosswinds_protocol::DraftStage::TeamUniquePick,
                                ..
                            } if !matches!(
                                prev,
                                Some(RoomPhase::Draft {
                                    stage: crosswinds_protocol::DraftStage::TeamUniquePick,
                                    ..
                                })
                            ) =>
                            {
                                outbound.push(ClientRoomMessage::LockHero(seat.hero));
                            }
                            RoomPhase::Draft {
                                stage: crosswinds_protocol::DraftStage::Finalization,
                                ..
                            } if !matches!(
                                prev,
                                Some(RoomPhase::Draft {
                                    stage: crosswinds_protocol::DraftStage::Finalization,
                                    ..
                                })
                            ) =>
                            {
                                outbound.push(ClientRoomMessage::Ready(true));
                            }
                            _ => {}
                        }
                        if matches!(roster.phase, RoomPhase::Playing { .. })
                            && play_started.is_none()
                        {
                            play_started = Some(Instant::now());
                        }
                        if let RoomPhase::Results { winner, .. } = roster.phase
                            && result_seen.is_none()
                        {
                            result_seen = Some((Instant::now(), winner));
                        }
                    }
                    ServerRoomMessage::JoinDenied | ServerRoomMessage::Incompatible(_) => {
                        bevy_log::warn!("Simulated seat {idx} rejected by room server");
                    }
                    _ => {}
                }
            }

            let snapshot = seat.app.world().resource::<SeatInbox>().snapshot.clone();
            if let (Some(snapshot), Some(phase)) = (snapshot.as_ref(), seat.phase) {
                if snapshot.time > latest_sim_secs {
                    latest_sim_secs = snapshot.time;
                }
                match phase {
                    RoomPhase::Loading { match_id: mid }
                        if mid == snapshot.match_id && seat.loaded != Some(mid) =>
                    {
                        seat.loaded = Some(mid);
                        outbound.push(ClientRoomMessage::Loaded(mid));
                    }
                    RoomPhase::Playing { .. } => {
                        if seat.latest_seen != snapshot.tick {
                            seat.latest_seen = snapshot.tick;
                            seat.last_received = Some(Instant::now());
                        }
                        let elapsed_ticks = seat
                            .last_received
                            .map_or(0, |seen| (seen.elapsed().as_secs_f64() * 60.0) as u64);
                        let target_tick = snapshot.tick + elapsed_ticks + 3;
                        if target_tick > seat.last_sent {
                            let frame = driver.input(idx, snapshot, seat.sequence, target_tick);
                            seat.sequence = seat.sequence.wrapping_add(1);
                            seat.last_sent = target_tick;
                            if let Some(mut sender) = seat
                                .app
                                .world_mut()
                                .get_mut::<MessageSender<InputFrame>>(seat.entity)
                            {
                                for previous in seat.recent_inputs.iter().rev().flatten() {
                                    sender.send::<InputChannel>(*previous);
                                }
                                sender.send::<InputChannel>(frame);
                            }
                            seat.recent_inputs = [seat.recent_inputs[1], Some(frame)];
                        }
                    }
                    _ => {}
                }
            }

            if !outbound.is_empty()
                && let Some(mut sender) = seat
                    .app
                    .world_mut()
                    .get_mut::<MessageSender<ClientRoomMessage>>(seat.entity)
            {
                for message in outbound {
                    sender.send::<RoomChannel>(message);
                }
            }
        }

        if let Some((seen_at, _)) = result_seen
            && seen_at.elapsed() >= Duration::from_secs(2)
        {
            break;
        }
        if launched.elapsed() >= Duration::from_secs(max_match_secs) {
            reason = "timeout";
            break;
        }
        thread::sleep(Duration::from_millis(12));
    }

    let connected_seats = seats.iter().filter(|seat| seat.is_some()).count();
    for seat in seats.iter_mut().flatten() {
        seat.app.world_mut().trigger(Disconnect {
            entity: seat.entity,
        });
    }
    for _ in 0..8 {
        for seat in seats.iter_mut().flatten() {
            seat.app.update();
        }
        thread::sleep(Duration::from_millis(10));
    }

    let wall_secs = play_started
        .map(|started| started.elapsed().as_secs_f64())
        .unwrap_or_else(|| launched.elapsed().as_secs_f64());
    let winner = result_seen.map(|(_, w)| w);
    let winner_name = match winner {
        Some(Team::Tide) => "tide",
        Some(Team::Gale) => "gale",
        None => "none",
    };

    span.attribute("sim.winner", winner_name);
    span.attribute("sim.duration_secs", wall_secs);
    span.attribute("sim.game_secs", f64::from(latest_sim_secs));
    span.attribute("sim.connected_seats", connected_seats as i64);
    span.finish(reason, None);

    bevy_log::info!(
        name: "sim.match_completed",
        {
            game.mode = mode.name(),
            sim.winner = winner_name,
            sim.duration_secs = wall_secs,
            sim.game_secs = f64::from(latest_sim_secs),
            sim.connected_seats = connected_seats as i64,
            outcome = reason,
        },
        "Live simulated match completed"
    );

    MatchOutcome { wall_secs, reason }
}
