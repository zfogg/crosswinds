use super::*;
use crosswinds_protocol::{Compatibility, Incompatible};
use lightyear::prelude::{Disconnect, Disconnected};
use std::{path::PathBuf, thread, time::Instant};

#[path = "../../tests/support/udp.rs"]
mod udp;
use udp::{ConfirmWelcome, Inbox, TestClient};

impl TestClient {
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
            let mut inbox = self.app.world_mut().resource_mut::<Inbox>();
            if let Some(index) = inbox
                .0
                .iter()
                .position(|msg| !matches!(msg, ServerRoomMessage::Roster(_)))
            {
                return inbox.0.remove(index);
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
fn canceled_managed_room_exits_before_opening_its_socket() {
    let nonce = u64::from_le_bytes(fresh_key().unwrap()[..8].try_into().unwrap());
    let directory = std::env::temp_dir().join(format!("crosswinds-room-canceled-{nonce:016x}"));
    std::fs::create_dir(&directory).unwrap();
    let marker = directory.join(ROOM_CANCEL_FILE);
    std::fs::write(&marker, []).unwrap();
    let occupied = std::net::UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    let result = serve(Config {
        bind: occupied.local_addr().unwrap(),
        public_address: None,
        invites: directory.join("invites"),
        load_timeout: 45,
        reconnect_grace: 90,
        snapshot_hz: 20,
        profile: false,
        managed_room: Some(directory.clone()),
        random_seed: None,
        room: Default::default(),
    });
    assert!(!directory.join("invites").exists());
    std::fs::remove_file(marker).unwrap();
    std::fs::remove_dir(directory).unwrap();
    result.unwrap();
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
        managed_room: None,
        random_seed: None,
        room: Default::default(),
    };
    let key = fresh_key().unwrap();
    let (mut server, address) = build_room(&config, key).unwrap();
    let player = PlayerId(0);
    let initial = ticket(address, key, player, false).unwrap();
    let mut client = TestClient::connect(address, &initial);
    let mut wrong = Compatibility::current();
    wrong.version += 1;
    assert_eq!(
        client.exchange(&mut server, wrong, None),
        ServerRoomMessage::Incompatible(Incompatible::ProtocolVersion)
    );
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
fn managed_profiles_reach_room_clients_and_survive_udp_reconnect() {
    use crosswinds_protocol::RoomProfile;

    let key = fresh_key().unwrap();
    let nonce = u64::from_le_bytes(key[..8].try_into().unwrap());
    let directory = std::env::temp_dir().join(format!("crosswinds-room-profiles-{nonce:016x}"));
    fs::create_dir(&directory).unwrap();
    let mut profiles = RoomProfiles::default();
    for (seat, tag) in [(2, "004821"), (8, "004822")] {
        profiles[seat] = Some(RoomProfile {
            display_name: "Stormcrow".into(),
            public_tag: tag.into(),
        });
    }
    let file = directory.join(ROOM_PROFILES_FILE);
    fs::write(&file, serde_json::to_vec(&profiles).unwrap()).unwrap();
    let config = Config {
        bind: "127.0.0.1:0".parse().unwrap(),
        public_address: None,
        invites: PathBuf::new(),
        load_timeout: 45,
        reconnect_grace: 90,
        snapshot_hz: 20,
        profile: false,
        managed_room: Some(directory.clone()),
        random_seed: None,
        room: Default::default(),
    };
    let room = build_room(&config, key);
    fs::remove_file(file).unwrap();
    fs::remove_dir(directory).unwrap();
    let (mut server, address) = room.unwrap();
    let seat = PlayerId(8);
    let initial = ticket(address, key, seat, false).unwrap();
    let check_roster = |client: &mut TestClient, server: &mut App| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            client.app.update();
            server.update();
            for message in &client.app.world().resource::<Inbox>().0 {
                if let ServerRoomMessage::Roster(roster) = message {
                    assert_eq!(roster.profiles, profiles);
                    assert_eq!(roster.profile(seat).unwrap().handle(), "Stormcrow#004822");
                    return;
                }
            }
            thread::sleep(Duration::from_millis(2));
        }
        panic!("no managed roster arrived over UDP");
    };
    let mut client = TestClient::connect(address, &initial);
    let ServerRoomMessage::Welcome {
        player,
        reconnect,
        reconnect_ticket,
    } = client.exchange(&mut server, Compatibility::current(), None)
    else {
        panic!("initial room admission failed");
    };
    assert_eq!(player, seat);
    check_roster(&mut client, &mut server);
    client.disconnect(&mut server, seat);
    let mut client = TestClient::connect(address, &reconnect_ticket);
    let ServerRoomMessage::Welcome { player, .. } =
        client.exchange(&mut server, Compatibility::current(), Some(reconnect))
    else {
        panic!("room reconnect failed");
    };
    assert_eq!(player, seat);
    check_roster(&mut client, &mut server);
}

#[test]
fn disconnected_seat_gets_a_bot_only_after_the_grace_period() {
    use bevy_time::TimeUpdateStrategy;
    use crosswinds_protocol::HeroPick;

    let config = Config {
        bind: "127.0.0.1:0".parse().unwrap(),
        public_address: None,
        invites: PathBuf::new(),
        load_timeout: 45,
        reconnect_grace: 1,
        snapshot_hz: 20,
        profile: false,
        managed_room: None,
        random_seed: None,
        room: Default::default(),
    };
    let key = fresh_key().unwrap();
    let (mut server, address) = build_room(&config, key).unwrap();
    let player = PlayerId(0);
    let invite = ticket(address, key, player, false).unwrap();
    let mut client = TestClient::connect(address, &invite);
    assert!(matches!(
        client.exchange(&mut server, Compatibility::current(), None),
        ServerRoomMessage::Welcome { .. }
    ));
    {
        let mut room = server.world_mut().resource_mut::<Room>();
        for i in 1..SEAT_COUNT {
            assert!(room.lobby.connect(PlayerId(i as u8)));
        }
        let now = room.tick;
        for i in 0..SEAT_COUNT {
            let id = PlayerId(i as u8);
            let hero = HeroPick::ALL[i % crosswinds_protocol::TEAM_SIZE];
            let _ = room.lobby.lock_hero(id, hero, now).expect("unique lock");
        }
        let mut loading = None;
        for i in 0..SEAT_COUNT {
            loading = room.lobby.ready(PlayerId(i as u8), true, now);
        }
        let Some(Transition::Load(id)) = loading else {
            panic!("expected a round")
        };
        room.apply_transition(loading);
        for i in 0..SEAT_COUNT {
            room.lobby.loaded(PlayerId(i as u8), id, now);
        }
        let RoomPhase::Scheduled { start_tick, .. } = room.lobby.roster().phase else {
            panic!("expected scheduled start");
        };
        room.tick = start_tick;
        assert_eq!(room.lobby.tick(start_tick), Some(Transition::Start(id)));
    }
    client.disconnect(&mut server, player);
    let (deadline, position) = {
        let room = server.world().resource::<Room>();
        assert!(!room.lobby.roster().seats[0].bot);
        (
            room.sessions[0].reserved_until.unwrap(),
            room.round.as_ref().unwrap().sim.hero.position,
        )
    };
    server.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        f64::from(crosswinds_sim::MATCH_TICK_SECONDS),
    )));
    for _ in 0..240 {
        if server.world().resource::<Time<Real>>().elapsed() >= deadline {
            break;
        }
        assert!(!server.world().resource::<Room>().lobby.roster().seats[0].bot);
        server.update();
    }
    assert!(server.world().resource::<Room>().lobby.roster().seats[0].bot);
    // The bot waits through the first four match seconds before advancing.
    for _ in 0..300 {
        server.update();
    }
    let room = server.world().resource::<Room>();
    assert!(!room.lobby.roster().seats[0].connected);
    assert!(
        room.round
            .as_ref()
            .unwrap()
            .sim
            .hero
            .position
            .distance(position)
            > 0.1
    );
}

