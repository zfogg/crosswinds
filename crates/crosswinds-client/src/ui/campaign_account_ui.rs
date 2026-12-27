use bevy::{
    input::{ButtonState, keyboard::KeyboardInput},
    input_focus::{FocusCause, InputFocus},
    picking::cursor::EntityCursor,
    prelude::*,
    ui::{InteractionDisabled, Pressed},
    ui_widgets::Button,
    window::SystemCursorIcon,
};

use crate::{
    campaign_api::existing_credential,
    campaign_identity::{Action, Identity},
    menu::Screen,
    ui_style as style,
    view_transition::ViewTransition,
};

pub(crate) struct AccountUi;

impl Plugin for AccountUi {
    fn build(&self, app: &mut App) {
        app.init_resource::<Identity>()
            .init_resource::<Form>()
            .add_systems(Startup, restore_saved_session)
            .add_systems(Update, poll_identity)
            .add_systems(OnEnter(Screen::Title), spawn)
            .add_systems(OnExit(Screen::Title), (despawn, despawn_logout_confirm))
            .add_systems(OnEnter(Screen::CampaignQueue), spawn)
            .add_systems(
                OnExit(Screen::CampaignQueue),
                (despawn, despawn_logout_confirm),
            )
            .add_systems(
                Update,
                (sync_logout_confirm, logout_confirm_input, input, render)
                    .chain()
                    .after(poll_identity)
                    .run_if(|screen: Res<State<Screen>>| {
                        matches!(screen.get(), Screen::Title | Screen::CampaignQueue)
                    }),
            );
    }
}

pub(crate) fn modal_open(identity: &Identity, screen: Screen) -> bool {
    identity.confirm_logout || identity.visible_on(screen)
}

fn restore_saved_session(mut identity: ResMut<Identity>) {
    identity.restore_saved_session();
}

fn poll_identity(mut identity: ResMut<Identity>) {
    identity.poll();
}

#[derive(Resource, Default)]
pub(super) struct Form {
    email: String,
    password: String,
    display_name: String,
    claim: bool,
    has_installation: bool,
    #[cfg(feature = "steam")]
    adding_standalone: bool,
}

impl Form {
    #[cfg(feature = "steam")]
    fn editing_standalone(&self, identity: &Identity) -> bool {
        self.adding_standalone && identity.can_add_standalone()
    }

    #[cfg(not(feature = "steam"))]
    fn editing_standalone(&self, _: &Identity) -> bool {
        false
    }
}

#[derive(Clone, Copy)]
pub(super) enum Field {
    Email,
    Password,
    DisplayName,
}

impl Field {
    fn label(self) -> &'static str {
        match self {
            Self::Email => "Email",
            Self::Password => "Password",
            Self::DisplayName => "Display name",
        }
    }

    fn value_mut(self, form: &mut Form) -> &mut String {
        match self {
            Self::Email => &mut form.email,
            Self::Password => &mut form.password,
            Self::DisplayName => &mut form.display_name,
        }
    }

    fn label_value(self, form: &Form) -> String {
        let value = match self {
            Self::Email => form.email.clone(),
            Self::Password => "•".repeat(form.password.chars().count().min(32)),
            Self::DisplayName => form.display_name.clone(),
        };
        format!("{}: {value}", self.label())
    }
}

#[derive(Component)]
pub(super) struct AccountPanel;

#[derive(Component)]
pub(super) struct LogoutConfirmOverlay;

#[derive(Clone, Copy, Component)]
enum LogoutControl {
    Cancel,
    Confirm,
}

#[derive(Component)]
pub(super) enum Readout {
    Title,
    Notice,
    Button,
}

#[derive(Clone, Copy, Component)]
pub(super) enum Control {
    Edit(Field),
    SignIn,
    Register,
    Recover,
    Claim,
    Rename,
    SignOut,
    Back,
    #[cfg(feature = "steam")]
    SteamSignIn,
    #[cfg(feature = "steam")]
    SteamCreate,
    #[cfg(feature = "steam")]
    SteamLink,
    #[cfg(feature = "steam")]
    AddStandalone,
    #[cfg(feature = "steam")]
    SaveStandalone,
}

impl Control {
    fn requires_provider_config(self) -> bool {
        matches!(self, Self::SignIn | Self::Register | Self::Recover) || {
            #[cfg(feature = "steam")]
            {
                matches!(
                    self,
                    Self::SteamSignIn | Self::SteamCreate | Self::SteamLink
                )
            }
            #[cfg(not(feature = "steam"))]
            {
                false
            }
        }
    }

