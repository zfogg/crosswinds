//! Shared Campaign wire types. IDs describe the match and survive reconnection.

mod handshake;
mod ids;
mod input;
mod room;
#[cfg(any(feature = "client", feature = "server"))]
mod transport;

pub use handshake::{Compatibility, Incompatible, PROTOCOL_VERSION};
pub use ids::{MatchId, NetEntityId, PlayerId, ServerTick};
pub use input::{AbilitySlot, Action, Aim, InputFrame};
pub use room::{
    CampaignMap, ClientRoomMessage, HeroPick, RoomPhase, RoomRoster, Seat, ServerRoomMessage,
    TEAM_SIZE, Team,
};
#[cfg(any(feature = "client", feature = "server"))]
pub use transport::{CampaignProtocol, InputChannel, NETCODE_PROTOCOL_ID, RoomChannel};