#[test]
fn interrupted_welcome_can_be_retried_with_the_last_delivered_credential() {
    let config = Config {
        bind: "127.0.0.1:0".parse().unwrap(),
        public_address: None,
        invites: PathBuf::new(),
        load_timeout: 45,
        reconnect_grace: 90,
        snapshot_hz: 20,
        profile: false,
        managed_room: None,
        random_seed: None,
        room: Default::default(),
    };
    let key = fresh_key().unwrap();
    let (mut server, address) = build_room(&config, key).unwrap();
    let player = PlayerId(0);
    let invitation = ticket(address, key, player, false).unwrap();
    let join = |server: &mut App, ticket: &[u8], proof, confirm| {
        let mut client = TestClient::connect(address, ticket);
        client.app.world_mut().resource_mut::<ConfirmWelcome>().0 = confirm;
        let ServerRoomMessage::Welcome {
            player: admitted,
            reconnect,
            reconnect_ticket,
        } = client.exchange(server, Compatibility::current(), proof)
        else {
            panic!("the last delivered credential should still admit its seat");
        };
        assert_eq!(admitted, player);
        (client, reconnect, reconnect_ticket)
    };

    let (client, interrupted, _) = join(&mut server, &invitation, None, false);
    client.disconnect(&mut server, player);
    let (mut client, current, reconnect_ticket) = join(&mut server, &invitation, None, true);
    assert_eq!(interrupted, current);
    let deadline = Instant::now() + Duration::from_secs(5);
    while server.world().resource::<Room>().sessions[0]
        .reconnect
        .accepts(false, None)
    {
        assert!(
            Instant::now() < deadline,
            "Welcome acknowledgement did not arrive"
        );
        client.app.update();
        server.update();
        thread::sleep(Duration::from_millis(2));
    }
    client.disconnect(&mut server, player);
    let (client, pending, _) = join(&mut server, &reconnect_ticket, Some(current), false);
    assert_ne!(pending, current);
    client.disconnect(&mut server, player);
    let (client, retried, pending_ticket) =
        join(&mut server, &reconnect_ticket, Some(current), false);
    assert_eq!(retried, pending);
    client.disconnect(&mut server, player);
    let (_, next, _) = join(&mut server, &pending_ticket, Some(pending), true);
    assert_ne!(next, pending);
    assert!(
        !server.world().resource::<Room>().sessions[0]
            .reconnect
            .accepts(true, Some(current))
    );
}

