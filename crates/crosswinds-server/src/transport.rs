use bevy_app::{App, AppExit, FixedUpdate, PostUpdate, PreUpdate, ScheduleRunnerPlugin, Update};
use bevy_ecs::prelude::*;
use bevy_time::TimePlugin;
use crosswinds_protocol::{
    Baseline, CampaignMap, CampaignProtocol, ClientRoomMessage, InputFrame, NETCODE_PROTOCOL_ID,
    PlayerId, RoomChannel, RoomPhase, ServerRoomMessage, ServerTick, Snapshot, SnapshotChannel,
};
use crosswinds_sim::MATCH_TICK_HZ;
use lightyear::{
    netcode::{Key, try_generate_key},
    prelude::server::{NetcodeConfig, NetcodeServer, ServerPlugins, ServerUdpIo, Start},
    prelude::{
        Connected, ConnectionSystems, Link, LinkSystems, Linked, LocalAddr, MessageReceiver,
        MessageSender, PeerId, RemoteId,
    },
};
use std::{
    fs,
    io::{self, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use crate::{
    config::Config,
    input_validation::SeatInput,
    lobby::{Lobby, SEAT_COUNT, Transition},
    match_host::LiveRound,
    reconnect::{Reconnect, identify, ticket},
    replication::Visibility,
};

#[derive(Default)]
struct Session {
    connection: Option<Entity>,
    reconnect: Reconnect,
    reserved_until: Option<ServerTick>,
    input: SeatInput,
}

#[derive(Resource)]
struct Room {
    public: SocketAddr,
    key: Key,
    lobby: Lobby,
    sessions: [Session; SEAT_COUNT],
    grace_ticks: u64,
    tick: ServerTick,
    seed: u64,
    round: Option<LiveRound>,
    visibility: Visibility,
    snapshot_hz: u32,
    metrics: Option<super::metrics::CampaignMetrics>,
    managed: bool,
}

type Connections<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static RemoteId,
        Option<&'static mut MessageReceiver<ClientRoomMessage>>,
        Option<&'static mut MessageReceiver<InputFrame>>,
        &'static mut MessageSender<ServerRoomMessage>,
        &'static mut MessageSender<Baseline>,
        &'static mut MessageSender<Snapshot>,
    ),
    With<Connected>,
>;

fn fresh_key() -> io::Result<Key> {
    try_generate_key().map_err(|error| io::Error::other(error.to_string()))
}

pub fn serve(config: Config) -> io::Result<()> {
    let key = fresh_key()?;
    let (mut app, bound) = build_room(&config, key)?;
    let public = app.world().resource::<Room>().public;
    fs::create_dir(&config.invites)?;
    for i in 0..SEAT_COUNT {
        let path = config.invites.join(format!("seat-{:02}.token", i + 1));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options
            .open(path)?
            .write_all(&ticket(public, key, PlayerId(i as u8), false)?)?;
    }
    println!(
        "Campaign room listening on {bound}. Seat invitations saved in {}.",
        config.invites.display()
    );
    if let Some(path) = config.managed_room {
        atomic_write(&path.join("ready"), b"ready")?;
        app.insert_resource(ManagedRoom {
            path,
            heartbeat: Instant::now(),
            launched: Instant::now(),
            started: false,
            result_written: None,
        });
        app.add_systems(Update, managed_room);
    }
    app.run();
    Ok(())
}

fn build_room(config: &Config, key: Key) -> io::Result<(App, SocketAddr)> {
    let seed = u64::from_le_bytes(fresh_key()?[..8].try_into().expect("slice length"));
    let public = config.public_address.unwrap_or(config.bind);
    if public.ip().is_unspecified() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "--public-address is required when binding to all interfaces",
        ));
    }
    let tick_duration = Duration::from_secs_f64(1.0 / f64::from(MATCH_TICK_HZ));
    let mut app = App::new();
    app.add_plugins(bevy_log::LogPlugin::default());
    app.add_plugins((
        TimePlugin,
        ScheduleRunnerPlugin::run_loop(tick_duration / 4),
        ServerPlugins { tick_duration },
        CampaignProtocol,
    ))
    .insert_resource(Room {
        public,
        key,
        lobby: Lobby::new(u64::from(config.load_timeout) * u64::from(MATCH_TICK_HZ)),
        sessions: std::array::from_fn(|_| Session::default()),
        grace_ticks: u64::from(config.reconnect_grace) * u64::from(MATCH_TICK_HZ),
        tick: 0,
        seed,
        round: None,
        visibility: Visibility::default(),
        snapshot_hz: config.snapshot_hz,
        managed: config.managed_room.is_some(),
        metrics: config
            .profile
            .then(super::metrics::CampaignMetrics::default),
    })
    .add_systems(Update, receive)
    .add_systems(FixedUpdate, tick_room);
    if config.profile {
        app.add_systems(
            PreUpdate,
            measure_receive
                .after(LinkSystems::Receive)
                .before(ConnectionSystems::Receive),
        )
        .add_systems(
            PostUpdate,
            measure_send
                .after(ConnectionSystems::Send)
                .before(LinkSystems::Send),
        );
    }

    let netcode = NetcodeConfig::default()
        .with_protocol_id(NETCODE_PROTOCOL_ID)
        .with_key(key)
        .with_max_clients(SEAT_COUNT)
        .with_additional_expected_addresses([public]);
    app.finish();
    app.cleanup();
    let endpoint = app
        .world_mut()
        .spawn((
            NetcodeServer::new(netcode),
            ServerUdpIo,
            LocalAddr(config.bind),
        ))
        .id();
    app.world_mut().trigger(Start { entity: endpoint });
    app.world_mut().flush();
    if app.world().get::<Linked>(endpoint).is_none() {
        return Err(io::Error::other(format!(
            "could not listen on {}",
            config.bind
        )));
    }

    let bound = app
        .world()
        .get::<LocalAddr>(endpoint)
        .expect("endpoint has an address")
        .0;
    app.world_mut().resource_mut::<Room>().public = config.public_address.unwrap_or(bound);
    Ok((app, bound))
}

