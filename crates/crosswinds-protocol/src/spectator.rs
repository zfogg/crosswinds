use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::{ServerTick, Team, social::SpectatePolicy};

/// Default maximum number of spectator timeline events kept in memory per match.
pub const SPECTATOR_TIMELINE_CAPACITY: usize = 512;

/// Request to obtain a read-only spectator ticket for a friend's active match.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SpectatorTicketRequest {
    pub match_id: String,
}

/// Read-only spectator ticket issued by the matchmaker (separate from player seat invites).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SpectatorTicket {
    pub match_id: String,
    pub region: String,
    pub port: u16,
    pub policy: SpectatePolicy,
    pub delay_seconds: u32,
    pub token: String,
    pub expires_at: i64,
}

/// Explicit connection role separating read-only spectators from player seats.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionRole {
    Player,
    Spectator {
        policy: SpectatePolicy,
        delay_ticks: u64,
    },
}

/// High-level category for jumpable spectator timeline events.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SpectatorEventKind {
    Fight,
    Kill,
    TowerAttack,
    TowerFall,
    Objective,
}

impl SpectatorEventKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fight => "Skirmish",
            Self::Kill => "Elimination",
            Self::TowerAttack => "Tower under attack",
            Self::TowerFall => "Tower destroyed",
            Self::Objective => "Objective",
        }
    }

    pub const fn telemetry_name(self) -> &'static str {
        match self {
            Self::Fight => "fight",
            Self::Kill => "kill",
            Self::TowerAttack => "tower_attack",
            Self::TowerFall => "tower_fall",
            Self::Objective => "objective",
        }
    }
}

/// Stable ordering key for spectator timeline events within a match.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct SpectatorEventKey {
    pub tick: ServerTick,
    pub ordinal: u16,
}

/// A notable match moment surfaced on the spectator timeline and alert chips.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SpectatorEvent {
    pub key: SpectatorEventKey,
    pub time_seconds: f32,
    pub kind: SpectatorEventKind,
    pub label: String,
    pub location: String,
    pub position: [f32; 3],
    pub team: Option<Team>,
}

/// Bounded ordered history of notable spectator events keyed by `(tick, ordinal)`.
#[derive(Clone, Debug)]
pub struct SpectatorTimeline {
    events: VecDeque<SpectatorEvent>,
    capacity: usize,
}

impl Default for SpectatorTimeline {
    fn default() -> Self {
        Self::new(SPECTATOR_TIMELINE_CAPACITY)
    }
}

impl SpectatorTimeline {
    pub fn new(capacity: usize) -> Self {
        Self {
            events: VecDeque::with_capacity(capacity.min(SPECTATOR_TIMELINE_CAPACITY)),
            capacity: capacity.max(1),
        }
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn clear(&mut self) {
        self.events.clear();
    }

    pub fn push(&mut self, event: SpectatorEvent) {
        if self.events.back().is_some_and(|last| last.key == event.key) {
            return;
        }
        if self.events.back().is_some_and(|last| last.key > event.key) {
            if self.events.iter().any(|existing| existing.key == event.key) {
                return;
            }
            let pos = self
                .events
                .partition_point(|existing| existing.key < event.key);
            self.events.insert(pos, event);
        } else {
            self.events.push_back(event);
        }
        while self.events.len() > self.capacity {
            self.events.pop_front();
        }
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &SpectatorEvent> {
        self.events.iter()
    }

    /// Returns events eligible for viewing at `max_tick` (used to enforce competitive delay).
    pub fn visible_up_to(&self, max_tick: ServerTick) -> Vec<&SpectatorEvent> {
        self.events
            .iter()
            .filter(|event| event.key.tick <= max_tick)
            .collect()
    }

    /// Filters events according to a spectator connection role.
    pub fn visible_for_role(
        &self,
        role: ConnectionRole,
        current_tick: ServerTick,
    ) -> Vec<&SpectatorEvent> {
        match role {
            ConnectionRole::Player => Vec::new(),
            ConnectionRole::Spectator {
                policy: SpectatePolicy::Disabled,
                ..
            } => Vec::new(),
            ConnectionRole::Spectator {
                policy: SpectatePolicy::Live,
                ..
            } => self.visible_up_to(current_tick),
            ConnectionRole::Spectator {
                policy: SpectatePolicy::Delayed,
                delay_ticks,
            } => self.visible_up_to(current_tick.saturating_sub(delay_ticks)),
        }
    }

    pub fn latest_of_kind(&self, kinds: &[SpectatorEventKind]) -> Option<&SpectatorEvent> {
        self.events
            .iter()
            .rev()
            .find(|event| kinds.contains(&event.kind))
    }

    pub fn next_after(&self, key: Option<SpectatorEventKey>) -> Option<&SpectatorEvent> {
        match key {
            Some(current) => self.events.iter().find(|event| event.key > current),
            None => self.events.front(),
        }
    }

    pub fn prev_before(&self, key: Option<SpectatorEventKey>) -> Option<&SpectatorEvent> {
        match key {
            Some(current) => self.events.iter().rev().find(|event| event.key < current),
            None => self.events.back(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(tick: ServerTick, ordinal: u16, kind: SpectatorEventKind) -> SpectatorEvent {
        SpectatorEvent {
            key: SpectatorEventKey { tick, ordinal },
            time_seconds: tick as f32 / 60.0,
            kind,
            label: kind.label().into(),
            location: "Mid".into(),
            position: [0.0, 0.0, 0.0],
            team: Some(Team::Tide),
        }
    }

    #[test]
    fn timeline_enforces_capacity_and_key_order() {
        let mut timeline = SpectatorTimeline::new(3);
        timeline.push(sample(10, 0, SpectatorEventKind::TowerAttack));
        timeline.push(sample(10, 1, SpectatorEventKind::Fight));
        timeline.push(sample(10, 1, SpectatorEventKind::Fight)); // duplicate ignored
        timeline.push(sample(20, 0, SpectatorEventKind::Kill));
        timeline.push(sample(30, 0, SpectatorEventKind::TowerFall));

        assert_eq!(timeline.len(), 3);
        let keys: Vec<_> = timeline
            .iter()
            .map(|e| (e.key.tick, e.key.ordinal))
            .collect();
        assert_eq!(keys, vec![(10, 1), (20, 0), (30, 0)]);
    }

    #[test]
    fn timeline_filters_by_role_and_delay() {
        let mut timeline = SpectatorTimeline::new(8);
        timeline.push(sample(100, 0, SpectatorEventKind::Fight));
        timeline.push(sample(200, 0, SpectatorEventKind::Kill));
        timeline.push(sample(300, 0, SpectatorEventKind::TowerFall));

        let live = timeline.visible_for_role(
            ConnectionRole::Spectator {
                policy: SpectatePolicy::Live,
                delay_ticks: 0,
            },
            300,
        );
        assert_eq!(live.len(), 3);

        let delayed = timeline.visible_for_role(
            ConnectionRole::Spectator {
                policy: SpectatePolicy::Delayed,
                delay_ticks: 120,
            },
            300,
        );
        assert_eq!(delayed.len(), 1);
        assert_eq!(delayed[0].key.tick, 100);

        let disabled = timeline.visible_for_role(
            ConnectionRole::Spectator {
                policy: SpectatePolicy::Disabled,
                delay_ticks: 0,
            },
            300,
        );
        assert!(disabled.is_empty());
    }
}
