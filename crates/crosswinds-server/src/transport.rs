use bevy_app::{
    App, AppExit, First, FixedUpdate, PostUpdate, PreUpdate, ScheduleRunnerPlugin, Update,
};
use bevy_ecs::prelude::*;
use bevy_time::{Fixed, Real, Time, TimePlugin, TimeSystems, Virtual};
use crosswinds_protocol::{
    Baseline, CampaignProtocol, ClientRoomMessage, InputFrame, NETCODE_PROTOCOL_ID, PlayerId,
    ROOM_CANCEL_FILE, ROOM_PROFILES_FILE, RoomChannel, RoomMode, RoomPhase, RoomProfiles,
    ScriptExit, ServerRoomMessage, ServerTick, Snapshot, SnapshotChannel,
};
use crosswinds_sim::{MATCH_TICK_HZ, RandomSeed, RandomSeedSource};
use gotel::{
    opentelemetry::{Context, trace::SpanKind},
    process::Span as Operation,
    propagation::TraceHeaders,
};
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
    num::NonZeroU16,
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
    reserved_until: Option<Duration>,
    input: SeatInput,
    last_ping: Option<Duration>,
}

#[derive(Resource)]
struct Room {
    public: SocketAddr,
    key: Key,
    lobby: Lobby,
    sessions: [Session; SEAT_COUNT],
    spectators: std::collections::HashMap<Entity, crate::spectator_host::SpectatorId>,
    spectator_signing_key: Option<String>,
    grace: Duration,
    tick: ServerTick,
    seed: RandomSeed,
    seed_source: RandomSeedSource,
    round: Option<LiveRound>,
    visibility: Visibility,
    snapshot_hz: u32,
    metrics: Option<super::metrics::CampaignMetrics>,
    managed: bool,
    arena_tickets: Option<NonZeroU16>,
    telemetry: Option<super::metrics::RoomMetrics>,
    trace_parent: Context,
    room_id: Option<String>,
    draft: Option<Operation>,
    draft_timed_out: bool,
    load: Option<Operation>,
    play: Option<Operation>,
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SpectatorAdmission {
    Allow,
    AlreadyJoined,
    Reject,
}

fn admit_spectator_role(is_player: bool, is_spectator: bool) -> SpectatorAdmission {
    if is_player {
        SpectatorAdmission::Reject
    } else if is_spectator {
        SpectatorAdmission::AlreadyJoined
    } else {
        SpectatorAdmission::Allow
    }
}

#[cfg(test)]
mod spectator_isolation_tests {
    use super::*;
    use crate::spectator_host::SpectatorHost;
    use crosswinds_protocol::social::SpectatePolicy;
    use std::collections::HashMap;

