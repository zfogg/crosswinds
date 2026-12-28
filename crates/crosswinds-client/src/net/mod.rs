mod connect;
#[path = "../ui/online_lobby.rs"]
mod lobby;
mod playback;
mod telemetry;

use std::path::PathBuf;

use bevy::prelude::*;
use crosswinds_protocol::CampaignProtocol;
use lightyear::prelude::client::ClientPlugins;

pub(crate) use connect::{DraftAudioCue, Online, script_viewport};
pub(crate) use playback::Playback;

pub(crate) struct OnlinePlay {
    pub invite: Option<PathBuf>,
    pub script: Option<Vec<(i8, String)>>,
}

impl Plugin for OnlinePlay {
    fn build(&self, app: &mut App) {
        let mut online = Online::new(self.invite.clone());
        online.pending_script = self.script.clone();
        app.add_plugins((ClientPlugins::default(), CampaignProtocol))
            .insert_resource(online)
            .add_systems(
                Update,
                (
                    connect::connect,
                    connect::exchange,
                    lobby::update,
                    crate::avatar::sync_match_avatars,
                )
                    .chain()
                    .run_if(crate::recording::accepts_game_work),
            )
            .add_systems(FixedUpdate, playback::advance.before(crate::tick));
    }
}
