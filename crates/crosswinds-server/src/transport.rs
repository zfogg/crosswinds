use bevy_app::{App, FixedUpdate, ScheduleRunnerPlugin, Update};
use bevy_ecs::prelude::*;
use bevy_time::TimePlugin;
use crosswinds_protocol::{
    CampaignMap, CampaignProtocol, ClientRoomMessage, InputFrame, NETCODE_PROTOCOL_ID, PlayerId,
    RoomChannel, RoomPhase, ServerRoomMessage, ServerTick,
};
use crosswinds_sim::MATCH_TICK_HZ;
use lightyear::{
    netcode::{Key, try_generate_key},
    prelude::server::{NetcodeConfig, NetcodeServer, ServerPlugins, ServerUdpIo, Start},
    prelude::{Connected, Linked, LocalAddr, MessageReceiver, MessageSender, PeerId, RemoteId},
};
use std::{
    fs,
    io::{self, Write},
    net::SocketAddr,
    time::Duration,
};

use crate::{
    config::Config,
    input_validation::SeatInput,
    lobby::{Lobby, SEAT_COUNT, Transition},
    reconnect::{Reconnect, identify, ticket},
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
    })
    .add_systems(Update, receive)
    .add_systems(FixedUpdate, tick_room);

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
    for (entity, remote, mut messages, mut inputs, mut sender) in &mut connections {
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
    if changed || transition.is_some() {
        broadcast(&room, &mut connections, transition);
    }
}

fn tick_room(mut room: ResMut<Room>, mut connections: Connections) {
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
            changed |= room.lobby.hand_to_bot(player);
        }
    }
    transition = room.lobby.tick(now).or(transition);
    if changed || transition.is_some() {
        broadcast(&room, &mut connections, transition);
    }
}

fn broadcast(room: &Room, connections: &mut Connections, transition: Option<Transition>) {
    for session in &room.sessions {
        let Some(entity) = session.connection else {
            continue;
        };
        let Ok((_, _, _, _, mut sender)) = connections.get_mut(entity) else {
            continue;
        };
        sender.send::<RoomChannel>(ServerRoomMessage::Roster(room.lobby.roster().clone()));
        if let Some(Transition::Load(match_id)) = transition {
            sender.send::<RoomChannel>(ServerRoomMessage::Load {
                match_id,
                map: CampaignMap::GaleReach,
                seed: room.seed ^ match_id.0,
            });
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
    struct Inbox(Vec<ServerRoomMessage>);

    fn record_messages(
        mut inbox: ResMut<Inbox>,
        mut messages: Query<&mut MessageReceiver<ServerRoomMessage>>,
    ) {
        for mut receiver in &mut messages {
            inbox.0.extend(receiver.receive());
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
}
