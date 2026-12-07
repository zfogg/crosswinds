use bevy::{
    input::{ButtonState, keyboard::KeyboardInput},
    input_focus::{FocusCause, InputFocus},
    picking::hover::Hovered,
    prelude::*,
    ui::Pressed,
    ui_widgets::Button,
};

use crate::{
    campaign_api::existing_credential,
    campaign_identity::{Action, Identity},
    menu::Screen,
    ui_style as style,
    view_transition::ViewTransition,
};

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
    PrivateRoom,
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
    fn shown(self, identity: &Identity, form: &Form) -> bool {
        let signed_in = identity.profile().is_some();
        match self {
            Self::Edit(Field::DisplayName) | Self::Rename | Self::SignOut => signed_in,
            Self::Claim => !signed_in && form.has_installation,
            Self::Back | Self::PrivateRoom => true,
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

    fn label(self, identity: &Identity, form: &Form) -> String {
        match self {
            Self::Edit(field) => field.label_value(form),
            Self::SignIn => "Sign in".into(),
            Self::Register => "Create account".into(),
            Self::Recover => "Send password reset email".into(),
            Self::Claim if form.claim => "Keep existing Campaign progress: On".into(),
            Self::Claim => "Keep existing Campaign progress: Off".into(),
            Self::Rename => "Save display name".into(),
            Self::SignOut => "Sign out".into(),
            Self::PrivateRoom => "Join a private room".into(),
            Self::Back if identity.profile().is_some() => "Back to queue".into(),
            Self::Back => "Back".into(),
            #[cfg(feature = "steam")]
            Self::SteamSignIn => "Sign in with Steam".into(),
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
}

pub(super) fn spawn(mut commands: Commands, mut form: ResMut<Form>, identity: Res<Identity>) {
    if !Identity::required() {
        return;
    }
    *form = Form {
        has_installation: existing_credential().is_ok_and(|credential| credential.is_some()),
        ..default()
    };
    commands
        .spawn((
            AccountPanel,
            style::FocusScope,
            GlobalZIndex(25),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: UiRect::all(Val::Px(12.0)),
                display: if identity.visible() {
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
                    padding: UiRect::all(Val::Px(16.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(6.0),
                    ..default()
                },
                BackgroundColor(style::PANEL),
            ))
            .with_children(|panel| {
                panel.spawn((
                    Text::default(),
                    Readout::Title,
                    style::heading(25.0),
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
                    Control::PrivateRoom,
                    Control::Back,
                ] {
                    panel
                        .spawn((
                            action,
                            Button,
                            Hovered::default(),
                            Node {
                                min_height: Val::Px(29.0),
                                padding: UiRect::horizontal(Val::Px(8.0)),
                                align_items: AlignItems::Center,
                                display: if action.shown(&identity, &form) {
                                    Display::Flex
                                } else {
                                    Display::None
                                },
                                ..default()
                            },
                            BackgroundColor(style::SURFACE),
                        ))
                        .with_child((
                            Readout::Button,
                            Text::new(action.label(&identity, &form)),
                            style::text(15.0),
                            TextColor(style::CREAM),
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

type AccountButtons<'w, 's> = Query<'w, 's, (Entity, &'static Control, Ref<'static, Pressed>)>;

pub(super) fn input(
    mut identity: ResMut<Identity>,
    mut form: ResMut<Form>,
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
    identity.poll();
    #[cfg(feature = "steam")]
    if !identity.can_add_standalone() {
        form.adding_standalone = false;
    }
    if !identity.visible() || transition.blocks_input() {
        events.clear();
        return;
    }
    let pressed = buttons
        .iter()
        .find(|(_, control, pressed)| pressed.is_added() && control.shown(&identity, &form));
    let mut action = pressed.map(|(entity, control, _)| {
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
    match action {
        Control::PrivateRoom => {
            form.password.clear();
            next.set(Screen::OnlineRoom);
        }
        Control::Back => {
            form.password.clear();
            #[cfg(feature = "steam")]
            {
                form.adding_standalone = false;
            }
            if identity.profile().is_some() {
                identity.opened = false;
            } else {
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
        Control::SignOut => identity.start(Action::SignOut),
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

type AccountControlStyle<'w, 's> = Query<
    'w,
    's,
    (
        &'static Control,
        &'static Hovered,
        &'static Children,
        &'static mut Node,
        &'static mut BackgroundColor,
    ),
    Without<AccountPanel>,
>;

pub(super) fn render(
    identity: Res<Identity>,
    form: Res<Form>,
    mut panel: Query<&mut Node, With<AccountPanel>>,
    mut controls: AccountControlStyle,
    mut readouts: Query<(&Readout, &mut Text)>,
) {
    let Ok(mut panel) = panel.single_mut() else {
        return;
    };
    panel.display = if identity.visible() {
        Display::Flex
    } else {
        Display::None
    };
    for (readout, mut text) in &mut readouts {
        match readout {
            Readout::Title => {
                text.set_if_neq(Text::new(identity.profile().map_or_else(
                    || "Campaign sign-in".into(),
                    |profile| profile.handle.clone(),
                )));
            }
            Readout::Notice => {
                text.set_if_neq(Text::new(identity.notice.clone()));
            }
            Readout::Button => (),
        }
    }
    for (&control, hover, children, mut node, mut color) in &mut controls {
        node.display = if control.shown(&identity, &form) {
            Display::Flex
        } else {
            Display::None
        };
        color.0 = style::control_color(false, hover.get());
        if let Some(child) = children.first()
            && let Ok((_, mut text)) = readouts.get_mut(*child)
        {
            text.set_if_neq(Text::new(control.label(&identity, &form)));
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
