use bevy::{
    picking::{cursor::EntityCursor, hover::Hovered},
    prelude::*,
    text::FontSize,
    ui::{InteractionDisabled, Pressed},
    ui_widgets::Button,
    window::{CursorOptions, PrimaryWindow, SystemCursorIcon},
};
#[cfg(test)]
use crosswinds_sim::MatchCommand;
use crosswinds_sim::{HeroDefinition, HeroId, MatchOutcome, MatchState};

use crate::campaign_identity::{AuthStatus, Identity};
use crate::ui::tooltip::StaticTooltip;
use crate::view_transition::{ViewTransition, ViewTransitions};
use crate::{Game, PlayerInput, PreviousPositions, ShoulderLook, modal, positions, shoulder};
use crate::{campaign_account_ui, hero_picker, ui_style as style};

/// The displayed route, including pages inside settings and debug tools.
/// Set `NextState<Screen>` to navigate. The transition plugin applies it at blackout.
/// Use `set_if_different` for navigation and `set` to intentionally reset the current view.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, States)]
pub(crate) enum Screen {
    #[default]
    Loading,
    LoadFailed,
    Title,
    TitleSettings(SettingsTab),
    Heroes,
    CampaignQueue,
    Leaderboard(bool),
    Social,
    OnlineRoom,
    OnlineLoading,
    Playing,
    EscMenu,
    LeaveConfirm,
    MatchSettings(SettingsTab),
    Debug(DebugOrigin, DebugPage),
    Results,
    Exiting,
}

impl Screen {
    pub(crate) const TITLE_SETTINGS: Self = Self::TitleSettings(SettingsTab::Display);
    pub(crate) const MATCH_SETTINGS: Self = Self::MatchSettings(SettingsTab::Display);

    pub(crate) fn match_is_live(self) -> bool {
        matches!(
            self,
            Self::Playing
                | Self::EscMenu
                | Self::LeaveConfirm
                | Self::MatchSettings(_)
                | Self::Debug(DebugOrigin::Match, _)
                | Self::OnlineLoading
        )
    }
}

#[derive(Clone, Copy, Component, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) enum SettingsTab {
    #[default]
    Display,
    Controls,
    Aim,
    Audio,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum DebugOrigin {
    Title,
    Match,
    Results,
}

