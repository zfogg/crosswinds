use std::sync::{Mutex, mpsc};

use bevy::{
    input_focus::InputFocus,
    picking::hover::Hovered,
    prelude::*,
    ui::{Pressed, UiScale, UiStack},
    ui_widgets::Button,
    window::PrimaryWindow,
};
use crosswinds_protocol::social::{MuteChannel, ReportReason, SocialAction};
use gotel::process::Span;

use crate::{
    campaign_identity::Identity,
    ladder::Ladder,
    menu::Screen,
    social::{self, Social},
    ui_style as style,
    view_transition::ViewTransition,
};

pub(crate) struct PlayerContexts;

impl Plugin for PlayerContexts {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlayerContext>().add_systems(
            PreUpdate,
            update
                .after(bevy::picking::PickingSystems::Last)
                .after(bevy::input::InputSystems),
        );
    }
}

#[derive(Clone, Component)]
pub(crate) struct PlayerTarget {
    tag: String,
    handle: String,
}

impl PlayerTarget {
    pub(crate) fn new(tag: &str, handle: &str) -> Self {
        Self {
            tag: tag.into(),
            handle: handle.into(),
        }
    }
}

#[derive(Component)]
pub(crate) struct ContextOverlay;

#[derive(Resource, Default)]
pub(crate) struct PlayerContext {
    open: Option<OpenMenu>,
}

impl PlayerContext {
    pub(crate) fn is_open(&self) -> bool {
        self.open.is_some()
    }
}

struct OpenMenu {
    player: PlayerTarget,
    screen: Screen,
    account: Option<String>,
    entity: Entity,
    anchor: Vec2,
    right: f32,
    bottom: f32,
    reporting: bool,
    notice: Option<String>,
    request: Option<Mutex<mpsc::Receiver<social::Reply>>>,
    submitted: Option<&'static str>,
}

#[derive(Clone, Copy, Component)]
enum Action {
    Dismiss,
    Profile,
    Report,
    Reason(ReportReason),
    Back,
    Mute(MuteChannel, bool),
}

fn eligible(screen: Screen) -> bool {
    matches!(
        screen,
        Screen::Title | Screen::Social | Screen::Leaderboard(_) | Screen::Results
    )
}

