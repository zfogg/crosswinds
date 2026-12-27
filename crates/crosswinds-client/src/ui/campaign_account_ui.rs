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

const STORE_UNAVAILABLE_NOTE: &str =
    "OS credential store unavailable — you may need to log in again after restarting.";

/// System set covering account modal input, overlay sync, and rendering.
/// Screen-level input systems (menu, queue) run after this set so closing a
/// modal with Escape or Enter never leaks the key press on the same frame.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ModalInputSystems;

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
                (logout_confirm_input, input, sync_logout_confirm, render)
                    .chain()
                    .after(poll_identity)
                    .in_set(ModalInputSystems)
                    .run_if(|screen: Res<State<Screen>>| {
                        matches!(screen.get(), Screen::Title | Screen::CampaignQueue)
                    }),
            );
    }
}

pub(crate) fn modal_open(identity: &Identity, screen: Screen) -> bool {
    identity.confirm_logout || identity.visible_on(screen)
}

fn panel_visible(identity: &Identity, form: &Form, screen: Screen) -> bool {
    identity.visible_on(screen)
        && !identity.confirm_logout
        && !(screen == Screen::CampaignQueue && form.leaving_queue)
}

fn restore_saved_session(mut identity: ResMut<Identity>) {
    identity.restore_saved_session();
}

fn poll_identity(mut identity: ResMut<Identity>) {
    identity.poll();
}

#[cfg(test)]
#[derive(Resource)]
pub(super) struct TestConfigError(pub(super) Option<String>);

fn provider_config_error(#[cfg(test)] test_override: Option<&TestConfigError>) -> Option<String> {
    #[cfg(test)]
    if let Some(override_) = test_override {
        return override_.0.clone();
    }
    Identity::configuration_error()
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum AccountTab {
    #[default]
    LogIn,
    Register,
    Recover,
}

impl AccountTab {
    fn label(self) -> &'static str {
        match self {
            Self::LogIn => "Log in",
            Self::Register => "Create account",
            Self::Recover => "Reset password",
        }
    }
}

#[derive(Resource, Default)]
pub(super) struct Form {
    tab: AccountTab,
    email: String,
    password: String,
    confirm_password: String,
    show_password: bool,
    display_name: String,
    was_signed_in: bool,
    was_visible: bool,
    leaving_queue: bool,
    config_error: Option<String>,
    claim: bool,
    has_installation: bool,
    #[cfg(feature = "steam")]
    adding_standalone: bool,
}

impl Form {
    fn clear_passwords(&mut self) {
        self.password.clear();
        self.confirm_password.clear();
        self.show_password = false;
    }

    #[cfg(feature = "steam")]
    fn editing_standalone(&self, identity: &Identity) -> bool {
        self.adding_standalone && identity.can_add_standalone()
    }

    #[cfg(not(feature = "steam"))]
    fn editing_standalone(&self, _: &Identity) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Field {
    Email,
    Password,
    ConfirmPassword,
    DisplayName,
}

impl Field {
    fn label(self) -> &'static str {
        match self {
            Self::Email => "Email",
            Self::Password => "Password",
            Self::ConfirmPassword => "Confirm password",
            Self::DisplayName => "Display name",
        }
    }

    fn value_mut(self, form: &mut Form) -> &mut String {
        match self {
            Self::Email => &mut form.email,
            Self::Password => &mut form.password,
            Self::ConfirmPassword => &mut form.confirm_password,
            Self::DisplayName => &mut form.display_name,
        }
    }

    fn label_value(self, form: &Form, focused: bool) -> String {
        let value = match self {
            Self::Email => form.email.clone(),
            Self::Password if form.show_password => form.password.clone(),
            Self::Password => "•".repeat(form.password.chars().count().min(32)),
            Self::ConfirmPassword if form.show_password => form.confirm_password.clone(),
            Self::ConfirmPassword => "•".repeat(form.confirm_password.chars().count().min(32)),
            Self::DisplayName => form.display_name.clone(),
        };
        let caret = if focused { "|" } else { "" };
        format!("{}: {value}{caret}", self.label())
    }
}

#[derive(Component)]
pub(super) struct AccountPanel;

#[derive(Component)]
pub(super) struct AccountBackdrop;

#[derive(Component)]
pub(super) struct AccountTabRow;

#[derive(Component)]
pub(super) struct LogoutConfirmOverlay;

#[derive(Component)]
pub(super) struct LogoutBackdrop;

#[derive(Clone, Copy, Component)]
pub(crate) enum LogoutControl {
    Cancel,
    Confirm,
}

#[derive(Component)]
pub(super) enum Readout {
    Title,
    Notice,
    StoreWarning,
    Button,
}