fn receive(mut room: ResMut<Room>, mut connections: Connections) {
    let mut changed = false;
    let mut transition = None;
    let mut new_seats = [false; SEAT_COUNT];
    for (entity, remote, mut messages, mut inputs, mut sender, _, _) in &mut connections {
        let PeerId::Netcode(peer_id) = remote.0 else {
            continue;
        };
        let Some((player, reconnect)) = identify(peer_id) else {
            continue;
        };
        let slot = usize::from(player.0);
        for message in messages.iter_mut().flat_map(|receiver| receiver.receive()) {
            if let ClientRoomMessage::Hello {
                compatibility,
                reconnect: proof,
            } = message
            {
                if let Err(reason) = compatibility.validate() {
                    sender.send::<RoomChannel>(ServerRoomMessage::Incompatible(reason));
                    continue;
                }
                if room.sessions[slot].connection.is_some()
                    || !room.sessions[slot].reconnect.accepts(reconnect, proof)
                {
                    sender.send::<RoomChannel>(ServerRoomMessage::JoinDenied);
                    continue;
                }
                let Ok(next) = fresh_key() else { continue };
                let Ok(reconnect_ticket) = ticket(room.public, room.key, player, true) else {
                    continue;
                };
                if !room.lobby.connect(player) {
                    sender.send::<RoomChannel>(ServerRoomMessage::JoinDenied);
                    continue;
                }
                let session = &mut room.sessions[slot];
                session.connection = Some(entity);
                let next = session.reconnect.offer(proof, next);
                session.reserved_until = None;
                new_seats[slot] = true;
                bevy_log::info!(seat = player.0 + 1, reconnect, "Campaign seat joined");
                sender.send::<RoomChannel>(ServerRoomMessage::Welcome {
                    player,
                    reconnect: next,
                    reconnect_ticket: reconnect_ticket.to_vec(),
                });
                changed = true;
                continue;
            }
            if room.sessions[slot].connection != Some(entity) {
                continue;
            }
            let now = room.tick;
            let next = match message {
                ClientRoomMessage::Pick(hero) => {
                    changed |= room.lobby.pick(player, hero);
                    None
                }
                ClientRoomMessage::Ready(ready) => {
                    changed = true;
                    room.lobby.ready(player, ready, now)
                }
                ClientRoomMessage::Loaded(id) => {
                    changed = true;
                    room.lobby.loaded(player, id, now)
                }
                ClientRoomMessage::ReturnToRoom if !room.managed => {
                    room.lobby.return_to_room(player)
                }
                ClientRoomMessage::ReturnToRoom => None,
                ClientRoomMessage::ConfirmReconnect(proof) => {
                    room.sessions[slot].reconnect.confirm(proof);
                    None
                }
                ClientRoomMessage::Hello { .. } => unreachable!(),
            };
            transition = next.or(transition);
        }
        for input in inputs.iter_mut().flat_map(|receiver| receiver.receive()) {
            if let RoomPhase::Playing { match_id } = room.lobby.roster().phase
                && room.sessions[slot].connection == Some(entity)
            {
                let now = room.tick;
                let _ = room.sessions[slot].input.submit(match_id, now, input);
            }
        }
    }
    room.apply_transition(transition);
    if changed || transition.is_some() {
        broadcast(&room, &mut connections, new_seats, transition);
    }
}

