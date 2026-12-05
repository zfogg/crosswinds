use bevy_app::{App, Plugin};
use lightyear::prelude::{
    AppChannelExt, AppMessageExt, ChannelMode, ChannelSettings, NetworkDirection,
};

use crate::{Baseline, ClientRoomMessage, InputFrame, ServerRoomMessage, Snapshot};

// Keep this fixed across game protocol revisions so the room can report a mismatch.
pub const NETCODE_PROTOCOL_ID: u64 = u64::from_le_bytes(*b"CROSSWND");

pub struct RoomChannel;
pub struct InputChannel;
pub struct SnapshotChannel;

pub struct CampaignProtocol;

impl Plugin for CampaignProtocol {
    fn build(&self, app: &mut App) {
        app.add_channel::<RoomChannel>(ChannelSettings {
            mode: ChannelMode::OrderedReliable(Default::default()),
            ..Default::default()
        })
        .add_direction(NetworkDirection::Bidirectional);

        app.add_channel::<InputChannel>(ChannelSettings {
            mode: ChannelMode::UnorderedUnreliable,
            ..Default::default()
        })
        .add_direction(NetworkDirection::ClientToServer);

        app.add_channel::<SnapshotChannel>(ChannelSettings {
            mode: ChannelMode::SequencedUnreliable,
            ..Default::default()
        })
        .add_direction(NetworkDirection::ServerToClient);

        app.register_message::<ClientRoomMessage>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<ServerRoomMessage>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<InputFrame>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<Baseline>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<Snapshot>()
            .add_direction(NetworkDirection::ServerToClient);
    }
}