fn update(
    mut commands: Commands,
    (mouse, mut keys, focus): (
        Res<ButtonInput<MouseButton>>,
        ResMut<ButtonInput<KeyCode>>,
        Res<InputFocus>,
    ),
    (screen, transition, mut identity): (
        Res<State<Screen>>,
        Option<Res<ViewTransition>>,
        Option<ResMut<Identity>>,
    ),
    (stack, targets, parents): (
        Res<UiStack>,
        Query<(&PlayerTarget, &Hovered)>,
        Query<&ChildOf>,
    ),
    (window, scale): (Query<&Window, With<PrimaryWindow>>, Res<UiScale>),
    actions: Query<&Action, Added<Pressed>>,
    (mut context, mut ladder, mut social, mut next): (
        ResMut<PlayerContext>,
        ResMut<Ladder>,
        ResMut<Social>,
        ResMut<NextState<Screen>>,
    ),
) {
    let screen = *screen.get();
    let account = identity
        .as_deref()
        .and_then(Identity::profile)
        .map(|profile| profile.public_tag.clone());
    let mut action = actions.iter().next().copied();
    let modal_open = identity
        .as_deref()
        .is_some_and(|id| crate::campaign_account_ui::modal_open(id, screen));
    let available = eligible(screen)
        && !(screen == Screen::Social && social.party_matchmaking())
        && !modal_open;
    if let Some(mut menu) = context.open.take() {
        if menu.screen != screen
            || menu.account != account
            || !available
            || transition
                .as_ref()
                .is_some_and(|transition| transition.blocks_input())
        {
            commands.entity(menu.entity).despawn();
            return;
        }
        if keys.just_pressed(KeyCode::Escape) {
            keys.clear_just_pressed(KeyCode::Escape);
            action = Some(if menu.reporting {
                Action::Back
            } else {
                Action::Dismiss
            });
        }
        if mouse.just_pressed(MouseButton::Right) {
            action = Some(Action::Dismiss);
        }
        let reply =
            menu.request
                .as_ref()
                .and_then(|request| match request.lock().ok()?.try_recv() {
                    Ok(reply) => Some(reply),
                    Err(mpsc::TryRecvError::Disconnected) => {
                        Some(Err("Request ended early. Try again.".into()))
                    }
                    Err(mpsc::TryRecvError::Empty) => None,
                });
        let mut redraw = reply.is_some();
        if let Some(reply) = reply {
            menu.request = None;
            match reply {
                Ok(state) => {
                    social.refresh_mutes(state);
                    menu.reporting = false;
                    menu.notice = Some(menu.submitted.unwrap_or_default().into());
                }
                Err(social::SocialError::Unauthorized) => {
                    if let Some(identity) = identity.as_deref_mut() {
                        identity.expire();
                    }
                    commands.entity(menu.entity).despawn();
                    return;
                }
                Err(social::SocialError::Message(message)) => {
                    menu.notice = Some(message);
                }
            }
        }
        match action {
            Some(Action::Dismiss) => {
                Span::start("player.context.dismiss").finish("cancelled", None);
                commands.entity(menu.entity).despawn();
                return;
            }
            Some(Action::Profile) => {
                commands.entity(menu.entity).despawn();
                if identity.as_deref().is_none_or(Identity::signed_in) {
                    ladder.open_player(menu.player.tag, screen, identity.as_deref(), &mut next);
                }
                return;
            }
            Some(Action::Report | Action::Back) if menu.request.is_none() => {
                menu.reporting = matches!(action, Some(Action::Report));
                menu.notice = None;
                redraw = true;
            }
            Some(Action::Reason(_) | Action::Mute(..)) if menu.request.is_none() => {
                if let Some(token) = identity.as_deref().and_then(Identity::token) {
                    let tag = menu.player.tag.clone();
                    let (request, notice) = match action {
                        Some(Action::Reason(reason)) => {
                            (SocialAction::Report { tag, reason }, "Report submitted.")
                        }
                        Some(Action::Mute(channel, muted)) => (
                            SocialAction::Mute {
                                tag,
                                channel,
                                muted,
                            },
                            if muted {
                                "Mute saved."
                            } else {
                                "Mute removed."
                            },
                        ),
                        _ => unreachable!(),
                    };
                    menu.request = Some(social::fetch(token.to_owned(), Some(request)));
                    menu.submitted = Some(notice);
                    menu.notice = Some("Saving…".into());
                    redraw = true;
                }
            }
            _ => {}
        }
        if redraw {
            commands.entity(menu.entity).despawn();
            menu.entity = render(&mut commands, &menu, &social, identity.as_deref());
        }
        context.open = Some(menu);
        return;
    }
    if !available || transition.as_ref().is_some_and(|fade| fade.blocks_input()) {
        return;
    }
    let keyboard = keys.just_pressed(KeyCode::F10)
        && keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let target = if keyboard {
        focus.get().and_then(|id| {
            std::iter::once(id)
                .chain(parents.iter_ancestors(id))
                .find_map(|entity| targets.get(entity).ok().map(|(player, _)| player))
        })
    } else if mouse.just_pressed(MouseButton::Right) {
        stack.uinodes.iter().rev().find_map(|&entity| {
            targets
                .get(entity)
                .ok()
                .filter(|(_, hovered)| hovered.get())
                .map(|(player, _)| player)
        })
    } else {
        None
    };
    let (Some(player), Ok(window)) = (target, window.single()) else {
        return;
    };
    let anchor = if keyboard {
        Vec2::new(window.width() * 0.45, window.height() * 0.35)
    } else if let Some(cursor) = window.cursor_position() {
        cursor
    } else {
        return;
    };
    let mut menu = OpenMenu {
        player: player.clone(),
        screen,
        account,
        entity: Entity::PLACEHOLDER,
        anchor: anchor / scale.0,
        right: window.width() / scale.0,
        bottom: window.height() / scale.0,
        reporting: false,
        notice: None,
        request: None,
        submitted: None,
    };
    menu.entity = render(&mut commands, &menu, &social, identity.as_deref());
    context.open = Some(menu);
    let opened = Span::start("player.context.open");
    opened.attribute("input.method", if keyboard { "keyboard" } else { "mouse" });
    opened.finish("ok", None);
}

