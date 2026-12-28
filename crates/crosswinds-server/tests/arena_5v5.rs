#![cfg(debug_assertions)]

use std::{
    fs,
    net::{SocketAddr, UdpSocket},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant, SystemTime},
};

use crosswinds_protocol::{
    AnchorFrame, ClientRoomMessage, Compatibility, HeroPick, MatchId, PlayerId, RoomChannel,
    RoomMap, RoomMode, RoomPhase, RoomRoster, RoomRules, ServerRoomMessage, Snapshot, Team,
};
use crosswinds_sim::modes::arena::{ArenaTickets, BargeStatus};
use lightyear::prelude::{Connected, Disconnect, MessageSender};

#[path = "support/udp.rs"]
mod udp;
use udp::{Inbox, TestClient};

struct Server {
    child: Child,
    directory: PathBuf,
    invites: PathBuf,
    address: SocketAddr,
}

impl Server {
    fn start(mode: &str, options: &[&str]) -> Self {
        Self::start_room(mode, options, false)
    }

    fn start_room(mode: &str, options: &[&str], managed: bool) -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let address = socket.local_addr().unwrap();
        drop(socket);
        static NEXT_DIR_ID: AtomicU64 = AtomicU64::new(0);
        let unique = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let seq = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let directory = std::env::temp_dir().join(format!("crosswinds-arena-{pid}-{unique}-{seq}"));
        let invites = if managed {
            directory.join("invites")
        } else {
            directory.clone()
        };
        let mut command = Command::new(env!("CARGO_BIN_EXE_crosswinds-server"));
        if managed {
            let profiles: crosswinds_protocol::RoomProfiles = std::array::from_fn(|seat| {
                Some(crosswinds_protocol::RoomProfile {
                    display_name: format!("Player{}", seat + 1),
                    public_tag: format!("{:06}", seat + 1),
                })
            });
            fs::create_dir_all(&directory).unwrap();
            fs::write(
                directory.join(crosswinds_protocol::ROOM_PROFILES_FILE),
                serde_json::to_vec(&profiles).unwrap(),
            )
            .unwrap();
            command.arg("--managed-room").arg(&directory);
        }
        let child = command
            .args(["--mode", mode, "--bind", &address.to_string(), "--invites"])
            .arg(&invites)
            .args(options)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut server = Self {
            child,
            directory,
            invites,
            address,
        };
        until(Duration::from_secs(10), || {
            assert!(
                server.child.try_wait().unwrap().is_none(),
                "room server exited"
            );
            server.invites.join("seat-10.token").is_file()
        });
        server
    }

    fn connect(&self, index: usize) -> Peer {
        let invitation =
            fs::read(self.invites.join(format!("seat-{:02}.token", index + 1))).unwrap();
        Peer::new(self.address, &invitation, None)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        // Remove only the files this server creates inside its disposable directory.
        for seat in 1..=10 {
            let _ = fs::remove_file(self.invites.join(format!("seat-{seat:02}.token")));
        }
        for file in [
            crosswinds_protocol::ROOM_PROFILES_FILE,
            "ready",
            "heartbeat",
            "result",
        ] {
            let _ = fs::remove_file(self.directory.join(file));
        }
        if self.invites != self.directory {
            let _ = fs::remove_dir(&self.invites);
        }
        let _ = fs::remove_dir(&self.directory);
    }
}

fn until(duration: Duration, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + duration;
    while !condition() {
        assert!(Instant::now() < deadline, "room test timed out");
        thread::sleep(Duration::from_millis(3));
    }
}

struct Peer {
    udp: TestClient,
    hello: bool,
    seat: Option<PlayerId>,
    reconnect: Option<[u8; 32]>,
    reconnect_ticket: Vec<u8>,
    roster: Option<RoomRoster>,
    rules: Option<RoomRules>,
    baseline_sent: Option<MatchId>,
}

