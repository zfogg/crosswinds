use crate::{Compatibility, Incompatible, MatchId, PlayerId, ServerTick};
use serde::{Deserialize, Serialize};

pub use crosswinds_sim::CAMPAIGN_TEAM_SIZE as TEAM_SIZE;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum Team {
    Tide,
    Gale,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum HeroPick {
    Brann,
    Sable,
    Ione,
    Pip,
    Kestral,
    Vesper,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum RoomMap {
    GaleReach,
    TheBellring,
    BellringPushEvent,
}

impl RoomMap {
    pub const fn name(self) -> &'static str {
        match self {
            Self::GaleReach => "Gale Reach",
            Self::TheBellring => "The Bellring",
            Self::BellringPushEvent => "The Bellring: Moving Grounds",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum RoomMode {
    #[default]
    Campaign,
    Arena,
    Coop,
}

impl RoomMode {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Campaign => "Campaign",
            Self::Arena => "Arena",
            Self::Coop => "Co-op Bot Match",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RoomRules {
    pub mode: RoomMode,
    pub map: RoomMap,
}

impl Default for RoomRules {
    fn default() -> Self {
        Self::for_mode(RoomMode::Campaign)
    }
}

impl RoomRules {
    pub const fn for_mode(mode: RoomMode) -> Self {
        match mode {
            RoomMode::Campaign | RoomMode::Coop => Self {
                mode,
                map: RoomMap::GaleReach,
            },
            RoomMode::Arena => Self {
                mode,
                map: RoomMap::TheBellring,
            },
        }
    }

    pub const fn is_valid(self) -> bool {
        matches!(
            (self.mode, self.map),
            (RoomMode::Campaign | RoomMode::Coop, RoomMap::GaleReach)
                | (
                    RoomMode::Arena,
                    RoomMap::TheBellring | RoomMap::BellringPushEvent
                )
        )
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum RoomPhase {
    ReadyUp,
    Loading {
        match_id: MatchId,
    },
    Scheduled {
        match_id: MatchId,
        start_tick: ServerTick,
    },
    Playing {
        match_id: MatchId,
    },
    Results {
        match_id: MatchId,
        winner: Team,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Seat {
    pub player: PlayerId,
    pub team: Team,
    pub connected: bool,
    pub hero: Option<HeroPick>,
    pub ready: bool,
    pub loaded: bool,
    pub bot: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RoomRoster {
    pub phase: RoomPhase,
    pub rules: RoomRules,
    pub seats: [Seat; TEAM_SIZE * 2],
    pub profiles: RoomProfiles,
}

pub type RoomProfiles = [Option<RoomProfile>; TEAM_SIZE * 2];
pub const ROOM_PROFILES_FILE: &str = "profiles.json";
pub const ROOM_CANCEL_FILE: &str = "canceled";

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RoomProfile {
    pub display_name: String,
    pub public_tag: String,
}

impl RoomProfile {
    pub fn handle(&self) -> String {
        format!("{}#{}", self.display_name, self.public_tag)
    }
}

impl RoomRoster {
    pub fn profile(&self, player: PlayerId) -> Option<&RoomProfile> {
        self.profiles.get(usize::from(player.0))?.as_ref()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum ClientRoomMessage {
    Hello {
        compatibility: Compatibility,
        reconnect: Option<[u8; 32]>,
    },
    SpectatorJoin {
        match_id: String,
        token: String,
    },
    Pick(HeroPick),
    Ready(bool),
    Loaded(MatchId),
    ReturnToRoom,
    ConfirmReconnect([u8; 32]),
    RunScript {
        match_id: MatchId,
        scripts: Vec<(i8, String)>,
        viewport: [u16; 2],
    },
    Ping {
        match_id: MatchId,
        ping: TeamPing,
    },
    PauseScript {
        match_id: MatchId,
        paused: bool,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum PingKind {
    Contest,
    Cross,
    Retreat,
    Attention,
}

/// An optional ground position in whole world meters (X, Z).
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TeamPing {
    pub kind: PingKind,
    pub position: Option<[i16; 2]>,
}

impl TeamPing {
    pub fn valid_for(self, bounds: [f32; 2]) -> bool {
        match self.position {
            Some(position) => position
                .into_iter()
                .zip(bounds)
                .all(|(coordinate, span)| f32::from(coordinate).abs() <= span * 0.5),
            None => self.kind != PingKind::Attention,
        }
    }
}

#[cfg(test)]
#[test]
fn location_pings_require_in_bounds_coordinates() {
    let bounds = [635.0, 576.0];
    assert!(
        TeamPing {
            kind: PingKind::Attention,
            position: Some([-317, 288])
        }
        .valid_for(bounds)
    );
    assert!(
        !TeamPing {
            kind: PingKind::Retreat,
            position: Some([318, 0])
        }
        .valid_for(bounds)
    );
    assert!(
        !TeamPing {
            kind: PingKind::Attention,
            position: None
        }
        .valid_for(bounds)
    );
    assert!(
        TeamPing {
            kind: PingKind::Contest,
            position: None
        }
        .valid_for(bounds)
    );
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum ScriptExit {
    #[default]
    None,
    Match,
    Crosswinds,
}

#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum ServerRoomMessage {
    Welcome {
        player: PlayerId,
        reconnect: [u8; 32],
        reconnect_ticket: Vec<u8>,
    },
    Incompatible(Incompatible),
    JoinDenied,
    ScriptFeedback {
        match_id: MatchId,
        message: String,
        exit: ScriptExit,
    },
    Roster(RoomRoster),
    Load {
        match_id: MatchId,
        rules: RoomRules,
        seed: u64,
    },
    Ping {
        match_id: MatchId,
        player: PlayerId,
        ping: TeamPing,
    },
    ScriptStatus {
        match_id: MatchId,
        paused: Option<bool>,
    },
    ScriptCommand {
        match_id: MatchId,
        command: String,
    },
}