fn render(
    commands: &mut Commands,
    menu: &OpenMenu,
    social: &Social,
    identity: Option<&Identity>,
) -> Entity {
    let width = 244.0_f32.min((menu.right - 16.0).max(0.0));
    let left = menu.anchor.x.min(menu.right - width - 8.0).max(8.0);
    let top = menu.anchor.y.min(menu.bottom - 350.0).max(8.0);
    let can_view_profile = identity.is_none_or(Identity::signed_in);
    let can_moderate = identity.and_then(Identity::token).is_some()
        && menu
            .account
            .as_ref()
            .is_some_and(|account| *account != menu.player.tag);
    let (text_muted, voice_muted) = social.mute(&menu.player.tag);
    commands
        .spawn((
            ContextOverlay,
            style::FocusScope,
            Button,
            Action::Dismiss,
            GlobalZIndex(30),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
        ))
        .with_children(|overlay| {
            overlay
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(left),
                        top: Val::Px(top),
                        width: Val::Px(width),
                        border: UiRect::all(Val::Px(1.0)),
                        ..style::card()
                    },
                    BorderColor::all(style::RULE),
                    BackgroundColor(style::PANEL),
                ))
                .with_children(|panel| {
                    panel
                        .spawn(Node {
                            column_gap: Val::Px(8.0),
                            align_items: AlignItems::Center,
                            ..default()
                        })
                        .with_children(|title| {
                            title.spawn(crate::player_avatar::PlayerAvatar::icon(
                                &menu.player.handle,
                                28.0,
                            ));
                            title.spawn((
                                Text::new(&menu.player.handle),
                                style::heading(16.0),
                                TextColor(style::MINT),
                            ));
                        });
                    if menu.reporting {
                        if menu.request.is_none() {
                            for (label, reason) in [
                                ("Harassment", ReportReason::Harassment),
                                ("Cheating", ReportReason::Cheating),
                                ("Inappropriate name", ReportReason::InappropriateName),
                                ("Other", ReportReason::Other),
                            ] {
                                entry(panel, label, Action::Reason(reason));
                            }
                            entry(panel, "Back", Action::Back);
                        }
                    } else if menu.request.is_none() {
                        if can_view_profile {
                            entry(panel, "View profile", Action::Profile);
                        }
                        if can_moderate {
                            entry(panel, "Report…", Action::Report);
                            entry(
                                panel,
                                if voice_muted {
                                    "Unmute voice"
                                } else {
                                    "Mute voice"
                                },
                                Action::Mute(MuteChannel::Voice, !voice_muted),
                            );
                            entry(
                                panel,
                                if text_muted {
                                    "Unmute text"
                                } else {
                                    "Mute text"
                                },
                                Action::Mute(MuteChannel::Text, !text_muted),
                            );
                        }
                        if !can_view_profile && !can_moderate && menu.notice.is_none() {
                            panel.spawn((
                                Text::new("Log in to view profile or moderate."),
                                style::text(14.0),
                                TextColor(style::MUTED),
                            ));
                        }
                    }
                    if let Some(notice) = &menu.notice {
                        panel.spawn((
                            Text::new(notice),
                            style::text(14.0),
                            TextColor(style::MUTED),
                        ));
                    }
                });
        })
        .id()
}

