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

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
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
    TacticalPing {
        match_id: MatchId,
        kind: PingKind,
        world_pos: [f32; 3],
    },
    VgsCallout {
        match_id: MatchId,
        callout: VgsCallout,
    },
    PauseScript {
        match_id: MatchId,
        paused: bool,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum PingKind {
    /// Generic attention ping.
    Alert,
    /// "?" missing laner warning.
    EnemyMissing,
    /// Rotating / ganking toward target.
    OnMyWay,
    /// Help defend or push.
    AssistMe,
    /// Danger / fall back.
    Retreat,
    /// Contextual ping on Storm Anchor, Barge, Tower, or neutral objective.
    ContestObjective,
}

impl PingKind {
    pub const ALL: [Self; 6] = [
        Self::Alert,
        Self::EnemyMissing,
        Self::OnMyWay,
        Self::AssistMe,
        Self::Retreat,
        Self::ContestObjective,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Alert => "Alert!",
            Self::EnemyMissing => "Enemy Missing!",
            Self::OnMyWay => "On My Way!",
            Self::AssistMe => "Assist Me!",
            Self::Retreat => "Retreat!",
            Self::ContestObjective => "Contest Objective!",
        }
    }

    pub const fn telemetry_name(self) -> &'static str {
        match self {
            Self::Alert => "alert",
            Self::EnemyMissing => "enemy_missing",
            Self::OnMyWay => "on_my_way",
            Self::AssistMe => "assist_me",
            Self::Retreat => "retreat",
            Self::ContestObjective => "contest_objective",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum VgsCallout {
    EnemyMissingHigh,
    EnemyMissingMid,
    EnemyMissingLow,
    AttackAnchor,
    DefendLane,
    GroupUp,
    BeRightBack,
    NicePlay,
}

impl VgsCallout {
    pub const ALL: [Self; 8] = [
        Self::EnemyMissingHigh,
        Self::EnemyMissingMid,
        Self::EnemyMissingLow,
        Self::AttackAnchor,
        Self::DefendLane,
        Self::GroupUp,
        Self::BeRightBack,
        Self::NicePlay,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::EnemyMissingHigh => "Enemy Missing High!",
            Self::EnemyMissingMid => "Enemy Missing Mid!",
            Self::EnemyMissingLow => "Enemy Missing Low!",
            Self::AttackAnchor => "Attack the Storm Anchor!",
            Self::DefendLane => "Defend the Lane!",
            Self::GroupUp => "Group Up!",
            Self::BeRightBack => "Be Right Back",
            Self::NicePlay => "Nice Play!",
        }
    }

    pub const fn chord(self) -> &'static str {
        match self {
            Self::EnemyMissingHigh => "V-1",
            Self::EnemyMissingMid => "V-2",
            Self::EnemyMissingLow => "V-3",
            Self::AttackAnchor => "V-A",
            Self::DefendLane => "V-D",
            Self::GroupUp => "V-G",
            Self::BeRightBack => "V-B",
            Self::NicePlay => "V-N",
        }
    }

    pub const fn telemetry_name(self) -> &'static str {
        match self {
            Self::EnemyMissingHigh => "enemy_missing_high",
            Self::EnemyMissingMid => "enemy_missing_mid",
            Self::EnemyMissingLow => "enemy_missing_low",
            Self::AttackAnchor => "attack_anchor",
            Self::DefendLane => "defend_lane",
            Self::GroupUp => "group_up",
            Self::BeRightBack => "be_right_back",
            Self::NicePlay => "nice_play",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct TacticalPing {
    pub sender: PlayerId,
    pub team: Team,
    pub kind: PingKind,
    pub world_pos: [f32; 3],
    pub tick: ServerTick,
}

impl TacticalPing {
    pub fn position_valid_for(world_pos: [f32; 3], bounds: [f32; 2]) -> bool {
        world_pos.into_iter().all(f32::is_finite)
            && world_pos[0].abs() <= bounds[0] * 0.5
            && world_pos[2].abs() <= bounds[1] * 0.5
            && world_pos[1].abs() <= 200.0
    }
}

#[cfg(test)]
#[test]
fn tactical_pings_require_finite_in_bounds_coordinates() {
    let bounds = [635.0, 576.0];
    assert!(TacticalPing::position_valid_for(
        [-317.0, 0.0, 288.0],
        bounds
    ));
    assert!(!TacticalPing::position_valid_for([318.0, 0.0, 0.0], bounds));
    assert!(!TacticalPing::position_valid_for(
        [f32::NAN, 0.0, 0.0],
        bounds
    ));
    assert!(!TacticalPing::position_valid_for([0.0, 250.0, 0.0], bounds));
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum ScriptExit {
    #[default]
    None,
    Match,
    Crosswinds,
}

#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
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
    TacticalPing {
        match_id: MatchId,
        ping: TacticalPing,
    },
    VgsCallout {
        match_id: MatchId,
        sender: PlayerId,
        team: Team,
        callout: VgsCallout,
        tick: ServerTick,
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
