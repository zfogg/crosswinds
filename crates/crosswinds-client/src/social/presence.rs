use std::collections::HashSet;

use super::*;

#[derive(Component)]
pub(crate) struct HomeFriends;

pub(super) fn changes(before: &SocialState, after: &SocialState) -> Vec<(String, bool)> {
    let before_online: HashSet<_> = before.online_friends.iter().collect();
    let after_online: HashSet<_> = after.online_friends.iter().collect();
    let prior_friends: HashSet<_> = before.friends.iter().map(|friend| &friend.tag).collect();
    after
        .friends
        .iter()
        .filter_map(|friend| {
            let online = after_online.contains(&friend.tag);
            (prior_friends.contains(&friend.tag) && before_online.contains(&friend.tag) != online)
                .then(|| (friend.handle.clone(), online))
        })
        .collect()
}

pub(super) fn render_home(
    mut commands: Commands,
    social: Res<Social>,
    slots: Query<(Entity, Option<&Children>), With<HomeFriends>>,
    mut snapshot: Local<Option<Vec<SocialPlayer>>>,
) {
    let Ok((slot, children)) = slots.single() else {
        return;
    };
    if !social.is_changed() && children.is_some() {
        return;
    }
    let friends = social.state.as_ref().map(|state| {
        let online: HashSet<_> = state.online_friends.iter().collect();
        state
            .friends
            .iter()
            .filter(|friend| online.contains(&friend.tag))
            .cloned()
            .collect::<Vec<_>>()
    });
    if children.is_some() && *snapshot == friends {
        return;
    }
    for child in children.into_iter().flatten() {
        commands.entity(*child).despawn();
    }
    if let Some(friends) = &friends {
        commands.entity(slot).with_children(|card| {
            card.spawn((
                Text::new(format!("Online friends · {}", friends.len())),
                style::heading(19.0),
                TextColor(style::CREAM),
            ));
            if friends.is_empty() {
                text(card, "No friends online", style::MUTED);
            } else {
                style::scroll_panel(
                    card,
                    Node {
                        width: Val::Percent(100.0),
                        max_height: Val::Px(110.0),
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
        });
    }
    *snapshot = friends;
}

#[derive(Component)]
pub(super) struct PresenceToast(Timer);

pub(super) fn toasts(
    mut commands: Commands,
    mut social: ResMut<Social>,
    time: Res<Time<Real>>,
    mut existing: Query<(Entity, &mut PresenceToast)>,
) {
    let changes = if social.presence_changes.is_empty() {
        Vec::new()
    } else {
        std::mem::take(&mut social.presence_changes)
    };
    for (entity, mut toast) in &mut existing {
        if !changes.is_empty()
            || social.viewer.is_none()
            || toast.0.tick(time.delta()).is_finished()
        {
            commands.entity(entity).despawn();
        }
    }
    if changes.is_empty() {
        return;
    }
    let event = Span::start("social.presence_changes");
    event.attribute("presence.changes", changes.len() as i64);
    event.finish("shown", None);
    commands
        .spawn((
            PresenceToast(Timer::from_seconds(4.0, TimerMode::Once)),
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
                let mut group = changes.iter().filter(|(_, status)| *status == online);
                if let Some((name, _)) = group.next() {
                    let extra = group.count();
                    let who = if extra == 0 {
                        name.clone()
                    } else {
                        format!("{name} and {extra} more")
                    };
                    let verb = if extra == 0 { "is" } else { "are" };
                    let status = if online { "online" } else { "offline" };
                    toast.spawn((
                        Text::new(format!("{who} {verb} {status}")),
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
            vec![("leaving".into(), false), ("joining".into(), true)]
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
            presence_changes: vec![("Online#000002".into(), true)],
            ..default()
        });
        world.init_resource::<Time<Real>>();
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
                .any(|text| text.contains("Online#000002 is online"))
        );
        assert!(shown.iter().any(|text| text == "Online#000002"));
        assert!(!shown.iter().any(|text| text.contains("Offline#000003")));
        world
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_secs(5));
        world.run_system_cached(toasts).unwrap();
        assert_eq!(world.query::<&PresenceToast>().iter(&world).count(), 0);
    }
}