fn entry(panel: &mut ChildSpawnerCommands, label: &str, action: Action) {
    panel
        .spawn((
            Button,
            action,
            style::HoverMotion::button(false),
            BackgroundColor(style::SURFACE),
            Node {
                padding: UiRect::axes(Val::Px(10.0), Val::Px(7.0)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                ..default()
            },
        ))
        .with_child((Text::new(label), style::text(15.0), TextColor(style::CREAM)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_click_opens_menu_and_profile_only_outside_live_and_pending_matches() {
        let mut world = World::new();
        let mut window = Window::default();
        window.set_cursor_position(Some(Vec2::new(30.0, 30.0)));
        world.spawn((window, PrimaryWindow));
        let row = world
            .spawn((PlayerTarget::new("000042", "Moth#000042"), Hovered(true)))
            .id();
        #[allow(clippy::single_range_in_vec_init)]
        world.insert_resource(UiStack {
            uinodes: vec![row],
            partition: vec![0..1],
        });
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<ButtonInput<MouseButton>>();
        world.init_resource::<InputFocus>();
        world.init_resource::<UiScale>();
        world.init_resource::<PlayerContext>();
        world.init_resource::<Ladder>();
        world.init_resource::<Social>();
        world.init_resource::<NextState<Screen>>();
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        for screen in [
            Screen::CampaignQueue,
            Screen::OnlineRoom,
            Screen::Heroes,
            Screen::Playing,
        ] {
            world.insert_resource(State::new(screen));
            world.run_system_cached(update).unwrap();
            assert!(!world.resource::<PlayerContext>().is_open());
        }
        world.insert_resource(State::new(Screen::Social));
        world.run_system_cached(update).unwrap();
        assert!(world.resource::<PlayerContext>().is_open());
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear_just_pressed(MouseButton::Right);
        let button = world
            .query::<(Entity, &Action)>()
            .iter(&world)
            .find_map(|(id, action)| matches!(action, Action::Profile).then_some(id))
            .unwrap();
        world.entity_mut(button).insert(Pressed);
        world.run_system_cached(update).unwrap();
        assert!(!world.resource::<PlayerContext>().is_open());
        assert!(matches!(
            *world.resource::<NextState<Screen>>(),
            NextState::Pending(Screen::Leaderboard(false))
        ));
    }

    fn context_test_world(screen: Screen, identity: Identity) -> (World, Entity) {
        let mut world = World::new();
        let mut window = Window::default();
        window.set_cursor_position(Some(Vec2::new(30.0, 30.0)));
        world.spawn((window, PrimaryWindow));
        let row = world
            .spawn((PlayerTarget::new("000042", "Moth#000042"), Hovered(true)))
            .id();
        #[allow(clippy::single_range_in_vec_init)]
        world.insert_resource(UiStack {
            uinodes: vec![row],
            partition: vec![0..1],
        });
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<ButtonInput<MouseButton>>();
        world.init_resource::<InputFocus>();
        world.init_resource::<UiScale>();
        world.init_resource::<PlayerContext>();
        world.init_resource::<Ladder>();
        world.init_resource::<Social>();
        world.init_resource::<NextState<Screen>>();
        world.insert_resource(State::new(screen));
        world.insert_resource(identity);
        (world, row)
    }

    #[test]
    fn context_menu_refuses_to_open_and_dismisses_when_account_modal_is_open() {
        let mut identity = Identity::default();
        identity.opened = true;
        let (mut world, row) = context_test_world(Screen::Title, identity);

        // Right-click cannot open while Login modal is open.
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        world.run_system_cached(update).unwrap();
        assert!(!world.resource::<PlayerContext>().is_open());
        world.resource_mut::<ButtonInput<MouseButton>>().reset_all();

        // Shift+F10 cannot open while Login modal is open.
        world
            .resource_mut::<InputFocus>()
            .set(row, bevy::input_focus::FocusCause::Navigated);
        {
            let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::ShiftLeft);
            keys.press(KeyCode::F10);
        }
        world.run_system_cached(update).unwrap();
        assert!(!world.resource::<PlayerContext>().is_open());
        world.resource_mut::<ButtonInput<KeyCode>>().reset_all();

        // Closing the Login modal allows opening, and reopening dismisses it.
        world.resource_mut::<Identity>().opened = false;
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        world.run_system_cached(update).unwrap();
        assert!(world.resource::<PlayerContext>().is_open());
        world.resource_mut::<ButtonInput<MouseButton>>().reset_all();

        world.resource_mut::<Identity>().opened = true;
        world.run_system_cached(update).unwrap();
        assert!(!world.resource::<PlayerContext>().is_open());
        assert_eq!(world.query::<&ContextOverlay>().iter(&world).count(), 0);

        // Logout confirmation modal also blocks opening and dismisses an open menu.
        world.resource_mut::<Identity>().opened = false;
        world.resource_mut::<Identity>().confirm_logout = true;
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        world.run_system_cached(update).unwrap();
        assert!(!world.resource::<PlayerContext>().is_open());
        world.resource_mut::<ButtonInput<MouseButton>>().reset_all();

        world.resource_mut::<Identity>().confirm_logout = false;
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        world.run_system_cached(update).unwrap();
        assert!(world.resource::<PlayerContext>().is_open());
        world.resource_mut::<ButtonInput<MouseButton>>().reset_all();

        world.resource_mut::<Identity>().confirm_logout = true;
        world.run_system_cached(update).unwrap();
        assert!(!world.resource::<PlayerContext>().is_open());
        assert_eq!(world.query::<&ContextOverlay>().iter(&world).count(), 0);
    }

    #[test]
    fn context_menu_unauthorized_reply_expires_identity_and_dismisses() {
        use crosswinds_protocol::accounts::{AccountSession, PlayerProfile};

        let identity = Identity::with_test_session(AccountSession {
            access_token: "expired-token".into(),
            expires_at: String::new(),
            player: PlayerProfile::new("acc".into(), "Viewer".into(), 1),
        });
        let (mut world, _) = context_test_world(Screen::Social, identity);
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        world.run_system_cached(update).unwrap();
        assert!(world.resource::<PlayerContext>().is_open());
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear_just_pressed(MouseButton::Right);

        let (send, receive) = mpsc::channel();
        send.send(Err(social::SocialError::Unauthorized)).unwrap();
        world
            .resource_mut::<PlayerContext>()
            .open
            .as_mut()
            .unwrap()
            .request = Some(Mutex::new(receive));
        world.run_system_cached(update).unwrap();
        assert!(!world.resource::<Identity>().signed_in());
        assert!(!world.resource::<PlayerContext>().is_open());
        assert_eq!(world.query::<&ContextOverlay>().iter(&world).count(), 0);
    }

    #[test]
    fn signed_out_context_menu_hides_and_blocks_view_profile_on_results() {
        let (mut world, _) = context_test_world(Screen::Results, Identity::default());
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        world.run_system_cached(update).unwrap();
        assert!(world.resource::<PlayerContext>().is_open());
        assert!(
            !world
                .query::<&Action>()
                .iter(&world)
                .any(|action| matches!(action, Action::Profile))
        );
        assert!(
            world
                .query::<&Text>()
                .iter(&world)
                .any(|label| label.0 == "Log in to view profile or moderate.")
        );

        // Even if Action::Profile is pressed while signed out, stay on Screen::Results.
        world.resource_mut::<ButtonInput<MouseButton>>().reset_all();
        world.spawn((Action::Profile, Pressed));
        world.run_system_cached(update).unwrap();
        assert!(!world.resource::<PlayerContext>().is_open());
        assert!(matches!(
            *world.resource::<NextState<Screen>>(),
            NextState::Unchanged
        ));
    }
}