#[test]
#[ignore = "fills selected seats in a running private room for a desktop smoke test"]
fn desktop_smoke_peers() {
    use crosswinds_protocol::{AbilitySlot, Action, Aim, GameplayEvent, HeroPick, InputChannel};

    let path =
        PathBuf::from(std::env::var_os("CROSSWINDS_SMOKE_INVITES").expect("invitation directory"));
    let address: SocketAddr = std::env::var("CROSSWINDS_SMOKE_ADDRESS")
        .expect("room address")
        .parse()
        .unwrap();
    let seats =
        std::env::var("CROSSWINDS_SMOKE_SEATS").unwrap_or_else(|_| "2,3,4,5,6,7,8,9,10".into());
    let expected_profiles: Option<RoomProfiles> = std::env::var_os("CROSSWINDS_SMOKE_PROFILES")
        .map(|path| {
            serde_json::from_slice(&fs::read(path).expect("managed room profile file"))
                .expect("valid managed room profile file")
        });
    let mut clients: Vec<_> = seats
        .split(',')
        .map(|seat| {
            let seat: u8 = seat.parse().expect("seat number");
            let ticket = std::fs::read(path.join(format!("seat-{seat:02}.token"))).unwrap();
            (TestClient::connect(address, &ticket), SmokeState::default())
        })
        .collect();
    let finish = std::env::var_os("CROSSWINDS_SMOKE_FINISH").is_some();
    let reconnect_enabled = std::env::var_os("CROSSWINDS_SMOKE_RECONNECT").is_some();
    let check_casts = std::env::var_os("CROSSWINDS_SMOKE_CASTS").is_some();
    let mut reconnect_started = false;
    let mut reconnected = false;
    let mut driver = CampaignDriver::new();
    let start = Instant::now();
    let duration = std::env::var("CROSSWINDS_SMOKE_DURATION")
        .ok()
        .map(|value| value.parse().expect("smoke duration in seconds"))
        .unwrap_or(if finish { 250 } else { 180 });
    while start.elapsed() < Duration::from_secs(duration) {
        for (client, smoke) in &mut clients {
            client.app.update();
            if client.app.world().get::<Connected>(client.entity).is_none() {
                continue;
            }
            let mut messages = Vec::new();
            if !smoke.sent_hello {
                smoke.sent_hello = true;
                messages.push(ClientRoomMessage::Hello {
                    compatibility: Compatibility::current(),
                    reconnect: smoke.reconnect,
                });
            }
            let inbox = client.app.world_mut().resource_mut::<Inbox>();
            let Inbox(messages_in, snapshot) = inbox.into_inner();
            for message in messages_in.drain(..) {
                match message {
                    ServerRoomMessage::Welcome {
                        player,
                        reconnect,
                        reconnect_ticket,
                    } => {
                        smoke.player = Some(player);
                        smoke.grant = Some((reconnect, reconnect_ticket));
                        if smoke.reconnect.take().is_some() {
                            reconnected = true;
                        } else {
                            let hero = HeroPick::ALL
                                [usize::from(player.0) % crosswinds_protocol::TEAM_SIZE];
                            messages.extend([
                                ClientRoomMessage::LockHero(hero),
                                ClientRoomMessage::Ready(true),
                            ]);
                        }
                    }
                    ServerRoomMessage::Roster(roster) => {
                        if let Some(expected) = &expected_profiles {
                            assert_eq!(&roster.profiles, expected);
                        }
                        if matches!(
                            roster.phase,
                            RoomPhase::Draft {
                                stage: crosswinds_protocol::DraftStage::Finalization,
                                ..
                            }
                        ) && smoke.phase != Some(roster.phase)
                        {
                            messages.push(ClientRoomMessage::Ready(true));
                        }
                        smoke.phase = Some(roster.phase);
                    }
                    ServerRoomMessage::JoinDenied | ServerRoomMessage::Incompatible(_) => {
                        panic!("desktop smoke peer could not join")
                    }
                    _ => {}
                }
            }
            if let (Some(player), Some(snapshot), Some(phase)) =
                (smoke.player, snapshot.as_ref(), smoke.phase)
            {
                if check_casts {
                    for event in &snapshot.events {
                        match event.effect {
                            GameplayEvent::AbilityStarted {
                                player: PlayerId(0),
                                slot: AbilitySlot::First,
                            } => smoke.cast_start = Some((event.tick, event.ordinal)),
                            GameplayEvent::AbilityReleased {
                                player: PlayerId(0),
                                slot: AbilitySlot::First,
                            } => smoke.cast_release = Some((event.tick, event.ordinal)),
                            _ => {}
                        }
                    }
                }
                match phase {
                    RoomPhase::Loading { match_id }
                        if match_id == snapshot.match_id && smoke.loaded != Some(match_id) =>
                    {
                        smoke.loaded = Some(match_id);
                        messages.push(ClientRoomMessage::Loaded(match_id));
                    }
                    RoomPhase::Playing { match_id } => {
                        if smoke.latest_seen != snapshot.tick {
                            smoke.latest_seen = snapshot.tick;
                            smoke.last_received = Some(Instant::now());
                        }
                        let elapsed = smoke
                            .last_received
                            .map_or(0, |seen| (seen.elapsed().as_secs_f64() * 60.0) as u64);
                        let tick = snapshot.tick + elapsed + 3;
                        if tick > smoke.last_sent {
                            let facing = snapshot
                                .heroes
                                .iter()
                                .find(|hero| hero.player == player)
                                .unwrap()
                                .facing;
                            let step = if (tick / 70 + u64::from(player.0)).is_multiple_of(2) {
                                0.8
                            } else {
                                -0.8
                            };
                            let frame = if finish {
                                driver.input(usize::from(player.0), snapshot, smoke.sequence, tick)
                            } else {
                                InputFrame {
                                    match_id,
                                    sequence: smoke.sequence,
                                    tick,
                                    movement: [facing[2] * step, -facing[0] * step],
                                    facing: [facing[0], facing[2]],
                                    aim: Aim::Direction(facing),
                                    attack_held: (tick + u64::from(player.0) * 8)
                                        .is_multiple_of(120),
                                    action: (check_casts
                                        && player == PlayerId(0)
                                        && smoke.sequence == 20)
                                        .then_some(Action::Cast(AbilitySlot::First)),
                                }
                            };
                            smoke.sequence = smoke.sequence.wrapping_add(1);
                            smoke.last_sent = tick;
                            let mut sender = client
                                .app
                                .world_mut()
                                .get_mut::<MessageSender<InputFrame>>(client.entity)
                                .unwrap();
                            // Match the client: resend its two latest frames over the
                            // unreliable input channel before sending the new frame.
                            for previous in smoke.recent_inputs.iter().rev().flatten() {
                                sender.send::<InputChannel>(*previous);
                            }
                            sender.send::<InputChannel>(frame);
                            smoke.recent_inputs = [smoke.recent_inputs[1], Some(frame)];
                        }
                    }
                    _ => {}
                }
            }
            for message in messages {
                client
                    .app
                    .world_mut()
                    .get_mut::<MessageSender<ClientRoomMessage>>(client.entity)
                    .unwrap()
                    .send::<RoomChannel>(message);
            }
        }
        if reconnect_enabled
            && !reconnect_started
            && let Some((client, smoke)) = clients.first_mut()
            && smoke.sequence > 30
            && let Some((proof, ticket)) = smoke.grant.take()
        {
            reconnect_started = true;
            client.app.world_mut().trigger(Disconnect {
                entity: client.entity,
            });
            let deadline = Instant::now() + Duration::from_millis(350);
            while Instant::now() < deadline {
                client.app.update();
                thread::sleep(Duration::from_millis(3));
            }
            *client = TestClient::connect(address, &ticket);
            smoke.reconnect = Some(proof);
            smoke.sent_hello = false;
        }
        if finish
            && clients.iter().all(|(_, smoke)| {
                matches!(
                    smoke.phase,
                    Some(RoomPhase::Results {
                        winner: crosswinds_protocol::Team::Tide,
                        ..
                    })
                )
            })
        {
            assert!(
                !reconnect_enabled || reconnected,
                "the first seat did not rejoin"
            );
            println!("All ten queue-assigned seats saw Tide destroy Gale's core.");
            return;
        }
        thread::sleep(Duration::from_millis(3));
    }
    assert!(
        !finish,
        "Ten queue-assigned clients did not reach a shared result in time"
    );
    assert!(clients.iter().all(|(_, smoke)| smoke.sequence > 0));
    if check_casts {
        let allies: Vec<_> = clients
            .iter()
            .filter(|(_, smoke)| smoke.player.is_some_and(|player| player.0 < 5))
            .collect();
        assert!(
            allies.len() >= 2,
            "the cast check needs at least two allied seats"
        );
        let start = allies[0]
            .1
            .cast_start
            .expect("no cast-start event observed");
        let release = allies[0]
            .1
            .cast_release
            .expect("no cast-release event observed");
        assert!(release.0 > start.0, "the cast had no wind-up");
        assert!(
            allies
                .iter()
                .all(|(_, smoke)| smoke.cast_start == Some(start)
                    && smoke.cast_release == Some(release)),
            "allies disagreed on cast events"
        );
        println!(
            "All {} allied peers observed cast start at tick {} and release at tick {}.",
            allies.len(),
            start.0,
            release.0
        );
    }
    assert!(
        !reconnect_enabled || reconnected,
        "the first seat did not rejoin"
    );
}

#[derive(Default)]
struct SmokeState {
    player: Option<PlayerId>,
    grant: Option<(Key, Vec<u8>)>,
    reconnect: Option<Key>,
    sent_hello: bool,
    phase: Option<RoomPhase>,
    loaded: Option<crosswinds_protocol::MatchId>,
    latest_seen: ServerTick,
    last_received: Option<Instant>,
    last_sent: ServerTick,
    recent_inputs: [Option<crosswinds_protocol::InputFrame>; 2],
    sequence: u32,
    cast_start: Option<(ServerTick, u16)>,
    cast_release: Option<(ServerTick, u16)>,
}