#[derive(Clone, Copy, Component, Eq, PartialEq)]
pub(super) enum Control {
    SelectTab(AccountTab),
    Edit(Field),
    TogglePassword,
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
        matches!(
            self,
            Self::Edit(Field::Email | Field::Password | Field::ConfirmPassword)
                | Self::TogglePassword
                | Self::Claim
                | Self::SignIn
                | Self::Register
                | Self::Recover
        ) || {
            #[cfg(feature = "steam")]
            {
                matches!(
                    self,
                    Self::SteamSignIn
                        | Self::SteamCreate
                        | Self::SteamLink
                        | Self::AddStandalone
                        | Self::SaveStandalone
                )
            }
            #[cfg(not(feature = "steam"))]
            {
                false
            }
        }
    }

    fn is_disabled(self, identity: &Identity, config_error: Option<&str>) -> bool {
        match self {
            Self::Back => false,
            _ if identity.busy() => true,
            _ => config_error.is_some() && self.requires_provider_config(),
        }
    }

    fn shown(self, identity: &Identity, form: &Form) -> bool {
        let signed_in = identity.signed_in();
        match self {
            Self::SelectTab(_) => !signed_in,
            Self::Edit(Field::Email) => !signed_in || form.editing_standalone(identity),
            Self::Edit(Field::Password) => {
                (!signed_in && matches!(form.tab, AccountTab::LogIn | AccountTab::Register))
                    || form.editing_standalone(identity)
            }
            Self::Edit(Field::ConfirmPassword) => !signed_in && form.tab == AccountTab::Register,
            Self::TogglePassword => {
                (!signed_in && matches!(form.tab, AccountTab::LogIn | AccountTab::Register))
                    || form.editing_standalone(identity)
            }
            Self::Edit(Field::DisplayName) | Self::Rename | Self::SignOut => signed_in,
            Self::Claim => {
                !signed_in
                    && form.has_installation
                    && matches!(form.tab, AccountTab::LogIn | AccountTab::Register)
            }
            Self::SignIn => !signed_in && form.tab == AccountTab::LogIn,
            Self::Register => !signed_in && form.tab == AccountTab::Register,
            Self::Recover => !signed_in && form.tab == AccountTab::Recover,
            Self::Back => true,
            #[cfg(feature = "steam")]
            Self::SteamSignIn => {
                !signed_in && form.tab == AccountTab::LogIn && !identity.steam_unlinked
            }
            #[cfg(feature = "steam")]
            Self::SteamCreate | Self::SteamLink => {
                !signed_in && form.tab == AccountTab::LogIn && identity.steam_unlinked
            }
            #[cfg(feature = "steam")]
            Self::AddStandalone => {
                signed_in && identity.can_add_standalone() && !form.adding_standalone
            }
            #[cfg(feature = "steam")]
            Self::SaveStandalone => signed_in && form.editing_standalone(identity),
        }
    }

    fn label(self, identity: &Identity, form: &Form, screen: Screen, focused: bool) -> String {
        match self {
            Self::SelectTab(tab) => tab.label().into(),
            Self::Edit(field) => field.label_value(form, focused),
            Self::TogglePassword if form.show_password => "Hide password".into(),
            Self::TogglePassword => "Show password".into(),
            Self::SignIn => "Log in".into(),
            Self::Register => "Create account".into(),
            Self::Recover => "Send password reset email".into(),
            Self::Claim if form.claim => "Keep existing Campaign progress: On".into(),
            Self::Claim => "Keep existing Campaign progress: Off".into(),
            Self::Rename => "Save display name".into(),
            Self::SignOut => "Log out".into(),
            Self::Back if screen == Screen::Title => "Close".into(),
            Self::Back if identity.signed_in() => "Back to queue".into(),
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

    fn cursor(self, disabled: bool) -> SystemCursorIcon {
        if disabled {
            SystemCursorIcon::NotAllowed
        } else if matches!(self, Self::Edit(_)) {
            SystemCursorIcon::Text
        } else {
            SystemCursorIcon::Pointer
        }
    }

    fn motion_and_fill(self, selected: bool) -> (style::HoverMotion, Color) {
        match self {
            Self::SelectTab(_) => {
                let mut motion = style::HoverMotion::tab();
                motion.select(selected);
                (
                    motion,
                    if selected {
                        style::LOGIN_BLUE
                    } else {
                        style::CARD
                    },
                )
            }
            Self::Edit(_) => (style::HoverMotion::field(), style::CARD),
            Self::SignIn | Self::Register | Self::Recover => (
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
    #[cfg(test)] test_config: Option<Res<TestConfigError>>,
) {
    let screen = *screen.get();
    let signed_in = identity.signed_in();
    let config_error = provider_config_error(
        #[cfg(test)]
        test_config.as_deref(),
    );
    *form = Form {
        display_name: identity
            .profile()
            .map(|profile| profile.display_name.clone())
            .unwrap_or_default(),
        was_signed_in: signed_in,
        config_error: config_error.clone(),
        has_installation: existing_credential().is_ok_and(|credential| credential.is_some()),
        ..default()
    };
    let visible = panel_visible(&identity, &form, screen);
    form.was_visible = visible;
    commands
        .spawn((
            AccountPanel,
            style::FocusScope,
            style::ModalFocusScope,
            GlobalZIndex(28),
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
                AccountBackdrop,
                Button,
                style::SkipKeyboardNav,
                BackgroundColor(Color::srgba(0.02, 0.05, 0.08, 0.62)),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
            ));
            style::scroll_panel(
                root,
                Node {
                    width: Val::Percent(100.0),
                    max_width: Val::Px(490.0),
                    max_height: Val::Percent(100.0),
                    overflow: Overflow::scroll_y(),
                    padding: UiRect::all(Val::Px(20.0)),
                    border_radius: BorderRadius::all(Val::Px(14.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(7.0),
                    ..default()
                },
                (
                    ZIndex(1),
                    Pickable::default(),
                    BackgroundColor(style::PANEL),
                ),
                |panel| {
                    panel.spawn((
                        Text::default(),
                        Readout::Title,
                        style::heading(26.0),
                        TextColor(style::CREAM),
                    ));
                    panel
                        .spawn((
                            AccountTabRow,
                            Node {
                                column_gap: Val::Px(6.0),
                                margin: UiRect::bottom(Val::Px(2.0)),
                                display: if signed_in {
                                    Display::None
                                } else {
                                    Display::Flex
                                },
                                ..default()
                            },
                        ))
                        .with_children(|row| {
                            for tab in
                                [AccountTab::LogIn, AccountTab::Register, AccountTab::Recover]
                            {
                                let control = Control::SelectTab(tab);
                                let selected = form.tab == tab;
                                let disabled =
                                    control.is_disabled(&identity, config_error.as_deref());
                                let (motion, fill) = control.motion_and_fill(selected);
                                let mut button = row.spawn((
                                    control,
                                    Button,
                                    motion,
                                    EntityCursor::System(control.cursor(disabled)),
                                    Node {
                                        min_height: Val::Px(32.0),
                                        flex_grow: 1.0,
                                        padding: UiRect::horizontal(Val::Px(8.0)),
                                        border_radius: BorderRadius::all(Val::Px(8.0)),
                                        align_items: AlignItems::Center,
                                        justify_content: JustifyContent::Center,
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
                                    Text::new(control.label(&identity, &form, screen, false)),
                                    style::heading(14.0),
                                    TextColor(if disabled {
                                        style::DISABLED_TEXT
                                    } else {
                                        style::CREAM
                                    }),
                                ));
                            }
                        });
                    panel.spawn((
                        Text::default(),
                        Readout::Notice,
                        style::text(14.0),
                        TextColor(style::MUTED),
                        Node {
                            display: Display::None,
                            ..default()
                        },
                    ));
                    panel.spawn((
                        Text::new(STORE_UNAVAILABLE_NOTE),
                        Readout::StoreWarning,
                        style::text(13.0),
                        TextColor(style::PEACH),
                        Node {
                            display: if signed_in && identity.store_unavailable() {
                                Display::Flex
                            } else {
                                Display::None
                            },
                            ..default()
                        },
                    ));
                    for action in [
                        Control::Edit(Field::Email),
                        Control::Edit(Field::Password),
                        Control::Edit(Field::ConfirmPassword),
                        Control::TogglePassword,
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
                        let disabled = action.is_disabled(&identity, config_error.as_deref());
                        let is_edit = matches!(action, Control::Edit(_));
                        let (motion, fill) = action.motion_and_fill(false);
                        let mut button = panel.spawn((
                            action,
                            Button,
                            motion,
                            EntityCursor::System(action.cursor(disabled)),
                            Node {
                                min_height: Val::Px(if is_edit { 36.0 } else { 34.0 }),
                                padding: UiRect::horizontal(Val::Px(10.0)),
                                border: if is_edit {
                                    UiRect::all(Val::Px(1.5))
                                } else {
                                    UiRect::ZERO
                                },
                                border_radius: BorderRadius::all(Val::Px(8.0)),
                                align_items: AlignItems::Center,
                                justify_content: if matches!(
                                    action,
                                    Control::SignIn
                                        | Control::Register
                                        | Control::Recover
                                        | Control::SignOut
                                ) {
                                    JustifyContent::Center
                                } else {
                                    JustifyContent::FlexStart
                                },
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
                            BorderColor::all(if is_edit { style::RULE } else { Color::NONE }),
                        ));
                        if disabled {
                            button.insert(InteractionDisabled);
                        }
                        button.with_child((
                            Readout::Button,
                            Text::new(action.label(&identity, &form, screen, false)),
                            if matches!(
                                action,
                                Control::SignIn
                                    | Control::Register
                                    | Control::Recover
                                    | Control::SignOut
                            ) {
                                style::heading(15.0)
                            } else {
                                style::text(15.0)
                            },
                            TextColor(if disabled {
                                style::DISABLED_TEXT
                            } else {
                                style::CREAM
                            }),
                        ));
                    }
                },
            );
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
                    LogoutBackdrop,
                    Button,
                    style::SkipKeyboardNav,
                    BackgroundColor(Color::srgba(0.02, 0.05, 0.08, 0.65)),
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(0.0),
                        top: Val::Px(0.0),
                        width: Val::Percent(100.0),
                        height: Val::Percent(100.0),
                        ..default()
                    },
                ));
                root.spawn((
                    ZIndex(1),
                    Pickable::default(),
                    Node {
                        width: Val::Percent(100.0),
                        max_width: Val::Px(410.0),
                        padding: UiRect::all(Val::Px(22.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(14.0)),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(10.0),
                        ..default()
                    },
                    BackgroundColor(style::PANEL),
                    BorderColor::all(style::RULE),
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
    mut form: ResMut<Form>,
    screen: Res<State<Screen>>,
    transition: Res<ViewTransition>,
    mut next: ResMut<NextState<Screen>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    buttons: Query<(&LogoutControl, Ref<Pressed>)>,
    backdrop: Query<Ref<Pressed>, With<LogoutBackdrop>>,
) {
    if !identity.confirm_logout || transition.blocks_input() {
        return;
    }
    let mut choice = buttons
        .iter()
        .find(|(_, pressed)| pressed.is_added())
        .map(|(&control, _)| control);
    if choice.is_none() && backdrop.iter().any(|pressed| pressed.is_added()) {
        choice = Some(LogoutControl::Cancel);
    }
    if keys.just_pressed(KeyCode::Escape) {
        keys.clear_just_pressed(KeyCode::Escape);
        choice = Some(LogoutControl::Cancel);
    }
    match choice {
        Some(LogoutControl::Cancel) => {
            identity.confirm_logout = false;
        }
        Some(LogoutControl::Confirm) => {
            identity.sign_out();
            if *screen.get() == Screen::CampaignQueue {
                form.leaving_queue = true;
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
        Option<Ref<'static, Pressed>>,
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
    backdrop: Query<Ref<Pressed>, With<AccountBackdrop>>,
    fields: Query<&Control>,
    (mut focus, mut keys, mut events): (
        ResMut<InputFocus>,
        ResMut<ButtonInput<KeyCode>>,
        MessageReader<KeyboardInput>,
    ),
    #[cfg(test)] test_config: Option<Res<TestConfigError>>,
) {
    #[cfg(feature = "steam")]
    if !identity.can_add_standalone() {
        form.adding_standalone = false;
    }
    #[cfg(test)]
    if let Some(override_) = test_config.as_deref()
        && form.config_error != override_.0
    {
        form.config_error = override_.0.clone();
    }
    let signed_in = identity.signed_in();
    if signed_in && !form.was_signed_in {
        form.clear_passwords();
        if let Some(profile) = identity.profile() {
            form.display_name = profile.display_name.clone();
        }
        form.was_signed_in = true;
    } else if !signed_in && form.was_signed_in {
        form.display_name.clear();
        form.was_signed_in = false;
    }
    let current_screen = *screen.get();
    if current_screen != Screen::CampaignQueue {
        form.leaving_queue = false;
    }
    let visible = panel_visible(&identity, &form, current_screen);
    if visible && !form.was_visible {
        if let Some(profile) = identity.profile()
            && form.display_name.is_empty()
        {
            form.display_name = profile.display_name.clone();
        }
        form.was_visible = true;
    } else if !visible && form.was_visible {
        form.was_visible = false;
    }
    if !visible || transition.blocks_input() {
        events.clear();
        return;
    }
    let config_error = form.config_error.clone();
    let pressed = buttons.iter().find(|(_, control, pressed, disabled)| {
        !disabled
            && pressed.as_ref().is_some_and(|state| state.is_added())
            && control.shown(&identity, &form)
    });
    let mut action = pressed.map(|(entity, control, _, _)| {
        focus.set(entity, FocusCause::Pressed);
        *control
    });
    if action.is_none() && !identity.busy() && backdrop.iter().any(|pressed| pressed.is_added()) {
        action = Some(Control::Back);
    }
    let focused = focus
        .get()
        .and_then(|entity| fields.get(entity).ok())
        .copied();
    if keys.just_pressed(KeyCode::Escape) {
        keys.clear_just_pressed(KeyCode::Escape);
        action = Some(Control::Back);
    } else if keys.just_pressed(KeyCode::Enter) && action.is_none() {
        keys.clear_just_pressed(KeyCode::Enter);
        let focus_field = |target: Field, focus: &mut InputFocus| {
            if let Some((entity, _, _, _)) = buttons
                .iter()
                .find(|(_, control, _, disabled)| !disabled && **control == Control::Edit(target))
            {
                focus.set(entity, FocusCause::Navigated);
            }
        };
        action = match focused {
            Some(Control::Edit(Field::Email)) => {
                if !signed_in && form.tab == AccountTab::Recover {
                    Some(Control::Recover)
                } else {
                    focus_field(Field::Password, &mut focus);
                    None
                }
            }
            Some(Control::Edit(Field::Password)) => {
                if !signed_in && form.tab == AccountTab::Register {
                    focus_field(Field::ConfirmPassword, &mut focus);
                    None
                } else if form.editing_standalone(&identity) {
                    #[cfg(feature = "steam")]
                    {
                        Some(Control::SaveStandalone)
                    }
                    #[cfg(not(feature = "steam"))]
                    {
                        None
                    }
                } else {
                    Some(Control::SignIn)
                }
            }
            Some(Control::Edit(Field::ConfirmPassword)) => Some(Control::Register),
            Some(Control::Edit(Field::DisplayName)) => Some(Control::Rename),
            other => other,
        };
    }
    if let Some(Control::Edit(field)) = focused
        && Control::Edit(field).shown(&identity, &form)
        && !Control::Edit(field).is_disabled(&identity, config_error.as_deref())
    {
        let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
        let super_key = keys.pressed(KeyCode::SuperLeft) || keys.pressed(KeyCode::SuperRight);
        let paste_mod = ctrl || super_key;
        let value = field.value_mut(&mut form);
        for event in events
            .read()
            .filter(|event| event.state == ButtonState::Pressed)
        {
            if event.key_code == KeyCode::Backspace {
                if ctrl {
                    value.clear();
                } else {
                    value.pop();
                }
            } else if event.key_code == KeyCode::KeyU && ctrl {
                value.clear();
            } else if event.key_code == KeyCode::KeyV && paste_mod {
                if let Ok(text) =
                    arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text())
                {
                    append_input(value, &text);
                }
            } else if !paste_mod && let Some(text) = &event.text {
                append_input(value, text);
            }
        }
    } else {
        events.clear();
    }
    let Some(action) = action else { return };
    if !action.shown(&identity, &form) || action.is_disabled(&identity, config_error.as_deref()) {
        return;
    }
    match action {
        Control::SelectTab(tab) => {
            form.tab = tab;
            identity.notice.clear();
        }
        Control::TogglePassword => {
            form.show_password = !form.show_password;
        }
        Control::Back => {
            form.clear_passwords();
            #[cfg(feature = "steam")]
            {
                form.adding_standalone = false;
            }
            identity.close();
            if current_screen == Screen::CampaignQueue && !identity.signed_in() {
                next.set(Screen::Title);
            }
        }
        Control::Claim => form.claim = !form.claim,
        Control::SignIn => {
            if form.email.trim().is_empty() || form.password.is_empty() {
                identity.notice = "Enter your email and password.".into();
                return;
            }
            identity.start(Action::SignIn {
                email: form.email.clone(),
                password: form.password.clone(),
                claim: form.claim,
            });
        }
        Control::Register => {
            if form.email.trim().is_empty() || form.password.is_empty() {
                identity.notice = "Enter your email and password.".into();
                return;
            }
            if form.password != form.confirm_password {
                identity.notice = "Passwords do not match.".into();
                return;
            }
            identity.start(Action::Register {
                email: form.email.clone(),
                password: form.password.clone(),
                claim: form.claim,
            });
        }
        Control::Recover => {
            if form.email.trim().is_empty() {
                identity.notice = "Enter your email address.".into();
                return;
            }
            identity.start(Action::Recover {
                email: form.email.clone(),
            });
        }
        Control::Rename => identity.start(Action::Rename(form.display_name.clone())),
        Control::SignOut => {
            identity.close();
            identity.confirm_logout = true;
        }
        #[cfg(feature = "steam")]
        Control::SteamSignIn | Control::SteamCreate => {
            form.clear_passwords();
            identity.start(Action::SteamSignIn {
                create: matches!(action, Control::SteamCreate),
                claim: form.claim,
            });
        }
        #[cfg(feature = "steam")]
        Control::AddStandalone => {
            form.adding_standalone = true;
            form.email.clear();
            form.clear_passwords();
        }
        #[cfg(feature = "steam")]
        Control::SteamLink | Control::SaveStandalone => {
            if form.email.trim().is_empty() || form.password.is_empty() {
                identity.notice = "Enter your email and password.".into();
                return;
            }
            let email = form.email.clone();
            let password = form.password.clone();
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
        Control::Edit(_) => {}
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
        Entity,
        &'static Control,
        &'static Children,
        &'static mut Node,
        &'static mut BackgroundColor,
        &'static mut BorderColor,
        &'static mut EntityCursor,
        &'static mut style::HoverMotion,
        Has<InteractionDisabled>,
    ),
    (
        Without<AccountPanel>,
        Without<AccountTabRow>,
        Without<Readout>,
    ),
>;

type AccountPanelQuery<'w, 's> = Query<
    'w,
    's,
    &'static mut Node,
    (
        With<AccountPanel>,
        Without<AccountTabRow>,
        Without<Control>,
        Without<Readout>,
    ),
>;

type AccountTabRowQuery<'w, 's> = Query<
    'w,
    's,
    &'static mut Node,
    (
        With<AccountTabRow>,
        Without<AccountPanel>,
        Without<Control>,
        Without<Readout>,
    ),
>;

type AccountReadouts<'w, 's> = Query<
    'w,
    's,
    (
        &'static Readout,
        &'static mut Text,
        &'static mut TextColor,
        &'static mut Node,
    ),
    (
        Without<AccountPanel>,
        Without<AccountTabRow>,
        Without<Control>,
    ),
>;

pub(super) fn render(
    mut commands: Commands,
    identity: Res<Identity>,
    form: Res<Form>,
    screen: Res<State<Screen>>,
    focus: Res<InputFocus>,
    mut panel: AccountPanelQuery,
    mut tab_row: AccountTabRowQuery,
    mut controls: AccountControlStyle,
    mut readouts: AccountReadouts,
) {
    let Ok(mut panel) = panel.single_mut() else {
        return;
    };
    let current_screen = *screen.get();
    let visible = panel_visible(&identity, &form, current_screen);
    let panel_display = if visible {
        Display::Flex
    } else {
        Display::None
    };
    if panel.display != panel_display {
        panel.display = panel_display;
    }
    if !visible {
        return;
    }
    let signed_in = identity.signed_in();
    for mut row in &mut tab_row {
        let display = if signed_in {
            Display::None
        } else {
            Display::Flex
        };
        if row.display != display {
            row.display = display;
        }
    }
    let config_error = form.config_error.as_deref();
    let notice = if !identity.notice.is_empty() {
        identity.notice.clone()
    } else if !signed_in {
        config_error.unwrap_or_default().to_owned()
    } else {
        String::new()
    };
    let show_store_warning = signed_in && identity.store_unavailable();
    for (readout, mut text, _, mut node) in &mut readouts {
        match readout {
            Readout::Title => {
                text.set_if_neq(Text::new(identity.profile().map_or_else(
                    || form.tab.label().to_owned(),
                    |profile| profile.handle.clone(),
                )));
            }
            Readout::Notice => {
                let display = if notice.is_empty() {
                    Display::None
                } else {
                    Display::Flex
                };
                if node.display != display {
                    node.display = display;
                }
                text.set_if_neq(Text::new(notice.clone()));
            }
            Readout::StoreWarning => {
                let display = if show_store_warning {
                    Display::Flex
                } else {
                    Display::None
                };
                if node.display != display {
                    node.display = display;
                }
                text.set_if_neq(Text::new(STORE_UNAVAILABLE_NOTE));
            }
            Readout::Button => (),
        }
    }
    let focused_entity = focus.get();
    for (
        entity,
        &control,
        children,
        mut node,
        mut bg,
        mut border,
        mut cursor,
        mut motion,
        was_disabled,
    ) in &mut controls
    {
        let shown = control.shown(&identity, &form);
        let display = if shown { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
        let disabled = control.is_disabled(&identity, config_error);
        if disabled != was_disabled {
            if disabled {
                commands.entity(entity).insert(InteractionDisabled);
            } else {
                commands.entity(entity).remove::<InteractionDisabled>();
            }
        }
        let next_cursor = EntityCursor::System(control.cursor(disabled));
        if *cursor != next_cursor {
            *cursor = next_cursor;
        }
        let is_focused =
            matches!(control, Control::Edit(_)) && !disabled && focused_entity == Some(entity);
        match control {
            Control::SelectTab(tab) => {
                let selected = form.tab == tab;
                let selection_changed = motion.is_selected() != selected;
                if selection_changed {
                    motion.select(selected);
                }
                if disabled {
                    bg.set_if_neq(BackgroundColor(style::DISABLED_SURFACE));
                } else if was_disabled || selection_changed {
                    bg.set_if_neq(BackgroundColor(if selected {
                        style::LOGIN_BLUE
                    } else {
                        style::CARD
                    }));
                }
            }
            Control::Edit(_) => {
                let edge = if is_focused {
                    style::LOGIN_BLUE
                } else {
                    style::RULE
                };
                border.set_if_neq(BorderColor::all(edge));
                if disabled {
                    bg.set_if_neq(BackgroundColor(style::DISABLED_SURFACE));
                } else if was_disabled {
                    bg.set_if_neq(BackgroundColor(style::CARD));
                }
            }
            _ => {
                if disabled {
                    bg.set_if_neq(BackgroundColor(style::DISABLED_SURFACE));
                } else if was_disabled {
                    bg.set_if_neq(BackgroundColor(control.motion_and_fill(false).1));
                }
            }
        }
        if let Some(child) = children.first()
            && let Ok((_, mut text, mut color, _)) = readouts.get_mut(*child)
        {
            text.set_if_neq(Text::new(control.label(
                &identity,
                &form,
                current_screen,
                is_focused,
            )));
            color.set_if_neq(TextColor(if disabled {
                style::DISABLED_TEXT
            } else {
                style::CREAM
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{
        input::keyboard::{Key, KeyboardInput},
        state::app::StatesPlugin,
    };
    use crosswinds_protocol::accounts::{AccountSession, PlayerProfile};

    fn account_test_app(config_error: Option<String>) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_state::<Screen>()
            .init_resource::<ViewTransition>()
            .init_resource::<InputFocus>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<KeyboardInput>()
            .insert_resource(TestConfigError(config_error))
            .add_plugins(AccountUi);
        app.world_mut()
            .resource_mut::<NextState<Screen>>()
            .set(Screen::Title);
        app.update();
        app.update();
        app
    }

    fn find_control(app: &mut App, target: Control) -> Entity {
        app.world_mut()
            .query::<(Entity, &Control)>()
            .iter(app.world())
            .find(|(_, control)| **control == target)
            .unwrap()
            .0
    }

    fn click_control(app: &mut App, target: Control) {
        let entity = find_control(app, target);
        app.world_mut().entity_mut(entity).insert(Pressed);
        app.update();
        app.world_mut().entity_mut(entity).remove::<Pressed>();
        app.update();
    }

    fn type_text(app: &mut App, text: &str) {
        for ch in text.chars() {
            let s = ch.to_string();
            app.world_mut().write_message(KeyboardInput {
                key_code: KeyCode::Unidentified(bevy::input::keyboard::NativeKeyCode::Unidentified),
                logical_key: Key::Character(s.clone().into()),
                state: ButtonState::Pressed,
                text: Some(s.into()),
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }
        app.update();
    }

    fn press_key(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.world_mut().write_message(KeyboardInput {
            key_code: key,
            logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.update();
    }

    fn control_display(app: &mut App, target: Control) -> Display {
        let entity = find_control(app, target);
        app.world().get::<Node>(entity).unwrap().display
    }

    fn control_label(app: &mut App, target: Control) -> String {
        let entity = find_control(app, target);
        let child = app.world().get::<Children>(entity).unwrap()[0];
        app.world().get::<Text>(child).unwrap().0.clone()
    }

    #[test]
    fn password_display_masks_text_and_input_discards_control_characters() {
        let mut form = Form::default();
        append_input(&mut form.password, "one\n猫\t");
        assert_eq!(form.password, "one猫");
        assert_eq!(Field::Password.label_value(&form, false), "Password: ••••");
        assert_eq!(Field::Password.label_value(&form, true), "Password: ••••|");
        form.show_password = true;
        assert_eq!(Field::Password.label_value(&form, false), "Password: one猫");
        append_input(&mut form.password, &"x".repeat(256));
        assert_eq!(form.password.chars().count(), 256);
    }

    #[test]
    fn tabs_switch_visible_controls_and_register_validates_confirm_password() {
        let mut app = account_test_app(None);
        app.world_mut().resource_mut::<Identity>().open();
        app.update();

        // Default tab is LogIn: Email, Password, TogglePassword, SignIn shown; ConfirmPassword, Register, Recover hidden.
        assert_eq!(
            control_display(&mut app, Control::Edit(Field::Email)),
            Display::Flex
        );
        assert_eq!(
            control_display(&mut app, Control::Edit(Field::Password)),
            Display::Flex
        );
        assert_eq!(
            control_display(&mut app, Control::Edit(Field::ConfirmPassword)),
            Display::None
        );
        assert_eq!(
            control_display(&mut app, Control::TogglePassword),
            Display::Flex
        );
        assert_eq!(control_display(&mut app, Control::SignIn), Display::Flex);
        assert_eq!(control_display(&mut app, Control::Register), Display::None);
        assert_eq!(control_display(&mut app, Control::Recover), Display::None);

        // Switch to Register tab: ConfirmPassword and Register become visible.
        click_control(&mut app, Control::SelectTab(AccountTab::Register));
        assert_eq!(
            control_display(&mut app, Control::Edit(Field::ConfirmPassword)),
            Display::Flex
        );
        assert_eq!(control_display(&mut app, Control::Register), Display::Flex);
        assert_eq!(control_display(&mut app, Control::SignIn), Display::None);

        // Fill email, password, mismatched confirm password via Enter progression.
        click_control(&mut app, Control::Edit(Field::Email));
        let email_entity = find_control(&mut app, Control::Edit(Field::Email));
        assert_eq!(
            *app.world().get::<BorderColor>(email_entity).unwrap(),
            BorderColor::all(style::LOGIN_BLUE)
        );
        assert_eq!(
            *app.world().get::<EntityCursor>(email_entity).unwrap(),
            EntityCursor::System(SystemCursorIcon::Text)
        );
        type_text(&mut app, "hero@example.com");
        assert!(control_label(&mut app, Control::Edit(Field::Email)).ends_with('|'));

        // Enter on Email advances focus to Password.
        press_key(&mut app, KeyCode::Enter);
        let password_entity = find_control(&mut app, Control::Edit(Field::Password));
        assert_eq!(
            app.world().resource::<InputFocus>().get(),
            Some(password_entity)
        );
        type_text(&mut app, "secret123");

        // Enter on Password in Register tab advances focus to ConfirmPassword.
        press_key(&mut app, KeyCode::Enter);
        let confirm_entity = find_control(&mut app, Control::Edit(Field::ConfirmPassword));
        assert_eq!(
            app.world().resource::<InputFocus>().get(),
            Some(confirm_entity)
        );
        type_text(&mut app, "different");

        // Toggle password visibility shows plaintext for both password fields.
        assert_eq!(
            control_label(&mut app, Control::Edit(Field::Password)),
            "Password: •••••••••"
        );
        click_control(&mut app, Control::TogglePassword);
        assert_eq!(
            control_label(&mut app, Control::TogglePassword),
            "Hide password"
        );
        assert_eq!(
            control_label(&mut app, Control::Edit(Field::Password)),
            "Password: secret123"
        );
        assert_eq!(
            control_label(&mut app, Control::Edit(Field::ConfirmPassword)),
            "Confirm password: different"
        );

        // Submitting with mismatched passwords sets error notice and preserves typed passwords.
        click_control(&mut app, Control::Register);
        assert_eq!(
            app.world().resource::<Identity>().notice,
            "Passwords do not match."
        );
        assert!(!app.world().resource::<Identity>().busy());
        assert_eq!(app.world().resource::<Form>().password, "secret123");
        assert_eq!(app.world().resource::<Form>().confirm_password, "different");

        // Switch to Recover tab: only Email + Recover shown; notice cleared.
        click_control(&mut app, Control::SelectTab(AccountTab::Recover));
        assert!(app.world().resource::<Identity>().notice.is_empty());
        assert_eq!(
            control_display(&mut app, Control::Edit(Field::Email)),
            Display::Flex
        );
        assert_eq!(
            control_display(&mut app, Control::Edit(Field::Password)),
            Display::None
        );
        assert_eq!(
            control_display(&mut app, Control::Edit(Field::ConfirmPassword)),
            Display::None
        );
        assert_eq!(
            control_display(&mut app, Control::TogglePassword),
            Display::None
        );
        assert_eq!(control_display(&mut app, Control::Recover), Display::Flex);

        // Closing via Control::Back clears passwords and resets show_password.
        click_control(&mut app, Control::Back);
        assert!(!app.world().resource::<Identity>().opened);
        assert!(app.world().resource::<Form>().password.is_empty());
        assert!(app.world().resource::<Form>().confirm_password.is_empty());
        assert!(!app.world().resource::<Form>().show_password);
    }

    #[test]
    fn ctrl_u_and_ctrl_backspace_clear_focused_field_and_backdrop_dismisses_modal() {
        let mut app = account_test_app(None);
        app.world_mut().resource_mut::<Identity>().open();
        app.update();

        click_control(&mut app, Control::Edit(Field::Email));
        type_text(&mut app, "alpha@example.com");
        assert_eq!(app.world().resource::<Form>().email, "alpha@example.com");

        // Ctrl+U clears the field.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ControlLeft);
        press_key(&mut app, KeyCode::KeyU);
        assert!(app.world().resource::<Form>().email.is_empty());

        // Ctrl+Backspace also clears the field.
        type_text(&mut app, "beta@example.com");
        assert_eq!(app.world().resource::<Form>().email, "beta@example.com");
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ControlRight);
        press_key(&mut app, KeyCode::Backspace);
        assert!(app.world().resource::<Form>().email.is_empty());

        // Clicking backdrop dismisses the modal when not busy.
        let backdrop = app
            .world_mut()
            .query_filtered::<Entity, With<AccountBackdrop>>()
            .single(app.world())
            .unwrap();
        app.world_mut().entity_mut(backdrop).insert(Pressed);
        app.update();
        assert!(!app.world().resource::<Identity>().opened);
    }

    #[test]
    fn config_error_disables_fields_and_submit_buttons() {
        let mut app = account_test_app(Some(
            "Online services are unavailable in this build.".into(),
        ));
        app.world_mut().resource_mut::<Identity>().open();
        app.update();

        for control in [
            Control::Edit(Field::Email),
            Control::Edit(Field::Password),
            Control::TogglePassword,
            Control::SignIn,
        ] {
            let entity = find_control(&mut app, control);
            assert!(app.world().entity(entity).contains::<InteractionDisabled>());
            assert_eq!(
                *app.world().get::<EntityCursor>(entity).unwrap(),
                EntityCursor::System(SystemCursorIcon::NotAllowed)
            );
        }

        // Typing into a disabled field is ignored.
        let email = find_control(&mut app, Control::Edit(Field::Email));
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(email, FocusCause::Pressed);
        type_text(&mut app, "blocked@example.com");
        assert!(app.world().resource::<Form>().email.is_empty());
    }

    #[test]
    fn busy_identity_disables_controls_and_ignores_backdrop_dismiss() {
        let mut app = account_test_app(None);
        let mut identity = Identity::default().with_test_busy();
        identity.open();
        app.world_mut().insert_resource(identity);
        app.update();

        for control in [
            Control::Edit(Field::Email),
            Control::Edit(Field::Password),
            Control::SignIn,
            Control::SelectTab(AccountTab::Register),
        ] {
            let entity = find_control(&mut app, control);
            assert!(app.world().entity(entity).contains::<InteractionDisabled>());
            assert_eq!(
                *app.world().get::<EntityCursor>(entity).unwrap(),
                EntityCursor::System(SystemCursorIcon::NotAllowed)
            );
        }

        // Typing is ignored while busy.
        let email = find_control(&mut app, Control::Edit(Field::Email));
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(email, FocusCause::Pressed);
        type_text(&mut app, "busy@example.com");
        assert!(app.world().resource::<Form>().email.is_empty());

        // Clicking backdrop does NOT dismiss while busy.
        let backdrop = app
            .world_mut()
            .query_filtered::<Entity, With<AccountBackdrop>>()
            .single(app.world())
            .unwrap();
        app.world_mut().entity_mut(backdrop).insert(Pressed);
        app.update();
        assert!(app.world().resource::<Identity>().opened);
    }

    #[test]
    fn signed_in_account_modal_prepopulates_display_name_shows_store_note_and_confirms_logout() {
        let mut app = account_test_app(None);
        app.world_mut().resource_mut::<Identity>().open();
        app.update();

        // Type a password while signed out; it should be cleared automatically once sign-in succeeds.
        click_control(&mut app, Control::Edit(Field::Password));
        type_text(&mut app, "keep-until-signed-in");
        assert_eq!(
            app.world().resource::<Form>().password,
            "keep-until-signed-in"
        );

        app.world_mut().insert_resource(
            Identity::with_test_session(AccountSession {
                access_token: "token".into(),
                expires_at: "2027-01-20T00:00:00Z".into(),
                player: PlayerProfile::new("p1".into(), "Kestrel".into(), 42),
            })
            .with_store_unavailable(),
        );
        app.world_mut().resource_mut::<Identity>().open();
        app.update();
        app.update();

        assert!(app.world().resource::<Form>().password.is_empty());
        assert_eq!(app.world().resource::<Form>().display_name, "Kestrel");
        assert_eq!(
            control_display(&mut app, Control::Edit(Field::DisplayName)),
            Display::Flex
        );
        assert_eq!(
            app.world_mut()
                .query_filtered::<&Node, With<AccountTabRow>>()
                .single(app.world())
                .unwrap()
                .display,
            Display::None
        );

        // OS credential store warning is shown while signed in with an unavailable store.
        let store_warning = app
            .world_mut()
            .query::<(&Readout, &Text, &Node)>()
            .iter(app.world())
            .find(|(readout, _, _)| matches!(readout, Readout::StoreWarning))
            .map(|(_, text, node)| (text.0.clone(), node.display))
            .unwrap();
        assert_eq!(store_warning.1, Display::Flex);
        assert_eq!(store_warning.0, STORE_UNAVAILABLE_NOTE);

        // Open logout confirm and dismiss via backdrop click.
        click_control(&mut app, Control::SignOut);
        assert!(app.world().resource::<Identity>().confirm_logout);
        let logout_backdrop = app
            .world_mut()
            .query_filtered::<Entity, With<LogoutBackdrop>>()
            .single(app.world())
            .unwrap();
        app.world_mut().entity_mut(logout_backdrop).insert(Pressed);
        app.update();
        assert!(!app.world().resource::<Identity>().confirm_logout);
        assert!(app.world().resource::<Identity>().signed_in());

        // Re-open logout confirm and confirm -> instant local sign_out().
        app.world_mut().resource_mut::<Identity>().confirm_logout = true;
        app.update();
        let confirm = app
            .world_mut()
            .query::<(Entity, &LogoutControl)>()
            .iter(app.world())
            .find(|(_, c)| matches!(c, LogoutControl::Confirm))
            .unwrap()
            .0;
        app.world_mut().entity_mut(confirm).insert(Pressed);
        app.update();
        assert!(!app.world().resource::<Identity>().signed_in());
        assert!(!app.world().resource::<Identity>().confirm_logout);
        assert_eq!(
            app.world_mut()
                .query::<&LogoutConfirmOverlay>()
                .iter(app.world())
                .count(),
            0
        );
    }

    #[test]
    fn closing_modal_consumes_escape_and_enter_and_campaign_queue_logout_hides_login_panel() {
        let mut app = account_test_app(None);
        app.world_mut().resource_mut::<Identity>().open();
        app.update();

        // AccountPanel body is scrollable so short viewports never clip Register controls.
        assert!(
            app.world_mut()
                .query::<&crate::hero_picker::ScrollPanel>()
                .iter(app.world())
                .next()
                .is_some()
        );

        // Pressing Escape closes the modal and consumes KeyCode::Escape so downstream systems don't see it.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        assert!(!app.world().resource::<Identity>().opened);
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .just_pressed(KeyCode::Escape)
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();

        // Pressing Enter while Control::Back is focused closes the modal and consumes KeyCode::Enter.
        app.world_mut().resource_mut::<Identity>().open();
        app.update();
        let back = find_control(&mut app, Control::Back);
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(back, FocusCause::Navigated);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        assert!(!app.world().resource::<Identity>().opened);
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .just_pressed(KeyCode::Enter)
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();

        // Confirming logout on Screen::CampaignQueue keeps AccountPanel hidden during transition to Title.
        app.world_mut()
            .insert_resource(Identity::with_test_session(AccountSession {
                access_token: "token".into(),
                expires_at: "2027-01-20T00:00:00Z".into(),
                player: PlayerProfile::new("p1".into(), "Kestrel".into(), 42),
            }));
        app.world_mut()
            .resource_mut::<NextState<Screen>>()
            .set(Screen::CampaignQueue);
        app.update();
        app.update();
        app.world_mut().resource_mut::<Identity>().confirm_logout = true;
        app.update();
        let confirm = app
            .world_mut()
            .query::<(Entity, &LogoutControl)>()
            .iter(app.world())
            .find(|(_, c)| matches!(c, LogoutControl::Confirm))
            .unwrap()
            .0;
        app.world_mut().entity_mut(confirm).insert(Pressed);
        app.update();
        assert!(!app.world().resource::<Identity>().signed_in());
        assert_eq!(
            app.world_mut()
                .query_filtered::<&Node, With<AccountPanel>>()
                .single(app.world())
                .unwrap()
                .display,
            Display::None
        );
        assert_eq!(
            app.world_mut()
                .query::<&LogoutConfirmOverlay>()
                .iter(app.world())
                .count(),
            0
        );
    }

    #[test]
    fn unselected_tab_background_is_not_overwritten_every_frame() {
        let mut app = account_test_app(None);
        app.world_mut().resource_mut::<Identity>().open();
        app.update();

        let register_tab = find_control(&mut app, Control::SelectTab(AccountTab::Register));
        let hovered_fill = Color::srgb(0.22, 0.20, 0.30);
        app.world_mut()
            .entity_mut(register_tab)
            .insert(BackgroundColor(hovered_fill));
        app.update();

        // `render` must not clobber animate_hover's BackgroundColor when tab selection didn't change.
        assert_eq!(
            app.world().get::<BackgroundColor>(register_tab).unwrap().0,
            hovered_fill
        );
    }
}