    #[test]
    fn role_transitions_repeat_admission_and_disconnect_cleanup() {
        let mut host = SpectatorHost::new(8);
        let mut spectators = HashMap::new();

        let e1 = Entity::from_raw_u32(1).unwrap();
        let e2 = Entity::from_raw_u32(2).unwrap();

        // Player cannot also join as spectator.
        let player_seat = Some(e1);
        assert_eq!(
            admit_spectator_role(player_seat == Some(e1), spectators.contains_key(&e1)),
            SpectatorAdmission::Reject
        );

        // Fresh entity can join as spectator once.
        assert_eq!(
            admit_spectator_role(player_seat == Some(e2), spectators.contains_key(&e2)),
            SpectatorAdmission::Allow
        );
        let spec_id = host.connect(SpectatePolicy::Live, 0);
        spectators.insert(e2, spec_id);
        assert_eq!(host.len(), 1);

        // Repeat spectator join is idempotent and does not leak a second session.
        assert_eq!(
            admit_spectator_role(player_seat == Some(e2), spectators.contains_key(&e2)),
            SpectatorAdmission::AlreadyJoined
        );
        assert_eq!(host.len(), 1);

        // Disconnect removes spectator session and allows clean future admission.
        if let Some(removed) = spectators.remove(&e2) {
            assert!(host.disconnect(removed));
        }
        assert!(host.is_empty());
        assert_eq!(
            admit_spectator_role(player_seat == Some(e2), spectators.contains_key(&e2)),
            SpectatorAdmission::Allow
        );
    }
}

fn fresh_key() -> io::Result<Key> {
    try_generate_key().map_err(|error| io::Error::other(error.to_string()))
}

pub fn serve(config: Config) -> io::Result<()> {
    if config
        .managed_room
        .as_ref()
        .is_some_and(|path| path.join(ROOM_CANCEL_FILE).is_file())
    {
        return Ok(());
    }
    crate::logging::init();
    let (parent, room_id) = room_context();
    let startup = room_operation(&parent, room_id.as_deref(), "room.start");
    let result = prepare_room(config, startup.context(), room_id);
    match result {
        Ok(mut app) => {
            {
                let _context = startup.context().attach();
                bevy_log::info!(name: "room.ready", { outcome = "ready" }, "Campaign room ready");
            }
            let running = startup.context();
            startup.finish("ready", None);
            app.run();
            Operation::at(
                "room.stop",
                SpanKind::Internal,
                &running,
                std::time::SystemTime::now(),
            )
            .finish("stopped", None);
            Ok(())
        }
        Err(error) => {
            crate::finish_span!(startup, "room.start", "failed", Some("room.start"));
            Err(error)
        }
    }
}

fn room_context() -> (Context, Option<String>) {
    let mut headers = TraceHeaders::default();
    for (key, env) in [
        ("traceparent", "CROSSWINDS_ROOM_TRACEPARENT"),
        ("tracestate", "CROSSWINDS_ROOM_TRACESTATE"),
    ] {
        if let Ok(value) = std::env::var(env) {
            headers.insert(key, value);
        }
    }
    (headers.context(), std::env::var("CROSSWINDS_ROOM_ID").ok())
}

fn room_operation(parent: &Context, id: Option<&str>, name: &'static str) -> Operation {
    let operation = Operation::at(
        name,
        SpanKind::Internal,
        parent,
        std::time::SystemTime::now(),
    );
    if let Some(id) = id {
        operation.attribute("room.id", id.to_owned());
    }
    operation
}

fn prepare_room(config: Config, parent: Context, room_id: Option<String>) -> io::Result<App> {
    let key = fresh_key()?;
    let (mut app, bound) = build_room(&config, key)?;
    let mut room = app.world_mut().resource_mut::<Room>();
    room.trace_parent = parent;
    room.room_id = room_id;
    let public = room.public;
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
        "{} room listening on {bound}. Seat invitations saved in {}.",
        app.world()
            .resource::<Room>()
            .lobby
            .roster()
            .rules
            .mode
            .name(),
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
    Ok(app)
}

fn read_profiles(directory: Option<&Path>) -> io::Result<RoomProfiles> {
    match directory {
        Some(path) => serde_json::from_slice(&fs::read(path.join(ROOM_PROFILES_FILE))?)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
        None => Ok(RoomProfiles::default()),
    }
}

fn build_room(config: &Config, key: Key) -> io::Result<(App, SocketAddr)> {
    let rules = config.room_rules()?;
    let (seed, seed_source) = match config.random_seed {
        Some(seed) => {
            let from_flag = std::env::args_os().any(|arg| {
                let text = arg.to_string_lossy();
                text == "--random-seed" || text.starts_with("--random-seed=")
            });
            let source = if from_flag {
                RandomSeedSource::Explicit
            } else {
                RandomSeedSource::Environment
            };
            (seed, source)
        }
        None => (RandomSeed::from_system_time(), RandomSeedSource::SystemTime),
    };
    let public = config.public_address.unwrap_or(config.bind);
    if public.ip().is_unspecified() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "--public-address is required when binding to all interfaces",
        ));
    }
    let tick_duration = Duration::from_secs_f64(1.0 / f64::from(MATCH_TICK_HZ));
    let profiles = read_profiles(config.managed_room.as_deref())?;
    let bots = if rules.mode == RoomMode::Coop {
        if profiles[..crosswinds_protocol::TEAM_SIZE]
            .iter()
            .all(Option::is_none)
            || profiles[crosswinds_protocol::TEAM_SIZE..]
                .iter()
                .any(Option::is_some)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid co-op roster",
            ));
        }
        std::array::from_fn(|seat| profiles[seat].is_none())
    } else {
        [false; SEAT_COUNT]
    };
    let mut app = App::new();
    app.add_plugins((
        TimePlugin,
        ScheduleRunnerPlugin::run_loop(tick_duration / 4),
        ServerPlugins { tick_duration },
        CampaignProtocol,
    ))
    .insert_resource(Room {
        public,
        key,
        lobby: Lobby::new(u64::from(config.load_timeout) * u64::from(MATCH_TICK_HZ))
            .with_rules(rules)
            .with_profiles(profiles)
            .with_bots(bots),
        sessions: std::array::from_fn(|_| Session::default()),
        spectators: std::collections::HashMap::new(),
        spectator_signing_key: std::env::var("SPECTATOR_SIGNING_KEY").ok(),
        grace: Duration::from_secs(u64::from(config.reconnect_grace)),
        tick: 0,
        seed,
        seed_source,
        round: None,
        visibility: Visibility::default(),
        snapshot_hz: config.snapshot_hz,
        managed: config.managed_room.is_some(),
        arena_tickets: config.room.arena_tickets,
        telemetry: super::metrics::RoomMetrics::new(config.managed_room.is_some()),
        trace_parent: Context::new(),
        room_id: None,
        draft: None,
        draft_timed_out: false,
        load: None,
        play: None,
        metrics: config
            .profile
            .then(super::metrics::CampaignMetrics::default),
    })
    .add_systems(First, configure_rate.before(TimeSystems))
    .add_systems(Update, receive)
    .add_systems(FixedUpdate, tick_room);
    if config.profile || gotel::process::application().is_some() {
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

fn receive(mut room: ResMut<Room>, mut connections: Connections, time: Res<Time<Real>>) {
    let current_tick = room.tick;
    room.lobby.sync_tick(current_tick);
    let mut changed = false;
    let mut transition = None;
    let mut new_seats = [false; SEAT_COUNT];
    let mut team_pings = Vec::new();
    for (entity, remote, mut messages, mut inputs, mut sender, _, _) in &mut connections {
        let PeerId::Netcode(peer_id) = remote.0 else {
            continue;
        };
        let Some((player, reconnect)) = identify(peer_id) else {
            continue;
        };
        let slot = usize::from(player.0);
        for message in messages.iter_mut().flat_map(|receiver| receiver.receive()) {
            if let ClientRoomMessage::SpectatorJoin { match_id, token } = message {
                let is_player = room.sessions.iter().any(|s| s.connection == Some(entity));
                let is_spectator = room.spectators.contains_key(&entity);
                match admit_spectator_role(is_player, is_spectator) {
                    SpectatorAdmission::Reject => {
                        sender.send::<RoomChannel>(ServerRoomMessage::JoinDenied);
                        continue;
                    }
                    SpectatorAdmission::AlreadyJoined => {
                        sender.send::<RoomChannel>(ServerRoomMessage::Roster(
                            room.lobby.roster_for_spectator(),
                        ));
                        continue;
                    }
                    SpectatorAdmission::Allow => {}
                }
                let verified_delay = room.spectator_signing_key.as_deref().and_then(|s| {
                    let key = crosswinds_protocol::spectator::spectator_key_from_secret(s);
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .ok()?
                        .as_secs() as i64;
                    crosswinds_protocol::spectator::verify_spectator_token(
                        &key, &token, &match_id, now,
                    )
                });
                let expected_match_id = room.room_id.clone().unwrap_or_default();
                let Some(round) = &mut room.round else {
                    sender.send::<RoomChannel>(ServerRoomMessage::JoinDenied);
                    continue;
                };
                let round_id_str = round.id.0.to_string();
                if match_id != round_id_str
                    && (expected_match_id.is_empty() || match_id != expected_match_id)
                {
                    sender.send::<RoomChannel>(ServerRoomMessage::JoinDenied);
                    continue;
                }
                let Some(delay_seconds) = verified_delay else {
                    sender.send::<RoomChannel>(ServerRoomMessage::JoinDenied);
                    continue;
                };
                let policy = if delay_seconds == 0 {
                    crosswinds_protocol::social::SpectatePolicy::Live
                } else {
                    crosswinds_protocol::social::SpectatePolicy::Delayed
                };
                let delay_ticks = u64::from(delay_seconds) * u64::from(MATCH_TICK_HZ);
                let spec_id = round.spectator_host.connect_with_context(
                    policy,
                    delay_ticks,
                    &round.trace_parent,
                );
                room.spectators.insert(entity, spec_id);
                sender.send::<RoomChannel>(ServerRoomMessage::Roster(
                    room.lobby.roster_for_spectator(),
                ));
                continue;
            }
            if room.spectators.contains_key(&entity) {
                sender.send::<RoomChannel>(ServerRoomMessage::JoinDenied);
                continue;
            }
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
                if room.draft.is_none()
                    && matches!(room.lobby.roster().phase, RoomPhase::Draft { .. })
                {
                    room.start_draft_span();
                }
                if reconnect {
                    room.operation("room.reconnect").finish("accepted", None);
                }
                let session = &mut room.sessions[slot];
                session.connection = Some(entity);
                let next = session.reconnect.offer(proof, next);
                session.reserved_until = None;
                new_seats[slot] = true;
                {
                    let _context = room.trace_parent.clone().attach();
                    bevy_log::info!(name: "room.seat_admitted", { reconnect }, "Campaign seat admitted");
                }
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
                ClientRoomMessage::HoverHero(hero) => {
                    match room.lobby.hover_hero(player, hero) {
                        Ok(()) => changed = true,
                        Err(error) => {
                            sender.send::<RoomChannel>(ServerRoomMessage::DraftRejected(error));
                        }
                    }
                    None
                }
                ClientRoomMessage::LockHero(hero) => {
                    match room.lobby.lock_hero(player, hero, now) {
                        Ok(next) => {
                            changed = true;
                            next
                        }
                        Err(error) => {
                            let mode = room.lobby.roster().rules.mode;
                            if let Some(telemetry) = &room.telemetry {
                                telemetry.draft_lock_rejected(mode, error);
                            }
                            let _context = room
                                .draft
                                .as_ref()
                                .map(Operation::context)
                                .unwrap_or_else(|| room.trace_parent.clone())
                                .attach();
                            bevy_log::info!(
                                name: "room.draft_lock_rejected",
                                {
                                    game.mode = super::metrics::draft_mode_label(mode),
                                    reason = super::metrics::draft_error_reason(error),
                                },
                                "Campaign draft lock rejected"
                            );
                            sender.send::<RoomChannel>(ServerRoomMessage::DraftRejected(error));
                            None
                        }
                    }
                }
                ClientRoomMessage::RequestSwap { target } => {
                    let mode = room.lobby.roster().rules.mode;
                    if room.lobby.request_swap(player, target).is_ok() {
                        changed = true;
                    } else if let Some(telemetry) = &room.telemetry {
                        telemetry.draft_swap(mode, false);
                    }
                    None
                }
                ClientRoomMessage::AcceptSwap { from } => {
                    let mode = room.lobby.roster().rules.mode;
                    if room.lobby.accept_swap(player, from).is_ok() {
                        changed = true;
                        if let Some(telemetry) = &room.telemetry {
                            telemetry.draft_swap(mode, true);
                        }
                        let _context = room
                            .draft
                            .as_ref()
                            .map(Operation::context)
                            .unwrap_or_else(|| room.trace_parent.clone())
                            .attach();
                        bevy_log::info!(
                            name: "room.draft_swap_completed",
                            { game.mode = super::metrics::draft_mode_label(mode) },
                            "Campaign draft hero swap completed"
                        );
                    } else if let Some(telemetry) = &room.telemetry {
                        telemetry.draft_swap(mode, false);
                    }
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
                ClientRoomMessage::RunScript {
                    match_id,
                    scripts,
                    viewport,
                } => {
                    let message = if matches!(room.lobby.roster().phase, RoomPhase::Playing { match_id: id } if id == match_id)
                        && let Some(round) = &mut room.round
                    {
                        round
                            .start_script(player, &scripts, viewport)
                            .map_or_else(|error| error, |()| "Server script started".into())
                    } else {
                        crate::play_telemetry::ScriptRun::new("server", &room.trace_parent)
                            .stop("rejected", "round_not_playing");
                        "Join a live match before sending a script".into()
                    };
                    if message != "Server script started"
                        && room
                            .round
                            .as_ref()
                            .is_none_or(|round| round.script_owner() != Some(player))
                    {
                        sender.send::<RoomChannel>(ServerRoomMessage::ScriptStatus {
                            match_id,
                            paused: None,
                        });
                    }
                    sender.send::<RoomChannel>(ServerRoomMessage::ScriptFeedback {
                        match_id,
                        message,
                        exit: ScriptExit::None,
                    });
                    None
                }
                ClientRoomMessage::PauseScript { match_id, paused } => {
                    let result = room
                        .round
                        .as_mut()
                        .filter(|round| round.id == match_id)
                        .ok_or("Join a live match before controlling a script.")
                        .and_then(|round| round.pause_script(player, paused));
                    let message = match result {
                        Ok(()) if paused => "Hosted script paused.",
                        Ok(()) => "Hosted script resumed.",
                        Err(error) => error,
                    };
                    sender.send::<RoomChannel>(ServerRoomMessage::ScriptFeedback {
                        match_id,
                        message: message.into(),
                        exit: ScriptExit::None,
                    });
                    None
                }
                ClientRoomMessage::Ping { match_id, ping } => {
                    let roster = room.lobby.roster();
                    let terrain = match roster.rules.mode {
                        RoomMode::Campaign | RoomMode::Coop => {
                            crosswinds_sim::Terrain::gale_reach()
                        }
                        RoomMode::Arena => crosswinds_sim::Terrain::the_bellring(),
                    };
                    if matches!(roster.phase, RoomPhase::Playing { match_id: id } if id == match_id)
                        && ping.valid_for(terrain.bounds)
                        && ping_permitted(&mut room.sessions[slot].last_ping, time.elapsed())
                    {
                        team_pings.push((player, match_id, ping));
                    }
                    None
                }
                ClientRoomMessage::Hello { .. } | ClientRoomMessage::SpectatorJoin { .. } => {
                    unreachable!()
                }
            };
            transition = next.or(transition);
        }
        for input in inputs.iter_mut().flat_map(|receiver| receiver.receive()) {
            if let Some(&spec_id) = room.spectators.get(&entity) {
                if let Some(round) = &mut room.round {
                    let _ = round.spectator_host.reject_input(spec_id, &input);
                }
                continue;
            }
            if let RoomPhase::Playing { match_id } = room.lobby.roster().phase
                && room.sessions[slot].connection == Some(entity)
            {
                let now = room.tick;
                if room
                    .round
                    .as_ref()
                    .is_some_and(|round| round.scripted_seats() & (1 << slot) != 0)
                {
                    continue;
                }
                if let Err(error) = room.sessions[slot].input.submit(match_id, now, input)
                    && let Some(telemetry) = &room.telemetry
                {
                    telemetry.reject(error);
                }
            }
        }
    }
    room.apply_transition(transition);
    for (player, match_id, ping) in team_pings {
        if !matches!(room.lobby.roster().phase, RoomPhase::Playing { match_id: id } if id == match_id)
        {
            continue;
        }
        let team = usize::from(player.0) / crosswinds_protocol::TEAM_SIZE;
        for session in room
            .sessions
            .as_chunks::<{ crosswinds_protocol::TEAM_SIZE }>()
            .0
            .get(team)
            .into_iter()
            .flatten()
        {
            if let Some(entity) = session.connection
                && let Ok((_, _, _, _, mut sender, _, _)) = connections.get_mut(entity)
            {
                sender.send::<RoomChannel>(ServerRoomMessage::Ping {
                    match_id,
                    player,
                    ping,
                });
            }
        }
    }
    if changed || transition.is_some() {
        let roster = room.lobby.roster().clone();
        if let Some(round) = &mut room.round {
            round.spectator_host.sync_roster(&roster);
        }
        broadcast(&room, &mut connections, new_seats, transition);
    }
}

fn ping_permitted(last: &mut Option<Duration>, now: Duration) -> bool {
    if last.is_some_and(|last| now.saturating_sub(last) < Duration::from_millis(950)) {
        return false;
    }
    *last = Some(now);
    true
}

#[test]
fn team_ping_rate_limit_uses_wall_time() {
    let mut last = None;
    assert!(ping_permitted(&mut last, Duration::ZERO));
    assert!(!ping_permitted(&mut last, Duration::from_millis(949)));
    assert!(ping_permitted(&mut last, Duration::from_millis(950)));
}

fn configure_rate(room: Res<Room>, mut time: ResMut<Time<Virtual>>) {
    time.set_relative_speed_f64(room.simulation_rate());
}

fn tick_room(
    mut room: ResMut<Room>,
    mut connections: Connections,
    mut fixed: ResMut<Time<Fixed>>,
    real: Res<Time<Real>>,
) {
    let started = (room.metrics.is_some() || room.telemetry.is_some()).then(Instant::now);
    room.tick += 1;
    let now = room.tick;
    let rate = room.simulation_rate();
    let grace = room.grace;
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
            session.reserved_until = Some(real.elapsed() + grace);
            if let Some(round) = &mut room.round
                && round.script_owner() == Some(player)
            {
                round.end_script(
                    "Script stopped when its player disconnected".into(),
                    false,
                    "player_disconnected",
                );
            }
            transition = room.lobby.disconnect(player).or(transition);
            let _context = room.trace_parent.clone().attach();
            bevy_log::info!(name: "room.seat_disconnected", "Campaign seat disconnected");
            changed = true;
        } else if session
            .reserved_until
            .is_some_and(|deadline| real.elapsed() >= deadline)
        {
            session.reserved_until = None;
            if room.lobby.hand_to_bot(player) {
                if let Some(round) = &mut room.round {
                    round.sim.give_control_to_bot(player.into());
                }
                let _context = room.trace_parent.clone().attach();
                bevy_log::info!(name: "room.seat_replaced", "A bot took over after reconnect grace expired");
                changed = true;
            }
        }
    }
    transition = room.lobby.tick(now).or(transition);
    room.apply_transition(transition);
    let mut finished = false;
    if matches!(room.lobby.roster().phase, RoomPhase::Playing { .. }) {
        let inputs = std::array::from_fn(|i| room.sessions[i].input.for_tick(now));
        let bots = room.lobby.roster().seats.each_ref().map(|seat| seat.bot);
        let round = room.round.as_mut().expect("started round");
        for (index, bot) in bots.into_iter().enumerate() {
            if bot && round.scripted_seats() & (1 << index) == 0 {
                round.sim.give_control_to_bot(PlayerId(index as u8).into());
            }
        }
        if let Some(winner) = round.step(now, inputs) {
            round.end_script("Script stopped at match end".into(), true, "match_finished");
            crate::play_telemetry::result(round.sim.outcome, round.sim.time, &round.trace_parent);
            finished = room.lobby.finish(winner);
            if finished && let Some(play) = room.play.take() {
                let _context = play.context().attach();
                bevy_log::info!(name: "room.round_completed", "Campaign round completed");
                play.finish("completed", None);
            }
            changed |= finished;
        }
    }
    if let Some((match_id, feedback)) = room
        .round
        .as_mut()
        .map(|round| (round.id, std::mem::take(&mut round.script_feedback)))
    {
        for (player, message, exit) in feedback {
            if let Some(entity) = room.sessions[usize::from(player.0)].connection
                && let Ok((_, _, _, _, mut sender, _, _)) = connections.get_mut(entity)
            {
                let exit = match exit {
                    crosswinds_sim::script::ScriptExit::None => ScriptExit::None,
                    crosswinds_sim::script::ScriptExit::Match => ScriptExit::Match,
                    crosswinds_sim::script::ScriptExit::Crosswinds => ScriptExit::Crosswinds,
                };
                sender.send::<RoomChannel>(ServerRoomMessage::ScriptFeedback {
                    match_id,
                    message,
                    exit,
                });
            }
        }
    }
    if let Some(round) = &mut room.round {
        let match_id = round.id;
        let statuses = std::mem::take(&mut round.script_status);
        let commands = std::mem::take(&mut round.script_commands);
        for (player, event) in statuses
            .into_iter()
            .map(|(player, paused)| (player, ServerRoomMessage::ScriptStatus { match_id, paused }))
            .chain(commands.into_iter().map(|(player, command)| {
                (
                    player,
                    ServerRoomMessage::ScriptCommand { match_id, command },
                )
            }))
        {
            if let Some(entity) = room.sessions[usize::from(player.0)].connection
                && let Ok((_, _, _, _, mut sender, _, _)) = connections.get_mut(entity)
            {
                sender.send::<RoomChannel>(event);
            }
        }
    }
    let new_rate = room.simulation_rate();
    if rate != new_rate {
        let overstep = fixed.overstep();
        fixed.discard_overstep(overstep);
        for session in &mut room.sessions {
            session.input.set_rate(now, new_rate);
        }
    }
    let snapshot_hz = u64::from(room.snapshot_hz);
    let tick_hz = (f64::from(MATCH_TICK_HZ) * new_rate.max(1.0)).ceil() as u64;
    let snapshot_due =
        rate != new_rate || now * snapshot_hz / tick_hz != (now - 1) * snapshot_hz / tick_hz;
    if finished || (snapshot_due && matches!(room.lobby.roster().phase, RoomPhase::Playing { .. }))
    {
        if room.spectator_capture_enabled()
            && let Some(snapshot) = room.spectator_snapshot()
            && let Some(round) = &mut room.round
        {
            round.spectator_host.push_snapshot(snapshot);
        }
        let stale: Vec<Entity> = room
            .spectators
            .keys()
            .copied()
            .filter(|entity| connections.get(*entity).is_err())
            .collect();
        for entity in stale {
            if let Some(spec_id) = room.spectators.remove(&entity)
                && let Some(round) = &mut room.round
            {
                round.spectator_host.disconnect(spec_id);
            }
        }
        let spectator_targets: Vec<(Entity, crate::spectator_host::SpectatorId)> = room
            .spectators
            .iter()
            .map(|(&entity, &id)| (entity, id))
            .collect();
        if let Some(round) = &mut room.round {
            for (entity, spec_id) in spectator_targets {
                let Some(snap) = round.spectator_host.next_snapshot_for(spec_id, now) else {
                    continue;
                };
                if let Ok((_, _, _, _, _, mut baselines, mut snapshots)) =
                    connections.get_mut(entity)
                {
                    if finished {
                        baselines.send::<RoomChannel>(Baseline(snap));
                    } else {
                        snapshots.send::<SnapshotChannel>(snap);
                    }
                }
            }
        }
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
        let roster = room.lobby.roster().clone();
        if let Some(round) = &mut room.round {
            round.spectator_host.sync_roster(&roster);
        }
        // Deliver the final baseline before making Results actionable.
        broadcast(&room, &mut connections, [false; SEAT_COUNT], transition);
    }
    let playing = matches!(room.lobby.roster().phase, RoomPhase::Playing { .. });
    let parent = room.trace_parent.clone();
    if let Some(telemetry) = &mut room.telemetry {
        if playing && let Some(started) = started {
            telemetry.record(started, new_rate, &parent);
        } else {
            telemetry.reset();
        }
    }
    if let Some(started) = started
        && room.metrics.is_some()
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
    if room.metrics.is_none() || !matches!(room.lobby.roster().phase, RoomPhase::Playing { .. }) {
        return;
    }
    let mut received = [0; SEAT_COUNT];
    for (i, session) in room.sessions.iter().enumerate() {
        if let Some(entity) = session.connection
            && let Ok(mut link) = links.get_mut(entity)
        {
            // Rotate the available FIFO exactly once without reconditioning packets.
            for _ in 0..link.recv.len() {
                let packet = link
                    .recv
                    .pop()
                    .expect("the receive buffer keeps its length");
                received[i] += packet.len();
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
    let mut sent = [0; SEAT_COUNT];
    for (i, session) in room.sessions.iter().enumerate() {
        if let Some(entity) = session.connection
            && let Ok(mut link) = links.get_mut(entity)
        {
            // Rotate the FIFO exactly once to preserve send order and capacity.
            for _ in 0..link.send.len() {
                let packet = link.send.pop().expect("the send buffer keeps its length");
                sent[i] += packet.len();
                link.send.push(packet);
            }
        }
    }
    if let Some(telemetry) = &mut room.telemetry {
        telemetry.sent(sent);
    }
    if let Some(metrics) = &mut room.metrics {
        for (total, bytes) in metrics.outbound.iter_mut().zip(sent) {
            *total += bytes;
        }
    }
}

impl Room {
    fn operation(&self, name: &'static str) -> Operation {
        room_operation(&self.trace_parent, self.room_id.as_deref(), name)
    }

    fn start_draft_span(&mut self) {
        let mode = super::metrics::draft_mode_label(self.lobby.roster().rules.mode);
        let draft = self.operation("room.draft");
        draft.attribute("game.mode", mode);
        {
            let _context = draft.context().attach();
            bevy_log::info!(
                name: "room.draft_started",
                { game.mode = mode },
                "Campaign draft started"
            );
        }
        self.draft_timed_out = false;
        self.draft = Some(draft);
    }

    fn record_draft_summary(&mut self) {
        let Some(summary) = self.lobby.take_draft_summary() else {
            return;
        };
        let mode = self.lobby.roster().rules.mode;
        let mode_label = super::metrics::draft_mode_label(mode);
        self.draft_timed_out = summary.timed_out;
        if let Some(telemetry) = &self.telemetry {
            telemetry.draft_completed(mode, summary);
        }
        if let Some(draft) = &self.draft {
            draft.attribute("draft.auto_picks", i64::from(summary.total_auto_picks()));
            draft.attribute("draft.timed_out", summary.timed_out);
            let _context = draft.context().attach();
            bevy_log::info!(
                name: "room.draft_completed",
                {
                    game.mode = mode_label,
                    draft.auto_picks = summary.total_auto_picks(),
                    draft.timed_out = summary.timed_out,
                },
                "Campaign draft pick stage completed"
            );
        }
    }

    fn simulation_rate(&self) -> f64 {
        self.round.as_ref().map_or(1.0, |round| round.script_rate)
    }

    fn apply_transition(&mut self, transition: Option<Transition>) {
        self.record_draft_summary();
        match transition {
            Some(Transition::Load(id)) => {
                if let Some(draft) = self.draft.take() {
                    let outcome = if self.draft_timed_out {
                        "timeout"
                    } else {
                        "completed"
                    };
                    draft.finish(outcome, None);
                }
                let load = self.operation("room.load");
                {
                    let _context = load.context().attach();
                    bevy_log::info!(name: "room.load_started", "Campaign room entered loading");
                }
                self.load = Some(load);
                let round_seed = if id.0 <= 1 {
                    self.seed
                } else {
                    self.seed.derive("round", id.0)
                };
                self.round = Some(LiveRound::new_with_seed(
                    id,
                    self.lobby.roster(),
                    self.arena_tickets,
                    round_seed,
                ));
            }
            Some(Transition::Start(_)) => {
                if let Some(load) = self.load.take() {
                    load.finish("ready", None);
                }
                let play = self.operation("room.round");
                let mode = match (self.managed, self.lobby.roster().rules.mode) {
                    (true, RoomMode::Arena) => "arena",
                    (true, RoomMode::Campaign) => "campaign",
                    (true, RoomMode::Coop) => "coop",
                    (false, _) => "private_room",
                };
                play.attribute("game.mode", mode);
                play.attribute("random.seed_source", self.seed_source.as_str());
                {
                    let _context = play.context().attach();
                    bevy_log::info!(
                        name: "room.round_started",
                        { game.mode = mode, random.seed_source = self.seed_source.as_str() },
                        "Campaign round started"
                    );
                }
                let round = self.round.as_mut().expect("started round");
                round.trace_parent = play.context();
                let started =
                    room_operation(&round.trace_parent, self.room_id.as_deref(), "game.started");
                started.attribute("game.mode", mode);
                started.attribute("random.seed_source", self.seed_source.as_str());
                started.finish("started", None);
                self.play = Some(play);
            }
            Some(Transition::CancelLoad(_) | Transition::Reset) => {
                if let Some(draft) = self.draft.take() {
                    draft.finish("cancelled", None);
                }
                if let Some(load) = self.load.take() {
                    let _context = load.context().attach();
                    bevy_log::info!(name: "room.load_cancelled", "Campaign room loading cancelled");
                    load.finish("abandoned", None);
                }
                self.play = None;
                self.round = None;
                self.spectators.clear();
                for session in &mut self.sessions {
                    session.input = SeatInput::default();
                    session.reserved_until = None;
                }
                if matches!(self.lobby.roster().phase, RoomPhase::Draft { .. })
                    && self
                        .lobby
                        .roster()
                        .seats
                        .iter()
                        .any(|s| s.connected && !s.bot)
                {
                    self.start_draft_span();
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

    fn spectator_capture_enabled(&self) -> bool {
        self.spectator_signing_key.is_some() || !self.spectators.is_empty()
    }

    fn spectator_snapshot(&self) -> Option<Snapshot> {
        Some(
            self.visibility
                .spectator_snapshot(self.round.as_ref()?, self.tick),
        )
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
        sender.send::<RoomChannel>(ServerRoomMessage::Roster(
            room.lobby.roster_for(PlayerId(i as u8)),
        ));
        if (new_seats[i] || matches!(transition, Some(Transition::Load(_))))
            && let Some(snapshot) = room.snapshot(i)
        {
            sender.send::<RoomChannel>(ServerRoomMessage::Load {
                match_id: snapshot.match_id,
                rules: room.lobby.roster().rules,
                seed: room.round.as_ref().map_or_else(
                    || room.seed.as_u64(),
                    |round| round.sim.random_seed().as_u64(),
                ),
            });
            baselines.send::<RoomChannel>(Baseline(snapshot));
        }
    }
    if !room.spectators.is_empty() {
        let spectator_roster = room.lobby.roster_for_spectator();
        for &entity in room.spectators.keys() {
            if let Ok((_, _, _, _, mut sender, _, _)) = connections.get_mut(entity) {
                sender.send::<RoomChannel>(ServerRoomMessage::Roster(spectator_roster.clone()));
            }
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
    if managed.path.join(ROOM_CANCEL_FILE).is_file() {
        exit.write(AppExit::Success);
        return;
    }
    let phase = room.lobby.roster().phase;
    managed.started |= matches!(phase, RoomPhase::Playing { .. } | RoomPhase::Results { .. });
    if !managed.started {
        let seats = (0..room.lobby.roster().seats.len())
            .filter(|seat| managed.path.join(format!("leave-{seat}")).is_file())
            .map(|seat| seat.to_string())
            .collect::<Vec<_>>();
        if !seats.is_empty() {
            match atomic_write(&managed.path.join("abandoned"), seats.join(" ").as_bytes()) {
                Ok(()) => {
                    let _context = room.trace_parent.clone().attach();
                    bevy_log::info!(name: "room.abandon_confirmed", "Campaign room abandonment recorded");
                    exit.write(AppExit::Success);
                    return;
                }
                Err(error) => bevy_log::warn!(%error, "Could not confirm Campaign room leave"),
            }
        }
    }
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
        use crosswinds_protocol::campaign_result::{
            CampaignCombat, CampaignResult, CombatLink, CombatRecord,
        };

        let result = CampaignResult {
            version: CampaignResult::VERSION,
            winner,
            bridge_story: room
                .round
                .as_ref()
                .and_then(|round| round.bridge_story.as_ref())
                .map(|story| story.openings.clone())
                .unwrap_or_default(),
            combat: room.round.as_ref().map(|round| CampaignCombat {
                duration_seconds: round.sim.time.round() as u32,
                map_name: Some(room.lobby.roster().rules.map.name().to_owned()),
                seats: std::array::from_fn(|seat| {
                    let hero = round
                        .sim
                        .hero_instance(PlayerId(seat as u8).into())
                        .expect("hero for every Campaign seat");
                    CombatRecord {
                        kills: hero.stats.kills,
                        deaths: hero.stats.deaths,
                        assists: hero.stats.assists,
                        hero_name: Some(hero.definition.name.clone()),
                    }
                }),
                pairs: round
                    .sim
                    .combat_relationships
                    .pairs()
                    .map(|(first, second, stats)| CombatLink {
                        first,
                        second,
                        shared_assists: stats.shared_assists,
                        first_kills: stats.first_kills,
                        second_kills: stats.second_kills,
                    })
                    .collect(),
            }),
        };
        let write = room.operation("result.write");
        write.attribute("bridge.openings", result.bridge_story.len() as i64);
        write.attribute(
            "combat.relationship_pairs",
            result
                .combat
                .as_ref()
                .map_or(0, |combat| combat.pairs.len()) as i64,
        );
        let result = serde_json::to_vec(&result).expect("Campaign result has no fallible fields");
        match atomic_write(&managed.path.join("result"), &result) {
            Ok(()) => {
                managed.result_written = Some(Instant::now());
                let _context = write.context().attach();
                bevy_log::info!(name: "room.result_committed", "Campaign room result written");
                write.finish("committed", None);
            }
            Err(error) => {
                crate::finish_span!(write, "result.write", "failed", Some("room.result_write"));
                bevy_log::warn!(%error, "Could not publish the Campaign result");
            }
        }
    }
}