    fn shown(self, identity: &Identity, form: &Form) -> bool {
        let signed_in = identity.profile().is_some();
        match self {
            Self::Edit(Field::DisplayName) | Self::Rename | Self::SignOut => signed_in,
            Self::Claim => !signed_in && form.has_installation,
            Self::Back => true,
            Self::Edit(Field::Email | Field::Password) => {
                !signed_in || form.editing_standalone(identity)
            }
            Self::SignIn | Self::Register | Self::Recover => !signed_in,
            #[cfg(feature = "steam")]
            Self::SteamSignIn => !signed_in && !identity.steam_unlinked,
            #[cfg(feature = "steam")]
            Self::SteamCreate | Self::SteamLink => !signed_in && identity.steam_unlinked,
            #[cfg(feature = "steam")]
            Self::AddStandalone => {
                signed_in && identity.can_add_standalone() && !form.adding_standalone
            }
            #[cfg(feature = "steam")]
            Self::SaveStandalone => signed_in && form.editing_standalone(identity),
        }
    }

    fn label(self, identity: &Identity, form: &Form, screen: Screen) -> String {
        match self {
            Self::Edit(field) => field.label_value(form),
            Self::SignIn => "Log in".into(),
            Self::Register => "Create account".into(),
            Self::Recover => "Send password reset email".into(),
            Self::Claim if form.claim => "Keep existing Campaign progress: On".into(),
            Self::Claim => "Keep existing Campaign progress: Off".into(),
            Self::Rename => "Save display name".into(),
            Self::SignOut => "Log out".into(),
            Self::Back if screen == Screen::Title => "Close".into(),
            Self::Back if identity.profile().is_some() => "Back to queue".into(),
            Self::Back => "Back".into(),
            #[cfg(feature = "steam")]
            Self::SteamSignIn => "Log in with Steam".into(),
            #[cfg(feature = "steam")]
            Self::SteamCreate => "Create account with Steam".into(),
            #[cfg(feature = "steam")]
            Self::SteamLink => "Link existing Crosswinds account".into(),
            #[cfg(feature = "steam")]
            Self::AddStandalone => "Add email sign-in".into(),
            #[cfg(feature = "steam")]
            Self::SaveStandalone => "Save email sign-in".into(),
        }
    }

    fn motion_and_fill(self) -> (style::HoverMotion, Color) {
        match self {
            Self::SignIn => (
                style::HoverMotion::tinted(style::LOGIN_BLUE, style::LOGIN_BLUE_HOVER),
                style::LOGIN_BLUE,
            ),
            Self::SignOut => (
                style::HoverMotion::tinted(style::LOGOUT_RED, style::LOGOUT_RED_HOVER),
                style::LOGOUT_RED,
            ),
            _ => (style::HoverMotion::button(false), style::SURFACE),
        }
    }
}

pub(super) fn spawn(
    mut commands: Commands,
    mut form: ResMut<Form>,
    identity: Res<Identity>,
    screen: Res<State<Screen>>,
) {
    *form = Form {
        has_installation: existing_credential().is_ok_and(|credential| credential.is_some()),
        ..default()
    };
    let screen = *screen.get();
    let config_error = Identity::configuration_error();
    let visible = identity.visible_on(screen) && !identity.confirm_logout;
    commands
        .spawn((
            AccountPanel,
            style::FocusScope,
            style::ModalFocusScope,
            GlobalZIndex(28),
            BackgroundColor(Color::srgba(0.02, 0.05, 0.08, 0.62)),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: UiRect::all(Val::Px(12.0)),
                display: if visible {
                    Display::Flex
                } else {
                    Display::None
                },
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    width: Val::Percent(100.0),
                    max_width: Val::Px(490.0),
                    max_height: Val::Percent(100.0),
                    padding: UiRect::all(Val::Px(20.0)),
                    border_radius: BorderRadius::all(Val::Px(14.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(7.0),
                    ..default()
                },
                BackgroundColor(style::PANEL),
            ))
            .with_children(|panel| {
                panel.spawn((
                    Text::default(),
                    Readout::Title,
                    style::heading(26.0),
                    TextColor(style::CREAM),
                ));
                panel.spawn((
                    Text::default(),
                    Readout::Notice,
                    style::text(14.0),
                    TextColor(style::MUTED),
                ));
                for action in [
                    Control::Edit(Field::Email),
                    Control::Edit(Field::Password),
                    Control::Claim,
                    Control::SignIn,
                    Control::Register,
                    Control::Recover,
                    #[cfg(feature = "steam")]
                    Control::SteamSignIn,
                    #[cfg(feature = "steam")]
                    Control::SteamLink,
                    #[cfg(feature = "steam")]
                    Control::SteamCreate,
                    #[cfg(feature = "steam")]
                    Control::AddStandalone,
                    #[cfg(feature = "steam")]
                    Control::SaveStandalone,
                    Control::Edit(Field::DisplayName),
                    Control::Rename,
                    Control::SignOut,
                    Control::Back,
                ] {
                    let disabled = config_error.is_some() && action.requires_provider_config();
                    let (motion, fill) = action.motion_and_fill();
                    let mut button = panel.spawn((
                        action,
                        Button,
                        motion,
                        EntityCursor::System(if disabled {
                            SystemCursorIcon::NotAllowed
                        } else {
                            SystemCursorIcon::Pointer
                        }),
                        Node {
                            min_height: Val::Px(33.0),
                            padding: UiRect::horizontal(Val::Px(10.0)),
                            border_radius: BorderRadius::all(Val::Px(8.0)),
                            align_items: AlignItems::Center,
                            display: if action.shown(&identity, &form) {
                                Display::Flex
                            } else {
                                Display::None
                            },
                            ..default()
                        },
                        BackgroundColor(if disabled {
                            style::DISABLED_SURFACE
                        } else {
                            fill
                        }),
                    ));
                    if disabled {
                        button.insert(InteractionDisabled);
                    }
                    button.with_child((
                        Readout::Button,
                        Text::new(action.label(&identity, &form, screen)),
                        style::text(15.0),
                        TextColor(if disabled {
                            style::DISABLED_TEXT
                        } else {
                            style::CREAM
                        }),
                    ));
                }
            });
        });
}

