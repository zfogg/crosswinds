use std::path::PathBuf;

use bevy::{prelude::*, text::FontSize, ui::Pressed, ui_widgets::Button, window::FileDragAndDrop};
use crosswinds_protocol::{ClientRoomMessage, HeroPick, RoomMode, RoomPhase, Team};
use crosswinds_sim::{HeroDefinition, TeamRole};

use super::Online;
use crate::{
    hero_picker,
    menu::Screen,
    ui_style as style,
    view_transition::{PanelMotion, ViewTransition},
};

#[derive(Component)]
pub(super) struct RoomOverlay;

#[derive(Component)]
pub(super) struct RoomContents;

enum RoomStage {
    Connecting,
    HeroSelect,
    Loading,
    Starting,
}

#[derive(Component)]
pub(super) enum RoomLabel {
    Heading,
    Status,
    Ready,
    Roster(Team, usize, RosterField),
}

#[derive(Clone, Copy)]
pub(super) enum RosterField {
    Seat,
    Hero,
    Readiness,
}

#[derive(Clone, Copy, Component)]
pub(super) enum Control {
    Paste,
    Pick(HeroPick),
    Ready,
    Leave,
}

type RoomButtons<'w, 's> = Query<
    'w,
    's,
    (
        &'static Control,
        Option<Ref<'static, Pressed>>,
        &'static mut style::HoverMotion,
        &'static mut Node,
        Option<&'static mut BorderColor>,
    ),
>;

pub(super) fn update(
    mut commands: Commands,
    mut online: ResMut<Online>,
    (screen, transition, mut next, mut queue): (
        Res<State<Screen>>,
        Res<ViewTransition>,
        ResMut<NextState<Screen>>,
        Option<ResMut<crate::campaign_queue::Queue>>,
    ),
    (keys, mut drop_files): (Res<ButtonInput<KeyCode>>, MessageReader<FileDragAndDrop>),
    (roots, assets): (Query<Entity, With<RoomOverlay>>, Option<Res<AssetServer>>),
    mut contents: Query<&mut PanelMotion, With<RoomContents>>,
    mut text: Query<(&RoomLabel, &mut Text, &mut TextColor)>,
    mut controls: RoomButtons,
) {
    if !matches!(screen.get(), Screen::OnlineRoom | Screen::OnlineLoading) {
        for entity in &roots {
            commands.entity(entity).despawn();
        }
        drop_files.clear();
        return;
    }
    if roots.is_empty() {
        spawn(&mut commands, assets.as_deref());
    }
    let local = online
        .roster
        .as_ref()
        .zip(online.player)
        .and_then(|(room, player)| room.seats.get(usize::from(player.0)))
        .copied();
    let ready_up = online
        .roster
        .as_ref()
        .is_some_and(|room| room.phase == RoomPhase::ReadyUp);
    let stage = match online.roster.as_ref().map(|room| room.phase) {
        Some(RoomPhase::ReadyUp) if local.is_some() => RoomStage::HeroSelect,
        Some(RoomPhase::Loading { .. }) => RoomStage::Loading,
        Some(
            RoomPhase::Scheduled { .. } | RoomPhase::Playing { .. } | RoomPhase::Results { .. },
        ) => RoomStage::Starting,
        _ => RoomStage::Connecting,
    } as u8;
    for mut motion in &mut contents {
        motion.set_stage(stage);
    }
    let can_join =
        !online.managed && online.link.is_none() && online.round.is_none() && local.is_none();
    for drop_file in drop_files.read() {
        if can_join
            && !transition.blocks_input()
            && let FileDragAndDrop::DroppedFile { path_buf, .. } = drop_file
        {
            online.invite = Some(path_buf.clone());
        }
    }
    let status = if online.status.is_empty() {
        "Drop a seat invitation here, or paste its file path.".to_owned()
    } else {
        online.status.clone()
    };
    for (label, mut text, mut color) in &mut text {
        let value = match *label {
            RoomLabel::Heading => match (
                online.managed,
                online.roster.as_ref().map(|room| room.rules.mode),
            ) {
                (_, Some(RoomMode::Coop)) => "Co-op Bot Match · Choose a hero",
                (true, _) => "Choose a hero",
                (false, Some(RoomMode::Arena)) => "Arena at The Bellring",
                (false, Some(RoomMode::Campaign)) => "Private Campaign",
                (false, None) => "Join private room",
            }
            .into(),
            RoomLabel::Status => status.clone(),
            RoomLabel::Ready if local.is_some_and(|seat| seat.ready) => "Unready".into(),
            RoomLabel::Ready => "Ready".into(),
            RoomLabel::Roster(team, slot, field) => roster_label(&online, team, slot, field),
        };
        color.set_if_neq(TextColor(match label {
            RoomLabel::Ready => style::INK,
            RoomLabel::Roster(_, _, RosterField::Seat) if value.ends_with("(you)") => style::PINK,
            RoomLabel::Roster(_, _, RosterField::Readiness) => match value.as_str() {
                "Ready" | "Loaded" => style::MINT,
                "Picking" => style::PEACH,
                _ => style::MUTED,
            },
            _ => style::CREAM,
        }));
        text.set_if_neq(Text::new(value));
    }
    let allow_input = !transition.blocks_input();
    let mut leave = allow_input && keys.just_pressed(KeyCode::Escape);
    let hero_key = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ]
    .into_iter()
    .zip(HeroDefinition::roster())
    .find_map(|(key, hero)| keys.just_pressed(key).then_some(HeroPick::from(hero.id)));
    for (&control, pressed, mut motion, mut node, border) in &mut controls {
        let shown = match control {
            Control::Paste => can_join,
            Control::Pick(_) => ready_up && local.is_some(),
            Control::Ready => ready_up && local.is_some_and(|seat| seat.hero.is_some()),
            Control::Leave => true,
        };
        node.display = if shown { Display::Flex } else { Display::None };
        let selected = matches!(control, Control::Pick(pick) if local.is_some_and(|seat| seat.hero == Some(pick)));
        motion.select(selected);
        if let Some(mut border) = border {
            border.set_if_neq(BorderColor::all(if selected {
                style::PINK
            } else {
                style::RULE
            }));
        }
        let shortcut = match control {
            Control::Pick(pick) => hero_key == Some(pick),
            Control::Ready => keys.just_pressed(KeyCode::Enter),
            _ => false,
        };
        if allow_input && shown && (shortcut || pressed.is_some_and(|pressed| pressed.is_added())) {
            match control {
                Control::Paste => {
                    match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
                        Ok(path) => {
                            online.invite = Some(PathBuf::from(path.trim().trim_matches('"')))
                        }
                        Err(_) => {
                            online.status = "Copy the invitation file path, then try again.".into()
                        }
                    }
                }
                Control::Pick(pick) => online.outgoing.push(ClientRoomMessage::Pick(pick)),
                Control::Ready => {
                    if let Some(seat) = local {
                        online.outgoing.push(ClientRoomMessage::Ready(!seat.ready));
                    }
                }
                Control::Leave => leave = true,
            }
        }
    }
    if leave {
        let target = if online.managed {
            if let Some(queue) = queue.as_deref_mut() {
                queue.leave_assignment();
            }
            Screen::CampaignQueue
        } else {
            Screen::Title
        };
        online.leave();
        next.set(target);
    }
}