fn tick_room(mut room: ResMut<Room>, mut connections: Connections) {
    let started = room.metrics.as_ref().map(|_| Instant::now());
    room.tick += 1;
    let now = room.tick;
    let grace = room.grace_ticks;
    let mut transition = None;
    let mut changed = false;
    for i in 0..SEAT_COUNT {
        let player = PlayerId(i as u8);
        let session = &mut room.sessions[i];
        if session
            .connection
            .is_some_and(|entity| connections.get(entity).is_err())
        {
            session.connection = None;
            session.input.disconnect();
            session.reserved_until = Some(now + grace);
            transition = room.lobby.disconnect(player).or(transition);
            changed = true;
        } else if session
            .reserved_until
            .is_some_and(|deadline| now >= deadline)
        {
            session.reserved_until = None;
            if room.lobby.hand_to_bot(player) {
                if let Some(round) = &mut room.round {
                    round.sim.give_control_to_bot(player.into());
                }
                changed = true;
            }
        }
    }
    transition = room.lobby.tick(now).or(transition);
    room.apply_transition(transition);
    let mut finished = false;
    if matches!(room.lobby.roster().phase, RoomPhase::Playing { .. }) {
        let inputs = std::array::from_fn(|i| room.sessions[i].input.for_tick(now));
        let round = room.round.as_mut().expect("started round");
        if let Some(winner) = round.step(now, inputs) {
            finished = room.lobby.finish(winner);
            changed |= finished;
        }
    }
    let snapshot_hz = u64::from(room.snapshot_hz);
    let tick_hz = u64::from(MATCH_TICK_HZ);
    let snapshot_due = now * snapshot_hz / tick_hz != (now - 1) * snapshot_hz / tick_hz;
    if finished || (snapshot_due && matches!(room.lobby.roster().phase, RoomPhase::Playing { .. }))
    {
        for (i, session) in room.sessions.iter().enumerate() {
            let Some(entity) = session.connection else {
                continue;
            };
            let Ok((_, _, _, _, _, mut baselines, mut snapshots)) = connections.get_mut(entity)
            else {
                continue;
            };
            let snapshot = room.snapshot(i).expect("active round");
            if finished {
                baselines.send::<RoomChannel>(Baseline(snapshot));
            } else {
                snapshots.send::<SnapshotChannel>(snapshot);
            }
        }
    }
    if changed || transition.is_some() {
        // Deliver the final baseline before making Results actionable.
        broadcast(&room, &mut connections, [false; SEAT_COUNT], transition);
    }
    if let Some(started) = started
        && let Some((id, minions)) = room
            .round
            .as_ref()
            .map(|round| (round.id, round.sim.minions().len()))
        && (finished || matches!(room.lobby.roster().phase, RoomPhase::Playing { .. }))
    {
        room.metrics.as_mut().expect("profiling enabled").record(
            started.elapsed(),
            id,
            minions,
            finished,
        );
    }
}

fn measure_receive(mut room: ResMut<Room>, mut links: Query<&mut Link>) {
    if !matches!(room.lobby.roster().phase, RoomPhase::Playing { .. }) {
        return;
    }
    let mut packets = Vec::new();
    let mut received = [0; SEAT_COUNT];
    for (i, session) in room.sessions.iter().enumerate() {
        if let Some(entity) = session.connection
            && let Ok(mut link) = links.get_mut(entity)
        {
            packets.extend(link.recv.drain());
            received[i] = packets.iter().map(|packet| packet.len()).sum();
            for packet in packets.drain(..) {
                link.recv.push_raw(packet);
            }
        }
    }
    let metrics = room.metrics.as_mut().expect("profiling enabled");
    for (total, bytes) in metrics.inbound.iter_mut().zip(received) {
        *total += bytes;
    }
}

