//! Shared Campaign wire types. IDs describe the match and survive reconnection.

pub mod accounts;
pub mod campaign_result;
mod handshake;
mod ids;
mod input;
pub mod matchmaking;
pub mod player_icon;
mod replication;
mod room;
#[cfg(feature = "simulation")]
pub mod sim;
pub mod social;
pub mod spectator;
#[cfg(any(feature = "client", feature = "server"))]
mod transport;

#[cfg(feature = "simulation")]
pub use crosswinds_sim::{WardFrame, WardKind};
pub use handshake::{Compatibility, Incompatible, PROTOCOL_VERSION};
pub use ids::{MatchId, NetEntityId, PlayerId, ServerTick};
pub use input::{AbilitySlot, Action, Aim, InputFrame};
pub use replication::{
    AbilityFrame, AnchorFrame, ArenaFrame, Baseline, CastFrame, CoreFrame, GameplayEvent,
    HeroFrame, HeroVitals, ImpactFeedbackRecipient, ImpactMarkRecipient, MatchEvent, MinionFrame,
    ProjectileFrame, ShockwaveFrame, Snapshot, TowerFrame, ZoneFrame,
};
pub use room::{
    ClientRoomMessage, HeroPick, PingKind, ROOM_CANCEL_FILE, ROOM_PROFILES_FILE, RoomMap, RoomMode,
    RoomPhase, RoomProfile, RoomProfiles, RoomRoster, RoomRules, ScriptExit, Seat,
    ServerRoomMessage, TEAM_SIZE, TacticalPing, Team, VgsCallout,
};
#[cfg(any(feature = "client", feature = "server"))]
pub use transport::{
    CampaignProtocol, InputChannel, NETCODE_PROTOCOL_ID, RoomChannel, SnapshotChannel,
};