#[test]
fn ten_udp_clients_capture_the_anchor_break_a_core_and_rematch() {
    use bevy_time::TimeUpdateStrategy;
    use crosswinds_protocol::{AnchorFrame, HeroPick, InputChannel, MatchId, Team};
    use glam::Vec3;
    use lightyear::prelude::{Endpoint, LinkConditionerConfig, RecvLinkConditioner};

    let config = Config {
        bind: "127.0.0.1:0".parse().unwrap(),
        public_address: None,
        invites: PathBuf::new(),
        load_timeout: 45,
        reconnect_grace: 90,
        snapshot_hz: 20,
        profile: true,
        managed_room: None,
        random_seed: None,
        room: Default::default(),
    };
    let key = fresh_key().unwrap();
    let (mut server, address) = build_room(&config, key).unwrap();
    let step = Duration::from_secs_f64(1.0 / f64::from(MATCH_TICK_HZ));
    let shaped = std::env::var_os("CROSSWINDS_PLAYTEST_NETWORK").is_some();
    let conditioner = LinkConditionerConfig::default()
        .with_incoming_latency(Duration::from_millis(50))
        .with_incoming_jitter(Duration::from_millis(8))
        .with_fixed_loss(0.02);
    if shaped {
        let world = server.world_mut();
        world
            .query::<&mut Endpoint>()
            .single_mut(world)
            .unwrap()
            .conditioner = Some(RecvLinkConditioner::new(conditioner.clone()));
    }
    server.insert_resource(TimeUpdateStrategy::ManualDuration(step));
    let mut clients: Vec<_> = (0..SEAT_COUNT)
        .map(|i| {
            let invite = ticket(address, key, PlayerId(i as u8), false).unwrap();
            let mut client = TestClient::connect(address, &invite);
            if shaped {
                client
                    .app
                    .world_mut()
                    .get_mut::<Link>(client.entity)
                    .expect("client link")
                    .recv
                    .conditioner = Some(RecvLinkConditioner::new(conditioner.clone()));
            }
            client
                .app
                .insert_resource(TimeUpdateStrategy::ManualDuration(step));
            client
        })
        .collect();

    let cycle = |server: &mut App, clients: &mut [TestClient]| {
        let frame_started = Instant::now();
        for client in clients {
            client.app.update();
        }
        server.update();
        if shaped {
            thread::sleep(step.saturating_sub(frame_started.elapsed()));
        }
    };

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

    let terrain = crosswinds_sim::Terrain::gale_reach();

    for number in 1..=2 {
        let mut first_grant = None;
        for (seat, client) in clients.iter_mut().enumerate() {
            let hero = HeroPick::ALL[seat % crosswinds_protocol::TEAM_SIZE];
            send(client, ClientRoomMessage::LockHero(hero));
        }
        for _ in 0..60 {
            cycle(&mut server, &mut clients);
            if matches!(
                server.world().resource::<Room>().lobby.roster().phase,
                RoomPhase::Draft {
                    stage: crosswinds_protocol::DraftStage::Finalization,
                    ..
                }
            ) {
                break;
            }
        }
        for client in &mut clients {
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
        for (seat, client) in clients.iter_mut().enumerate() {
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
                baseline
                    .cores
                    .iter()
                    .all(|core| core.protected && core.health == crosswinds_sim::CORE_MAX_HEALTH)
            );
            if number == 1 && seat == 0 {
                first_grant =
                    client.app.world().resource::<Inbox>().0.iter().find_map(
                        |message| match message {
                            ServerRoomMessage::Welcome {
                                reconnect,
                                reconnect_ticket,
                                ..
                            } => Some((*reconnect, reconnect_ticket.clone())),
                            _ => None,
                        },
                    );
            }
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

        let mut driver = CampaignDriver::new();
        let mut bridge_opened = [None; SEAT_COUNT];
        let mut bridge_closed = [None; SEAT_COUNT];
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
                let bridge_open = matches!(frame.anchor, AnchorFrame::Open { .. });
                if bridge_open {
                    bridge_opened[i].get_or_insert(frame.bridge_effective_tick);
                } else if let Some(opened) = bridge_opened[i]
                    && frame.bridge_effective_tick > opened
                {
                    bridge_closed[i].get_or_insert(frame.bridge_effective_tick);
                }
                let command = driver.input(i, frame, sequence, now + 2);
                client
                    .app
                    .world_mut()
                    .get_mut::<MessageSender<InputFrame>>(client.entity)
                    .unwrap()
                    .send::<InputChannel>(command);
            }
            cycle(&mut server, &mut clients);
            elapsed = sequence;
            if number == 1 && sequence == 300 {
                let player = PlayerId(0);
                let (proof, ticket) = first_grant.take().expect("initial reconnect credential");
                let client = &mut clients[0];
                client.app.world_mut().trigger(Disconnect {
                    entity: client.entity,
                });
                for _ in 0..180 {
                    cycle(&mut server, &mut clients);
                    if !server.world().resource::<Room>().lobby.roster().seats[0].connected {
                        break;
                    }
                }
                let room = server.world().resource::<Room>();
                assert!(!room.lobby.roster().seats[0].connected);
                assert!(matches!(
                    room.lobby.roster().phase,
                    RoomPhase::Playing { .. }
                ));
                let hero = room
                    .round
                    .as_ref()
                    .unwrap()
                    .sim
                    .hero_instance(player.into())
                    .unwrap();
                let saved_progress = (hero.level, hero.xp, hero.skill_points);
                assert!(hero.position.distance(terrain.hero_spawn(hero.team)) > 5.0);
                let mut positions = vec![(room.tick, hero.position)];
                let mut client = TestClient::connect(address, &ticket);
                if shaped {
                    client
                        .app
                        .world_mut()
                        .get_mut::<Link>(client.entity)
                        .unwrap()
                        .recv
                        .conditioner = Some(RecvLinkConditioner::new(conditioner.clone()));
                }
                client
                    .app
                    .insert_resource(TimeUpdateStrategy::ManualDuration(step));
                clients[0] = client;
                let mut hello = false;
                for _ in 0..240 {
                    cycle(&mut server, &mut clients);
                    // The seat can be shoved while the new connection is being admitted.
                    let room = server.world().resource::<Room>();
                    let position = room
                        .round
                        .as_ref()
                        .unwrap()
                        .sim
                        .hero_instance(player.into())
                        .unwrap()
                        .position;
                    positions.push((room.tick, position));
                    let client = &mut clients[0];
                    if !hello && client.app.world().get::<Connected>(client.entity).is_some() {
                        send(
                            client,
                            ClientRoomMessage::Hello {
                                compatibility: Compatibility::current(),
                                reconnect: Some(proof),
                            },
                        );
                        hello = true;
                    }
                    if client.app.world().resource::<Inbox>().1.is_some() {
                        break;
                    }
                }
                let received = clients[0].app.world().resource::<Inbox>();
                assert!(received.0.iter().any(|message| matches!(message, ServerRoomMessage::Welcome { player: restored, reconnect, .. } if *restored == player && *reconnect != proof)));
                let baseline = received.1.as_ref().expect("midmatch reconnect baseline");
                assert_eq!(baseline.match_id, id);
                let restored = baseline
                    .heroes
                    .iter()
                    .find(|frame| frame.player == player)
                    .unwrap();
                assert_eq!(
                    (restored.level, restored.xp, restored.skill_points),
                    saved_progress
                );
                let (_, position) = positions
                    .iter()
                    .find(|(tick, _)| *tick == baseline.tick)
                    .expect("received snapshot tick was observed on the host");
                assert_eq!(Vec3::from_array(restored.position), *position);
                assert_eq!(baseline.towers.len(), 22);
            }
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
        assert!(driver.took_anchor, "Tide did not capture the storm anchor");
        for (title, observed) in [("opening", bridge_opened), ("closing", bridge_closed)] {
            let tick = observed[0].expect("the first seat observed the bridge transition");
            assert!(tick > 0);
            assert_eq!(observed, [Some(tick); SEAT_COUNT], "bridge {title} tick");
        }
        let roster = server.world().resource::<Room>().lobby.roster();
        let RoomPhase::Results { winner, .. } = roster.phase else {
            let round = server.world().resource::<Room>().round.as_ref().unwrap();
            panic!(
                "no core defeat after {} ticks; tide positions {:?}; gale core {}; defenses {:?}",
                elapsed,
                round
                    .sim
                    .heroes()
                    .filter(|hero| hero.team == crosswinds_sim::Team::Tide)
                    .map(|hero| hero.position)
                    .collect::<Vec<_>>(),
                round.sim.gale_core,
                driver
                    .defense
                    .iter()
                    .map(|(id, _)| (*id, round.sim.towers()[*id as usize].health))
                    .collect::<Vec<_>>(),
            );
        };
        assert_eq!(winner, Team::Tide);
        let result = RoomPhase::Results {
            match_id: id,
            winner,
        };
        // The final state can span several UDP packets. Allow retransmission under loss.
        for _ in 0..180 {
            if clients.iter().all(|client| {
                let inbox = client.app.world().resource::<Inbox>();
                inbox.0.iter().any(|message| {
                    matches!(message, ServerRoomMessage::Roster(roster) if roster.phase == result)
                }) && inbox.1.as_ref().is_some_and(|snapshot| {
                    snapshot.match_id == id && snapshot.cores[1].health == 0.0
                })
            }) {
                break;
            }
            cycle(&mut server, &mut clients);
        }
        for client in &mut clients {
            let inbox = client.app.world().resource::<Inbox>();
            assert_eq!(inbox.0.iter().filter(|event| matches!(event, ServerRoomMessage::Roster(roster) if roster.phase == RoomPhase::Results { match_id: id, winner })).count(), 1);
            assert_eq!(inbox.1.as_ref().unwrap().cores[1].health, 0.0);
            send(client, ClientRoomMessage::ReturnToRoom);
        }
        for _ in 0..60 {
            cycle(&mut server, &mut clients);
            if matches!(
                server.world().resource::<Room>().lobby.roster().phase,
                RoomPhase::Draft {
                    stage: crosswinds_protocol::DraftStage::TeamUniquePick,
                    ..
                }
            ) {
                break;
            }
        }
        assert!(matches!(
            server.world().resource::<Room>().lobby.roster().phase,
            RoomPhase::Draft {
                stage: crosswinds_protocol::DraftStage::TeamUniquePick,
                ..
            }
        ));
    }
}