fn roster_label(online: &Online, team: Team, slot: usize, field: RosterField) -> String {
    let Some(roster) = online.roster.as_ref() else {
        return String::new();
    };
    let Some(seat) = roster
        .seats
        .iter()
        .filter(|seat| seat.team == team)
        .nth(slot)
    else {
        return String::new();
    };
    match field {
        RosterField::Seat => {
            let is_local = Some(seat.player) == online.player;
            if online.managed {
                let role = TeamRole::ALL[slot].label();
                let label = if is_local {
                    format!("{role} (you)")
                } else {
                    role.into()
                };
                if let Some(profile) = roster.profile(seat.player) {
                    format!("{label}\n{}", profile.handle())
                } else {
                    label
                }
            } else if is_local {
                "You".into()
            } else {
                format!("Seat {}", slot + 1)
            }
        }
        RosterField::Hero if seat.connected || seat.bot => seat.hero.map_or("", hero_name).into(),
        RosterField::Hero => String::new(),
        RosterField::Readiness if seat.bot => "Bot".into(),
        RosterField::Readiness if !seat.connected => "Open".into(),
        RosterField::Readiness if seat.loaded => "Loaded".into(),
        RosterField::Readiness if seat.ready => "Ready".into(),
        RosterField::Readiness => "Picking".into(),
    }
}

fn hero_name(pick: HeroPick) -> &'static str {
    HeroDefinition::roster()
        .iter()
        .find(|hero| hero.id == pick.into())
        .map_or("Hero", |hero| {
            hero.name.split(',').next().unwrap_or(&hero.name)
        })
}