pub(super) fn despawn(
    mut commands: Commands,
    panels: Query<Entity, With<AccountPanel>>,
    mut form: ResMut<Form>,
) {
    *form = Form::default();
    for entity in panels.iter() {
        commands.entity(entity).despawn();
    }
}

fn despawn_logout_confirm(
    mut commands: Commands,
    overlays: Query<Entity, With<LogoutConfirmOverlay>>,
    mut identity: ResMut<Identity>,
) {
    identity.confirm_logout = false;
    for entity in &overlays {
        commands.entity(entity).despawn();
    }
}

fn sync_logout_confirm(
    mut commands: Commands,
    identity: Res<Identity>,
    overlays: Query<Entity, With<LogoutConfirmOverlay>>,
) {
    if identity.confirm_logout && identity.signed_in() {
        if !overlays.is_empty() {
            return;
        }
        commands
            .spawn((
                LogoutConfirmOverlay,
                style::FocusScope,
                style::ModalFocusScope,
                GlobalZIndex(30),
                BackgroundColor(Color::srgba(0.02, 0.05, 0.08, 0.65)),
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    padding: UiRect::all(Val::Px(12.0)),
                    ..default()
                },
            ))
            .with_children(|root| {
                root.spawn((
                    Node {
                        width: Val::Percent(100.0),
                        max_width: Val::Px(410.0),
                        padding: UiRect::all(Val::Px(22.0)),
                        border_radius: BorderRadius::all(Val::Px(14.0)),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(10.0),
                        ..default()
                    },
                    BackgroundColor(style::PANEL),
                ))
                .with_children(|panel| {
                    panel.spawn((
                        Text::new("Log out?"),
                        style::heading(26.0),
                        TextColor(style::CREAM),
                    ));
                    panel.spawn((
                        Text::new(
                            "Online matchmaking, private rooms, friends, and leaderboards require an account.",
                        ),
                        style::text(15.0),
                        TextColor(style::MUTED),
                    ));
                    panel
                        .spawn(Node {
                            column_gap: Val::Px(8.0),
                            margin: UiRect::top(Val::Px(4.0)),
                            ..default()
                        })
                        .with_children(|row| {
                            row.spawn((
                                LogoutControl::Cancel,
                                Button,
                                style::HoverMotion::button(false),
                                EntityCursor::System(SystemCursorIcon::Pointer),
                                BackgroundColor(style::SURFACE),
                                Node {
                                    min_height: Val::Px(36.0),
                                    flex_grow: 1.0,
                                    padding: UiRect::horizontal(Val::Px(12.0)),
                                    border_radius: BorderRadius::all(Val::Px(8.0)),
                                    align_items: AlignItems::Center,
                                    justify_content: JustifyContent::SpaceBetween,
                                    ..default()
                                },
                            ))
                            .with_children(|btn| {
                                btn.spawn((
                                    Text::new("Cancel"),
                                    style::text(16.0),
                                    TextColor(style::CREAM),
                                ));
                                btn.spawn((
                                    Text::new("Esc"),
                                    style::text(13.0),
                                    TextColor(style::MUTED),
                                ));
                            });
                            row.spawn((
                                LogoutControl::Confirm,
                                Button,
                                style::HoverMotion::tinted(
                                    style::LOGOUT_RED,
                                    style::LOGOUT_RED_HOVER,
                                ),
                                EntityCursor::System(SystemCursorIcon::Pointer),
                                BackgroundColor(style::LOGOUT_RED),
                                Node {
                                    min_height: Val::Px(36.0),
                                    flex_grow: 1.0,
                                    padding: UiRect::horizontal(Val::Px(12.0)),
                                    border_radius: BorderRadius::all(Val::Px(8.0)),
                                    align_items: AlignItems::Center,
                                    justify_content: JustifyContent::Center,
                                    ..default()
                                },
                            ))
                            .with_child((
                                Text::new("Log out"),
                                style::heading(16.0),
                                TextColor(style::CREAM),
                            ));
                        });
                });
            });
    } else if !overlays.is_empty() {
        for entity in &overlays {
            commands.entity(entity).despawn();
        }
    }
}