fn measure_send(mut room: ResMut<Room>, mut links: Query<&mut Link>) {
    if !matches!(room.lobby.roster().phase, RoomPhase::Playing { .. }) {
        return;
    }
    let mut packets = Vec::new();
    let mut sent = [0; SEAT_COUNT];
    for (i, session) in room.sessions.iter().enumerate() {
        if let Some(entity) = session.connection
            && let Ok(mut link) = links.get_mut(entity)
        {
            packets.extend(link.send.drain());
            sent[i] = packets.iter().map(|packet| packet.len()).sum();
            for packet in packets.drain(..) {
                link.send.push(packet);
            }
        }
    }
    let metrics = room.metrics.as_mut().expect("profiling enabled");
    for (total, bytes) in metrics.outbound.iter_mut().zip(sent) {
        *total += bytes;
    }
}

impl Room {
    fn apply_transition(&mut self, transition: Option<Transition>) {
        match transition {
            Some(Transition::Load(id)) => {
                self.round = Some(LiveRound::new(id, self.lobby.roster()));
            }
            Some(Transition::CancelLoad(_) | Transition::Reset) => {
                self.round = None;
                for session in &mut self.sessions {
                    session.input = SeatInput::default();
                    session.reserved_until = None;
                }
            }
            _ => {}
        }
    }

    fn snapshot(&self, i: usize) -> Option<Snapshot> {
        Some(self.visibility.snapshot(
            self.round.as_ref()?,
            PlayerId(i as u8),
            self.tick,
            self.sessions[i].input.last_processed(),
        ))
    }
}

fn broadcast(
    room: &Room,
    connections: &mut Connections,
    new_seats: [bool; SEAT_COUNT],
    transition: Option<Transition>,
) {
    for (i, session) in room.sessions.iter().enumerate() {
        let Some(entity) = session.connection else {
            continue;
        };
        let Ok((_, _, _, _, mut sender, mut baselines, _)) = connections.get_mut(entity) else {
            continue;
        };
        sender.send::<RoomChannel>(ServerRoomMessage::Roster(room.lobby.roster().clone()));
        if (new_seats[i] || matches!(transition, Some(Transition::Load(_))))
            && let Some(snapshot) = room.snapshot(i)
        {
            sender.send::<RoomChannel>(ServerRoomMessage::Load {
                match_id: snapshot.match_id,
                map: CampaignMap::GaleReach,
                seed: room.seed ^ snapshot.match_id.0,
            });
            baselines.send::<RoomChannel>(Baseline(snapshot));
        }
    }
}

#[cfg(test)]
mod tests;

#[derive(Resource)]
struct ManagedRoom {
    path: PathBuf,
    heartbeat: Instant,
    launched: Instant,
    started: bool,
    result_written: Option<Instant>,
}

fn atomic_write(path: &Path, content: &[u8]) -> io::Result<()> {
    let temp = path.with_extension("tmp");
    fs::write(&temp, content)?;
    fs::rename(temp, path)
}

fn managed_room(
    room: Res<Room>,
    mut managed: ResMut<ManagedRoom>,
    mut exit: MessageWriter<AppExit>,
) {
    if managed.heartbeat.elapsed() < Duration::from_secs(1) {
        return;
    }
    managed.heartbeat = Instant::now();
    let phase = room.lobby.roster().phase;
    managed.started |= matches!(phase, RoomPhase::Playing { .. } | RoomPhase::Results { .. });
    let age = managed.launched.elapsed();
    if managed
        .result_written
        .is_some_and(|written| written.elapsed() >= Duration::from_secs(30))
        || (!managed.started && age >= Duration::from_secs(600))
        || age >= Duration::from_secs(4 * 3600)
    {
        exit.write(AppExit::Success);
        return;
    }
    let progress: &[u8] = if matches!(phase, RoomPhase::Playing { .. } | RoomPhase::Results { .. })
    {
        b"playing"
    } else {
        b"lobby"
    };
    if let Err(error) = atomic_write(&managed.path.join("heartbeat"), progress) {
        bevy_log::warn!(%error, "Could not write Campaign room heartbeat");
    }
    if managed.result_written.is_none()
        && let RoomPhase::Results { winner, .. } = phase
    {
        let result = match winner {
            crosswinds_protocol::Team::Tide => b"0",
            crosswinds_protocol::Team::Gale => b"1",
        };
        match atomic_write(&managed.path.join("result"), result) {
            Ok(()) => managed.result_written = Some(Instant::now()),
            Err(error) => bevy_log::warn!(%error, "Could not publish the Campaign result"),
        }
    }
}
