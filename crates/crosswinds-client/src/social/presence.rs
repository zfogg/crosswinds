use std::collections::HashSet;

use super::*;
use crate::{settings::ClientSettings, sound::PresenceSounds};

// Both cues are 440 ms. Leave a short gap when a batch contains both directions.
const SECOND_CHIME_DELAY: f32 = 0.54;

#[derive(Component)]
pub(super) struct HomeFriends;

pub(crate) fn home_friends(root: &mut ChildSpawnerCommands) {
    root.spawn((
        HomeFriends,
        BackgroundColor(style::PANEL),
        Node {
            width: Val::Percent(40.0),
            max_width: Val::Px(304.0),
            max_height: Val::Percent(100.0),
            ..style::card()
        },
    ));
}

pub(super) fn changes(before: &SocialState, after: &SocialState) -> Vec<(String, String, bool)> {
    let before_online: HashSet<_> = before.online_friends.iter().collect();
    let after_online: HashSet<_> = after.online_friends.iter().collect();
    let prior_friends: HashSet<_> = before.friends.iter().map(|friend| &friend.tag).collect();
    after
        .friends
        .iter()
        .filter_map(|friend| {
            let online = after_online.contains(&friend.tag);
            (prior_friends.contains(&friend.tag) && before_online.contains(&friend.tag) != online)
                .then(|| (friend.tag.clone(), friend.handle.clone(), online))
        })
        .collect()
}

#[derive(PartialEq)]
pub(super) enum HomePresence {
    SignedOut,
    Loading,
    Unavailable,
    Ready(Vec<SocialPlayer>),
}

pub(super) fn render_home(
    mut commands: Commands,
    social: Res<Social>,
    slots: Query<(Entity, Option<&Children>), With<HomeFriends>>,
    mut snapshot: Local<Option<HomePresence>>,
) {
    let Ok((slot, children)) = slots.single() else {
        return;
    };
    if !social.is_changed() && children.is_some() {
        return;
    }
    let next = if let Some(state) = social.state.as_ref() {
        let online: HashSet<_> = state.online_friends.iter().collect();
        HomePresence::Ready(
            state
                .friends
                .iter()
                .filter(|friend| online.contains(&friend.tag))
                .cloned()
                .collect(),
        )
    } else if social.viewer.is_none() {
        HomePresence::SignedOut
    } else if social.message.is_some() {
        HomePresence::Unavailable
    } else {
        HomePresence::Loading
    };
    if children.is_some() && snapshot.as_ref() == Some(&next) {
        return;
    }
    for child in children.into_iter().flatten() {
        commands.entity(*child).despawn();
    }
    commands.entity(slot).with_children(|card| {
        let heading = match &next {
            HomePresence::Ready(friends) => format!("Online friends · {}", friends.len()),
            _ => "Online friends".into(),
        };
        card.spawn((
            Text::new(heading),
            style::heading(19.0),
            TextColor(style::CREAM),
        ));
        match &next {
            HomePresence::SignedOut => text(
                card,
                "Sign in through Campaign to see who's online.",
                style::MUTED,
            ),
            HomePresence::Loading => text(card, "Checking who’s online…", style::MUTED),
            HomePresence::Unavailable => text(
                card,
                "Friend status is temporarily unavailable.",
                style::MUTED,
            ),
            HomePresence::Ready(friends) if friends.is_empty() => {
                text(card, "No friends online", style::MUTED)
            }
            HomePresence::Ready(friends) => {
                style::scroll_panel(
                    card,
                    Node {
                        width: Val::Percent(100.0),
                        max_height: Val::Vh(45.0),
                        overflow: Overflow::scroll_y(),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(4.0),
                        ..default()
                    },
                    (),
                    |rows| {
                        for friend in friends {
                            friend_row(rows, friend, |_, _| {});
                        }
                    },
                );
            }
        }
    });
    *snapshot = Some(next);
}

#[derive(Component)]
pub(super) struct PresenceToast {
    lifetime: Timer,
    viewer: String,
    offline_chime: Option<Timer>,
}