#[test]
fn udp_draft_rejects_duplicate_lock_hides_enemies_swaps_and_survives_reconnect() {
    use crosswinds_protocol::{DraftError, DraftStage, HeroPick, SeatPickState};

    let send = |client: &mut TestClient, message: ClientRoomMessage| {
        client
            .app
            .world_mut()
            .get_mut::<MessageSender<ClientRoomMessage>>(client.entity)
            .unwrap()
            .send::<RoomChannel>(message);
    };

    let config = Config {
        bind: "127.0.0.1:0".parse().unwrap(),
        public_address: None,
        invites: PathBuf::new(),
        load_timeout: 45,
        reconnect_grace: 90,
        snapshot_hz: 20,
        profile: false,
        managed_room: None,
        random_seed: None,
        room: Default::default(),
    };
    let key = fresh_key().unwrap();
    let (mut server, address) = build_room(&config, key).unwrap();
    let mut clients: Vec<_> = (0..SEAT_COUNT)
        .map(|i| {
            let token = ticket(address, key, PlayerId(i as u8), false).unwrap();
            TestClient::connect(address, &token)
        })
        .collect();
    let mut grants: Vec<Option<([u8; 32], Vec<u8>)>> = vec![None; SEAT_COUNT];
    let mut hello = [false; SEAT_COUNT];
    for _ in 0..180 {
        for (i, client) in clients.iter_mut().enumerate() {
            client.app.update();
            if !hello[i] && client.app.world().get::<Connected>(client.entity).is_some() {
                send(
                    client,
                    ClientRoomMessage::Hello {
                        compatibility: Compatibility::current(),
                        reconnect: None,
                    },
                );
                hello[i] = true;
            }
            for msg in &client.app.world().resource::<Inbox>().0 {
                if let ServerRoomMessage::Welcome {
                    reconnect,
                    reconnect_ticket,
                    ..
                } = msg
                {
                    grants[i] = Some((*reconnect, reconnect_ticket.clone()));
                }
            }
        }
        server.update();
        if server
            .world()
            .resource::<Room>()
            .lobby
            .roster()
            .seats
            .iter()
            .all(|seat| seat.connected)
            && grants.iter().all(Option::is_some)
        {
            break;
        }
        thread::sleep(Duration::from_millis(2));
    }
    assert!(matches!(
        server.world().resource::<Room>().lobby.roster().phase,
        RoomPhase::Draft {
            stage: DraftStage::TeamUniquePick,
            ..
        }
    ));

    // Seat 0 and Seat 1 both hover Sable, then Seat 0 locks Sable first.
    send(
        &mut clients[0],
        ClientRoomMessage::HoverHero(HeroPick::Sable),
    );
    send(
        &mut clients[1],
        ClientRoomMessage::HoverHero(HeroPick::Sable),
    );
    send(
        &mut clients[0],
        ClientRoomMessage::LockHero(HeroPick::Sable),
    );
    for _ in 0..40 {
        for client in &mut clients {
            client.app.update();
        }
        server.update();
        if server.world().resource::<Room>().lobby.roster().seats[0].pick
            == SeatPickState::Locked(HeroPick::Sable)
        {
            break;
        }
        thread::sleep(Duration::from_millis(2));
    }
    // Seat 1 attempts to lock the same Sable -> rejected over UDP.
    clients[1].app.world_mut().resource_mut::<Inbox>().0.clear();
    send(
        &mut clients[1],
        ClientRoomMessage::LockHero(HeroPick::Sable),
    );
    for _ in 0..40 {
        for client in &mut clients {
            client.app.update();
        }
        server.update();
        if clients[1]
            .app
            .world()
            .resource::<Inbox>()
            .0
            .iter()
            .any(|msg| {
                matches!(
                    msg,
                    ServerRoomMessage::DraftRejected(DraftError::DuplicateOnTeam(HeroPick::Sable))
                )
            })
        {
            break;
        }
        thread::sleep(Duration::from_millis(2));
    }
    assert!(
        clients[1]
            .app
            .world()
            .resource::<Inbox>()
            .0
            .iter()
            .any(|msg| {
                matches!(
                    msg,
                    ServerRoomMessage::DraftRejected(DraftError::DuplicateOnTeam(HeroPick::Sable))
                )
            })
    );

    // Enemy client (seat 5, Gale) does NOT see Tide's locked Sable hero identity.
    let enemy_roster = clients[5]
        .app
        .world()
        .resource::<Inbox>()
        .0
        .iter()
        .rev()
        .find_map(|msg| match msg {
            ServerRoomMessage::Roster(roster) => Some(roster.clone()),
            _ => None,
        })
        .expect("enemy received roster");
    assert_eq!(enemy_roster.seats[0].pick, SeatPickState::Unpicked);

    // Seat 0 disconnects and reconnects during Draft -> locked Sable survives.
    let (proof, reconnect_ticket) = grants[0].clone().expect("seat 0 grant");
    clients.remove(0).disconnect(&mut server, PlayerId(0));
    clients.insert(0, TestClient::connect(address, &reconnect_ticket));
    assert!(matches!(
        clients[0].exchange(&mut server, Compatibility::current(), Some(proof)),
        ServerRoomMessage::Welcome {
            player: PlayerId(0),
            ..
        }
    ));
    assert_eq!(
        server.world().resource::<Room>().lobby.roster().seats[0].pick,
        SeatPickState::Locked(HeroPick::Sable)
    );

    // Remaining seats lock unique heroes -> enters Finalization.
    let tide_picks = [
        HeroPick::Sable,
        HeroPick::Brann,
        HeroPick::Ione,
        HeroPick::Pip,
        HeroPick::Kestral,
    ];
    for (seat, hero) in tide_picks.iter().enumerate().skip(1) {
        send(&mut clients[seat], ClientRoomMessage::LockHero(*hero));
    }
    for i in 0..crosswinds_protocol::TEAM_SIZE {
        send(
            &mut clients[crosswinds_protocol::TEAM_SIZE + i],
            ClientRoomMessage::LockHero(HeroPick::ALL[i]),
        );
    }
    for _ in 0..80 {
        for client in &mut clients {
            client.app.update();
        }
        server.update();
        if matches!(
            server.world().resource::<Room>().lobby.roster().phase,
            RoomPhase::Draft {
                stage: DraftStage::Finalization,
                ..
            }
        ) {
            break;
        }
        thread::sleep(Duration::from_millis(2));
    }
    assert!(matches!(
        server.world().resource::<Room>().lobby.roster().phase,
        RoomPhase::Draft {
            stage: DraftStage::Finalization,
            ..
        }
    ));

    // Seat 0 (Sable) and Seat 1 (Brann) swap heroes during Finalization.
    send(
        &mut clients[0],
        ClientRoomMessage::RequestSwap {
            target: PlayerId(1),
        },
    );
    for _ in 0..40 {
        for client in &mut clients {
            client.app.update();
        }
        server.update();
        if !server
            .world()
            .resource::<Room>()
            .lobby
            .roster()
            .pending_swaps
            .is_empty()
        {
            break;
        }
        thread::sleep(Duration::from_millis(2));
    }
    send(
        &mut clients[1],
        ClientRoomMessage::AcceptSwap { from: PlayerId(0) },
    );
    for _ in 0..40 {
        for client in &mut clients {
            client.app.update();
        }
        server.update();
        if server.world().resource::<Room>().lobby.roster().seats[0].pick
            == SeatPickState::Locked(HeroPick::Brann)
        {
            break;
        }
        thread::sleep(Duration::from_millis(2));
    }
    let seats = server.world().resource::<Room>().lobby.roster().seats;
    assert_eq!(seats[0].pick, SeatPickState::Locked(HeroPick::Brann));
    assert_eq!(seats[1].pick, SeatPickState::Locked(HeroPick::Sable));
}

