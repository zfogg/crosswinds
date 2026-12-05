//! Shared Campaign wire types. IDs describe the match and survive reconnection.

mod handshake;
mod ids;
mod input;
mod room;

pub use handshake::{Compatibility, Incompatible, PROTOCOL_VERSION};
pub use ids::{MatchId, NetEntityId, PlayerId, ServerTick};
pub use input::{AbilitySlot, Action, Aim, InputFrame};
pub use room::{
    CampaignMap, ClientRoomMessage, HeroPick, RoomPhase, RoomRoster, Seat, ServerRoomMessage,
    TEAM_SIZE, Team,
};
