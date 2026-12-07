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
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum RoomMap {
    GaleReach,
    TheBellring,
}

impl RoomMap {
    pub const fn name(self) -> &'static str {
        match self {
            Self::GaleReach => "Gale Reach",
            Self::TheBellring => "The Bellring",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum RoomMode {
    #[default]
    Campaign,
    Arena,
}

impl RoomMode {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Campaign => "Campaign",
            Self::Arena => "Arena",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RoomRules {
    pub mode: RoomMode,
    pub map: RoomMap,
    pub barge: bool,
}

impl Default for RoomRules {
    fn default() -> Self {
        Self::for_mode(RoomMode::Campaign)
    }
}

impl RoomRules {
    pub const fn for_mode(mode: RoomMode) -> Self {
        match mode {
            RoomMode::Campaign => Self {
                mode,
                map: RoomMap::GaleReach,
                barge: false,
            },
            RoomMode::Arena => Self {
                mode,
                map: RoomMap::TheBellring,
                barge: true,
            },
        }
    }

    pub const fn is_valid(self) -> bool {
        matches!(
            (self.mode, self.map, self.barge),
            (RoomMode::Campaign, RoomMap::GaleReach, false)
                | (RoomMode::Arena, RoomMap::TheBellring, _)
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
        kind: PingKind,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum PingKind {
    Contest,
    Cross,
    Retreat,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum ScriptExit {
    #[default]
    None,
    Match,
    Crosswinds,
}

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
        kind: PingKind,
    },
}