fn logout_confirm_input(
    mut identity: ResMut<Identity>,
    screen: Res<State<Screen>>,
    transition: Res<ViewTransition>,
    mut next: ResMut<NextState<Screen>>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Query<(&LogoutControl, Ref<Pressed>)>,
) {
    if !identity.confirm_logout || transition.blocks_input() {
        return;
    }
    let mut choice = buttons
        .iter()
        .find(|(_, pressed)| pressed.is_added())
        .map(|(&control, _)| control);
    if keys.just_pressed(KeyCode::Escape) {
        choice = Some(LogoutControl::Cancel);
    }
    match choice {
        Some(LogoutControl::Cancel) => {
            identity.confirm_logout = false;
        }
        Some(LogoutControl::Confirm) => {
            identity.confirm_logout = false;
            identity.start(Action::SignOut);
            if *screen.get() == Screen::CampaignQueue {
                next.set_if_different(Screen::Title);
            }
        }
        None => {}
    }
}

type AccountButtons<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Control,
        Ref<'static, Pressed>,
        Has<InteractionDisabled>,
    ),
>;

pub(super) fn input(
    mut identity: ResMut<Identity>,
    mut form: ResMut<Form>,
    screen: Res<State<Screen>>,
    transition: Res<ViewTransition>,
    mut next: ResMut<NextState<Screen>>,
    buttons: AccountButtons,
    fields: Query<&Control>,
    (mut focus, keys, mut events): (
        ResMut<InputFocus>,
        Res<ButtonInput<KeyCode>>,
        MessageReader<KeyboardInput>,
    ),
) {
    #[cfg(feature = "steam")]
    if !identity.can_add_standalone() {
        form.adding_standalone = false;
    }
    let current_screen = *screen.get();
    if identity.confirm_logout || !identity.visible_on(current_screen) || transition.blocks_input()
    {
        events.clear();
        return;
    }
    let config_error = Identity::configuration_error();
    let pressed = buttons.iter().find(|(_, control, pressed, disabled)| {
        !disabled && pressed.is_added() && control.shown(&identity, &form)
    });
    let mut action = pressed.map(|(entity, control, _, _)| {
        focus.set(entity, FocusCause::Pressed);
        *control
    });
    let focused = focus
        .get()
        .and_then(|entity| fields.get(entity).ok())
        .copied();
    if keys.just_pressed(KeyCode::Escape) {
        action = Some(Control::Back);
    } else if keys.just_pressed(KeyCode::Enter) && action.is_none() {
        action = match focused {
            #[cfg(feature = "steam")]
            Some(Control::Edit(Field::Email | Field::Password))
                if form.editing_standalone(&identity) =>
            {
                Some(Control::SaveStandalone)
            }
            Some(Control::Edit(Field::Email | Field::Password)) => Some(Control::SignIn),
            Some(Control::Edit(Field::DisplayName)) => Some(Control::Rename),
            other => other,
        };
    }
    if !identity.busy()
        && let Some(Control::Edit(field)) = focused
        && Control::Edit(field).shown(&identity, &form)
    {
        let value = field.value_mut(&mut form);
        for event in events
            .read()
            .filter(|event| event.state == ButtonState::Pressed)
        {
            if event.key_code == KeyCode::Backspace {
                value.pop();
            } else if event.key_code == KeyCode::KeyV
                && (keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::SuperLeft))
                && let Ok(text) =
                    arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text())
            {
                append_input(value, &text);
            } else if let Some(text) = &event.text {
                append_input(value, text);
            }
        }
    } else {
        events.clear();
    }
    let Some(action) = action else { return };
    if !action.shown(&identity, &form) {
        return;
    }
    if config_error.is_some() && action.requires_provider_config() {
        return;
    }
    match action {
        Control::Back => {
            form.password.clear();
            #[cfg(feature = "steam")]
            {
                form.adding_standalone = false;
            }
            identity.close();
            if current_screen == Screen::CampaignQueue && !identity.signed_in() {
                next.set(Screen::Title);
            }
        }
        Control::Claim if !identity.busy() => form.claim = !form.claim,
        Control::SignIn | Control::Register if !identity.busy() => {
            if form.email.trim().is_empty() || form.password.is_empty() {
                identity.notice = "Enter your email and password.".into();
                return;
            }
            let email = form.email.clone();
            let password = std::mem::take(&mut form.password);
            let claim = form.claim;
            identity.start(if matches!(action, Control::Register) {
                Action::Register {
                    email,
                    password,
                    claim,
                }
            } else {
                Action::SignIn {
                    email,
                    password,
                    claim,
                }
            });
        }
        Control::Recover => identity.start(Action::Recover {
            email: form.email.clone(),
        }),
        Control::Rename => identity.start(Action::Rename(form.display_name.clone())),
        Control::SignOut => {
            identity.close();
            identity.confirm_logout = true;
        }
        #[cfg(feature = "steam")]
        Control::SteamSignIn | Control::SteamCreate => {
            form.password.clear();
            identity.start(Action::SteamSignIn {
                create: matches!(action, Control::SteamCreate),
                claim: form.claim,
            });
        }
        #[cfg(feature = "steam")]
        Control::AddStandalone if !identity.busy() => {
            form.adding_standalone = true;
            form.email.clear();
            form.password.clear();
        }
        #[cfg(feature = "steam")]
        Control::SteamLink | Control::SaveStandalone if !identity.busy() => {
            if form.email.trim().is_empty() || form.password.is_empty() {
                identity.notice = "Enter your email and password.".into();
                return;
            }
            let email = form.email.clone();
            let password = std::mem::take(&mut form.password);
            identity.start(if matches!(action, Control::SteamLink) {
                Action::LinkSteam {
                    email,
                    password,
                    claim: form.claim,
                }
            } else {
                Action::AddStandalone { email, password }
            });
        }
        _ => {}
    }
}

