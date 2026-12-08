use std::{net::SocketAddr, time::Duration};

use bevy_app::{App, Update};
use bevy_ecs::prelude::*;
use crosswinds_protocol::{
    Baseline, CampaignProtocol, ClientRoomMessage, RoomChannel, ServerRoomMessage, Snapshot,
};
use lightyear::{
    netcode::ConnectToken,
    prelude::client::{ClientPlugins, NetcodeClient, NetcodeConfig},
    prelude::{
        Authentication, Connect, LocalAddr, MessageReceiver, MessageSender, PeerAddr, UdpIo,
    },
};

pub struct TestClient {
    pub app: App,
    pub entity: Entity,
}

#[derive(Default, Resource)]
pub struct Inbox(pub Vec<ServerRoomMessage>, pub Option<Snapshot>);

#[derive(Resource)]
pub struct ConfirmWelcome(pub bool);

fn record_messages(
    mut inbox: ResMut<Inbox>,
    confirm: Res<ConfirmWelcome>,
    mut messages: Query<(
        &mut MessageReceiver<ServerRoomMessage>,
        &mut MessageSender<ClientRoomMessage>,
    )>,
    mut baselines: Query<&mut MessageReceiver<Baseline>>,
    mut snapshots: Query<&mut MessageReceiver<Snapshot>>,
) {
    for (mut receiver, mut sender) in &mut messages {
        for message in receiver.receive() {
            if confirm.0
                && let ServerRoomMessage::Welcome { reconnect, .. } = &message
            {
                sender.send::<RoomChannel>(ClientRoomMessage::ConfirmReconnect(*reconnect));
            }
            inbox.0.push(message);
        }
    }
    for mut receiver in &mut baselines {
        for Baseline(snapshot) in receiver.receive() {
            inbox.1 = Some(snapshot);
        }
    }
    for mut receiver in &mut snapshots {
        for snapshot in receiver.receive() {
            if inbox.1.as_ref().is_none_or(|latest| {
                (snapshot.match_id, snapshot.tick) > (latest.match_id, latest.tick)
            }) {
                inbox.1 = Some(snapshot);
            }
        }
    }
}

impl TestClient {
    pub fn connect(address: SocketAddr, ticket: &[u8]) -> Self {
        let mut app = App::new();
        app.add_plugins((
            ClientPlugins {
                tick_duration: Duration::from_secs_f64(1.0 / 60.0),
            },
            CampaignProtocol,
        ))
        .init_resource::<Inbox>()
        .insert_resource(ConfirmWelcome(true))
        .add_systems(Update, record_messages);
        app.finish();
        app.cleanup();
        let token = ConnectToken::try_from_bytes(ticket).unwrap();
        let entity = app
            .world_mut()
            .spawn((
                NetcodeClient::new(Authentication::Token(token), NetcodeConfig::default()).unwrap(),
                UdpIo::default(),
                LocalAddr(
                    if address.is_ipv4() {
                        "0.0.0.0:0"
                    } else {
                        "[::]:0"
                    }
                    .parse()
                    .unwrap(),
                ),
                PeerAddr(address),
            ))
            .id();
        app.world_mut().trigger(Connect { entity });
        Self { app, entity }
    }
}