impl Peer {
    fn new(address: SocketAddr, ticket: &[u8], reconnect: Option<[u8; 32]>) -> Self {
        Self {
            udp: TestClient::connect(address, ticket),
            hello: false,
            seat: None,
            reconnect,
            reconnect_ticket: Vec::new(),
            roster: None,
            rules: None,
            baseline_sent: None,
        }
    }

    fn send(&mut self, message: ClientRoomMessage) {
        self.udp
            .app
            .world_mut()
            .get_mut::<MessageSender<ClientRoomMessage>>(self.udp.entity)
            .unwrap()
            .send::<RoomChannel>(message);
    }

    fn snapshot(&self) -> Option<&Snapshot> {
        self.udp.app.world().resource::<Inbox>().1.as_ref()
    }

    fn phase(&self) -> Option<RoomPhase> {
        self.roster.as_ref().map(|roster| roster.phase)
    }

    fn cycle(&mut self) {
        self.udp.app.update();
        if !self.hello
            && self
                .udp
                .app
                .world()
                .get::<Connected>(self.udp.entity)
                .is_some()
        {
            self.hello = true;
            self.send(ClientRoomMessage::Hello {
                compatibility: Compatibility::current(),
                reconnect: self.reconnect,
            });
        }
        let messages = std::mem::take(&mut self.udp.app.world_mut().resource_mut::<Inbox>().0);
        for message in messages {
            match message {
                ServerRoomMessage::Welcome {
                    player,
                    reconnect,
                    reconnect_ticket,
                } => {
                    self.seat = Some(player);
                    self.reconnect = Some(reconnect);
                    self.reconnect_ticket = reconnect_ticket;
                }
                ServerRoomMessage::Roster(roster) => self.roster = Some(roster),
                ServerRoomMessage::Load { rules, .. } => self.rules = Some(rules),
                ServerRoomMessage::Incompatible(reason) => panic!("incompatible room: {reason:?}"),
                ServerRoomMessage::JoinDenied => panic!("private room denied admission"),
                ServerRoomMessage::ScriptFeedback { message, .. } => {
                    assert!(
                        matches!(
                            message.as_str(),
                            "Server script started"
                                | "Server script finished"
                                | "Script stopped at match end"
                        ),
                        "server script feedback: {message}"
                    );
                }
                _ => {}
            }
        }
        if let Some(RoomPhase::Loading { match_id }) = self.phase()
            && self.baseline_sent != Some(match_id)
            && self
                .snapshot()
                .is_some_and(|frame| frame.match_id == match_id)
        {
            self.baseline_sent = Some(match_id);
            self.send(ClientRoomMessage::Loaded(match_id));
        }
    }
}

fn enter_match(server: &Server, mode: RoomMode) -> Vec<Peer> {
    enter_match_with_rules(server, RoomRules::for_mode(mode))
}