struct CampaignDriver {
    navigators: [crosswinds_sim::Navigator; SEAT_COUNT],
    anchor: glam::Vec3,
    core: glam::Vec3,
    core_approach: glam::Vec3,
    defense: Vec<(u32, glam::Vec3)>,
    took_anchor: bool,
}

impl CampaignDriver {
    fn new() -> Self {
        use crosswinds_sim::{Terrain, TowerLine};
        use glam::Vec3;
        let terrain = Terrain::gale_reach();
        let anchor = Vec3::from_array(terrain.anchor().position) + Vec3::Y;
        let core = terrain.core_position(crosswinds_sim::Team::Gale)
            + Vec3::Y * crosswinds_sim::CORE_RADIUS;
        let core_entry = terrain
            .lane_route(terrain.lanes.len() / 2, crosswinds_sim::Team::Gale)
            .nth(1)
            .expect("the middle lane enters the Gale court");
        let core_approach = core + (core_entry - core).with_y(0.0).normalize() * 4.0;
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

        Self {
            navigators: std::array::from_fn(|_| crosswinds_sim::Navigator::default()),
            anchor,
            core,
            core_approach,
            defense,
            took_anchor: false,
        }
    }

    fn input(
        &mut self,
        seat: usize,
        frame: &Snapshot,
        sequence: u32,
        tick: ServerTick,
    ) -> InputFrame {
        use crosswinds_protocol::{AbilitySlot, Action, Aim, AnchorFrame, TEAM_SIZE, Team};
        use glam::{Vec2, Vec3};
        let terrain = crosswinds_sim::Terrain::gale_reach();
        let hero = frame
            .heroes
            .iter()
            .find(|hero| hero.player == PlayerId(seat as u8))
            .unwrap();
        let position = Vec3::from_array(hero.position);
        let bridge_open = matches!(frame.anchor, AnchorFrame::Open { .. });
        self.took_anchor |= bridge_open;
        let visible = |target: Vec3| {
            position.distance_squared(target) < 17.0f32.powi(2)
                && terrain
                    .sphere_cast_in_match(position.to_array(), target.to_array(), 0.12, bridge_open)
                    .is_none()
        };
        let mut destination = if seat < TEAM_SIZE {
            self.anchor
        } else {
            position
        };
        let mut target = None;
        let mut flanking = false;
        if seat < TEAM_SIZE && self.took_anchor {
            let remaining = |id| {
                frame
                    .towers
                    .iter()
                    .any(|tower| tower.id == id && tower.health > 0.0)
            };
            let tower = self
                .defense
                .iter()
                .filter(|(id, _)| remaining(*id))
                .map(|(_, position)| *position)
                .min_by(|a, b| {
                    a.distance_squared(position)
                        .total_cmp(&b.distance_squared(position))
                });
            destination = tower.unwrap_or(self.core_approach).with_y(position.y);
            let attack = tower.unwrap_or(self.core);
            if tower.is_some() {
                let ray = attack - position;
                let along =
                    ((self.core - position).dot(ray) / ray.length_squared()).clamp(0.0, 1.0);
                flanking = (position + ray * along).distance_squared(self.core) < 1.6f32.powi(2);
                if flanking {
                    destination = (self.core
                        + Vec3::new(-10.0, 0.0, (attack.z - self.core.z).signum() * 12.0))
                    .with_y(position.y);
                }
            }
            target = (!flanking && visible(attack))
                .then_some(attack)
                .or_else(|| {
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
        let steer = if seat < TEAM_SIZE
            && hero.alive
            && position.distance_squared(destination) > 1.2f32.powi(2)
            && (flanking
                || target.is_none()
                || destination.distance_squared(position) > 15.5f32.powi(2))
        {
            self.navigators[seat]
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
        InputFrame {
            match_id: frame.match_id,
            sequence,
            tick,
            movement: [steer.x, steer.z],
            facing: [facing.x, facing.z],
            aim,
            attack_held: target.is_some(),
            action: if hero.skill_points > 0 {
                Some(Action::RankUp(AbilitySlot::First))
            } else if target.is_some() && sequence.is_multiple_of(4) {
                Some(Action::Cast(AbilitySlot::First))
            } else {
                None
            },
        }
    }
}

#[cfg(debug_assertions)]
#[test]
fn server_runs_uploaded_script_while_another_udp_client_controls_their_hero() {
    use bevy_time::TimeUpdateStrategy;
    use crosswinds_protocol::{AbilitySlot, Aim, GameplayEvent, HeroPick, InputChannel, MatchId};

    let config = Config {
        bind: "127.0.0.1:0".parse().unwrap(),
        public_address: None,
        invites: PathBuf::new(),
        load_timeout: 45,
        reconnect_grace: 90,
        snapshot_hz: 20,
        profile: false,
        managed_room: None,
        random_seed: None,
        room: Default::default(),
    };
    let key = fresh_key().unwrap();
    let (mut server, address) = build_room(&config, key).unwrap();
    let mut clients = [PlayerId(0), PlayerId(1)].map(|player| {
        let invite = ticket(address, key, player, false).unwrap();
        let mut client = TestClient::connect(address, &invite);
        assert!(matches!(
            client.exchange(&mut server, Compatibility::current(), None),
            ServerRoomMessage::Welcome { player: seat, .. } if seat == player
        ));
        client
    });
    let step = Duration::from_secs_f64(1.0 / 60.0);
    server.insert_resource(TimeUpdateStrategy::ManualDuration(step));
    for client in &mut clients {
        client
            .app
            .insert_resource(TimeUpdateStrategy::ManualDuration(step));
    }
    let id = MatchId(1);
    {
        let mut room = server.world_mut().resource_mut::<Room>();
        let now = room.tick;
        // The two UDP clients own seats 0 and 1. Fill the other seats in the
        // lobby so the test can exercise the live transport with two peers.
        let team_heroes = [
            HeroPick::Sable,
            HeroPick::Brann,
            HeroPick::Ione,
            HeroPick::Pip,
            HeroPick::Kestral,
        ];
        for seat in 0..SEAT_COUNT {
            let player = PlayerId(seat as u8);
            if seat >= 2 {
                assert!(room.lobby.connect(player));
            }
            let hero = team_heroes[seat % crosswinds_protocol::TEAM_SIZE];
            let _ = room
                .lobby
                .lock_hero(player, hero, now)
                .expect("unique lock");
        }
        let mut transition = None;
        for seat in 0..SEAT_COUNT {
            transition = room
                .lobby
                .ready(PlayerId(seat as u8), true, now)
                .or(transition);
        }
        room.apply_transition(transition);
        for seat in 0..SEAT_COUNT {
            room.lobby.loaded(PlayerId(seat as u8), id, now);
        }
    }
    fn pump(server: &mut App, clients: &mut [TestClient]) {
        for client in clients {
            client.app.update();
        }
        server.update();
    }
    for _ in 0..100 {
        pump(&mut server, &mut clients);
    }
    assert_eq!(
        server.world().resource::<Room>().lobby.roster().phase,
        RoomPhase::Playing { match_id: id }
    );

    {
        let sender = &mut clients[0];
        sender
            .app
            .world_mut()
            .get_mut::<MessageSender<ClientRoomMessage>>(sender.entity)
            .unwrap()
            .send::<RoomChannel>(ClientRoomMessage::RunScript {
                match_id: id,
                scripts: vec![(0, "player select: 2|speed: 8x".into()), (2, "w".into())],
                viewport: [1280, 720],
            });
    }
    for _ in 0..20 {
        pump(&mut server, &mut clients);
    }
    assert!(clients[0].app.world().resource::<Inbox>().0.iter().any(|event| matches!(
        event,
        ServerRoomMessage::ScriptFeedback { message, .. } if message.contains("another script")
    )));
    assert_eq!(
        server
            .world()
            .resource::<Room>()
            .round
            .as_ref()
            .unwrap()
            .scripted_seats(),
        0
    );

    let original = {
        let room = server.world().resource::<Room>();
        let round = room.round.as_ref().unwrap();
        [PlayerId(0), PlayerId(1)]
            .map(|player| round.sim.hero_instance(player.into()).unwrap().position)
    };
    let sender = &mut clients[0];
    sender
        .app
        .world_mut()
        .get_mut::<MessageSender<ClientRoomMessage>>(sender.entity)
        .unwrap()
        .send::<RoomChannel>(ClientRoomMessage::RunScript {
            match_id: id,
            scripts: vec![(
                0,
                "speed: 8x|F2|2|wait: player=self: mana: < 335 timeout=0.5|sleep: 1.5".into(),
            )],
            viewport: [1280, 720],
        });
    let mut accelerated = false;
    let mut observed = [false; 2];
    let mut releases = [None; 2];
    let mut starts = [None; 2];
    let mut accelerated_ticks = 0;
    for sequence in 0..150 {
        let now = server.world().resource::<Room>().tick;
        let other = &mut clients[1];
        other
            .app
            .world_mut()
            .get_mut::<MessageSender<InputFrame>>(other.entity)
            .unwrap()
            .send::<InputChannel>(InputFrame {
                match_id: id,
                sequence,
                tick: now + if accelerated { 40 } else { 5 },
                movement: [1.0, 0.0],
                facing: [1.0, 0.0],
                aim: Aim::Direction([1.0, 0.0, 0.0]),
                attack_held: false,
                action: None,
            });
        pump(&mut server, &mut clients);
        let room = server.world().resource::<Room>();
        if room.simulation_rate() == 8.0 {
            accelerated = true;
            accelerated_ticks = accelerated_ticks.max(room.tick - now);
        }
        for (((client, seen), release), start) in clients
            .iter()
            .zip(&mut observed)
            .zip(&mut releases)
            .zip(&mut starts)
        {
            *seen |= client
                .app
                .world()
                .resource::<Inbox>()
                .1
                .as_ref()
                .is_some_and(|snapshot| {
                    snapshot.simulation_rate == 8.0 && snapshot.scripted_seats == 1
                });
            if let Some(snapshot) = client.app.world().resource::<Inbox>().1.as_ref() {
                for event in &snapshot.events {
                    if matches!(
                        event.effect,
                        GameplayEvent::AbilityStarted {
                            player: PlayerId(0),
                            slot: AbilitySlot::Second
                        }
                    ) {
                        *start = Some((event.tick, event.ordinal));
                    }
                    if matches!(
                        event.effect,
                        GameplayEvent::AbilityReleased {
                            player: PlayerId(0),
                            slot: AbilitySlot::Second,
                        }
                    ) {
                        *release = Some((event.tick, event.ordinal));
                    }
                }
            }
        }
        if accelerated && clients[0].app.world().resource::<Inbox>().0.iter().any(|event| matches!(
            event,
            ServerRoomMessage::ScriptFeedback { message, .. } if message == "Server script finished"
        )) {
            break;
        }
    }
    let room = server.world().resource::<Room>();
    let round = room.round.as_ref().unwrap();
    assert_eq!(observed, [true, true]);
    assert!(
        starts[0].is_some(),
        "caster did not receive the start event"
    );
    assert_eq!(starts[0], starts[1], "clients saw different start ticks");
    assert!(
        releases[0].is_some(),
        "caster did not receive the release event"
    );
    assert_eq!(
        releases[0], releases[1],
        "clients saw different release ticks"
    );
    assert!(accelerated_ticks >= 7);
    assert_eq!(round.script_rate, 1.0);
    assert_eq!(round.script_owner(), None);
    assert!(
        round
            .sim
            .hero_instance(PlayerId(0).into())
            .unwrap()
            .position
            .distance(original[0])
            > 0.5
    );
    assert!(
        round
            .sim
            .hero_instance(PlayerId(1).into())
            .unwrap()
            .position
            .distance(original[1])
            > 2.0
    );

    for (sources, expected_mask, expected_exit) in [
        (
            vec![
                (0, "speed: 4x|sleep: 0.4|quit: game".into()),
                (3, "key: w down|sleep: 0.7|key: w up".into()),
                (
                    -1,
                    "key: w down|sleep: 1.0|key: w up|quit: crosswinds".into(),
                ),
            ],
            (1 << 0) | (1 << 2) | (1 << 5),
            ScriptExit::Crosswinds,
        ),
        (
            [0, 2, 3, 4, 5, -1, -2, -3, -4, -5]
                .into_iter()
                .map(|target| {
                    let source = if target == 0 {
                        format!(
                            "# {}\nspeed: 8x|sleep: 1.0|quit: game",
                            "script data ".repeat(300)
                        )
                    } else {
                        "mouse delta: x=40 y=0|mouse click: left|sleep: 1.4".into()
                    };
                    (target, source)
                })
                .collect(),
            (1 << 10) - 1,
            ScriptExit::Match,
        ),
    ] {
        for client in &mut clients {
            client.app.world_mut().resource_mut::<Inbox>().0.clear();
        }
        let sender = &mut clients[0];
        sender
            .app
            .world_mut()
            .get_mut::<MessageSender<ClientRoomMessage>>(sender.entity)
            .unwrap()
            .send::<RoomChannel>(ClientRoomMessage::RunScript {
                match_id: id,
                scripts: sources,
                viewport: [1280, 720],
            });
        let mut seen = [false; 2];
        let mut exit = None;
        for _ in 0..200 {
            pump(&mut server, &mut clients);
            for (client, seen) in clients.iter().zip(&mut seen) {
                *seen |= client
                    .app
                    .world()
                    .resource::<Inbox>()
                    .1
                    .as_ref()
                    .is_some_and(|snapshot| snapshot.scripted_seats == expected_mask);
            }
            exit = clients[0]
                .app
                .world()
                .resource::<Inbox>()
                .0
                .iter()
                .find_map(|event| match event {
                    ServerRoomMessage::ScriptFeedback { message, exit, .. }
                        if message == "Server script finished" =>
                    {
                        Some(*exit)
                    }
                    _ => None,
                });
            if exit.is_some() {
                break;
            }
        }
        assert_eq!(seen, [true, true]);
        assert_eq!(exit, Some(expected_exit));
        assert!(
            !clients[1]
                .app
                .world()
                .resource::<Inbox>()
                .0
                .iter()
                .any(|event| matches!(event, ServerRoomMessage::ScriptFeedback { .. }))
        );
    }
}

#[test]
fn managed_coop_admits_its_human_role_and_denies_bot_seats() {
    use clap::Parser;
    use crosswinds_protocol::RoomProfile;

    let key = fresh_key().unwrap();
    let nonce = u64::from_le_bytes(key[..8].try_into().unwrap());
    let directory = std::env::temp_dir().join(format!("crosswinds-coop-{nonce:016x}"));
    fs::create_dir(&directory).unwrap();
    let mut profiles = RoomProfiles::default();
    let role = PlayerId(3);
    profiles[usize::from(role.0)] = Some(RoomProfile {
        display_name: "Fixture".into(),
        public_tag: "000001".into(),
    });
    let file = directory.join(ROOM_PROFILES_FILE);
    fs::write(&file, serde_json::to_vec(&profiles).unwrap()).unwrap();
    let config = Config::parse_from([
        "crosswinds-server",
        "--bind",
        "127.0.0.1:0",
        "--invites",
        "unused",
        "--managed-room",
        directory.to_str().unwrap(),
        "--mode",
        "coop",
    ]);
    let room = build_room(&config, key);
    fs::remove_file(file).unwrap();
    fs::remove_dir(directory).unwrap();
    let (mut server, address) = room.unwrap();
    let roster = server.world().resource::<Room>().lobby.roster();
    assert_eq!(roster.rules.mode, RoomMode::Coop);
    assert_eq!(roster.seats.iter().filter(|seat| seat.bot).count(), 9);
    assert!(roster.seats[5..].iter().all(|seat| seat.bot));
    let mut bot = TestClient::connect(address, &ticket(address, key, PlayerId(0), false).unwrap());
    assert_eq!(
        bot.exchange(&mut server, Compatibility::current(), None),
        ServerRoomMessage::JoinDenied
    );
    let mut human = TestClient::connect(address, &ticket(address, key, role, false).unwrap());
    assert!(
        matches!(human.exchange(&mut server, Compatibility::current(), None),
        ServerRoomMessage::Welcome { player, .. } if player == role)
    );
}
