mod connect;
mod lobby;
mod playback;

use std::path::PathBuf;

use bevy::prelude::*;
use crosswinds_protocol::CampaignProtocol;
use lightyear::prelude::client::ClientPlugins;

pub(crate) use connect::Online;
pub(crate) use playback::Playback;

pub(crate) struct OnlinePlay {
    pub invite: Option<PathBuf>,
}

impl Plugin for OnlinePlay {
    fn build(&self, app: &mut App) {
        app.add_plugins((ClientPlugins::default(), CampaignProtocol))
            .insert_resource(Online::new(self.invite.clone()))
            .add_systems(
                Update,
                (
                    connect::connect,
                    connect::exchange,
                    lobby::update,
                    crate::avatar::sync_match_avatars,
                )
                    .chain(),
            )
            .add_systems(FixedUpdate, playback::advance.before(crate::tick));
    }
}