fn enter_match_with_rules(server: &Server, rules: RoomRules) -> Vec<Peer> {
    let mut peers: Vec<_> = (0..10).map(|index| server.connect(index)).collect();
    let expected_lobby_phase = |phase: Option<RoomPhase>| match rules.mode {
        RoomMode::Arena => phase == Some(RoomPhase::ReadyUp),
        RoomMode::Campaign | RoomMode::Coop => matches!(
            phase,
            Some(RoomPhase::Draft {
                stage: crosswinds_protocol::DraftStage::TeamUniquePick,
                ..
            })
        ),
    };
    until(Duration::from_secs(12), || {
        peers.iter_mut().for_each(Peer::cycle);
        peers
            .iter()
            .all(|peer| peer.seat.is_some() && expected_lobby_phase(peer.phase()))
    });
    for (index, peer) in peers.iter_mut().enumerate() {
        assert_eq!(peer.seat, Some(PlayerId(index as u8)));
        match rules.mode {
            RoomMode::Arena => {
                peer.send(ClientRoomMessage::Pick(HeroPick::Sable));
                peer.send(ClientRoomMessage::Ready(true));
            }
            RoomMode::Campaign | RoomMode::Coop => {
                let picks = [
                    HeroPick::Sable,
                    HeroPick::Brann,
                    HeroPick::Ione,
                    HeroPick::Pip,
                    HeroPick::Kestral,
                ];
                let hero = picks[index % crosswinds_protocol::TEAM_SIZE];
                peer.send(ClientRoomMessage::LockHero(hero));
            }
        }
    }
    if rules.mode != RoomMode::Arena {
        until(Duration::from_secs(10), || {
            peers.iter_mut().for_each(Peer::cycle);
            peers.iter().all(|peer| {
                matches!(
                    peer.phase(),
                    Some(RoomPhase::Draft {
                        stage: crosswinds_protocol::DraftStage::Finalization,
                        ..
                    })
                )
            })
        });
        for peer in &mut peers {
            peer.send(ClientRoomMessage::Ready(true));
        }
    }
    until(Duration::from_secs(15), || {
        peers.iter_mut().for_each(Peer::cycle);
        peers.iter().all(|peer| {
            peer.phase()
                == Some(RoomPhase::Playing {
                    match_id: MatchId(1),
                })
        })
    });
    for peer in &peers {
        assert_eq!(peer.rules, Some(rules));
        let frame = peer.snapshot().unwrap();
        assert_eq!(frame.heroes.len(), 10);
        assert_eq!(frame.arena.is_some(), rules.mode == RoomMode::Arena);
    }
    peers
}

#[test]
fn event_map_reaches_all_ten_udp_clients() {
    let server = Server::start("arena", &["--map", "bellring-push-event"]);
    let mut peers = enter_match_with_rules(
        &server,
        RoomRules {
            mode: RoomMode::Arena,
            map: RoomMap::BellringPushEvent,
        },
    );
    for peer in &peers {
        let frame = peer.snapshot().unwrap();
        assert!(frame.arena.unwrap().push_event);
        assert_eq!(frame.pushable_walls.len(), 7);
        assert_eq!(frame.pushable_latched, vec![false; 7]);
        assert_eq!(frame.pushable_cooldowns, vec![false; 7]);
    }
    let initial = peers[0].snapshot().unwrap().pushable_walls[4][0];
    peers[0].send(ClientRoomMessage::RunScript {
        match_id: MatchId(1),
        scripts: vec![(0, "speed: 8x|navigate: x=-13 y=-19|navigate: x=-10.2 y=-19|key: w down|sleep: 3|key: w up|sleep: 2".into())],
        viewport: [1280, 720],
    });
    until(Duration::from_secs(30), || {
        peers.iter_mut().for_each(Peer::cycle);
        peers.iter().all(|peer| {
            peer.snapshot()
                .is_some_and(|frame| frame.pushable_walls[4][0] > initial + 0.2)
        })
    });
}

