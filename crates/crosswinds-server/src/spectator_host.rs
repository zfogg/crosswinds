use std::collections::{HashMap, VecDeque};

use crosswinds_protocol::{
    HeroPick, InputFrame, RoomRoster, ServerTick, Snapshot, TEAM_SIZE,
    social::SpectatePolicy,
    spectator::{ConnectionRole, SpectatorEvent, SpectatorTimeline},
};
use gotel::process::Span;

/// Maximum number of snapshots retained for delayed spectators (default: 150s @ 60Hz).
pub const DEFAULT_DELAY_RING_CAPACITY: usize = 9_000;

/// Connection identifier for a read-only spectator (completely separate from `PlayerId` seats).
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SpectatorId(pub u64);

/// Read-only spectator session registered outside `SEAT_COUNT`.
#[derive(Clone, Debug)]
pub struct SpectatorSession {
    pub id: SpectatorId,
    pub role: ConnectionRole,
    pub last_sent_tick: Option<ServerTick>,
    pub rejected_logged: bool,
}

/// Bounded ring of match snapshots + spectator host registry for read-only viewing.
///
/// Guarantees:
/// - Spectators never occupy player seats (`SEAT_COUNT`).
/// - Any attempted player input/action from a spectator is explicitly rejected.
/// - Delayed spectators strictly receive snapshots and timeline events at or before
///   `current_tick.saturating_sub(delay_ticks)`.
pub struct SpectatorHost {
    next_id: u64,
    sessions: HashMap<SpectatorId, SpectatorSession>,
    snapshots: VecDeque<Snapshot>,
    roster: Option<RoomRoster>,
    capacity: usize,
}

impl Default for SpectatorHost {
    fn default() -> Self {
        Self::new(DEFAULT_DELAY_RING_CAPACITY)
    }
}

impl SpectatorHost {
    pub fn new(capacity: usize) -> Self {
        Self {
            next_id: 1,
            sessions: HashMap::new(),
            snapshots: VecDeque::with_capacity(capacity.min(256)),
            roster: None,
            capacity: capacity.max(1),
        }
    }

    /// Synchronizes spectator roster metadata with the authoritative lobby roster.
    pub fn sync_roster(&mut self, roster: &RoomRoster) {
        self.roster = Some(roster.clone());
    }

    /// Returns the latest synchronized room roster metadata for spectators.
    pub fn roster(&self) -> Option<&RoomRoster> {
        self.roster.as_ref()
    }

    /// Returns locked heroes per seat for spectator HUD/metadata parity.
    pub fn locked_heroes(&self) -> [Option<HeroPick>; TEAM_SIZE * 2] {
        match &self.roster {
            Some(roster) => std::array::from_fn(|i| roster.seats[i].locked_hero()),
            None => [None; TEAM_SIZE * 2],
        }
    }

    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    /// Registers a new read-only spectator outside player seats.
    pub fn connect(&mut self, policy: SpectatePolicy, delay_ticks: u64) -> SpectatorId {
        self.connect_with_context(
            policy,
            delay_ticks,
            &gotel::opentelemetry::Context::current(),
        )
    }

    /// Registers a new read-only spectator, parenting the telemetry span to `parent`.
    pub fn connect_with_context(
        &mut self,
        policy: SpectatePolicy,
        delay_ticks: u64,
        parent: &gotel::opentelemetry::Context,
    ) -> SpectatorId {
        let id = SpectatorId(self.next_id);
        self.next_id += 1;
        let role = ConnectionRole::Spectator {
            policy,
            delay_ticks,
        };
        self.sessions.insert(
            id,
            SpectatorSession {
                id,
                role,
                last_sent_tick: None,
                rejected_logged: false,
            },
        );
        let span = Span::at(
            "server.spectator.connect",
            gotel::opentelemetry::trace::SpanKind::Server,
            parent,
            std::time::SystemTime::now(),
        );
        span.attribute("spectator.policy", policy_str(policy));
        span.finish("ok", None);
        id
    }