impl DebugOrigin {
    pub(crate) fn resume(self) -> Screen {
        match self {
            Self::Title => Screen::Title,
            Self::Match => Screen::Playing,
            Self::Results => Screen::Results,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub(crate) enum DebugPage {
    #[default]
    Home,
    History,
    Scripts,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct LiveMatch;

impl ComputedStates for LiveMatch {
    type SourceStates = Screen;
    const ALLOW_SAME_STATE_TRANSITIONS: bool = false;

    fn compute(screen: Screen) -> Option<Self> {
        screen.match_is_live().then_some(Self)
    }
}

#[derive(Clone, Copy, Component)]
enum Action {
    ToggleBotMatch,
    Heroes,
    ArenaHeroes,
    ArenaOnline,
    JoinPrivate,
    Online,
    LogIn,
    RetryRestore,
    Account,
    LogOut,
    Title,
    Play(HeroId),
    Try(HeroId),
    OpenEscMenu,
    Debug,
    Resume,
    Rematch,
    QueueAgain,
    Standings,
    Social,
    Settings,
    ExitCrosswinds,
    CancelLeave,
    ConfirmLeave,
}

impl Action {
    fn requires_login(self) -> bool {
        matches!(
            self,
            Self::ArenaOnline
                | Self::Online
                | Self::QueueAgain
                | Self::JoinPrivate
                | Self::Social
                | Self::Standings
        )
    }

    fn destination(self, screen: Screen) -> Screen {
        match self {
            Self::ToggleBotMatch
            | Self::LogIn
            | Self::RetryRestore
            | Self::Account
            | Self::LogOut => screen,
            Self::Heroes | Self::ArenaHeroes => Screen::Heroes,
            Self::JoinPrivate => Screen::OnlineRoom,
            Self::Online | Self::ArenaOnline => Screen::CampaignQueue,
            Self::QueueAgain => Screen::CampaignQueue,
            Self::Standings => Screen::Leaderboard(screen == Screen::Results),
            Self::Social => Screen::Social,
            Self::Title => Screen::Title,
            Self::Play(_) | Self::Try(_) | Self::Resume | Self::Rematch => Screen::Playing,
            Self::OpenEscMenu => Screen::EscMenu,
            Self::Debug => Screen::Debug(
                match screen {
                    Screen::Title => DebugOrigin::Title,
                    Screen::Results => DebugOrigin::Results,
                    _ => DebugOrigin::Match,
                },
                DebugPage::Home,
            ),
            Self::Settings if screen == Screen::EscMenu => Screen::MATCH_SETTINGS,
            Self::Settings => Screen::TITLE_SETTINGS,
            Self::ExitCrosswinds => Screen::Exiting,
            Self::CancelLeave => Screen::EscMenu,
            Self::ConfirmLeave => Screen::Title,
        }
    }
}

pub(crate) fn reset_bot_match(
    hero: HeroId,
    seed: crosswinds_sim::RandomSeed,
    game: &mut Game,
    look: &mut ShoulderLook,
    previous: &mut PreviousPositions,
) {
    game.0 = MatchState::new_with_seed(hero, seed);
    *look = ShoulderLook::for_spawn(game.0.hero.facing.to_array());
    *previous = positions(&game.0);
}

pub(crate) fn reset_arena_match(
    hero: HeroId,
    seed: crosswinds_sim::RandomSeed,
    game: &mut Game,
    look: &mut ShoulderLook,
    previous: &mut PreviousPositions,
) {
    game.0 = MatchState::arena_practice_with_seed(hero, seed.as_u64());
    *look = ShoulderLook::for_spawn(game.0.hero.facing.to_array());
    *previous = positions(&game.0);
}

const HERO_SHORTCUTS: [(KeyCode, &str); 9] = [
    (KeyCode::Digit1, "1"),
    (KeyCode::Digit2, "2"),
    (KeyCode::Digit3, "3"),
    (KeyCode::Digit4, "4"),
    (KeyCode::Digit5, "5"),
    (KeyCode::Digit6, "6"),
    (KeyCode::Digit7, "7"),
    (KeyCode::Digit8, "8"),
    (KeyCode::Digit9, "9"),
];

#[derive(Component)]
struct Overlay;

#[derive(Component)]
struct LoginLocked;

#[derive(Component)]
struct BotMatchChevron;

#[derive(Component)]
struct BotMatchSubmenu;

#[derive(Component)]
struct TitleAuthHeaderRow;

#[derive(Component)]
struct TitleContentRow;

#[derive(Component)]
struct TitleAuthBar;

#[derive(Clone, Copy, Component, Eq, PartialEq)]
enum TitleAuthSlot {
    Restoring,
    Offline,
    Login,
    SignedIn,
}

#[derive(Component)]
struct TitleAccountHandle;

#[derive(Default, Resource)]
struct BotMatchExpanded(bool);

#[derive(Default, Resource)]
struct LeaveRequest(Option<Action>);

#[derive(Default, Resource)]
struct LocalMatchRequest(Option<LocalMatch>);

#[derive(Default, Resource)]
struct ArenaSelection(bool);

enum LocalMatch {
    Play(HeroId),
    Arena(HeroId),
    Practice(HeroId),
    Rematch,
}

pub(crate) struct MatchMenu;

impl Plugin for MatchMenu {
    fn build(&self, app: &mut App) {
        app.init_state::<Screen>()
            .add_computed_state::<LiveMatch>()
            .add_plugins(ViewTransitions)
            .init_resource::<Identity>()
            .init_resource::<BotMatchExpanded>()
            .init_resource::<LeaveRequest>()
            .init_resource::<LocalMatchRequest>()
            .init_resource::<ArenaSelection>()
            .add_systems(
                StateTransition,
                start_local_match
                    .in_set(bevy::state::state::StateTransitionSystems::TransitionSchedules)
                    .run_if(resource_changed::<State<Screen>>),
            )
            .add_systems(OnExit(Screen::Playing), suspend_controls)
            .add_systems(
                Update,
                exit_crosswinds
                    .run_if(in_state(Screen::Exiting))
                    .run_if(crate::view_transition::accepts_input),
            )
            .add_systems(
                Update,
                menu_input
                    .after(campaign_account_ui::ModalInputSystems)
                    .run_if(crate::too_small::fits),
            )
            .add_systems(
                Update,
                sync_title_menu
                    .after(menu_input)
                    .run_if(in_state(Screen::Title)),
            )
            .add_systems(
                Update,
                sync_results_menu
                    .after(menu_input)
                    .run_if(in_state(Screen::Results)),
            );
        for screen in [
            Screen::Loading,
            Screen::LoadFailed,
            Screen::Title,
            Screen::Heroes,
            Screen::EscMenu,
            Screen::LeaveConfirm,
            Screen::Results,
        ] {
            app.add_systems(OnEnter(screen), show_menu)
                .add_systems(OnExit(screen), clear_menu);
        }
    }
}

fn show_menu(
    mut commands: Commands,
    screen: Res<State<Screen>>,
    game: Res<Game>,
    online: Option<Res<crate::net::Online>>,
    assets: Option<Res<AssetServer>>,
    leave: Res<LeaveRequest>,
    arena: Res<ArenaSelection>,
    bot_match: Res<BotMatchExpanded>,
    identity: Res<Identity>,
    social: Option<Res<crate::social::Social>>,
) {
    let mut actions = Vec::new();
    let (heading, detail) = match screen.get() {
        Screen::Loading => ("Crosswinds", "Loading maps"),
        Screen::LoadFailed => (
            "Crosswinds",
            "A game map could not load. Restart to try again.",
        ),
        Screen::Title => {
            actions.push((Action::ArenaOnline, "A", "Arena".into()));
            actions.push((Action::Online, "C", "Campaign".into()));
            actions.push((Action::ToggleBotMatch, "", "Bot Match".into()));
            actions.push((Action::JoinPrivate, "J", "Join private room".into()));
            actions.push((Action::Social, "", "Friends & Party".into()));
            actions.push((Action::Standings, "", "Leaderboard".into()));
            actions.push((Action::Settings, "S", "Settings".into()));
            actions.push((Action::ExitCrosswinds, "", "Exit Crosswinds".into()));
            ("Crosswinds", "Select game mode")
        }
        Screen::Heroes => {
            for (index, hero) in HeroDefinition::roster().iter().enumerate() {
                let shortcut = HERO_SHORTCUTS.get(index).map_or("", |&(_, label)| label);
                actions.push((Action::Play(hero.id), shortcut, hero.name.clone()));
                let name = hero
                    .name
                    .split_once(',')
                    .map_or(hero.name.as_str(), |(name, _)| name);
                if !arena.0 {
                    actions.push((Action::Try(hero.id), "", format!("Try {name}")));
                }
            }
            (
                "Choose a hero",
                if arena.0 {
                    "The Bellring · Arena practice"
                } else {
                    "Lead Tide on Gale Reach."
                },
            )
        }
        Screen::EscMenu => {
            actions.push((Action::Resume, "Esc", "Resume".into()));
            actions.push((Action::Settings, "S", "Settings".into()));
            actions.push((Action::Title, "", "Exit match".into()));
            actions.push((Action::ExitCrosswinds, "", "Exit Crosswinds".into()));
            ("Match menu", "Match is live")
        }
        Screen::LeaveConfirm => {
            let quitting = matches!(leave.0, Some(Action::ExitCrosswinds));
            actions.push((Action::CancelLeave, "Esc", "Stay in match".into()));
            actions.push((
                Action::ConfirmLeave,
                "",
                if quitting {
                    "Quit Crosswinds"
                } else {
                    "Leave match"
                }
                .into(),
            ));
            ("Leave this match?", "The other players will keep playing.")
        }
        Screen::TitleSettings(_) | Screen::MatchSettings(_) | Screen::Debug(..) => {
            return;
        }
        Screen::Results => {
            if online
                .as_ref()
                .is_some_and(|session| session.round.is_some())
            {
                if online.as_ref().is_some_and(|session| session.managed) {
                    actions.extend(managed_results_actions(
                        identity.signed_in(),
                        social
                            .as_deref()
                            .is_some_and(crate::social::Social::in_party),
                        online
                            .as_deref()
                            .and_then(crate::net::Online::managed_match_id)
                            .is_some(),
                    ));
                } else {
                    actions.push((Action::Rematch, "R", "Return to room".into()));
                }
                actions.push((Action::Title, "", "Exit match".into()));
            } else {
                actions.push((Action::Rematch, "R", "Play again".into()));
                actions.push((Action::Heroes, "H", "Hero select".into()));
            }
            match (game.0.outcome, game.0.arena_tickets()) {
                (MatchOutcome::TideVictory, Some(_)) => ("Tide wins", "Arena at The Bellring"),
                (MatchOutcome::GaleVictory, Some(_)) => ("Gale wins", "Arena at The Bellring"),
                (MatchOutcome::TideVictory, None) => ("Tide wins", "Gale's core has fallen."),
                (MatchOutcome::GaleVictory, None) => ("Gale wins", "Tide's core has fallen."),
                (MatchOutcome::InProgress, _) => return,
            }
        }
        Screen::Playing
        | Screen::Leaderboard(_)
        | Screen::Social
        | Screen::CampaignQueue
        | Screen::OnlineRoom
        | Screen::OnlineLoading
        | Screen::Exiting => {
            return;
        }
    };
    let home = *screen.get() == Screen::Title;
    let signed_in = identity.signed_in();
    let contents = |panel: &mut ChildSpawnerCommands| {
        let result = (*screen.get() == Screen::Results).then(|| {
            (
                &game.0,
                online.as_ref().and_then(|online| online.round.as_ref()),
            )
        });
        draw_menu(
            panel,
            heading,
            detail,
            actions,
            assets.as_deref(),
            result,
            home,
            signed_in,
            bot_match.0,
        );
    };
    if matches!(screen.get(), Screen::EscMenu | Screen::LeaveConfirm) {
        modal::spawn(&mut commands, Overlay, 430.0, contents);
        return;
    }
    let veil = if home || *screen.get() == Screen::Heroes {
        0.28
    } else if matches!(screen.get(), Screen::Loading | Screen::LoadFailed) {
        1.0
    } else {
        0.78
    };
    commands
        .spawn((
            Overlay,
            style::FocusScope,
            GlobalZIndex(20),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: if home {
                    FlexDirection::Column
                } else {
                    FlexDirection::Row
                },
                row_gap: if home { Val::Px(12.0) } else { Val::Px(0.0) },
                align_items: if home {
                    AlignItems::Stretch
                } else {
                    AlignItems::Center
                },
                justify_content: if home {
                    JustifyContent::FlexStart
                } else {
                    JustifyContent::Start
                },
                padding: UiRect::all(Val::Px(22.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.05, 0.08, veil)),
        ))
        .with_children(|root| {
            let panel_node = Node {
                width: Val::Percent(if home { 56.0 } else { 100.0 }),
                max_width: Val::Px(match screen.get() {
                    Screen::Heroes => 1200.0,
                    Screen::Results => 920.0,
                    _ => 430.0,
                }),
                max_height: Val::Percent(100.0),
                overflow: Overflow::scroll_y(),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(7.0),
                padding: UiRect::all(Val::Px(24.0)),
                border_radius: BorderRadius::all(Val::Px(20.0)),
                ..default()
            };
            if home {
                root.spawn((
                    TitleAuthHeaderRow,
                    Node {
                        width: Val::Percent(100.0),
                        flex_shrink: 0.0,
                        justify_content: JustifyContent::FlexEnd,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                ))
                .with_children(|header| {
                    spawn_title_auth_bar(header, &identity);
                });
                root.spawn((
                    TitleContentRow,
                    Node {
                        width: Val::Percent(100.0),
                        flex_grow: 1.0,
                        min_height: Val::Px(0.0),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::SpaceBetween,
                        column_gap: Val::Px(16.0),
                        ..default()
                    },
                ))
                .with_children(|row| {
                    style::scroll_panel(row, panel_node, BackgroundColor(style::PANEL), contents);
                    crate::social::home_friends(row);
                });
            } else {
                style::scroll_panel(root, panel_node, BackgroundColor(style::PANEL), contents);
            }
        });
}

fn managed_results_rematch_action(
    signed_in: bool,
    in_party: bool,
    has_managed_match_id: bool,
) -> Option<Action> {
    if !signed_in {
        return None;
    }
    if in_party {
        Some(Action::Social)
    } else if has_managed_match_id {
        Some(Action::QueueAgain)
    } else {
        None
    }
}

fn managed_results_actions(
    signed_in: bool,
    in_party: bool,
    has_managed_match_id: bool,
) -> Vec<(Action, &'static str, String)> {
    let mut actions = Vec::new();
    if signed_in {
        if in_party {
            actions.push((Action::Social, "R", "Return to party".into()));
        } else if has_managed_match_id {
            actions.push((Action::QueueAgain, "R", "Queue again".into()));
        }
        if has_managed_match_id {
            actions.push((Action::Standings, "", "View match".into()));
        }
    }
    actions
}

fn draw_menu(
    panel: &mut ChildSpawnerCommands,
    heading: &str,
    detail: &str,
    actions: Vec<(Action, &str, String)>,
    assets: Option<&AssetServer>,
    result: Option<(&MatchState, Option<&crate::net::Playback>)>,
    home: bool,
    signed_in: bool,
    bot_match_expanded: bool,
) {
    panel.spawn((
        Text::new(heading),
        style::heading(38.0),
        TextColor(style::CREAM),
    ));
    if !detail.is_empty() {
        panel.spawn((
            Text::new(detail),
            TextFont {
                font_size: FontSize::Px(15.0),
                ..default()
            },
            TextColor(style::MUTED),
            Node {
                margin: UiRect::bottom(Val::Px(7.0)),
                ..default()
            },
        ));
    }
    if let Some((game, round)) = result {
        if let Some(tickets) = game.arena_tickets() {
            panel.spawn((
                Text::new(format!("Tide {}   ·   {} Gale", tickets.tide, tickets.gale)),
                style::heading(23.0),
                TextColor(style::MINT),
            ));
        }
        crate::debrief::draw(panel, game, round);
        if actions
            .iter()
            .any(|(action, _, _)| matches!(action, Action::Standings))
        {
            panel.spawn((
                crate::ladder::ResultLabel,
                Text::new("Publishing match result…"),
                style::text(15.0),
                TextColor(style::MINT),
            ));
        }
    }
    if actions
        .iter()
        .any(|(action, _, _)| matches!(action, Action::Play(_)))
    {
        panel
            .spawn(hero_picker::card_grid())
            .with_children(|cards| {
                for (action, key, _) in &actions {
                    if let Action::Play(id) = action
                        && let Some(hero) =
                            HeroDefinition::roster().iter().find(|hero| hero.id == *id)
                    {
                        hero_picker::card(cards, hero, assets, *action, key);
                    }
                }
            });
    }
    let (practice, actions): (Vec<_>, Vec<_>) = actions
        .into_iter()
        .filter(|(action, _, _)| !matches!(action, Action::Play(_)))
        .partition(|(action, _, _)| matches!(action, Action::Try(_)));
    if !practice.is_empty() {
        panel.spawn(hero_picker::list()).with_children(|row| {
            for (action, key, label) in practice {
                menu_button(row, action, key, label, false);
            }
        });
    }
    for (action, key, label) in actions {
        if matches!(action, Action::ToggleBotMatch) {
            bot_match_group(panel, label, bot_match_expanded);
        } else {
            let locked = home && action.requires_login() && !signed_in;
            menu_button(panel, action, key, label, locked);
        }
    }
}

fn bot_match_group(panel: &mut ChildSpawnerCommands, label: String, expanded: bool) {
    panel
        .spawn((
            Button,
            style::HoverMotion::button(true),
            EntityCursor::System(SystemCursorIcon::Pointer),
            Action::ToggleBotMatch,
            Node {
                min_height: Val::Px(35.0),
                padding: UiRect::horizontal(Val::Px(11.0)),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                border_radius: BorderRadius::all(Val::Px(8.0)),
                ..default()
            },
            BackgroundColor(style::control_color(true, false)),
        ))
        .with_children(|row| {
            row.spawn((
                Text::new(label),
                TextColor(style::INK),
                TextFont {
                    font_size: FontSize::Px(17.0),
                    ..default()
                },
            ));
            row.spawn((
                BotMatchChevron,
                UiTransform {
                    rotation: if expanded {
                        Rot2::FRAC_PI_2
                    } else {
                        Rot2::IDENTITY
                    },
                    ..default()
                },
                Text::new("›"),
                style::heading(20.0),
                TextColor(style::INK),
            ));
        });
    panel
        .spawn((
            BotMatchSubmenu,
            Node {
                display: if expanded {
                    Display::Flex
                } else {
                    Display::None
                },
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(5.0),
                padding: UiRect::left(Val::Px(18.0)),
                ..default()
            },
        ))
        .with_children(|sub| {
            menu_button(sub, Action::ArenaHeroes, "", "Arena".into(), false);
            menu_button(sub, Action::Heroes, "Enter", "Campaign".into(), false);
        });
}

fn spawn_title_auth_bar(header: &mut ChildSpawnerCommands, identity: &Identity) {
    let status = identity.status();
    let handle = identity.profile().map(|profile| profile.handle.as_str());
    header
        .spawn((
            TitleAuthBar,
            BackgroundColor(style::PANEL.with_alpha(0.94)),
            BorderColor::all(style::RULE),
            Node {
                padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                column_gap: Val::Px(8.0),
                align_items: AlignItems::Center,
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(12.0)),
                ..default()
            },
        ))
        .with_children(|bar| {
            bar.spawn((
                TitleAuthSlot::Restoring,
                BackgroundColor(style::SURFACE),
                Node {
                    display: if status == AuthStatus::Restoring {
                        Display::Flex
                    } else {
                        Display::None
                    },
                    min_height: Val::Px(34.0),
                    padding: UiRect::horizontal(Val::Px(12.0)),
                    align_items: AlignItems::Center,
                    border_radius: BorderRadius::all(Val::Px(8.0)),
                    ..default()
                },
            ))
            .with_child((
                Text::new("Checking session…"),
                style::text(14.0),
                TextColor(style::MUTED),
            ));

            bar.spawn((
                TitleAuthSlot::Offline,
                Node {
                    display: if status == AuthStatus::Offline {
                        Display::Flex
                    } else {
                        Display::None
                    },
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(7.0),
                    ..default()
                },
            ))
            .with_children(|slot| {
                slot.spawn((
                    BackgroundColor(style::CARD),
                    BorderColor::all(style::PEACH),
                    Node {
                        min_height: Val::Px(34.0),
                        padding: UiRect::horizontal(Val::Px(10.0)),
                        align_items: AlignItems::Center,
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(8.0)),
                        ..default()
                    },
                ))
                .with_child((
                    Text::new("Offline"),
                    style::heading(13.0),
                    TextColor(style::PEACH),
                ));
                slot.spawn((
                    Button,
                    style::HoverMotion::button(false),
                    EntityCursor::System(SystemCursorIcon::Pointer),
                    Action::RetryRestore,
                    BackgroundColor(style::SURFACE),
                    Node {
                        min_height: Val::Px(34.0),
                        padding: UiRect::horizontal(Val::Px(12.0)),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        border_radius: BorderRadius::all(Val::Px(8.0)),
                        ..default()
                    },
                ))
                .with_child((
                    Text::new("Retry"),
                    style::heading(14.0),
                    TextColor(style::CREAM),
                ));
            });

            bar.spawn((
                TitleAuthSlot::Login,
                Node {
                    display: if matches!(status, AuthStatus::SignedOut | AuthStatus::Offline) {
                        Display::Flex
                    } else {
                        Display::None
                    },
                    align_items: AlignItems::Center,
                    ..default()
                },
            ))
            .with_children(|slot| {
                slot.spawn((
                    Button,
                    style::HoverMotion::tinted(style::LOGIN_BLUE, style::LOGIN_BLUE_HOVER),
                    EntityCursor::System(SystemCursorIcon::Pointer),
                    Action::LogIn,
                    Node {
                        min_height: Val::Px(34.0),
                        padding: UiRect::horizontal(Val::Px(14.0)),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        border_radius: BorderRadius::all(Val::Px(8.0)),
                        ..default()
                    },
                    BackgroundColor(style::LOGIN_BLUE),
                ))
                .with_child((
                    Text::new("Log in"),
                    style::heading(15.0),
                    TextColor(style::CREAM),
                ));
            });

            bar.spawn((
                TitleAuthSlot::SignedIn,
                Node {
                    display: if status == AuthStatus::SignedIn {
                        Display::Flex
                    } else {
                        Display::None
                    },
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(7.0),
                    ..default()
                },
            ))
            .with_children(|slot| {
                slot.spawn((
                    Button,
                    style::HoverMotion::button(false),
                    EntityCursor::System(SystemCursorIcon::Pointer),
                    Action::Account,
                    Node {
                        min_height: Val::Px(34.0),
                        padding: UiRect::horizontal(Val::Px(12.0)),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        border_radius: BorderRadius::all(Val::Px(8.0)),
                        ..default()
                    },
                    BackgroundColor(style::SURFACE),
                ))
                .with_child((
                    TitleAccountHandle,
                    Text::new(handle.unwrap_or("Account")),
                    style::text(14.0),
                    TextColor(style::CREAM),
                ));
                slot.spawn((
                    Button,
                    style::HoverMotion::tinted(style::LOGOUT_RED, style::LOGOUT_RED_HOVER),
                    EntityCursor::System(SystemCursorIcon::Pointer),
                    Action::LogOut,
                    Node {
                        min_height: Val::Px(34.0),
                        padding: UiRect::horizontal(Val::Px(14.0)),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        border_radius: BorderRadius::all(Val::Px(8.0)),
                        ..default()
                    },
                    BackgroundColor(style::LOGOUT_RED),
                ))
                .with_child((
                    Text::new("Log out"),
                    style::heading(15.0),
                    TextColor(style::CREAM),
                ));
            });
        });
}

fn menu_button(
    panel: &mut ChildSpawnerCommands,
    action: Action,
    key: &str,
    label: String,
    locked: bool,
) {
    let primary = matches!(
        action,
        Action::Resume | Action::QueueAgain | Action::Rematch | Action::CancelLeave
    );
    let ink = if locked {
        style::DISABLED_TEXT
    } else if primary {
        style::INK
    } else {
        style::CREAM
    };
    let mut button = panel.spawn((
        Button,
        style::HoverMotion::button(primary),
        EntityCursor::System(if locked {
            SystemCursorIcon::NotAllowed
        } else {
            SystemCursorIcon::Pointer
        }),
        action,
        Node {
            min_height: Val::Px(35.0),
            flex_grow: if matches!(action, Action::Try(_)) {
                1.0
            } else {
                0.0
            },
            padding: UiRect::horizontal(Val::Px(11.0)),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            border_radius: BorderRadius::all(Val::Px(8.0)),
            ..default()
        },
        BackgroundColor(if locked {
            style::DISABLED_SURFACE
        } else {
            style::control_color(primary, false)
        }),
    ));
    if locked {
        button.insert((
            InteractionDisabled,
            LoginLocked,
            StaticTooltip::text("Please log in"),
        ));
    }
    button.with_children(|row| {
        row.spawn((
            Text::new(label),
            TextColor(ink),
            TextFont {
                font_size: FontSize::Px(17.0),
                ..default()
            },
        ));
        if !key.is_empty() {
            row.spawn((
                Text::new(key),
                TextFont {
                    font_size: FontSize::Px(14.0),
                    ..default()
                },
                TextColor(ink),
            ));
        }
    });
}

fn clear_menu(mut commands: Commands, roots: Query<Entity, With<Overlay>>) {
    for root in &roots {
        commands.entity(root).despawn();
    }
}

fn suspend_controls(
    mut look: ResMut<ShoulderLook>,
    mut input: ResMut<PlayerInput>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    look.captured = false;
    look.cursor_mode = crate::hud_input::CursorMode::Menu;
    *input = PlayerInput::default();
    if let Ok(mut cursor) = cursor.single_mut() {
        shoulder::set_cursor_capture(&mut cursor, false);
    }
}

type MenuButtons<'w, 's> = Query<
    'w,
    's,
    (
        &'static Hovered,
        Option<Ref<'static, Pressed>>,
        &'static Action,
        Option<&'static mut BorderColor>,
        Has<InteractionDisabled>,
    ),
>;

fn menu_input(
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<State<Screen>>,
    (mut next, transition, mut leave): (
        ResMut<NextState<Screen>>,
        Res<ViewTransition>,
        ResMut<LeaveRequest>,
    ),
    (mut local_match, mut arena, mut bot_match, mut identity): (
        ResMut<LocalMatchRequest>,
        ResMut<ArenaSelection>,
        ResMut<BotMatchExpanded>,
        ResMut<Identity>,
    ),
    mut buttons: MenuButtons,
    (mut online, mut queue, social, signals): (
        Option<ResMut<crate::net::Online>>,
        Option<ResMut<crate::campaign_queue::Queue>>,
        Option<Res<crate::social::Social>>,
        Option<Res<crate::team_hud::TeamSignals>>,
    ),
) {
    if transition.blocks_input() || campaign_account_ui::modal_open(&identity, *screen.get()) {
        return;
    }
    let mut click = None;
    for (hovered, pressed, &action, border, disabled) in &mut buttons {
        if disabled {
            continue;
        }
        let active = hovered.get() || pressed.is_some();
        if let Some(mut border) = border {
            border.set_if_neq(BorderColor::all(if active {
                style::PINK
            } else {
                style::RULE
            }));
        }
        if pressed.is_some_and(|state| state.is_added()) {
            click = Some(action);
        }
    }
    let action = click.or_else(|| {
        if *screen.get() == Screen::Title && bot_match.0 {
            if keys.just_pressed(KeyCode::Digit1) {
                return Some(Action::ArenaHeroes);
            }
            if keys.just_pressed(KeyCode::Digit2) {
                return Some(Action::Heroes);
            }
        }
        if *screen.get() == Screen::Playing
            && keys.just_pressed(KeyCode::Escape)
            && signals
                .as_deref()
                .is_some_and(crate::team_hud::TeamSignals::vgs_open)
        {
            return None;
        }
        keyboard_action(*screen.get(), &keys)
    });
    let Some(mut action) = action else {
        return;
    };
    if matches!(*screen.get(), Screen::Title | Screen::Results)
        && action.requires_login()
        && !identity.signed_in()
    {
        return;
    }
    match action {
        Action::ToggleBotMatch => {
            bot_match.0 = !bot_match.0;
            return;
        }
        Action::LogIn | Action::Account => {
            identity.open();
            return;
        }
        Action::RetryRestore => {
            identity.retry_restore();
            return;
        }
        Action::LogOut => {
            if identity.signed_in() {
                identity.confirm_logout = true;
            }
            return;
        }
        _ => {}
    }
    let managed_result = *screen.get() == Screen::Results
        && online
            .as_ref()
            .is_some_and(|session| session.managed && session.round.is_some());
    if managed_result && matches!(action, Action::Rematch) {
        let Some(next_action) = managed_results_rematch_action(
            identity.signed_in(),
            social
                .as_deref()
                .is_some_and(crate::social::Social::in_party),
            online
                .as_deref()
                .and_then(crate::net::Online::managed_match_id)
                .is_some(),
        ) else {
            return;
        };
        action = next_action;
    }
    if needs_leave_confirmation(
        *screen.get(),
        online
            .as_ref()
            .is_some_and(|session| session.round.is_some()),
        action,
    ) {
        leave.0 = Some(if matches!(action, Action::ExitCrosswinds) {
            action
        } else {
            Action::Title
        });
        next.set_if_different(Screen::LeaveConfirm);
        return;
    }
    if matches!(action, Action::ConfirmLeave) {
        action = leave.0.take().unwrap_or(Action::CancelLeave);
    } else if matches!(action, Action::CancelLeave) {
        leave.0 = None;
    }
    match action {
        Action::Heroes if *screen.get() == Screen::Title => arena.0 = false,
        Action::ArenaHeroes => arena.0 = true,
        Action::Play(hero) => {
            mode_selected(if arena.0 { "arena" } else { "bots" }, "menu");
            local_match.0 = Some(if arena.0 {
                LocalMatch::Arena(hero)
            } else {
                LocalMatch::Play(hero)
            });
        }
        Action::Try(hero) => {
            mode_selected("practice", "menu");
            local_match.0 = Some(LocalMatch::Practice(hero));
        }
        Action::Online | Action::ArenaOnline => {
            let mode = if matches!(action, Action::ArenaOnline) {
                crosswinds_protocol::RoomMode::Arena
            } else {
                crosswinds_protocol::RoomMode::Campaign
            };
            if let Some(queue) = &mut queue {
                queue.select_mode(mode);
            }
            mode_selected(
                if matches!(action, Action::ArenaOnline) {
                    "arena"
                } else {
                    "campaign"
                },
                "menu",
            );
        }
        Action::Title | Action::QueueAgain | Action::Social => {
            if matches!(action, Action::QueueAgain) {
                mode_selected("campaign", "menu");
            }
            if let Some(session) = &mut online
                && session.round.is_some()
            {
                if managed_result && let Some(queue) = &mut queue {
                    queue.finish_assignment(matches!(action, Action::QueueAgain));
                }
                session.leave();
            }
        }
        Action::Rematch | Action::Heroes
            if *screen.get() == Screen::Results
                && online
                    .as_ref()
                    .is_some_and(|session| session.round.is_some()) =>
        {
            if let Some(session) = &mut online
                && !session.managed
            {
                session
                    .outgoing
                    .push(crosswinds_protocol::ClientRoomMessage::ReturnToRoom);
            }
            return;
        }
        Action::Rematch => local_match.0 = Some(LocalMatch::Rematch),
        _ => {}
    }
    next.set_if_different(action.destination(*screen.get()));
}

type TitleActionButtons<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Action,
        Has<LoginLocked>,
        &'static Children,
        &'static mut BackgroundColor,
        &'static mut EntityCursor,
    ),
>;

fn sync_title_menu(
    mut commands: Commands,
    identity: Res<Identity>,
    bot_match: Res<BotMatchExpanded>,
    mut buttons: TitleActionButtons,
    mut texts: Query<&mut TextColor>,
    mut submenu: Query<&mut Node, (With<BotMatchSubmenu>, Without<TitleAuthSlot>)>,
    mut chevron: Query<&mut UiTransform, With<BotMatchChevron>>,
    mut auth_slots: Query<(&TitleAuthSlot, &mut Node), Without<BotMatchSubmenu>>,
    mut handle_label: Query<&mut Text, With<TitleAccountHandle>>,
) {
    let signed_in = identity.signed_in();
    let status = identity.status();
    for (entity, action, was_locked, children, mut bg, mut cursor) in &mut buttons {
        if !action.requires_login() {
            continue;
        }
        let locked = !signed_in;
        if locked != was_locked {
            if locked {
                commands.entity(entity).insert((
                    InteractionDisabled,
                    LoginLocked,
                    StaticTooltip::text("Please log in"),
                ));
                bg.set_if_neq(BackgroundColor(style::DISABLED_SURFACE));
                *cursor = EntityCursor::System(SystemCursorIcon::NotAllowed);
                for &child in children {
                    if let Ok(mut color) = texts.get_mut(child) {
                        color.set_if_neq(TextColor(style::DISABLED_TEXT));
                    }
                }
            } else {
                commands
                    .entity(entity)
                    .remove::<(InteractionDisabled, LoginLocked, StaticTooltip)>();
                bg.set_if_neq(BackgroundColor(style::SURFACE));
                *cursor = EntityCursor::System(SystemCursorIcon::Pointer);
                for &child in children {
                    if let Ok(mut color) = texts.get_mut(child) {
                        color.set_if_neq(TextColor(style::CREAM));
                    }
                }
            }
        }
    }
    let sub_display = if bot_match.0 {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in &mut submenu {
        if node.display != sub_display {
            node.display = sub_display;
        }
    }
    let rotation = if bot_match.0 {
        Rot2::FRAC_PI_2
    } else {
        Rot2::IDENTITY
    };
    for mut transform in &mut chevron {
        if transform.rotation != rotation {
            transform.rotation = rotation;
        }
    }
    for (&slot, mut node) in &mut auth_slots {
        let shown = match slot {
            TitleAuthSlot::Restoring => status == AuthStatus::Restoring,
            TitleAuthSlot::Offline => status == AuthStatus::Offline,
            TitleAuthSlot::Login => matches!(status, AuthStatus::SignedOut | AuthStatus::Offline),
            TitleAuthSlot::SignedIn => status == AuthStatus::SignedIn,
        };
        let display = if shown { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
    if let Some(profile) = identity.profile() {
        for mut text in &mut handle_label {
            text.set_if_neq(Text::new(profile.handle.clone()));
        }
    }
}

fn sync_results_menu(
    mut commands: Commands,
    identity: Res<Identity>,
    mut buttons: TitleActionButtons,
    mut texts: Query<&mut TextColor>,
) {
    let signed_in = identity.signed_in();
    for (entity, action, was_locked, children, mut bg, mut cursor) in &mut buttons {
        if !action.requires_login() {
            continue;
        }
        let locked = !signed_in;
        if locked != was_locked {
            if locked {
                commands.entity(entity).insert((
                    InteractionDisabled,
                    LoginLocked,
                    StaticTooltip::text("Please log in"),
                ));
                bg.set_if_neq(BackgroundColor(style::DISABLED_SURFACE));
                *cursor = EntityCursor::System(SystemCursorIcon::NotAllowed);
                for &child in children {
                    if let Ok(mut color) = texts.get_mut(child) {
                        color.set_if_neq(TextColor(style::DISABLED_TEXT));
                    }
                }
            } else {
                commands
                    .entity(entity)
                    .remove::<(InteractionDisabled, LoginLocked, StaticTooltip)>();
                let primary = matches!(action, Action::QueueAgain);
                bg.set_if_neq(BackgroundColor(style::control_color(primary, false)));
                *cursor = EntityCursor::System(SystemCursorIcon::Pointer);
                let ink = if primary { style::INK } else { style::CREAM };
                for &child in children {
                    if let Ok(mut color) = texts.get_mut(child) {
                        color.set_if_neq(TextColor(ink));
                    }
                }
            }
        }
    }
}

pub(crate) fn mode_selected(mode: &'static str, source: &'static str) {
    let operation = gotel::process::Span::start("game.mode_selected");
    operation.attribute("game.mode", mode);
    operation.attribute("game.selection_source", source);
    operation.finish("selected", None);
}

pub(crate) fn local_game_started(
    mode: &'static str,
    seed_source: crosswinds_sim::RandomSeedSource,
) {
    let operation = gotel::process::Span::start("game.started");
    operation.attribute("game.mode", mode);
    operation.attribute("random.seed_source", seed_source.as_str());
    operation.finish("started", None);
}

// Swap the match data with the route, before its enter systems warm up the new scene.
fn start_local_match(
    screen: Res<State<Screen>>,
    mut request: ResMut<LocalMatchRequest>,
    mut game: ResMut<Game>,
    mut look: ResMut<ShoulderLook>,
    mut previous: ResMut<PreviousPositions>,
    practice: Option<ResMut<crate::practice::PracticeSession>>,
    random_seed: Option<Res<crate::RandomSeedConfig>>,
) {
    let Some(request) = request
        .0
        .take()
        .filter(|_| *screen.get() == Screen::Playing)
    else {
        return;
    };
    let (seed, seed_source) = random_seed
        .as_deref()
        .copied()
        .unwrap_or_default()
        .resolve();
    match request {
        LocalMatch::Play(hero) => {
            reset_bot_match(hero, seed, &mut game, &mut look, &mut previous);
            local_game_started("bots", seed_source);
            return;
        }
        LocalMatch::Arena(hero) => {
            reset_arena_match(hero, seed, &mut game, &mut look, &mut previous);
            local_game_started("arena", seed_source);
            return;
        }
        LocalMatch::Practice(hero) => {
            if let Some(mut practice) = practice {
                practice.begin(hero, seed, &mut game);
                local_game_started("practice", seed_source);
            }
        }
        LocalMatch::Rematch => {
            game.0.rematch_with_seed(seed);
        }
    }
    *look = ShoulderLook::for_spawn(game.0.hero.facing.to_array());
    *previous = positions(&game.0);
}

fn exit_crosswinds(mut exit: MessageWriter<AppExit>) {
    exit.write(AppExit::Success);
}

fn needs_leave_confirmation(screen: Screen, connected: bool, action: Action) -> bool {
    connected
        && screen == Screen::EscMenu
        && matches!(
            action,
            Action::Title | Action::Heroes | Action::ExitCrosswinds
        )
}

fn keyboard_action(screen: Screen, keys: &ButtonInput<KeyCode>) -> Option<Action> {
    action_for_key(screen, |key| keys.just_pressed(key))
}

pub(crate) fn keyboard_destination(screen: Screen, key: KeyCode) -> Screen {
    if let Screen::Debug(origin, page) = screen {
        return match (page, key) {
            (_, KeyCode::Backquote) | (DebugPage::Home, KeyCode::Escape) => origin.resume(),
            (_, KeyCode::Escape) => Screen::Debug(origin, DebugPage::Home),
            (DebugPage::Home, KeyCode::KeyH) => Screen::Debug(origin, DebugPage::History),
            (DebugPage::Home, KeyCode::KeyR) => Screen::Debug(origin, DebugPage::Scripts),
            _ => screen,
        };
    }
    action_for_key(screen, |candidate| candidate == key)
        .map_or(screen, |action| action.destination(screen))
}

fn action_for_key(screen: Screen, pressed: impl Fn(KeyCode) -> bool) -> Option<Action> {
    match screen {
        Screen::Title | Screen::Playing | Screen::Results
            if cfg!(debug_assertions) && pressed(KeyCode::Backquote) =>
        {
            Some(Action::Debug)
        }
        Screen::Title | Screen::EscMenu if pressed(KeyCode::KeyS) => Some(Action::Settings),
        Screen::Title if pressed(KeyCode::KeyB) => Some(Action::ToggleBotMatch),
        Screen::Title if pressed(KeyCode::KeyC) => Some(Action::Online),
        Screen::Title if pressed(KeyCode::KeyA) => Some(Action::ArenaOnline),
        Screen::Title if pressed(KeyCode::KeyJ) => Some(Action::JoinPrivate),
        Screen::Title => pressed(KeyCode::Enter).then_some(Action::Heroes),
        Screen::Loading
        | Screen::LoadFailed
        | Screen::TitleSettings(_)
        | Screen::MatchSettings(_)
        | Screen::Leaderboard(_)
        | Screen::Social
        | Screen::CampaignQueue
        | Screen::Debug(..)
        | Screen::OnlineRoom
        | Screen::OnlineLoading
        | Screen::Exiting => None,
        Screen::Heroes if pressed(KeyCode::Escape) => Some(Action::Title),
        Screen::Heroes => HERO_SHORTCUTS
            .into_iter()
            .zip(HeroDefinition::roster())
            .find_map(|((key, _), hero)| pressed(key).then_some(Action::Play(hero.id))),
        Screen::Playing => pressed(KeyCode::Escape).then_some(Action::OpenEscMenu),
        Screen::EscMenu if pressed(KeyCode::Escape) => Some(Action::Resume),
        Screen::LeaveConfirm => pressed(KeyCode::Escape).then_some(Action::CancelLeave),
        Screen::Results if pressed(KeyCode::KeyR) => Some(Action::Rematch),
        Screen::EscMenu | Screen::Results => pressed(KeyCode::KeyH).then_some(Action::Heroes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;

    #[test]
    fn play_shortcuts_are_inactive_during_startup() {
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::Enter);
        keys.press(KeyCode::Digit1);
        assert!(keyboard_action(Screen::Loading, &keys).is_none());
        assert!(keyboard_action(Screen::LoadFailed, &keys).is_none());
        assert!(matches!(
            keyboard_action(Screen::Title, &keys),
            Some(Action::Heroes)
        ));
        assert_eq!(
            keyboard_destination(Screen::Title, KeyCode::KeyC),
            Screen::CampaignQueue
        );
    }

    #[test]
    fn match_keeps_running_with_gameplay_input_disabled_in_menus() {
        use bevy::asset::AssetApp;

        #[derive(Default, Resource)]
        struct MatchEntries(usize);

        let mut app = App::new();
        let initial = MatchState::new(HeroId::Sable);
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            bevy::asset::AssetPlugin::default(),
            bevy::scene::ScenePlugin,
        ))
        .init_asset::<Font>()
        .init_asset::<Image>()
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_millis(17),
        ))
        .init_resource::<crate::settings::ClientSettings>()
        .insert_resource(positions(&initial))
        .insert_resource(Game(initial))
        .init_resource::<ShoulderLook>()
        .init_resource::<PlayerInput>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<MatchEntries>()
        .add_plugins((MatchMenu, crate::settings_menu::SettingsMenu))
        .add_systems(OnEnter(LiveMatch), |mut entries: ResMut<MatchEntries>| {
            entries.0 += 1
        })
        .add_systems(
            PreUpdate,
            crate::sample_input.run_if(in_state(Screen::Playing)),
        )
        .add_systems(FixedUpdate, crate::tick.run_if(in_state(LiveMatch)));
        app.world_mut()
            .resource_mut::<NextState<Screen>>()
            .set(Screen::Title);
        app.update();
        let press = |app: &mut App, key| {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
            app.update();
            while app.world().resource::<ViewTransition>().blocks_input() {
                app.update();
            }
        };
        let screen = |app: &App| *app.world().resource::<State<Screen>>().get();
        assert_eq!(screen(&app), Screen::Title);
        press(&mut app, KeyCode::KeyS);
        assert_eq!(screen(&app), Screen::TITLE_SETTINGS);
        press(&mut app, KeyCode::Escape);
        assert_eq!(screen(&app), Screen::Title);
        press(&mut app, KeyCode::Enter);
        assert_eq!(screen(&app), Screen::Heroes);
        let mut menu_actions = app.world_mut().query::<&Action>();
        let hero_buttons: Vec<_> = menu_actions
            .iter(app.world())
            .filter_map(|action| match action {
                Action::Play(hero) => Some(*hero),
                _ => None,
            })
            .collect();
        let roster = HeroDefinition::roster();
        assert_eq!(hero_buttons.len(), roster.len());
        for (index, hero) in roster.iter().enumerate() {
            assert!(hero_buttons.contains(&hero.id));
            if let Some(&(key, _)) = HERO_SHORTCUTS.get(index) {
                let mut keys = ButtonInput::default();
                keys.press(key);
                assert!(matches!(
                    keyboard_action(Screen::Heroes, &keys),
                    Some(Action::Play(id)) if id == hero.id
                ));
            }
        }
        press(&mut app, KeyCode::Digit1);
        assert_eq!(screen(&app), Screen::Playing);
        assert_eq!(
            app.world().resource::<Game>().0.hero.definition.id,
            HeroId::Brann
        );

        app.world_mut().resource_mut::<ShoulderLook>().captured = true;
        press(&mut app, KeyCode::Escape);
        assert_eq!(screen(&app), Screen::EscMenu);
        assert!(!app.world().resource::<ShoulderLook>().captured);
        let camera_heading = app.world().resource::<ShoulderLook>().heading();
        let check_live_menu = |app: &mut App| {
            let before = &app.world().resource::<Game>().0;
            let (time, position) = (before.time, before.hero.position);
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .press(MouseButton::Left);
            press(app, KeyCode::KeyW);
            press(app, KeyCode::Space);
            app.world_mut()
                .resource_mut::<PlayerInput>()
                .pending
                .push(MatchCommand::Move {
                    direction: Vec3::X.to_array(),
                });
            app.world_mut().run_schedule(FixedUpdate);
            let game = &app.world().resource::<Game>().0;
            assert!(game.time > time);
            assert_eq!(game.hero.position, position);
            assert_eq!(
                app.world().resource::<ShoulderLook>().heading(),
                camera_heading
            );
            let input = app.world().resource::<PlayerInput>();
            assert_eq!(input.movement, Vec3::ZERO);
            assert!(input.pending.is_empty());
            assert_eq!(app.world().resource::<MatchEntries>().0, 1);
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .reset_all();
        };
        check_live_menu(&mut app);
        press(&mut app, KeyCode::KeyS);
        assert_eq!(screen(&app), Screen::MATCH_SETTINGS);
        check_live_menu(&mut app);
        press(&mut app, KeyCode::Escape);
        assert_eq!(screen(&app), Screen::EscMenu);
        press(&mut app, KeyCode::Escape);
        assert_eq!(screen(&app), Screen::Playing);
        assert_eq!(app.world().resource::<MatchEntries>().0, 1);

        press(&mut app, KeyCode::Escape);
        press(&mut app, KeyCode::KeyS);
        assert_eq!(screen(&app), Screen::MATCH_SETTINGS);
        app.world_mut().resource_mut::<Game>().0.gale_core = 0.0;
        app.world_mut().run_schedule(FixedUpdate);
        app.update();
        assert_eq!(screen(&app), Screen::Results);
        press(&mut app, KeyCode::KeyR);
        assert_eq!(screen(&app), Screen::Playing);
        let match_state = &app.world().resource::<Game>().0;
        assert_eq!(match_state.gale_core, 1000.0);
        assert_eq!(match_state.hero.definition.id, HeroId::Brann);

        let click = |app: &mut App, find: fn(&Action) -> bool| {
            let button = app
                .world_mut()
                .query::<(Entity, &Action)>()
                .iter(app.world())
                .find(|(_, action)| find(action))
                .unwrap()
                .0;
            app.world_mut().entity_mut(button).insert(Pressed);
            app.update();
            app.update();
            while app.world().resource::<ViewTransition>().blocks_input() {
                app.update();
            }
        };
        press(&mut app, KeyCode::Escape);
        click(&mut app, |action| matches!(action, Action::Resume));
        assert_eq!(screen(&app), Screen::Playing);
        press(&mut app, KeyCode::Escape);
        click(&mut app, |action| matches!(action, Action::Title));
        assert_eq!(screen(&app), Screen::Title);
        press(&mut app, KeyCode::Enter);
        press(&mut app, KeyCode::Digit1);
        press(&mut app, KeyCode::Escape);
        let mut exits = app.world().resource::<Messages<AppExit>>().get_cursor();
        click(&mut app, |action| matches!(action, Action::ExitCrosswinds));
        assert!(
            exits
                .read(app.world().resource::<Messages<AppExit>>())
                .any(|exit| *exit == AppExit::Success)
        );
    }

    #[test]
    fn leaving_an_online_match_requires_confirmation_and_keeps_the_match_live() {
        assert!(needs_leave_confirmation(
            Screen::EscMenu,
            true,
            Action::Title
        ));
        assert!(needs_leave_confirmation(
            Screen::EscMenu,
            true,
            Action::ExitCrosswinds
        ));
        assert!(!needs_leave_confirmation(
            Screen::EscMenu,
            false,
            Action::Title
        ));
        assert!(!needs_leave_confirmation(
            Screen::Results,
            true,
            Action::Title
        ));
        assert!(Screen::LeaveConfirm.match_is_live());
        assert_eq!(
            keyboard_destination(Screen::LeaveConfirm, KeyCode::Escape),
            Screen::EscMenu
        );
    }

    fn title_test_app() -> App {
        use bevy::asset::AssetApp;

        let mut app = App::new();
        let initial = MatchState::new(HeroId::Sable);
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            bevy::asset::AssetPlugin::default(),
            bevy::scene::ScenePlugin,
        ))
        .init_asset::<Font>()
        .init_asset::<Image>()
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_millis(17),
        ))
        .init_resource::<crate::settings::ClientSettings>()
        .insert_resource(positions(&initial))
        .insert_resource(Game(initial))
        .init_resource::<ShoulderLook>()
        .init_resource::<PlayerInput>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<bevy::input_focus::InputFocus>()
        .add_message::<bevy::input::keyboard::KeyboardInput>()
        .add_plugins((
            MatchMenu,
            campaign_account_ui::AccountUi,
            crate::ui::tooltip::TooltipPlugin,
        ));

        let mut window = Window {
            resolution: bevy::window::WindowResolution::new(1280, 720),
            ..default()
        };
        window.set_cursor_position(Some(Vec2::new(200.0, 150.0)));
        app.world_mut().spawn((window, PrimaryWindow));
        app.world_mut()
            .resource_mut::<NextState<Screen>>()
            .set(Screen::Title);
        app.update();
        while app.world().resource::<ViewTransition>().blocks_input() {
            app.update();
        }
        app
    }

    #[test]
    fn title_locks_online_modes_until_signed_in_and_toggles_bot_match_chevron() {
        let mut app = title_test_app();
        let screen = |app: &App| *app.world().resource::<State<Screen>>().get();

        // All login-gated actions start disabled with NotAllowed cursor and StaticTooltip.
        let mut locked_query = app.world_mut().query::<(
            &Action,
            Has<InteractionDisabled>,
            Has<LoginLocked>,
            Has<StaticTooltip>,
            &EntityCursor,
        )>();
        let gated_count = locked_query
            .iter(app.world())
            .filter(|(action, _, _, _, _)| action.requires_login())
            .inspect(|(_, disabled, locked, has_tooltip, cursor)| {
                assert!(*disabled);
                assert!(*locked);
                assert!(*has_tooltip);
                assert_eq!(**cursor, EntityCursor::System(SystemCursorIcon::NotAllowed));
            })
            .count();
        assert_eq!(gated_count, 5);

        // Exit Crosswinds is always present and unlocked on Screen::Title.
        let exit_locked = app
            .world_mut()
            .query::<(&Action, Has<InteractionDisabled>, Has<LoginLocked>)>()
            .iter(app.world())
            .find(|(action, _, _)| matches!(action, Action::ExitCrosswinds))
            .map(|(_, disabled, locked)| (disabled, locked))
            .unwrap();
        assert_eq!(exit_locked, (false, false));

        // Hotkeys for locked online modes do nothing while logged out.
        for key in [KeyCode::KeyA, KeyCode::KeyC, KeyCode::KeyJ] {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
            app.update();
            assert_eq!(screen(&app), Screen::Title);
        }

        // Hovering a locked button displays the StaticTooltipPopup with "Please log in" near the cursor.
        let campaign_entity = app
            .world_mut()
            .query::<(Entity, &Action)>()
            .iter(app.world())
            .find(|(_, action)| matches!(action, Action::Online))
            .unwrap()
            .0;
        app.world_mut()
            .entity_mut(campaign_entity)
            .insert(Hovered(true));
        app.update();
        let (tip_vis, tip_node) = app
            .world_mut()
            .query_filtered::<(&Visibility, &Node), With<crate::ui::tooltip::StaticTooltipPopup>>()
            .single(app.world())
            .unwrap();
        assert_eq!(*tip_vis, Visibility::Inherited);
        assert_eq!(tip_node.left, Val::Px(214.0));
        assert_eq!(tip_node.top, Val::Px(168.0));
        let tip_title = app
            .world_mut()
            .query::<(&crate::ui::tooltip::StaticTooltipLine, &Text)>()
            .iter(app.world())
            .find(|(line, _)| line.0 == 0)
            .map(|(_, text)| text.0.clone())
            .unwrap();
        assert_eq!(tip_title, "Please log in");

        // Opening the Login modal hides the tooltip even while the locked button remains hovered.
        app.world_mut().resource_mut::<Identity>().open();
        app.update();
        let tip_vis = *app
            .world_mut()
            .query_filtered::<&Visibility, With<crate::ui::tooltip::StaticTooltipPopup>>()
            .single(app.world())
            .unwrap();
        assert_eq!(tip_vis, Visibility::Hidden);
        app.world_mut().resource_mut::<Identity>().close();
        app.update();
        let tip_vis = *app
            .world_mut()
            .query_filtered::<&Visibility, With<crate::ui::tooltip::StaticTooltipPopup>>()
            .single(app.world())
            .unwrap();
        assert_eq!(tip_vis, Visibility::Inherited);

        // Top-right auth bar lives in its own non-overlapping header row above the main content row.
        let header_row = app
            .world_mut()
            .query_filtered::<&Node, With<TitleAuthHeaderRow>>()
            .single(app.world())
            .unwrap();
        assert_eq!(header_row.justify_content, JustifyContent::FlexEnd);
        assert_eq!(header_row.flex_shrink, 0.0);
        let content_row = app
            .world_mut()
            .query_filtered::<&Node, With<TitleContentRow>>()
            .single(app.world())
            .unwrap();
        assert_eq!(content_row.flex_grow, 1.0);
        assert_eq!(content_row.min_height, Val::Px(0.0));
        let auth_bar = app
            .world_mut()
            .query_filtered::<&Node, With<TitleAuthBar>>()
            .single(app.world())
            .unwrap();
        assert_eq!(auth_bar.position_type, PositionType::Relative);

        // Bot Match chevron starts collapsed and toggles open to reveal Arena & Campaign bots.
        let sub_display = |app: &mut App| {
            app.world_mut()
                .query_filtered::<&Node, With<BotMatchSubmenu>>()
                .single(app.world())
                .unwrap()
                .display
        };
        assert_eq!(sub_display(&mut app), Display::None);
        let toggle = app
            .world_mut()
            .query::<(Entity, &Action)>()
            .iter(app.world())
            .find(|(_, action)| matches!(action, Action::ToggleBotMatch))
            .unwrap()
            .0;
        app.world_mut().entity_mut(toggle).insert(Pressed);
        app.update();
        assert_eq!(sub_display(&mut app), Display::Flex);

        // Clicking Arena inside Bot Match opens offline Arena hero select even when logged out.
        let arena_bots = app
            .world_mut()
            .query::<(Entity, &Action)>()
            .iter(app.world())
            .find(|(_, action)| matches!(action, Action::ArenaHeroes))
            .unwrap()
            .0;
        app.world_mut().entity_mut(arena_bots).insert(Pressed);
        app.update();
        app.update();
        while app.world().resource::<ViewTransition>().blocks_input() {
            app.update();
        }
        assert_eq!(screen(&app), Screen::Heroes);
        assert!(app.world().resource::<ArenaSelection>().0);
    }

    #[test]
    fn title_login_unlocks_modes_and_logout_requires_confirmation_modal() {
        use crosswinds_protocol::accounts::{AccountSession, PlayerProfile};

        let mut app = title_test_app();

        // Clicking blue Log in opens the account modal.
        let login_btn = app
            .world_mut()
            .query::<(Entity, &Action)>()
            .iter(app.world())
            .find(|(_, action)| matches!(action, Action::LogIn))
            .unwrap()
            .0;
        app.world_mut().entity_mut(login_btn).insert(Pressed);
        app.update();
        assert!(app.world().resource::<Identity>().opened);

        // Signing in unlocks all online buttons and switches to signed-in slot.
        app.world_mut()
            .insert_resource(Identity::with_test_session(AccountSession {
                access_token: "token".into(),
                expires_at: "2026-12-30T00:00:00Z".into(),
                player: PlayerProfile::new("p1".into(), "Gale".into(), 7),
            }));
        app.update();
        app.update();

        let mut unlocked_query = app.world_mut().query::<(
            &Action,
            Has<InteractionDisabled>,
            Has<LoginLocked>,
            Has<StaticTooltip>,
            &EntityCursor,
        )>();
        for (action, disabled, locked, has_tooltip, cursor) in unlocked_query.iter(app.world()) {
            if action.requires_login() {
                assert!(!disabled);
                assert!(!locked);
                assert!(!has_tooltip);
                assert_eq!(*cursor, EntityCursor::System(SystemCursorIcon::Pointer));
            }
        }

        // Clicking red Log out opens confirmation modal instead of signing out immediately.
        let logout_btn = app
            .world_mut()
            .query::<(Entity, &Action)>()
            .iter(app.world())
            .find(|(_, action)| matches!(action, Action::LogOut))
            .unwrap()
            .0;
        app.world_mut().entity_mut(logout_btn).insert(Pressed);
        app.update();
        assert!(app.world().resource::<Identity>().confirm_logout);
        assert!(app.world().resource::<Identity>().signed_in());

        // Pressing Escape cancels the confirmation modal and keeps the session active.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.update();
        assert!(!app.world().resource::<Identity>().confirm_logout);
        assert!(app.world().resource::<Identity>().signed_in());

        // Re-opening logout confirm and clicking Confirm performs instant local sign-out.
        app.world_mut().resource_mut::<Identity>().confirm_logout = true;
        app.update();
        let confirm_btn = app
            .world_mut()
            .query::<(Entity, &campaign_account_ui::LogoutControl)>()
            .iter(app.world())
            .find(|(_, control)| matches!(control, campaign_account_ui::LogoutControl::Confirm))
            .unwrap()
            .0;
        app.world_mut().entity_mut(confirm_btn).insert(Pressed);
        app.update();
        app.update();
        assert!(!app.world().resource::<Identity>().signed_in());
        assert_eq!(
            app.world().resource::<Identity>().status(),
            AuthStatus::SignedOut
        );
    }

    fn slot_display(app: &mut App, target: TitleAuthSlot) -> Display {
        app.world_mut()
            .query::<(&TitleAuthSlot, &Node)>()
            .iter(app.world())
            .find(|(slot, _)| **slot == target)
            .unwrap()
            .1
            .display
    }

    #[test]
    fn title_auth_header_reflects_restoring_and_offline_states_and_retries_restore() {
        let mut app = title_test_app();

        // SignedOut: only Login slot is visible.
        assert_eq!(slot_display(&mut app, TitleAuthSlot::Login), Display::Flex);
        assert_eq!(
            slot_display(&mut app, TitleAuthSlot::Restoring),
            Display::None
        );
        assert_eq!(
            slot_display(&mut app, TitleAuthSlot::Offline),
            Display::None
        );
        assert_eq!(
            slot_display(&mut app, TitleAuthSlot::SignedIn),
            Display::None
        );

        // Restoring: only Checking session pill is visible.
        app.world_mut()
            .insert_resource(Identity::with_test_status(AuthStatus::Restoring));
        app.update();
        assert_eq!(
            slot_display(&mut app, TitleAuthSlot::Restoring),
            Display::Flex
        );
        assert_eq!(slot_display(&mut app, TitleAuthSlot::Login), Display::None);
        assert_eq!(
            slot_display(&mut app, TitleAuthSlot::Offline),
            Display::None
        );
        assert_eq!(
            slot_display(&mut app, TitleAuthSlot::SignedIn),
            Display::None
        );

        // Offline: Offline badge + Retry button AND blue Log in button are visible.
        app.world_mut().insert_resource(
            Identity::with_test_status(AuthStatus::Offline)
                .with_test_endpoint("http://127.0.0.1:9"),
        );
        app.update();
        assert_eq!(
            slot_display(&mut app, TitleAuthSlot::Offline),
            Display::Flex
        );
        assert_eq!(slot_display(&mut app, TitleAuthSlot::Login), Display::Flex);
        assert_eq!(
            slot_display(&mut app, TitleAuthSlot::Restoring),
            Display::None
        );
        assert_eq!(
            slot_display(&mut app, TitleAuthSlot::SignedIn),
            Display::None
        );

        // Clicking Retry invokes retry_restore() and leaves Offline state.
        let retry_btn = app
            .world_mut()
            .query::<(Entity, &Action)>()
            .iter(app.world())
            .find(|(_, action)| matches!(action, Action::RetryRestore))
            .unwrap()
            .0;
        app.world_mut().entity_mut(retry_btn).insert(Pressed);
        app.update();
        assert_ne!(
            app.world().resource::<Identity>().status(),
            AuthStatus::Offline
        );
        assert_eq!(
            slot_display(&mut app, TitleAuthSlot::Offline),
            Display::None
        );
    }

    #[test]
    fn results_screen_gates_online_actions_when_signed_out() {
        // Managed Results buttons are omitted when logged out.
        assert!(managed_results_actions(false, true, true).is_empty());
        assert!(managed_results_actions(false, false, true).is_empty());

        let party_actions = managed_results_actions(true, true, true);
        assert!(
            party_actions
                .iter()
                .any(|(action, _, _)| matches!(action, Action::Social))
        );
        assert!(
            party_actions
                .iter()
                .any(|(action, _, _)| matches!(action, Action::Standings))
        );

        let solo_actions = managed_results_actions(true, false, true);
        assert!(
            solo_actions
                .iter()
                .any(|(action, _, _)| matches!(action, Action::QueueAgain))
        );
        assert!(
            solo_actions
                .iter()
                .any(|(action, _, _)| matches!(action, Action::Standings))
        );

        // KeyR rematch routing mirrors managed_results_actions exactly.
        assert!(managed_results_rematch_action(false, true, true).is_none());
        assert!(matches!(
            managed_results_rematch_action(true, true, true),
            Some(Action::Social)
        ));
        assert!(matches!(
            managed_results_rematch_action(true, false, true),
            Some(Action::QueueAgain)
        ));
        assert!(managed_results_rematch_action(true, false, false).is_none());

        // If session expires while already on Screen::Results, online buttons become locked and blocked.
        let mut app = title_test_app();
        app.world_mut().resource_mut::<Game>().0.outcome = MatchOutcome::TideVictory;
        app.world_mut()
            .resource_mut::<NextState<Screen>>()
            .set(Screen::Results);
        app.update();
        while app.world().resource::<ViewTransition>().blocks_input() {
            app.update();
        }
        let queue_again = app
            .world_mut()
            .spawn((
                Overlay,
                Button,
                Hovered(false),
                Action::QueueAgain,
                BackgroundColor(style::PINK),
                EntityCursor::System(SystemCursorIcon::Pointer),
            ))
            .with_child((Text::new("Queue again"), TextColor(style::INK)))
            .id();
        app.update();
        assert!(
            app.world()
                .entity(queue_again)
                .contains::<InteractionDisabled>()
        );
        assert!(app.world().entity(queue_again).contains::<StaticTooltip>());
        app.world_mut().entity_mut(queue_again).insert(Pressed);
        app.update();
        assert_eq!(
            *app.world().resource::<State<Screen>>().get(),
            Screen::Results
        );
    }

    #[test]
    fn closing_account_modal_with_enter_does_not_leak_to_title_menu() {
        let mut app = title_test_app();
        app.world_mut().resource_mut::<Identity>().open();
        app.update();

        let back = app
            .world_mut()
            .query::<(Entity, &campaign_account_ui::Control)>()
            .iter(app.world())
            .find(|(_, control)| matches!(control, campaign_account_ui::Control::Back))
            .unwrap()
            .0;
        app.world_mut()
            .resource_mut::<bevy::input_focus::InputFocus>()
            .set(back, bevy::input_focus::FocusCause::Navigated);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.update();
        while app.world().resource::<ViewTransition>().blocks_input() {
            app.update();
        }
        assert!(!app.world().resource::<Identity>().opened);
        assert_eq!(
            *app.world().resource::<State<Screen>>().get(),
            Screen::Title
        );
    }
}