fn append_input(value: &mut String, text: &str) {
    let remaining = 256usize.saturating_sub(value.chars().count());
    value.extend(text.chars().filter(|ch| !ch.is_control()).take(remaining));
}

type AccountControlStyle<'w, 's> =
    Query<'w, 's, (&'static Control, &'static Children, &'static mut Node), Without<AccountPanel>>;

pub(super) fn render(
    identity: Res<Identity>,
    form: Res<Form>,
    screen: Res<State<Screen>>,
    mut panel: Query<&mut Node, With<AccountPanel>>,
    mut controls: AccountControlStyle,
    mut readouts: Query<(&Readout, &mut Text)>,
) {
    let Ok(mut panel) = panel.single_mut() else {
        return;
    };
    let current_screen = *screen.get();
    let visible = identity.visible_on(current_screen) && !identity.confirm_logout;
    panel.display = if visible {
        Display::Flex
    } else {
        Display::None
    };
    let notice = if !identity.notice.is_empty() {
        identity.notice.clone()
    } else if !identity.signed_in() {
        Identity::configuration_error().unwrap_or_default()
    } else {
        String::new()
    };
    for (readout, mut text) in &mut readouts {
        match readout {
            Readout::Title => {
                text.set_if_neq(Text::new(
                    identity
                        .profile()
                        .map_or_else(|| "Log in".into(), |profile| profile.handle.clone()),
                ));
            }
            Readout::Notice => {
                text.set_if_neq(Text::new(notice.clone()));
            }
            Readout::Button => (),
        }
    }
    for (&control, children, mut node) in &mut controls {
        node.display = if control.shown(&identity, &form) {
            Display::Flex
        } else {
            Display::None
        };
        if let Some(child) = children.first()
            && let Ok((_, mut text)) = readouts.get_mut(*child)
        {
            text.set_if_neq(Text::new(control.label(&identity, &form, current_screen)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_display_masks_text_and_input_discards_control_characters() {
        let mut form = Form::default();
        append_input(&mut form.password, "one\n猫\t");
        assert_eq!(form.password, "one猫");
        assert_eq!(Field::Password.label_value(&form), "Password: ••••");
        append_input(&mut form.password, &"x".repeat(256));
        assert_eq!(form.password.chars().count(), 256);
    }
}