    pub fn disconnect(&mut self, id: SpectatorId) -> bool {
        let removed = self.sessions.remove(&id).is_some();
        if removed {
            Span::start("server.spectator.disconnect").finish("ok", None);
        }
        removed
    }

    /// Spectators are strictly read-only and may never submit player input frames.
    /// Rate-limits rejection telemetry to once per spectator session.
    pub fn reject_input(
        &mut self,
        id: SpectatorId,
        _input: &InputFrame,
    ) -> Result<(), &'static str> {
        if let Some(session) = self.sessions.get_mut(&id) {
            if !session.rejected_logged {
                session.rejected_logged = true;
                let span = Span::start("server.spectator.input_rejected");
                span.attribute("reason", "read_only_role");
                span.finish("rejected", None);
            }
            Err("Spectator connections are read-only and cannot submit inputs")
        } else {
            Err("Unknown spectator connection")
        }
    }

    /// Appends a freshly stepped server snapshot to the bounded delay ring.
    pub fn push_snapshot(&mut self, snapshot: Snapshot) {
        if self
            .snapshots
            .back()
            .is_some_and(|last| last.tick == snapshot.tick)
        {
            return;
        }
        self.snapshots.push_back(snapshot);
        while self.snapshots.len() > self.capacity {
            self.snapshots.pop_front();
        }
    }

    /// Returns the latest snapshot visible to a spectator under its policy and delay.
    pub fn next_snapshot_for(
        &mut self,
        id: SpectatorId,
        current_tick: ServerTick,
    ) -> Option<Snapshot> {
        let session = self.sessions.get_mut(&id)?;
        let max_tick = match session.role {
            ConnectionRole::Player => return None,
            ConnectionRole::Spectator {
                policy: SpectatePolicy::Disabled,
                ..
            } => return None,
            ConnectionRole::Spectator {
                policy: SpectatePolicy::Live,
                ..
            } => current_tick,
            ConnectionRole::Spectator {
                policy: SpectatePolicy::Delayed,
                delay_ticks,
            } => current_tick.saturating_sub(delay_ticks),
        };
        let snapshot = self
            .snapshots
            .iter()
            .rev()
            .find(|snap| snap.tick <= max_tick)?;
        if session
            .last_sent_tick
            .is_some_and(|sent| snapshot.tick <= sent)
        {
            return None;
        }
        session.last_sent_tick = Some(snapshot.tick);
        Some(snapshot.clone())
    }

    /// Filters timeline events strictly according to the spectator's role and delay.
    pub fn events_for<'a>(
        &self,
        id: SpectatorId,
        timeline: &'a SpectatorTimeline,
        current_tick: ServerTick,
    ) -> Vec<&'a SpectatorEvent> {
        let Some(session) = self.sessions.get(&id) else {
            return Vec::new();
        };
        timeline.visible_for_role(session.role, current_tick)
    }
}