pub(super) fn toasts(
    mut commands: Commands,
    mut social: ResMut<Social>,
    time: Res<Time<Real>>,
    settings: Res<ClientSettings>,
    sounds: Res<PresenceSounds>,
    mut existing: Query<(Entity, &mut PresenceToast)>,
) {
    let mut showing = false;
    for (entity, mut toast) in &mut existing {
        if social.viewer.as_ref() != Some(&toast.viewer)
            || toast.lifetime.tick(time.delta()).is_finished()
        {
            commands.entity(entity).despawn();
        } else {
            showing = true;
            if let Some(timer) = &mut toast.offline_chime
                && timer.tick(time.delta()).is_finished()
            {
                toast.offline_chime = None;
                sounds.play(&mut commands, false, settings.master_volume());
            }
        }
    }
    if showing || social.presence_changes.is_empty() {
        return;
    }
    let Some(viewer) = social.viewer.clone() else {
        return;
    };
    let changes = std::mem::take(&mut social.presence_changes);
    let online = changes.iter().any(|(_, _, status)| *status);
    let offline = changes.iter().any(|(_, _, status)| !*status);
    let master = settings.master_volume();
    sounds.play(&mut commands, online, master);
    let event = Span::start("social.presence_changes");
    event.attribute("presence.changes", changes.len() as i64);
    event.attribute(
        "presence.chime",
        match (master > 0.0, online, offline) {
            (false, _, _) => "muted",
            (true, true, true) => "both",
            (true, true, false) => "online",
            (true, false, _) => "offline",
        },
    );
    event.finish("shown", None);
    commands
        .spawn((
            PresenceToast {
                lifetime: Timer::from_seconds(7.0, TimerMode::Once),
                viewer,
                offline_chime: (master > 0.0 && online && offline)
                    .then(|| Timer::from_seconds(SECOND_CHIME_DELAY, TimerMode::Once)),
            },
            bevy::picking::Pickable::IGNORE,
            GlobalZIndex(40),
            BackgroundColor(style::PANEL),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(20.0),
                top: Val::Px(20.0),
                max_width: Val::Percent(70.0),
                ..style::card()
            },
        ))
        .with_children(|toast| {
            for online in [true, false] {
                let mut group = changes.iter().filter(|(_, _, status)| *status == online);
                if let Some((_, name, _)) = group.next() {
                    let extra = group.count();
                    let who = if extra == 0 {
                        name.clone()
                    } else {
                        format!("{name} and {extra} more")
                    };
                    let status = if online {
                        "came online"
                    } else {
                        "went offline"
                    };
                    toast.spawn((
                        Text::new(format!("{who} {status}")),
                        style::text(15.0),
                        TextColor(if online { style::MINT } else { style::MUTED }),
                        bevy::picking::Pickable::IGNORE,
                    ));
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::{CoastAmbience, load};

    fn init_toasts(world: &mut World) {
        world.init_resource::<Time<Real>>();
        world.init_resource::<ClientSettings>();
        world.init_resource::<Assets<AudioSource>>();
        world.run_system_cached(load).unwrap();
    }

    #[test]
    fn toasts_only_track_existing_friends_who_change_status() {
        let friend = |name: &str| SocialPlayer {
            tag: name.into(),
            handle: name.into(),
        };
        let before = SocialState {
            friends: ["leaving", "joining", "removed"].map(friend).to_vec(),
            online_friends: vec!["leaving".into(), "removed".into()],
            ..default()
        };
        let after = SocialState {
            friends: ["leaving", "joining", "new"].map(friend).to_vec(),
            online_friends: vec!["joining".into(), "new".into()],
            ..default()
        };
        assert_eq!(
            changes(&before, &after),
            vec![
                ("leaving".into(), "leaving".into(), false),
                ("joining".into(), "joining".into(), true)
            ]
        );
        assert!(changes(&after, &after).is_empty());
    }

    #[test]
    fn home_lists_online_names_and_toast_expires() {
        let mut world = World::new();
        world.spawn(HomeFriends);
        world.insert_resource(Social {
            viewer: Some("000001".into()),
            state: Some(SocialState {
                friends: vec![
                    SocialPlayer {
                        tag: "000002".into(),
                        handle: "Online#000002".into(),
                    },
                    SocialPlayer {
                        tag: "000003".into(),
                        handle: "Offline#000003".into(),
                    },
                ],
                online_friends: vec!["000002".into()],
                ..default()
            }),
            presence_changes: vec![("000002".into(), "Online#000002".into(), true)],
            ..default()
        });
        init_toasts(&mut world);
        world.run_system_cached(render_home).unwrap();
        world.run_system_cached(toasts).unwrap();
        let shown = world
            .query::<&Text>()
            .iter(&world)
            .map(|text| text.0.clone())
            .collect::<Vec<_>>();
        assert!(
            shown
                .iter()
                .any(|text| text.contains("Online#000002 came online"))
        );
        assert!(shown.iter().any(|text| text == "Online#000002"));
        assert!(!shown.iter().any(|text| text.contains("Offline#000003")));
        world.resource_mut::<Social>().presence_changes =
            vec![("000003".into(), "Offline#000003".into(), false)];
        world.run_system_cached(toasts).unwrap();
        assert_eq!(world.resource::<Social>().presence_changes.len(), 1);
        world
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_secs(7));
        world.run_system_cached(toasts).unwrap();
        assert!(world.resource::<Social>().presence_changes.is_empty());
        assert!(
            world
                .query::<&Text>()
                .iter(&world)
                .any(|text| text.0 == "Offline#000003 went offline")
        );
        world
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_secs(7));
        world.run_system_cached(toasts).unwrap();
        assert_eq!(world.query::<&PresenceToast>().iter(&world).count(), 0);
    }

    #[test]
    fn presence_sounds_play_once_per_direction_and_respect_mute() {
        let mut world = World::new();
        world.insert_resource(Social {
            viewer: Some("000001".into()),
            presence_changes: vec![
                ("000002".into(), "Arriving".into(), true),
                ("000003".into(), "Also arriving".into(), true),
                ("000004".into(), "Leaving".into(), false),
            ],
            ..default()
        });
        init_toasts(&mut world);
        world.run_system_cached(toasts).unwrap();
        let mut cues =
            world.query_filtered::<(&AudioPlayer, &PlaybackSettings), Without<CoastAmbience>>();
        let (online, playback) = cues.single(&world).unwrap();
        let first = online.0.id();
        assert!((playback.volume.to_linear() - 0.8 * 0.36).abs() < 1e-5);

        world
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_millis(500));
        world.run_system_cached(toasts).unwrap();
        assert_eq!(cues.iter(&world).count(), 1);
        world
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_millis(50));
        world.run_system_cached(toasts).unwrap();
        assert_eq!(cues.iter(&world).count(), 2);
        assert!(cues.iter(&world).any(|(cue, _)| cue.0.id() != first));

        world
            .resource_mut::<ClientSettings>()
            .change(|values| values.master_volume = 0.0);
        world.resource_mut::<Social>().presence_changes =
            vec![("000005".into(), "Next".into(), true)];
        world
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_secs(7));
        world.run_system_cached(toasts).unwrap();
        assert_eq!(cues.iter(&world).count(), 2);
        assert!(
            world
                .query::<&Text>()
                .iter(&world)
                .any(|text| text.0 == "Next came online")
        );
    }

    #[test]
    fn home_explains_why_presence_is_missing_before_sign_in() {
        let mut world = World::new();
        world.spawn(HomeFriends);
        world.init_resource::<Social>();
        world.run_system_cached(render_home).unwrap();
        let mut text = world.query::<&Text>();
        assert!(text.iter(&world).any(|label| label.0 == "Online friends"));
        assert!(
            text.iter(&world)
                .any(|label| label.0.contains("Sign in through Campaign"))
        );
    }
}