#[test]
fn campaign_gate_latch_and_release_reach_all_ten_udp_clients() {
    let server = Server::start("campaign", &[]);
    let mut peers = enter_match(&server, RoomMode::Campaign);
    eprintln!("all ten clients entered the Campaign match");
    peers[0].send(ClientRoomMessage::RunScript {
        match_id: MatchId(1),
        scripts: vec![(0, "speed: 8x|navigate: x=-161 y=-58|navigate: x=-136.5 y=-3.2|navigate: x=-154.5 y=17.6|navigate: x=-158.2 y=19|navigate: x=-171 y=19 async|sleep: 13.5|navigate: x=-164 y=19 async|sleep: 300".into())],
        viewport: [1280, 720],
    });
    until(Duration::from_secs(60), || {
        peers.iter_mut().for_each(Peer::cycle);
        peers.iter().all(|peer| {
            peer.snapshot()
                .is_some_and(|frame| frame.pushable_latched == [true])
        })
    });
    let open = peers[0].snapshot().unwrap().pushable_walls[0][0];
    eprintln!("all ten clients observed the open latch");
    assert!(open < -167.9);
    until(Duration::from_secs(30), || {
        peers.iter_mut().for_each(Peer::cycle);
        peers.iter().all(|peer| {
            peer.snapshot().is_some_and(|frame| {
                frame.pushable_latched == [false] && frame.pushable_walls[0][0] > open + 0.2
            })
        })
    });
    eprintln!("all ten clients observed the return starting");
    let cooldown_wait_started = Instant::now();
    let mut diagnosed = false;
    until(Duration::from_secs(30), || {
        peers.iter_mut().for_each(Peer::cycle);
        if !diagnosed && cooldown_wait_started.elapsed() > Duration::from_secs(5) {
            diagnosed = true;
            if let Some(frame) = peers[0].snapshot() {
                let nearby: Vec<_> = frame
                    .heroes
                    .iter()
                    .filter(|hero| {
                        (hero.position[0] + 160.0).abs() < 15.0
                            && (hero.position[2] - 19.0).abs() < 10.0
                    })
                    .map(|hero| (hero.player, hero.position))
                    .collect();
                eprintln!(
                    "gate diagnostic: time={}, rate={}, position={:?}, latched={:?}, cooling={:?}, nearby={nearby:?}",
                    frame.time,
                    frame.simulation_rate,
                    frame.pushable_walls,
                    frame.pushable_latched,
                    frame.pushable_cooldowns
                );
            }
        }
        peers.iter().all(|peer| {
            peer.snapshot()
                .is_some_and(|frame| frame.pushable_cooldowns == [true])
        })
    });
    eprintln!("all ten clients observed the cooldown starting");
    until(Duration::from_secs(60), || {
        peers.iter_mut().for_each(Peer::cycle);
        peers.iter().all(|peer| {
            peer.snapshot()
                .is_some_and(|frame| frame.pushable_cooldowns == [false])
        })
    });
    eprintln!("all ten clients observed the cooldown ending");
}