fn spawn(commands: &mut Commands, assets: Option<&AssetServer>) {
    commands
        .spawn((
            RoomOverlay,
            style::FocusScope,
            GlobalZIndex(24),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                padding: UiRect::all(Val::Px(16.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.05, 0.08, 0.55)),
        ))
        .with_children(|root| {
            style::scroll_panel(
                root,
                Node {
                    width: Val::Percent(100.0),
                    max_width: Val::Px(1200.0),
                    max_height: Val::Percent(100.0),
                    overflow: Overflow::scroll_y(),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(12.0),
                    padding: UiRect::all(Val::Px(20.0)),
                    border_radius: BorderRadius::all(Val::Px(20.0)),
                    ..default()
                },
                (
                    RoomContents,
                    PanelMotion::staged(0.25),
                    BackgroundColor(style::PANEL),
                ),
                |panel| {
                    panel.spawn((
                        RoomLabel::Heading,
                        Text::default(),
                        style::heading(32.0),
                        TextColor(style::CREAM),
                    ));
                    panel.spawn((
                        Text::default(),
                        RoomLabel::Status,
                        font(15.0),
                        TextColor(style::MUTED),
                    ));
                    panel
                        .spawn(Node {
                            flex_wrap: FlexWrap::Wrap,
                            column_gap: Val::Px(24.0),
                            row_gap: Val::Px(12.0),
                            ..default()
                        })
                        .with_children(|teams| {
                            for (team, title, color) in [
                                (Team::Tide, "Tide", style::MINT),
                                (Team::Gale, "Gale", style::PEACH),
                            ] {
                                teams
                                    .spawn(Node {
                                        flex_grow: 1.0,
                                        flex_basis: Val::Px(255.0),
                                        min_width: Val::Px(0.0),
                                        flex_direction: FlexDirection::Column,
                                        row_gap: Val::Px(5.0),
                                        ..default()
                                    })
                                    .with_children(|column| {
                                        column.spawn((
                                            Text::new(title),
                                            font(19.0),
                                            TextColor(color),
                                        ));
                                        column
                                            .spawn(Node {
                                                display: Display::Grid,
                                                grid_template_columns: vec![
                                                    GridTrack::px(120.0),
                                                    GridTrack::flex(1.0),
                                                    GridTrack::px(64.0),
                                                ],
                                                column_gap: Val::Px(4.0),
                                                row_gap: Val::Px(3.0),
                                                ..default()
                                            })
                                            .with_children(|grid| {
                                                for slot in 0..TeamRole::ALL.len() {
                                                    for field in [
                                                        RosterField::Seat,
                                                        RosterField::Hero,
                                                        RosterField::Readiness,
                                                    ] {
                                                        grid.spawn((
                                                            Text::default(),
                                                            font(15.0),
                                                            TextColor(style::CREAM),
                                                            RoomLabel::Roster(team, slot, field),
                                                        ));
                                                    }
                                                }
                                            });
                                    });
                            }
                        });
                    panel
                        .spawn(Node {
                            flex_wrap: FlexWrap::Wrap,
                            column_gap: Val::Px(7.0),
                            row_gap: Val::Px(7.0),
                            ..default()
                        })
                        .with_children(|row| {
                            for (control, label) in [(Control::Paste, "Paste invite path")]
                                .into_iter()
                                .chain([(Control::Ready, "Ready"), (Control::Leave, "Leave")])
                            {
                                row.spawn((
                                    control,
                                    Button,
                                    style::HoverMotion::button(matches!(control, Control::Ready)),
                                    BackgroundColor(style::control_color(
                                        matches!(control, Control::Ready),
                                        false,
                                    )),
                                    Node {
                                        min_height: Val::Px(34.0),
                                        padding: UiRect::horizontal(Val::Px(10.0)),
                                        align_items: AlignItems::Center,
                                        border_radius: BorderRadius::all(Val::Px(8.0)),
                                        ..default()
                                    },
                                ))
                                .with_children(|button| {
                                    let mut text =
                                        button.spawn((Text::new(label), style::heading(16.0)));
                                    if matches!(control, Control::Ready) {
                                        text.insert(RoomLabel::Ready);
                                    }
                                });
                            }
                        });
                    panel
                        .spawn(hero_picker::card_grid())
                        .with_children(|cards| {
                            for (index, hero) in HeroDefinition::roster().iter().enumerate() {
                                let key = ["1", "2", "3", "4", "5", "6", "7", "8", "9"]
                                    .get(index)
                                    .copied()
                                    .unwrap_or("");
                                hero_picker::card(
                                    cards,
                                    hero,
                                    assets,
                                    Control::Pick(hero.id.into()),
                                    key,
                                );
                            }
                        });
                },
            );
        });
}

fn font(size: f32) -> TextFont {
    TextFont {
        font_size: FontSize::Px(size),
        ..default()
    }
}
