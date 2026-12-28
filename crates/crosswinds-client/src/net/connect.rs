use gotel::{opentelemetry::Context, process::Span as Operation};

use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use bevy::{prelude::*, window::PrimaryWindow};
use crosswinds_protocol::{
    Baseline, ClientRoomMessage, Compatibility, DraftError, MatchId, PlayerId, RoomChannel,
    RoomPhase, RoomRoster, ScriptExit, ServerRoomMessage, Snapshot, Team, TeamPing,
};
use lightyear::{
    netcode::ConnectToken,
    prelude::client::{NetcodeClient, NetcodeConfig},
    prelude::{
        Authentication, Connect, Connected, Disconnect, Disconnected, LocalAddr, MessageReceiver,
        MessageSender, PeerAddr, UdpIo,
    },
};

use crate::{Game, PreviousPositions, ShoulderLook, menu::Screen, positions};

use super::playback::Playback;

fn game_for_baseline(
    hero: crosswinds_sim::HeroId,
    arena: Option<crosswinds_protocol::ArenaFrame>,
    load_seed: Option<u64>,
) -> crosswinds_sim::MatchState {
    if let Some(frame) = arena {
        if frame.push_event {
            let map = crosswinds_sim::Terrain::bellring_push_event();
            crosswinds_sim::MatchState::arena_on_map_with_seed(
                [hero; 5],
                [hero; 5],
                map,
                map.arena_site().expect("event Arena rules").tickets,
                load_seed.unwrap_or(frame.cover_seed),
            )
        } else {
            crosswinds_sim::MatchState::arena_with_seed(
                [hero; 5],
                [hero; 5],
                crosswinds_sim::RandomSeed::from_u64(frame.cover_seed),
            )
        }
    } else if let Some(seed) = load_seed {
        crosswinds_sim::MatchState::new_with_seed(hero, crosswinds_sim::RandomSeed::from_u64(seed))
    } else {
        crosswinds_sim::MatchState::new(hero)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DraftAudioCue {
    Locked,
    Rejected,
    Swapped,
}

#[derive(Resource)]
pub(crate) struct Online {
    pub(crate) invite: Option<PathBuf>,
    pub(crate) status: String,
    pub(crate) managed: bool,
    managed_invite: Option<Vec<u8>>,
    pub(crate) player: Option<PlayerId>,
    pub(crate) roster: Option<RoomRoster>,
    pub(crate) roster_received_at: Duration,
    pub(crate) draft_cue: Option<DraftAudioCue>,
    pub(crate) round: Option<Playback>,
    pub(crate) outgoing: Vec<ClientRoomMessage>,
    pub(crate) team_pings: Vec<(PlayerId, TeamPing)>,
    pub(crate) pending_script: Option<Vec<(i8, String)>>,
    pub(crate) console_script: Option<String>,
    pub(crate) console_script_paused: bool,
    pub(crate) link: Option<Entity>,
    rejoin: Option<Rejoin>,
    joining_ticket: Option<Vec<u8>>,
    hello_sent: bool,
    loading: Option<MatchId>,
    load_seed: Option<u64>,
    acked_load: Option<MatchId>,
    started: Duration,
    next_attempt: Option<Duration>,
    initial_launch: bool,
    awaiting_login_for_invite: bool,
    leaving: bool,
    room_id: Option<String>,
    connection_span: Option<Operation>,
    admitted_context: Option<Context>,
    reconnect_span: Option<Operation>,
    load_span: Option<Operation>,
    baseline_span: Option<Operation>,
    telemetry: Option<super::telemetry::ClientMetrics>,
}

struct Rejoin {
    proof: [u8; 32],
    ticket: Vec<u8>,
}

#[derive(Component)]
pub(super) struct RetiredLink;

impl Online {
    pub(crate) fn new(invite: Option<PathBuf>) -> Self {
        let initial_launch = invite.is_some();
        Self {
            invite,
            status: String::new(),
            managed: false,
            managed_invite: None,
            player: None,
            roster: None,
            roster_received_at: Duration::ZERO,
            draft_cue: None,
            round: None,
            outgoing: Vec::new(),
            team_pings: Vec::new(),
            pending_script: None,
            console_script: None,
            console_script_paused: false,
            link: None,
            rejoin: None,
            joining_ticket: None,
            hello_sent: false,
            loading: None,
            load_seed: None,
            acked_load: None,
            started: Duration::ZERO,
            next_attempt: None,
            initial_launch,
            awaiting_login_for_invite: false,
            leaving: false,
            room_id: None,
            connection_span: None,
            admitted_context: None,
            reconnect_span: None,
            load_span: None,
            baseline_span: None,
            telemetry: super::telemetry::ClientMetrics::new(),
        }
    }

    pub(crate) fn run_script(
        &mut self,
        scripts: Vec<(i8, String)>,
        viewport: [u16; 2],
    ) -> Result<(), String> {
        if !cfg!(debug_assertions) {
            return Err("Online scripts require a debug client".into());
        }
        let Some(RoomPhase::Playing { match_id }) = self.roster.as_ref().map(|room| room.phase)
        else {
            return Err("Join a live match before sending a script".into());
        };
        if let Some(player) = self.player
            && let Some((_, role)) = crosswinds_sim::HeroInstanceId::from(player).team_role()
            && scripts
                .iter()
                .any(|(target, _)| *target == role.number() as i8)
        {
            return Err("Use --script or --script-file to script your own player".into());
        }
        self.outgoing.push(ClientRoomMessage::RunScript {
            match_id,
            scripts,
            viewport,
        });
        Ok(())
    }

    pub(crate) fn assign(&mut self, room_id: String, invitation: Vec<u8>, status: String) {
        self.room_id = uuid::Uuid::parse_str(&room_id)
            .ok()
            .map(|id| id.to_string());
        self.managed = true;
        self.managed_invite = Some(invitation);
        self.status = status;
    }

    pub(crate) fn managed_match_id(&self) -> Option<&str> {
        if self
            .roster
            .as_ref()
            .is_some_and(|room| room.rules.mode == crosswinds_protocol::RoomMode::Coop)
        {
            return None;
        }
        self.room_id.as_deref()
    }

    pub(crate) fn control_script(&mut self, paused: bool) -> Result<(), String> {
        let Some(round) = &self.round else {
            return Err("Join a live match before controlling a script.".into());
        };
        self.outgoing.push(ClientRoomMessage::PauseScript {
            match_id: round.id,
            paused,
        });
        Ok(())
    }

    pub(crate) fn leave(&mut self) {
        if self.link.is_some() && !self.leaving {
            let operation = self
                .reconnect_span
                .as_ref()
                .or(self.load_span.as_ref())
                .or(self.connection_span.as_ref());
            let _context = operation
                .map(Operation::context)
                .or_else(|| self.admitted_context.clone())
                .map(Context::attach);
            info!(name: "client.room_left", { managed = self.managed }, "Left the online room");
        }
        self.room_id = None;
        self.connection_span = None;
        self.admitted_context = None;
        self.reconnect_span = None;
        self.load_span = None;
        self.baseline_span = None;
        if let Some(telemetry) = &mut self.telemetry {
            telemetry.reset();
        }
        self.console_script = None;
        self.console_script_paused = false;
        self.managed = false;
        self.managed_invite = None;
        self.leaving = true;
        self.awaiting_login_for_invite = false;
        self.invite = None;
        self.round = None;
        self.roster = None;
        self.roster_received_at = Duration::ZERO;
        self.draft_cue = None;
        self.player = None;
        self.rejoin = None;
        self.joining_ticket = None;
        self.loading = None;
        self.acked_load = None;
        self.outgoing.clear();
        self.team_pings.clear();
        self.pending_script = None;
        self.next_attempt = None;
        self.status.clear();
    }

    pub(crate) fn shutdown_for_exit(&mut self, commands: &mut Commands) {
        self.leave();
        if let Some(entity) = self.link.take() {
            commands.trigger(Disconnect { entity });
            commands.entity(entity).try_insert(RetiredLink);
        }
    }

    fn operation(&self, name: &'static str) -> Operation {
        let operation = Operation::start(name);
        if let Some(room) = &self.room_id {
            operation.attribute("room.id", room.clone());
        }
        operation
    }

    fn fail_connection(&mut self, reason: &'static str) {
        if let Some(connection) = self.connection_span.take() {
            crate::finish_span!(connection, "client.connect", "failed", Some(reason));
        }
        if let Some(reconnect) = self.reconnect_span.take() {
            crate::finish_span!(reconnect, "client.reconnect", "failed", Some(reason));
        }
    }

    fn update_roster(&mut self, roster: RoomRoster, screen: Screen) -> bool {
        let mut return_to_room = false;
        let prev_local_locked = self
            .roster
            .as_ref()
            .zip(self.player)
            .and_then(|(prev, player)| prev.seats.get(usize::from(player.0)))
            .and_then(|seat| seat.locked_hero());
        let next_local_locked = self
            .player
            .and_then(|player| roster.seats.get(usize::from(player.0)))
            .and_then(|seat| seat.locked_hero());
        let was_in_draft = self
            .roster
            .as_ref()
            .is_some_and(|prev| matches!(prev.phase, RoomPhase::Draft { .. }));
        if was_in_draft || matches!(roster.phase, RoomPhase::Draft { .. }) {
            match (prev_local_locked, next_local_locked) {
                (None, Some(_)) => self.draft_cue = Some(DraftAudioCue::Locked),
                (Some(prev), Some(next)) if prev != next => {
                    self.draft_cue = Some(DraftAudioCue::Swapped);
                }
                _ => {}
            }
        }
        let in_lobby = matches!(roster.phase, RoomPhase::ReadyUp | RoomPhase::Draft { .. });
        if in_lobby {
            let was_loading = self.loading.take().is_some();
            if let Some(load) = self.load_span.take() {
                let _context = load.context().attach();
                info!(name: "client.load_cancelled", "Server returned to lobby before loading completed");
                load.finish("abandoned", None);
            }
            self.baseline_span = None;
            let had_round = self.round.take().is_some();
            self.acked_load = None;
            return_to_room = had_round || screen == Screen::OnlineLoading;
            if was_loading || return_to_room {
                self.status = if matches!(roster.phase, RoomPhase::Draft { .. }) {
                    "Lock in your hero for Campaign draft.".into()
                } else {
                    "Ready up for Campaign.".into()
                };
            }
        }
        self.roster = Some(roster);
        return_to_room
    }

    fn expects_baseline(&self, id: MatchId) -> bool {
        self.loading == Some(id)
            && self
                .roster
                .as_ref()
                .is_some_and(|roster| match roster.phase {
                    RoomPhase::Loading { match_id }
                    | RoomPhase::Scheduled { match_id, .. }
                    | RoomPhase::Playing { match_id }
                    | RoomPhase::Results { match_id, .. } => match_id == id,
                    RoomPhase::ReadyUp | RoomPhase::Draft { .. } => false,
                })
    }
}

pub(super) type PendingSockets<'w, 's> =
    Query<'w, 's, (Entity, &'static PeerAddr), (With<NetcodeClient>, Without<LocalAddr>)>;

fn handle_initial_launch(
    online: &mut Online,
    identity: Option<&mut crate::campaign_identity::Identity>,
    next: &mut NextState<Screen>,
    require_login: bool,
) {
    if !require_login {
        online.initial_launch = false;
        online.awaiting_login_for_invite = false;
        next.set(Screen::OnlineRoom);
        return;
    }
    match identity {
        Some(identity) if identity.restoring() => {}
        Some(identity) if identity.signed_in() => {
            online.initial_launch = false;
            online.awaiting_login_for_invite = false;
            next.set(Screen::OnlineRoom);
        }
        Some(identity) if online.awaiting_login_for_invite => {
            if !identity.opened && !identity.busy() {
                online.initial_launch = false;
                online.awaiting_login_for_invite = false;
                online.invite = None;
                online.status.clear();
            }
        }
        Some(identity) => {
            online.awaiting_login_for_invite = true;
            online.status = "Log in before joining a private room.".into();
            identity.open();
            identity.notice = "Log in before joining a private room.".into();
        }
        None => {
            online.initial_launch = false;
            online.awaiting_login_for_invite = false;
            online.invite = None;
            online.status = "Log in before joining a private room.".into();
        }
    }
}

pub(super) fn connect(
    mut commands: Commands,
    mut online: ResMut<Online>,
    mut identity: Option<ResMut<crate::campaign_identity::Identity>>,
    (screen, mut next): (Res<State<Screen>>, ResMut<NextState<Screen>>),
    time: Res<Time<Real>>,
    peers: PendingSockets,
    retired: Query<Entity, (With<RetiredLink>, With<Disconnected>)>,
) {
    for entity in &retired {
        commands.entity(entity).despawn();
    }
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
    if std::mem::take(&mut online.leaving)
        && let Some(entity) = online.link.take()
    {
        commands.trigger(Disconnect { entity });
        commands.entity(entity).insert(RetiredLink);
    }
    if online.initial_launch && *screen.get() == Screen::Title {
        let require_login = !cfg!(debug_assertions) && online.pending_script.is_none();
        handle_initial_launch(
            &mut online,
            identity.as_deref_mut(),
            &mut next,
            require_login,
        );
    }
    if !matches!(screen.get(), Screen::OnlineRoom | Screen::OnlineLoading) || online.link.is_some()
    {
        return;
    }
    let bytes = if let Some(bytes) = online.managed_invite.take() {
        online.next_attempt = None;
        online.joining_ticket = Some(bytes.clone());
        bytes
    } else if let Some(path) = online.invite.take() {
        online.next_attempt = None;
        online.joining_ticket = None;
        match std::fs::read(path) {
            Ok(bytes) => {
                online.joining_ticket = Some(bytes.clone());
                bytes
            }
            Err(error) => {
                warn!(name: "client.invitation_unreadable", "Could not open the local room invitation");
                online.status = format!("Could not open the invitation. {error}");
                return;
            }
        }
    } else if online.next_attempt.is_some_and(|at| time.elapsed() >= at) {
        online.next_attempt = None;
        let ticket = online
            .rejoin
            .as_ref()
            .map(|grant| &grant.ticket)
            .or(online.joining_ticket.as_ref());
        let Some(ticket) = ticket else { return };
        ticket.clone()
    } else {
        return;
    };
    let Ok(token) = ConnectToken::try_from_bytes(&bytes) else {
        online.joining_ticket = None;
        warn!(name: "client.invitation_rejected", { reason = "invalid" }, "Room invitation rejected");
        online.status = "The invitation file is invalid.".into();
        return;
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    if token.expire_timestamp() <= now {
        online.joining_ticket = None;
        warn!(name: "client.invitation_rejected", { reason = "expired" }, "Room invitation rejected");
        online.status = "The Campaign invitation has expired.".into();
        return;
    }
    let client = NetcodeClient::new(Authentication::Token(token), NetcodeConfig::default()).ok();
    let Some(client) = client else {
        warn!(name: "client.invitation_rejected", { reason = "netcode_setup" }, "Room invitation rejected");
        online.status = "The invitation file is invalid.".into();
        return;
    };
    online.started = time.elapsed();
    let _context = online.admitted_context.clone().map(Context::attach);
    online.connection_span = Some(online.operation("client.connect"));
    if online.rejoin.is_some() {
        online.reconnect_span = Some(online.operation("client.reconnect"));
    }
    online.hello_sent = false;
    online.status = if online.rejoin.is_some() {
        "Reconnecting...".into()
    } else {
        "Connecting...".into()
    };
    online.link = Some(commands.spawn((client, UdpIo::default())).id());
}

type LinkMessages<'w, 's> = Query<
    'w,
    's,
    (
        Has<Connected>,
        Has<Disconnected>,
        Option<&'static mut MessageSender<ClientRoomMessage>>,
        Option<&'static mut MessageReceiver<ServerRoomMessage>>,
        Option<&'static mut MessageReceiver<Baseline>>,
        Option<&'static mut MessageReceiver<Snapshot>>,
    ),
>;

pub(super) fn exchange(
    mut transcript: Option<ResMut<crate::script::console::Transcript>>,
    mut commands: Commands,
    mut online: ResMut<Online>,
    (time, frames): (Res<Time<Real>>, Option<Res<crate::loading::MatchFrames>>),
    (screen, mut next): (Res<State<Screen>>, ResMut<NextState<Screen>>),
    mut view: (
        ResMut<Game>,
        ResMut<ShoulderLook>,
        ResMut<PreviousPositions>,
    ),
    mut links: LinkMessages,
    window: Query<&Window, With<PrimaryWindow>>,
) {
    let Some(entity) = online.link else { return };
    let Ok((connected, disconnected, mut send, mut messages, mut baselines, mut snapshots)) =
        links.get_mut(entity)
    else {
        return;
    };
    let viewing_results = matches!(
        screen.get(),
        Screen::Results
            | Screen::Leaderboard(true)
            | Screen::Debug(crate::menu::DebugOrigin::Results, _)
    );
    if !connected {
        let elapsed = time.elapsed().saturating_sub(online.started);
        if (disconnected && elapsed > Duration::from_secs(2)) || elapsed > Duration::from_secs(10) {
            commands.entity(entity).despawn();
            online.link = None;
            if online.connection_span.is_none() && online.rejoin.is_some() {
                let _context = online.admitted_context.clone().map(Context::attach);
                warn!(name: "client.link_lost", { in_round = online.round.is_some() }, "Lost an admitted room connection");
            }
            online.fail_connection("connection.timeout");
            online.status = "Connection lost. Reconnecting...".into();
            if online.rejoin.is_some() || online.joining_ticket.is_some() {
                online.next_attempt = Some(time.elapsed() + Duration::from_secs(1));
            } else {
                online.status = "Could not reach the Campaign host.".into();
            }
            if online.round.is_some() && !viewing_results {
                next.set(Screen::OnlineLoading);
            }
        }
        return;
    }
    let Some(ref mut send) = send else { return };
    if !online.hello_sent {
        send.send::<RoomChannel>(ClientRoomMessage::Hello {
            compatibility: Compatibility::current(),
            reconnect: online.rejoin.as_ref().map(|grant| grant.proof),
        });
        online.hello_sent = true;
    }
    if *screen.get() == Screen::Playing
        && let Some(source) = online.pending_script.take()
    {
        let viewport = script_viewport(window.single().ok());
        if let Err(error) = online.run_script(source, viewport) {
            warn!("{error}");
            online.status = error;
        }
    }
    for message in online.outgoing.drain(..) {
        send.send::<RoomChannel>(message);
    }

    for message in messages.iter_mut().flat_map(|receiver| receiver.receive()) {
        match message {
            ServerRoomMessage::Welcome {
                player,
                reconnect,
                reconnect_ticket,
            } => {
                info!(seat = player.0 + 1, "Joined the Campaign room");
                online.player = Some(player);
                online.rejoin = Some(Rejoin {
                    proof: reconnect,
                    ticket: reconnect_ticket,
                });
                online.joining_ticket = None;
                send.send::<RoomChannel>(ClientRoomMessage::ConfirmReconnect(reconnect));
                online.status = "Connected".into();
                if let Some(connection) = online.connection_span.take() {
                    let context = connection.context();
                    online.admitted_context = Some(context.clone());
                    let _context = context.attach();
                    info!(name: "campaign.join_confirmed", { outcome = "connected" }, "Campaign join confirmed");
                    connection.finish("connected", None);
                }
                if online.round.is_none()
                    && let Some(reconnect) = online.reconnect_span.take()
                {
                    let _context = reconnect.context().attach();
                    info!(name: "client.reconnect_restored", { phase = "room" }, "Online connection restored");
                    reconnect.finish("room_restored", None);
                }
            }
            ServerRoomMessage::Incompatible(reason) => {
                online.fail_connection("connection.incompatible");
                commands.trigger(Disconnect { entity });
                commands.entity(entity).insert(RetiredLink);
                online.link = None;
                online.rejoin = None;
                online.admitted_context = None;
                online.joining_ticket = None;
                online.status =
                    format!("The invitation is for a different Crosswinds build. {reason:?}");
            }
            ServerRoomMessage::JoinDenied => {
                online.fail_connection("connection.denied");
                commands.trigger(Disconnect { entity });
                commands.entity(entity).insert(RetiredLink);
                online.link = None;
                online.rejoin = None;
                online.admitted_context = None;
                online.joining_ticket = None;
                online.status =
                    "The seat is unavailable. Ask the host for a fresh invitation.".into();
                online.round = None;
                next.set(Screen::OnlineRoom);
            }
            ServerRoomMessage::ScriptStatus { match_id, paused }
                if online
                    .round
                    .as_ref()
                    .is_some_and(|round| round.id == match_id) =>
            {
                if let Some(paused) = paused {
                    online
                        .console_script
                        .get_or_insert_with(|| "Hosted script".into());
                    online.console_script_paused = paused;
                } else {
                    online.console_script = None;
                    online.console_script_paused = false;
                }
            }
            ServerRoomMessage::ScriptCommand { match_id, command }
                if online
                    .round
                    .as_ref()
                    .is_some_and(|round| round.id == match_id) =>
            {
                if let Some(transcript) = transcript.as_mut() {
                    transcript.push(command);
                }
            }
            ServerRoomMessage::ScriptStatus { .. } | ServerRoomMessage::ScriptCommand { .. } => {}
            ServerRoomMessage::ScriptFeedback {
                match_id,
                message,
                exit: disposition,
            } => {
                if online
                    .round
                    .as_ref()
                    .is_some_and(|round| round.id == match_id)
                {
                    info!("Hosted script reported a status update");
                    if let Some(transcript) = transcript.as_mut() {
                        transcript.push(message.clone());
                    }
                    online.status = message;
                    match disposition {
                        ScriptExit::None => {}
                        ScriptExit::Match => {
                            online.leave();
                            next.set(Screen::Title);
                        }
                        ScriptExit::Crosswinds => {
                            next.set_if_different(Screen::Exiting);
                            return;
                        }
                    }
                }
            }
            ServerRoomMessage::Load {
                match_id,
                rules,
                seed,
            } => {
                if !rules.is_valid() {
                    online.status = "The server sent an invalid mode or map.".into();
                    continue;
                }
                if online.loading != Some(match_id) {
                    let _context = online.admitted_context.clone().map(Context::attach);
                    let load = online.operation("client.load");
                    {
                        let _context = load.context().attach();
                        info!(name: "client.load_received", "Server requested loading the online match");
                        online.baseline_span = Some(online.operation("client.first_baseline"));
                    }
                    online.load_span = Some(load);
                }
                online.loading = Some(match_id);
                online.load_seed = Some(seed);
                online.acked_load = None;
                online.status = format!("Preparing {}…", rules.map.name());
            }
            ServerRoomMessage::Roster(roster) => {
                online.roster_received_at = time.elapsed();
                if online.update_roster(roster, *screen.get()) {
                    next.set(Screen::OnlineRoom);
                }
            }
            ServerRoomMessage::DraftRejected(error) => {
                online.draft_cue = Some(DraftAudioCue::Rejected);
                online.status = match error {
                    DraftError::DuplicateOnTeam(hero) => {
                        format!(
                            "{} is already locked by a teammate — choose another hero.",
                            hero.name()
                        )
                    }
                    DraftError::HeroBanned(hero) => {
                        format!("{} is banned for this match.", hero.name())
                    }
                    DraftError::AlreadyLocked => "Your hero is already locked in.".into(),
                    DraftError::WrongPhase => "Hero locking is not active right now.".into(),
                    DraftError::SeatNotConnected => "Seat is not connected.".into(),
                };
            }
            ServerRoomMessage::Ping {
                match_id,
                player,
                ping,
            } => {
                if online
                    .round
                    .as_ref()
                    .is_some_and(|round| round.id == match_id)
                {
                    online.team_pings.push((player, ping));
                }
            }
        }
    }

    for Baseline(snapshot) in baselines.iter_mut().flat_map(|receiver| receiver.receive()) {
        let Some(player) = online.player else {
            continue;
        };
        if online.expects_baseline(snapshot.match_id) {
            online.loading = None;
            let arena = snapshot.arena;
            let mut round = Playback::new(snapshot, player, time.elapsed_secs_f64());
            let Some(hero) = round.local_pick() else {
                if let Some(baseline) = online.baseline_span.take() {
                    crate::finish_span!(
                        baseline,
                        "client.baseline_unusable",
                        "failed",
                        Some("missing_local_pick")
                    );
                }
                continue;
            };
            view.0.0 = game_for_baseline(hero, arena, online.load_seed);
            round.present(&mut view.0.0, time.elapsed_secs_f64());
            *view.1 = ShoulderLook::for_spawn(view.0.0.hero.facing.to_array());
            *view.2 = positions(&view.0.0);
            online.round = Some(round);
            if let Some(baseline) = online.baseline_span.take() {
                let _context = baseline.context().attach();
                info!(name: "client.baseline_applied", "First usable online snapshot applied");
                baseline.finish("usable", None);
            }
            let at_results = online
                .roster
                .as_ref()
                .is_some_and(|roster| matches!(roster.phase, RoomPhase::Results { .. }));
            if !at_results {
                next.set(Screen::OnlineLoading);
            }
        } else if let Some(round) = &mut online.round {
            round.push(snapshot, time.elapsed_secs_f64());
            round.present(&mut view.0.0, time.elapsed_secs_f64());
            *view.2 = positions(&view.0.0);
        }
    }
    {
        let Online {
            round, telemetry, ..
        } = &mut *online;
        let now = time.elapsed_secs_f64();
        for snapshot in snapshots.iter_mut().flat_map(|receiver| receiver.receive()) {
            if let Some(round) = round.as_mut() {
                let previous = round.last_received();
                let accepted = round.push(snapshot, now);
                if let Some(telemetry) = telemetry.as_mut() {
                    telemetry.snapshot(accepted.then_some((now - previous).max(0.0) * 1000.0));
                }
            }
        }
    }
    {
        let Online {
            round,
            telemetry,
            room_id,
            ..
        } = &mut *online;
        if let Some(telemetry) = telemetry {
            if *screen.get() == Screen::Playing
                && let Some(round) = round
            {
                let age = (time.elapsed_secs_f64() - round.last_received()).max(0.0) * 1000.0;
                telemetry.frame(time.elapsed(), time.delta(), age, room_id.as_deref());
            } else {
                telemetry.reset();
            }
        }
    }
    let Some(phase) = online.roster.as_ref().map(|roster| roster.phase) else {
        return;
    };
    if let RoomPhase::Results { match_id, winner } = phase
        && !viewing_results
        && let Some(round) = &mut online.round
        && round.id == match_id
        && round.has_finished(winner)
    {
        round.present(&mut view.0.0, time.elapsed_secs_f64());
        view.0.0.outcome = match winner {
            Team::Tide => crosswinds_sim::MatchOutcome::TideVictory,
            Team::Gale => crosswinds_sim::MatchOutcome::GaleVictory,
        };
        next.set(Screen::Results);
        return;
    }
    if *screen.get() != Screen::OnlineLoading || !crate::loading::match_frame_ready(frames) {
        return;
    }
    match phase {
        RoomPhase::Loading { match_id } if online.acked_load != Some(match_id) => {
            online.acked_load = Some(match_id);
            send.send::<RoomChannel>(ClientRoomMessage::Loaded(match_id));
            online.status = "Waiting for the other players...".into();
            if let Some(load) = online.load_span.take() {
                let _context = load.context().attach();
                info!(name: "client.load_acknowledged", "Online client reported that assets are ready");
                load.finish("assets_ready", None);
            }
        }
        RoomPhase::Scheduled { .. } => online.status = "Starting Campaign...".into(),
        RoomPhase::Playing { .. } if connected => {
            if let Some(load) = online.load_span.take() {
                load.finish("assets_ready", None);
            }
            if let Some(reconnect) = online.reconnect_span.take() {
                let _context = reconnect.context().attach();
                info!(name: "client.reconnect_restored", { phase = "play" }, "Online connection restored");
                reconnect.finish("play_restored", None);
            }
            next.set(Screen::Playing);
        }
        _ => {}
    }
}

pub(crate) fn script_viewport(window: Option<&Window>) -> [u16; 2] {
    window.map_or([1280, 720], |window| {
        [window.width() as u16, window.height() as u16]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosswinds_protocol::Seat;

    #[test]
    fn event_baseline_selects_the_matching_client_terrain() {
        use crosswinds_protocol::ArenaFrame;
        use crosswinds_sim::{HeroId, modes::arena::ArenaTickets};
        let frame = ArenaFrame {
            cover_seed: 1,
            push_event: true,
            tickets: ArenaTickets {
                tide: 100,
                gale: 100,
                sudden_death: false,
            },
            barge: None,
            winner: None,
        };
        let game = game_for_baseline(HeroId::Sable, Some(frame), Some(frame.cover_seed));
        assert!(game.terrain().is_push_event());
        assert_eq!(game.pushable_walls().len(), 7);
    }

    #[test]
    fn exit_requests_disconnect_and_retires_the_link() {
        #[derive(Resource, Default)]
        struct Seen(bool);
        let mut app = App::new();
        app.init_resource::<Seen>()
            .add_observer(|_: On<Disconnect>, mut seen: ResMut<Seen>| seen.0 = true);
        let link = app.world_mut().spawn_empty().id();
        let mut online = Online::new(None);
        online.link = Some(link);
        app.insert_resource(online);
        app.world_mut()
            .run_system_cached(|mut online: ResMut<Online>, mut commands: Commands| {
                online.shutdown_for_exit(&mut commands);
            })
            .unwrap();
        assert!(app.world().resource::<Online>().link.is_none());
        assert!(app.world().resource::<Seen>().0);
        assert!(app.world().get::<RetiredLink>(link).is_some());
    }

    #[test]
    fn campaign_finish_after_reconnect_keeps_the_assignment_uuid() {
        use lightyear::prelude::{PeerId, RemoteId};

        let id = "af804256-e788-42a6-a632-e02650688bc4";
        let round = MatchId(17);
        let mut online = Online::new(None);
        online.assign(id.into(), vec![42], "Assigned".into());
        let roster = |phase| RoomRoster {
            phase,
            rules: Default::default(),
            profiles: Default::default(),
            seats: std::array::from_fn(|i| Seat {
                player: PlayerId(i as u8),
                team: Team::Tide,
                connected: true,
                pick: crosswinds_protocol::SeatPickState::Unpicked,
                ready: false,
                loaded: false,
                bot: false,
            }),
            server_tick: 0,
            pending_swaps: Vec::new(),
        };
        online.update_roster(
            roster(RoomPhase::Playing { match_id: round }),
            Screen::OnlineRoom,
        );
        online.loading = Some(round);
        assert!(online.expects_baseline(round));
        assert!(!online.expects_baseline(MatchId(18)));
        online.update_roster(
            roster(RoomPhase::Results {
                match_id: round,
                winner: Team::Gale,
            }),
            Screen::OnlineLoading,
        );
        let mut final_frame = crate::net::playback::tests::world(120);
        final_frame.match_id = round;
        final_frame
            .cores
            .iter_mut()
            .find(|core| core.team == Team::Tide)
            .unwrap()
            .health = 0.0;
        online.round = Some(Playback::new(final_frame, PlayerId(0), 0.0));
        online.hello_sent = true;
        let mut app = App::new();
        online.link = Some(
            app.world_mut()
                .spawn((
                    RemoteId(PeerId::Server),
                    Connected,
                    MessageSender::<ClientRoomMessage>::default(),
                ))
                .id(),
        );
        let game = crosswinds_sim::MatchState::new(crosswinds_sim::HeroId::Sable);
        app.insert_resource(positions(&game))
            .insert_resource(Game(game))
            .init_resource::<ShoulderLook>()
            .init_resource::<Time<Real>>()
            .insert_resource(State::new(Screen::OnlineLoading))
            .init_resource::<NextState<Screen>>()
            .insert_resource(online);
        app.world_mut().run_system_cached(exchange).unwrap();
        assert!(matches!(
            app.world().resource::<NextState<Screen>>(),
            NextState::Pending(Screen::Results)
        ));
        app.insert_resource(State::new(Screen::Leaderboard(true)))
            .insert_resource(NextState::<Screen>::Unchanged);
        app.world_mut().run_system_cached(exchange).unwrap();
        assert!(matches!(
            app.world().resource::<NextState<Screen>>(),
            NextState::Unchanged
        ));
        let mut online = app.world_mut().resource_mut::<Online>();
        assert_eq!(online.managed_match_id(), Some(id));
        online.leave();
        assert_eq!(online.managed_match_id(), None);
    }

    #[test]
    fn ready_up_invalidates_a_baseline_that_arrives_in_the_same_update() {
        let mut online = Online::new(None);
        let roster = |phase| RoomRoster {
            phase,
            rules: Default::default(),
            profiles: Default::default(),
            seats: std::array::from_fn(|i| Seat {
                player: PlayerId(i as u8),
                team: Team::Tide,
                connected: true,
                pick: crosswinds_protocol::SeatPickState::Unpicked,
                ready: false,
                loaded: false,
                bot: false,
            }),
            server_tick: 0,
            pending_swaps: Vec::new(),
        };
        let id = MatchId(1);
        online.update_roster(
            roster(RoomPhase::Loading { match_id: id }),
            Screen::OnlineRoom,
        );
        online.loading = Some(id);
        assert!(online.expects_baseline(id));
        assert!(!online.update_roster(roster(RoomPhase::ReadyUp), Screen::OnlineRoom));
        assert!(!online.expects_baseline(id));
        assert_eq!(online.loading, None);

        let next = MatchId(2);
        online.update_roster(
            roster(RoomPhase::Loading { match_id: next }),
            Screen::OnlineRoom,
        );
        online.loading = Some(next);
        assert!(!online.expects_baseline(id));
        assert!(online.expects_baseline(next));
    }

    #[test]
    fn initial_launch_invite_guards_release_clients_until_logged_in() {
        use crosswinds_protocol::accounts::{AccountSession, PlayerProfile};

        // Debug or scripted runs enter OnlineRoom immediately without logging in.
        let mut online = Online::new(Some(PathBuf::from("seat.invite")));
        let mut identity = crate::campaign_identity::Identity::default();
        let mut next = NextState::<Screen>::Unchanged;
        handle_initial_launch(&mut online, Some(&mut identity), &mut next, false);
        assert!(!online.initial_launch);
        assert!(!identity.opened);
        assert!(matches!(next, NextState::Pending(Screen::OnlineRoom)));

        // Release runs while restoring wait without opening the login modal or dropping invite.
        let mut online = Online::new(Some(PathBuf::from("seat.invite")));
        let mut identity = crate::campaign_identity::Identity::with_test_status(
            crate::campaign_identity::AuthStatus::Restoring,
        );
        let mut next = NextState::<Screen>::Unchanged;
        handle_initial_launch(&mut online, Some(&mut identity), &mut next, true);
        assert!(online.initial_launch);
        assert!(!online.awaiting_login_for_invite);
        assert!(online.invite.is_some());
        assert!(!identity.opened);
        assert!(matches!(next, NextState::Unchanged));

        // Release runs without a session open the login modal and resume once signed in.
        let mut online = Online::new(Some(PathBuf::from("seat.invite")));
        let mut identity = crate::campaign_identity::Identity::default();
        let mut next = NextState::<Screen>::Unchanged;
        handle_initial_launch(&mut online, Some(&mut identity), &mut next, true);
        assert!(online.initial_launch);
        assert!(online.awaiting_login_for_invite);
        assert!(online.invite.is_some());
        assert!(identity.opened);
        assert_eq!(online.status, "Log in before joining a private room.");
        assert_eq!(identity.notice, "Log in before joining a private room.");
        assert!(matches!(next, NextState::Unchanged));

        // Completing login smoothly enters OnlineRoom with the invite still intact.
        let mut signed_in = crate::campaign_identity::Identity::with_test_session(AccountSession {
            access_token: "valid-token".into(),
            expires_at: String::new(),
            player: PlayerProfile::new("acc".into(), "Player".into(), 1),
        });
        handle_initial_launch(&mut online, Some(&mut signed_in), &mut next, true);
        assert!(!online.initial_launch);
        assert!(!online.awaiting_login_for_invite);
        assert!(online.invite.is_some());
        assert!(matches!(next, NextState::Pending(Screen::OnlineRoom)));

        // Dismissing the login modal cancels the pending launch invite so it cannot leak later.
        let mut online = Online::new(Some(PathBuf::from("seat.invite")));
        let mut identity = crate::campaign_identity::Identity::default();
        let mut next = NextState::<Screen>::Unchanged;
        handle_initial_launch(&mut online, Some(&mut identity), &mut next, true);
        assert!(identity.opened);
        identity.close();
        handle_initial_launch(&mut online, Some(&mut identity), &mut next, true);
        assert!(!online.initial_launch);
        assert!(!online.awaiting_login_for_invite);
        assert!(online.invite.is_none());
        assert!(online.status.is_empty());
        assert!(matches!(next, NextState::Unchanged));
    }
}