#[test]
fn ten_udp_clients_finish_managed_arena_rejoin_and_then_play_campaign() {
    let server = Server::start_room("arena", &["--arena-tickets", "18"], true);
    let mut peers = enter_match(&server, RoomMode::Arena);
    assert_eq!(
        peers[0]
            .roster
            .as_ref()
            .unwrap()
            .profile(PlayerId(0))
            .unwrap()
            .handle(),
        "Player1#000001"
    );
    let starting = ArenaTickets {
        tide: 18,
        gale: 18,
        sudden_death: false,
    };
    assert!(
        peers
            .iter()
            .all(|peer| peer.snapshot().unwrap().arena.unwrap().tickets == starting)
    );
    let cover_seed = peers[0].snapshot().unwrap().arena.unwrap().cover_seed;
    assert!(
        peers
            .iter()
            .all(|peer| peer.snapshot().unwrap().arena.unwrap().cover_seed == cover_seed)
    );
    let escort = (3..=35)
        .step_by(2)
        .map(|x| format!("navigate: x={x} y=2|sleep: 1.25"))
        .collect::<Vec<_>>()
        .join("|");
    let script = format!(
        "speed: 8x|navigate: x=0 y=2|sleep: 27|speed: 1x|sleep: 7|speed: 8x|sleep: 83|{escort}|sleep: 30"
    );
    peers[0].send(ClientRoomMessage::RunScript {
        match_id: MatchId(1),
        scripts: vec![(0, script)],
        viewport: [1280, 720],
    });
    until(Duration::from_secs(30), || {
        peers.iter_mut().for_each(Peer::cycle);
        peers[9]
            .snapshot()
            .is_some_and(|frame| frame.time >= 32.0 && frame.arena.is_some())
    });
    let disconnected = &mut peers[9];
    let entity = disconnected.udp.entity;
    disconnected
        .udp
        .app
        .world_mut()
        .trigger(Disconnect { entity });
    let mut reconnect = Peer::new(
        server.address,
        &disconnected.reconnect_ticket,
        disconnected.reconnect,
    );
    until(Duration::from_secs(10), || {
        peers.iter_mut().for_each(Peer::cycle);
        peers[0]
            .roster
            .as_ref()
            .is_some_and(|room| !room.seats[9].connected)
    });
    until(Duration::from_secs(10), || {
        peers[..9].iter_mut().for_each(Peer::cycle);
        reconnect.cycle();
        reconnect.snapshot().is_some()
    });
    assert_eq!(reconnect.seat, Some(PlayerId(9)));
    assert_eq!(reconnect.rules, Some(RoomRules::for_mode(RoomMode::Arena)));
    let rejoined = reconnect.snapshot().unwrap();
    assert_eq!(rejoined.match_id, MatchId(1));
    assert!(matches!(rejoined.anchor, AnchorFrame::Ready));
    assert_eq!(rejoined.arena.unwrap().tickets, starting);
    assert_eq!(rejoined.arena.unwrap().cover_seed, cover_seed);
    assert!(matches!(
        rejoined.arena.unwrap().barge,
        Some(BargeStatus::Waiting { .. })
    ));
    peers[9] = reconnect;

    let mut saw_barge = false;
    until(Duration::from_secs(120), || {
        peers.iter_mut().for_each(Peer::cycle);
        saw_barge |= peers[0].snapshot().is_some_and(|frame| {
            frame.arena.is_some_and(|arena| {
                matches!(
                    arena.barge,
                    Some(BargeStatus::UnderTow {
                        team: crosswinds_sim::Team::Tide,
                        ..
                    })
                )
            })
        });
        peers.iter().all(|peer| {
            peer.phase()
                == Some(RoomPhase::Results {
                    match_id: MatchId(1),
                    winner: Team::Tide,
                })
                && peer.snapshot().is_some_and(|frame| {
                    frame.arena.is_some_and(|arena| {
                        arena.tickets.gale == 0 && arena.winner == Some(Team::Tide)
                    })
                })
        })
    });
    assert!(
        saw_barge,
        "completed objective never appeared in an Arena snapshot"
    );
    let result_path = server.directory.join("result");
    until(Duration::from_secs(5), || result_path.is_file());
    let result: crosswinds_protocol::campaign_result::CampaignResult =
        serde_json::from_slice(&fs::read(result_path).unwrap()).unwrap();
    assert_eq!(result.winner, Team::Tide);
    assert!(result.bridge_story.is_empty());
    assert_eq!(
        result.combat.unwrap().map_name.as_deref(),
        Some("The Bellring")
    );
    drop(peers);
    drop(server);
    let campaign = Server::start("campaign", &[]);
    let peers = enter_match(&campaign, RoomMode::Campaign);
    assert!(peers.iter().all(|peer| {
        peer.snapshot()
            .unwrap()
            .cores
            .iter()
            .all(|core| core.health > 0.0)
    }));
}

#[test]
fn campaign_reconnect_restores_the_same_player_and_round() {
    let server = Server::start("campaign", &[]);
    let mut peers = enter_match(&server, RoomMode::Campaign);
    let disconnected = &mut peers[9];
    let seat = disconnected.seat;
    let round = disconnected.snapshot().unwrap().match_id;
    let entity = disconnected.udp.entity;
    disconnected
        .udp
        .app
        .world_mut()
        .trigger(Disconnect { entity });
    let mut rejoined = Peer::new(
        server.address,
        &disconnected.reconnect_ticket,
        disconnected.reconnect,
    );
    until(Duration::from_secs(10), || {
        peers.iter_mut().for_each(Peer::cycle);
        peers[0]
            .roster
            .as_ref()
            .is_some_and(|room| !room.seats[9].connected)
    });
    until(Duration::from_secs(10), || {
        peers[..9].iter_mut().for_each(Peer::cycle);
        rejoined.cycle();
        rejoined.snapshot().is_some()
    });
    assert_eq!(rejoined.seat, seat);
    assert_eq!(
        rejoined.rules,
        Some(RoomRules::for_mode(RoomMode::Campaign))
    );
    assert_eq!(rejoined.snapshot().unwrap().match_id, round);
}