const fn policy_str(policy: SpectatePolicy) -> &'static str {
    match policy {
        SpectatePolicy::Live => "live",
        SpectatePolicy::Delayed => "delayed",
        SpectatePolicy::Disabled => "disabled",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosswinds_protocol::{
        Aim, MatchId,
        spectator::{SpectatorEventKey, SpectatorEventKind},
    };

    fn snap(tick: ServerTick) -> Snapshot {
        Snapshot {
            match_id: MatchId(1),
            tick,
            simulation_rate: 1.0,
            scripted_seats: 0,
            time: tick as f32 / 60.0,
            last_input: None,
            heroes: Vec::new(),
            minions: Vec::new(),
            towers: Vec::new(),
            pushable_walls: Vec::new(),
            dynamic_pushables: Vec::new(),
            wind_ribbons: Vec::new(),
            delivery_zones: Vec::new(),
            tempest_moorings: Vec::new(),
            pushable_latched: Vec::new(),
            pushable_cooldowns: Vec::new(),
            cores: [
                crosswinds_protocol::CoreFrame {
                    team: crosswinds_protocol::Team::Tide,
                    health: 1000.0,
                    protected: true,
                },
                crosswinds_protocol::CoreFrame {
                    team: crosswinds_protocol::Team::Gale,
                    health: 1000.0,
                    protected: true,
                },
            ],
            arena: None,
            anchor: crosswinds_protocol::AnchorFrame::Ready,
            bridge_effective_tick: 0,
            projectiles: Vec::new(),
            zones: Vec::new(),
            shockwaves: Vec::new(),
            events: Vec::new(),
            objectives: Vec::new(),
        }
    }

    #[test]
    fn spectators_are_isolated_from_seats_and_cannot_submit_input() {
        let mut host = SpectatorHost::new(16);
        let id = host.connect(SpectatePolicy::Live, 0);
        assert_eq!(host.len(), 1);
        let input = InputFrame {
            match_id: MatchId(1),
            sequence: 1,
            tick: 1,
            movement: [1.0, 0.0],
            facing: [1.0, 0.0],
            aim: Aim::Direction([1.0, 0.0, 0.0]),
            attack_held: true,
            action: None,
        };
        assert!(host.reject_input(id, &input).is_err());
        assert!(host.reject_input(id, &input).is_err()); // rate-limited span on repeat
        assert!(host.disconnect(id));
        assert!(host.is_empty());
    }

    #[test]
    fn delay_ring_and_timeline_enforce_policy_delay() {
        let mut host = SpectatorHost::new(10);
        let live = host.connect(SpectatePolicy::Live, 0);
        let delayed = host.connect(SpectatePolicy::Delayed, 5);
        let disabled = host.connect(SpectatePolicy::Disabled, 0);

        for tick in 1..=8 {
            host.push_snapshot(snap(tick));
        }

        assert_eq!(host.next_snapshot_for(live, 8).map(|s| s.tick), Some(8));
        assert_eq!(host.next_snapshot_for(delayed, 8).map(|s| s.tick), Some(3));
        assert_eq!(host.next_snapshot_for(disabled, 8), None);
        // Same tick is not re-sent
        assert_eq!(host.next_snapshot_for(delayed, 8), None);
        // Advancing tick releases the next delayed snapshot
        host.push_snapshot(snap(9));
        assert_eq!(host.next_snapshot_for(delayed, 9).map(|s| s.tick), Some(4));

        let mut timeline = SpectatorTimeline::new(16);
        timeline.push(SpectatorEvent {
            key: SpectatorEventKey {
                tick: 2,
                ordinal: 0,
            },
            time_seconds: 2.0 / 60.0,
            kind: SpectatorEventKind::Fight,
            label: "Skirmish".into(),
            location: "Bridge".into(),
            position: [0.0; 3],
            team: None,
        });
        timeline.push(SpectatorEvent {
            key: SpectatorEventKey {
                tick: 7,
                ordinal: 0,
            },
            time_seconds: 7.0 / 60.0,
            kind: SpectatorEventKind::Kill,
            label: "Elimination".into(),
            location: "Mid".into(),
            position: [0.0; 3],
            team: None,
        });

        assert_eq!(host.events_for(live, &timeline, 8).len(), 2);
        assert_eq!(host.events_for(delayed, &timeline, 8).len(), 1);
        assert_eq!(host.events_for(delayed, &timeline, 8)[0].key.tick, 2);
        assert!(host.events_for(disabled, &timeline, 8).is_empty());
    }

    #[test]
    fn spectator_roster_metadata_tracks_locked_heroes() {
        let mut lobby = crate::lobby::Lobby::new(60);
        assert!(lobby.connect(crosswinds_protocol::PlayerId(0)));
        assert!(lobby.connect(crosswinds_protocol::PlayerId(1)));
        assert!(
            lobby
                .hover_hero(crosswinds_protocol::PlayerId(0), HeroPick::Brann)
                .is_ok()
        );
        assert!(
            lobby
                .lock_hero(crosswinds_protocol::PlayerId(1), HeroPick::Kestral, 1)
                .is_ok()
        );

        let mut host = SpectatorHost::new(8);
        host.sync_roster(lobby.roster());
        let locked = host.locked_heroes();
        assert_eq!(locked[0], None);
        assert_eq!(locked[1], Some(HeroPick::Kestral));
        assert_eq!(host.roster(), Some(lobby.roster()));
    }
}
