use bevy_app::{App, FixedUpdate, PostUpdate, PreUpdate, ScheduleRunnerPlugin, Update};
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
                session.reconnect.rotate(next);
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
                ClientRoomMessage::ReturnToRoom => room.lobby.return_to_room(player),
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
    if changed || transition.is_some() {
        broadcast(&room, &mut connections, [false; SEAT_COUNT], transition);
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
mod tests {
    use super::*;
    use crosswinds_protocol::{Compatibility, Incompatible};
    use lightyear::{
        netcode::ConnectToken,
        prelude::client::{ClientPlugins, NetcodeClient, NetcodeConfig},
        prelude::{Authentication, Connect, Disconnect, Disconnected, PeerAddr, UdpIo},
    };
    use std::{path::PathBuf, thread, time::Instant};

    struct TestClient {
        app: App,
        entity: Entity,
    }

    #[derive(Default, Resource)]
    struct Inbox(Vec<ServerRoomMessage>, Option<Snapshot>);

    fn record_messages(
        mut inbox: ResMut<Inbox>,
        mut messages: Query<&mut MessageReceiver<ServerRoomMessage>>,
        mut baselines: Query<&mut MessageReceiver<Baseline>>,
        mut snapshots: Query<&mut MessageReceiver<Snapshot>>,
    ) {
        for mut receiver in &mut messages {
            inbox.0.extend(receiver.receive());
        }
        for mut receiver in &mut baselines {
            for Baseline(snapshot) in receiver.receive() {
                inbox.1 = Some(snapshot);
            }
        }
        for mut receiver in &mut snapshots {
            for snapshot in receiver.receive() {
                if inbox.1.as_ref().is_none_or(|latest| {
                    (snapshot.match_id, snapshot.tick) > (latest.match_id, latest.tick)
                }) {
                    inbox.1 = Some(snapshot);
                }
            }
        }
    }

    impl TestClient {
        fn connect(address: SocketAddr, ticket: &[u8]) -> Self {
            let mut app = App::new();
            app.add_plugins((
                ClientPlugins {
                    tick_duration: Duration::from_secs_f64(1.0 / 60.0),
                },
                CampaignProtocol,
            ))
            .init_resource::<Inbox>()
            .add_systems(Update, record_messages);
            app.finish();
            app.cleanup();
            let token = ConnectToken::try_from_bytes(ticket).unwrap();
            let entity = app
                .world_mut()
                .spawn((
                    NetcodeClient::new(Authentication::Token(token), NetcodeConfig::default())
                        .unwrap(),
                    UdpIo::default(),
                    LocalAddr("127.0.0.1:0".parse().unwrap()),
                    PeerAddr(address),
                ))
                .id();
            app.world_mut().trigger(Connect { entity });
            Self { app, entity }
        }

        #[track_caller]
        fn exchange(
            &mut self,
            server: &mut App,
            compatibility: Compatibility,
            reconnect: Option<Key>,
        ) -> ServerRoomMessage {
            let mut sent = false;
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                self.app.update();
                server.update();
                let mut entity = self.app.world_mut().entity_mut(self.entity);
                if !sent && entity.contains::<Connected>() {
                    entity
                        .get_mut::<MessageSender<ClientRoomMessage>>()
                        .unwrap()
                        .send::<RoomChannel>(ClientRoomMessage::Hello {
                            compatibility,
                            reconnect,
                        });
                    sent = true;
                }
                if let Some(reply) = self
                    .app
                    .world_mut()
                    .resource_mut::<Inbox>()
                    .0
                    .drain(..)
                    .find(|msg| !matches!(msg, ServerRoomMessage::Roster(_)))
                {
                    return reply;
                }
                thread::sleep(Duration::from_millis(2));
            }
            panic!(
                "server did not answer the UDP handshake (hello sent: {sent}, client disconnected: {:?}, seats: {:?})",
                self.app.world().get::<Disconnected>(self.entity),
                server.world().resource::<Room>().lobby.roster().seats,
            );
        }

        fn disconnect(mut self, server: &mut App, player: PlayerId) {
            self.app.world_mut().trigger(Disconnect {
                entity: self.entity,
            });
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                self.app.update();
                server.update();
                if !server.world().resource::<Room>().lobby.roster().seats[usize::from(player.0)]
                    .connected
                {
                    return;
                }
                thread::sleep(Duration::from_millis(2));
            }
            panic!("the seat was not released after disconnect");
        }
    }

    #[test]
    fn udp_admission_verifies_content_and_rotates_the_reconnect_credential() {
        let config = Config {
            bind: "127.0.0.1:0".parse().unwrap(),
            public_address: None,
            invites: PathBuf::new(),
            load_timeout: 45,
            reconnect_grace: 90,
            snapshot_hz: 20,
            profile: false,
        };
        let key = fresh_key().unwrap();
        let (mut server, address) = build_room(&config, key).unwrap();
        let player = PlayerId(0);
        let initial = ticket(address, key, player, false).unwrap();
        let mut client = TestClient::connect(address, &initial);
        let mut wrong = Compatibility::current();
        wrong.gameplay_hash[0] ^= 1;
        assert_eq!(
            client.exchange(&mut server, wrong, None),
            ServerRoomMessage::Incompatible(Incompatible::GameplayContent)
        );
        let ServerRoomMessage::Welcome {
            player: admitted,
            reconnect,
            reconnect_ticket,
        } = client.exchange(&mut server, Compatibility::current(), None)
        else {
            panic!("server did not admit a compatible client")
        };
        assert_eq!(admitted, player);
        client.disconnect(&mut server, player);
        let mut client = TestClient::connect(address, &reconnect_ticket);
        assert_eq!(
            client.exchange(&mut server, Compatibility::current(), None),
            ServerRoomMessage::JoinDenied
        );
        let ServerRoomMessage::Welcome {
            player: rejoined,
            reconnect: rotated,
            ..
        } = client.exchange(&mut server, Compatibility::current(), Some(reconnect))
        else {
            panic!("server did not admit the returning client")
        };
        assert_eq!(rejoined, player);
        assert_ne!(reconnect, rotated);
    }

    #[test]
    fn ten_udp_clients_capture_the_anchor_break_a_core_and_rematch() {
        use bevy_time::TimeUpdateStrategy;
        use crosswinds_protocol::{
            AbilitySlot, Action, Aim, AnchorFrame, HeroPick, InputChannel, MatchId, TEAM_SIZE, Team,
        };
        use crosswinds_sim::{Navigator, Terrain, TowerLine};
        use glam::{Vec2, Vec3};

        let config = Config {
            bind: "127.0.0.1:0".parse().unwrap(),
            public_address: None,
            invites: PathBuf::new(),
            load_timeout: 45,
            reconnect_grace: 90,
            snapshot_hz: 20,
            profile: true,
        };
        let key = fresh_key().unwrap();
        let (mut server, address) = build_room(&config, key).unwrap();
        let step = Duration::from_secs_f64(1.0 / f64::from(MATCH_TICK_HZ));
        server.insert_resource(TimeUpdateStrategy::ManualDuration(step));
        let mut clients: Vec<_> = (0..SEAT_COUNT)
            .map(|i| {
                let invite = ticket(address, key, PlayerId(i as u8), false).unwrap();
                let mut client = TestClient::connect(address, &invite);
                client
                    .app
                    .insert_resource(TimeUpdateStrategy::ManualDuration(step));
                client
            })
            .collect();

        fn cycle(server: &mut App, clients: &mut [TestClient]) {
            for client in clients {
                client.app.update();
            }
            server.update();
        }

        fn send(client: &mut TestClient, message: ClientRoomMessage) {
            client
                .app
                .world_mut()
                .get_mut::<MessageSender<ClientRoomMessage>>(client.entity)
                .unwrap()
                .send::<RoomChannel>(message);
        }

        let mut sent_hello = [false; SEAT_COUNT];
        for _ in 0..360 {
            cycle(&mut server, &mut clients);
            for (client, sent) in clients.iter_mut().zip(&mut sent_hello) {
                if !*sent && client.app.world().get::<Connected>(client.entity).is_some() {
                    send(
                        client,
                        ClientRoomMessage::Hello {
                            compatibility: Compatibility::current(),
                            reconnect: None,
                        },
                    );
                    *sent = true;
                }
            }
            if server
                .world()
                .resource::<Room>()
                .lobby
                .roster()
                .seats
                .iter()
                .all(|seat| seat.connected)
            {
                break;
            }
        }
        assert!(
            server
                .world()
                .resource::<Room>()
                .lobby
                .roster()
                .seats
                .iter()
                .all(|seat| seat.connected)
        );

        let terrain = Terrain::gale_reach();
        let anchor = Vec3::from_array(terrain.anchor().position) + Vec3::Y;
        let core = terrain.core_position(crosswinds_sim::Team::Gale)
            + Vec3::Y * crosswinds_sim::CORE_RADIUS;
        let defense: Vec<_> = terrain
            .towers
            .iter()
            .enumerate()
            .filter(|(_, site)| {
                site.team == crosswinds_sim::Team::Gale
                    && (site.lane.as_deref() == Some("stormway")
                        || site.line == TowerLine::CoreGuard)
            })
            .map(|(id, site)| {
                (
                    id as u32,
                    Vec3::from_array(site.position) + Vec3::Y * crosswinds_sim::TOWER_RADIUS,
                )
            })
            .collect();

        for number in 1..=2 {
            for client in &mut clients {
                send(client, ClientRoomMessage::Pick(HeroPick::Sable));
                send(client, ClientRoomMessage::Ready(true));
            }
            let id = MatchId(number);
            for _ in 0..240 {
                cycle(&mut server, &mut clients);
                if clients.iter().all(|client| {
                    client
                        .app
                        .world()
                        .resource::<Inbox>()
                        .1
                        .as_ref()
                        .is_some_and(|frame| frame.match_id == id)
                }) {
                    break;
                }
            }
            for client in &mut clients {
                let baseline = client
                    .app
                    .world()
                    .resource::<Inbox>()
                    .1
                    .as_ref()
                    .expect("starting baseline");
                assert_eq!(baseline.match_id, id);
                assert_eq!(baseline.heroes.len(), SEAT_COUNT);
                assert_eq!(baseline.towers.len(), 22);
                assert!(
                    baseline.cores.iter().all(
                        |core| core.protected && core.health == crosswinds_sim::CORE_MAX_HEALTH
                    )
                );
                client.app.world_mut().resource_mut::<Inbox>().0.clear();
                send(client, ClientRoomMessage::Loaded(id));
            }
            for _ in 0..240 {
                cycle(&mut server, &mut clients);
                if server.world().resource::<Room>().lobby.roster().phase
                    == (RoomPhase::Playing { match_id: id })
                {
                    break;
                }
            }
            assert_eq!(
                server.world().resource::<Room>().lobby.roster().phase,
                RoomPhase::Playing { match_id: id }
            );

            let mut navigators: [Navigator; SEAT_COUNT] =
                std::array::from_fn(|_| Navigator::default());
            let mut took_anchor = false;
            let mut elapsed = 0;
            let attempts = if number == 1 { 60 * 360 } else { 180 };
            for sequence in 0..attempts {
                let now = server.world().resource::<Room>().tick;
                for (i, client) in clients.iter_mut().enumerate() {
                    let frame = client
                        .app
                        .world()
                        .resource::<Inbox>()
                        .1
                        .as_ref()
                        .expect("playing state");
                    let hero = frame
                        .heroes
                        .iter()
                        .find(|hero| hero.player == PlayerId(i as u8))
                        .unwrap();
                    let position = Vec3::from_array(hero.position);
                    let bridge_open = matches!(frame.anchor, AnchorFrame::Open { .. });
                    took_anchor |= bridge_open;
                    let visible = |target: Vec3| {
                        position.distance_squared(target) < 17.0f32.powi(2)
                            && terrain
                                .sphere_cast_in_match(
                                    position.to_array(),
                                    target.to_array(),
                                    0.12,
                                    bridge_open,
                                )
                                .is_none()
                    };
                    let mut destination = if i < TEAM_SIZE { anchor } else { position };
                    let mut target = None;
                    if i < TEAM_SIZE && took_anchor {
                        let remaining = |id| {
                            frame
                                .towers
                                .iter()
                                .any(|tower| tower.id == id && tower.health > 0.0)
                        };
                        let tower = defense
                            .iter()
                            .filter(|(id, _)| remaining(*id))
                            .map(|(_, position)| *position)
                            .min_by(|a, b| {
                                a.distance_squared(position)
                                    .total_cmp(&b.distance_squared(position))
                            });
                        destination = tower.unwrap_or(core).with_y(position.y);
                        let attack = tower.unwrap_or(core);
                        target = visible(attack).then_some(attack).or_else(|| {
                            frame
                                .minions
                                .iter()
                                .filter(|unit| unit.team == Team::Gale)
                                .map(|unit| {
                                    Vec3::from_array(unit.position)
                                        + Vec3::Y * crosswinds_sim::MINION_MODEL_LIFT
                                })
                                .filter(|point| visible(*point))
                                .min_by(|a, b| {
                                    a.distance_squared(position)
                                        .total_cmp(&b.distance_squared(position))
                                })
                        });
                    }
                    // Give each player a distinct facing and feed the same UDP input path as a desktop client.
                    let steer = if i < TEAM_SIZE
                        && hero.health > 0.0
                        && position.distance_squared(destination) > 1.2f32.powi(2)
                        && (target.is_none()
                            || destination.distance_squared(position) > 15.5f32.powi(2))
                    {
                        navigators[i]
                            .walking_heading(
                                terrain,
                                position,
                                Vec2::new(destination.x, destination.z),
                                bridge_open,
                            )
                            .with_y(0.0)
                            .normalize_or_zero()
                    } else {
                        Vec3::ZERO
                    };
                    let facing = steer
                        .try_normalize()
                        .unwrap_or_else(|| Vec3::from_array(hero.facing));
                    let aim = target.map_or(Aim::Direction(facing.to_array()), |target| {
                        Aim::GroundPoint(target.to_array())
                    });
                    let command = InputFrame {
                        match_id: id,
                        sequence,
                        tick: now + 2,
                        movement: [steer.x, steer.z],
                        facing: [facing.x, facing.z],
                        aim,
                        attack_held: target.is_some(),
                        action: if hero.skill_points > 0 {
                            Some(Action::RankUp(AbilitySlot::First))
                        } else if target.is_some() && sequence % 4 == 0 {
                            Some(Action::Cast(AbilitySlot::First))
                        } else {
                            None
                        },
                    };
                    client
                        .app
                        .world_mut()
                        .get_mut::<MessageSender<InputFrame>>(client.entity)
                        .unwrap()
                        .send::<InputChannel>(command);
                }
                cycle(&mut server, &mut clients);
                elapsed = sequence;
                if matches!(
                    server.world().resource::<Room>().lobby.roster().phase,
                    RoomPhase::Results { .. }
                ) {
                    break;
                }
                if sequence % 120 == 0 {
                    for client in &mut clients {
                        client.app.world_mut().resource_mut::<Inbox>().0.clear();
                    }
                }
            }
            for _ in 0..20 {
                cycle(&mut server, &mut clients);
            }
            if number == 2 {
                assert!(clients.iter().all(|client| {
                    client
                        .app
                        .world()
                        .resource::<Inbox>()
                        .1
                        .as_ref()
                        .is_some_and(|frame| {
                            frame.match_id == id && frame.last_input.is_some() && frame.time > 1.0
                        })
                }));
                break;
            }
            assert!(took_anchor, "Tide did not capture the storm anchor");
            let roster = server.world().resource::<Room>().lobby.roster();
            let RoomPhase::Results { winner, .. } = roster.phase else {
                let round = server.world().resource::<Room>().round.as_ref().unwrap();
                panic!(
                    "no core defeat after {} ticks; tide positions {:?}; gale core {}",
                    elapsed,
                    round
                        .sim
                        .heroes()
                        .filter(|hero| hero.team == crosswinds_sim::Team::Tide)
                        .map(|hero| hero.position)
                        .collect::<Vec<_>>(),
                    round.sim.gale_core
                );
            };
            assert_eq!(winner, Team::Tide);
            for client in &mut clients {
                let inbox = client.app.world().resource::<Inbox>();
                assert_eq!(inbox.0.iter().filter(|event| matches!(event, ServerRoomMessage::Roster(roster) if roster.phase == RoomPhase::Results { match_id: id, winner })).count(), 1);
                assert_eq!(inbox.1.as_ref().unwrap().cores[1].health, 0.0);
                send(client, ClientRoomMessage::ReturnToRoom);
            }
            for _ in 0..60 {
                cycle(&mut server, &mut clients);
                if server.world().resource::<Room>().lobby.roster().phase == RoomPhase::ReadyUp {
                    break;
                }
            }
            assert_eq!(
                server.world().resource::<Room>().lobby.roster().phase,
                RoomPhase::ReadyUp
            );
        }
    }
}
