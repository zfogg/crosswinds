use std::{path::PathBuf, time::Duration};

use bevy::{
    prelude::*,
    text::FontSize,
    ui::{InteractionDisabled, Pressed},
    ui_widgets::Button,
    window::FileDragAndDrop,
};
use crosswinds_protocol::{
    ClientRoomMessage, DraftStage, HeroPick, PlayerId, RoomMode, RoomPhase, RoomRoster, Seat,
    SeatPickState, SwapOffer, Team,
};
use crosswinds_sim::{HeroDefinition, MATCH_TICK_HZ, TeamRole};

use super::{DraftAudioCue, Online};
use crate::{
    hero_picker,
    menu::Screen,
    settings::ClientSettings,
    sound::CombatSounds,
    ui_style as style,
    view_transition::{PanelMotion, ViewTransition},
};

#[derive(Component)]
pub(super) struct RoomOverlay;

#[derive(Component)]
pub(super) struct RoomContents;

#[derive(Component)]
pub(super) struct SwapPromptBanner;

enum RoomStage {
    Connecting,
    HeroSelect,
    Loading,
    Starting,
}

#[derive(Component)]
pub(super) enum RoomLabel {
    Heading,
    Clock,
    Status,
    Ready,
    SwapPrompt,
    SwapButton(usize),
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
    Swap(usize),
    AcceptPendingSwap,
    Leave,
}

type RoomButtons<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Control,
        Option<Ref<'static, Pressed>>,
        Has<InteractionDisabled>,
        &'static mut style::HoverMotion,
        &'static mut Node,
        Option<&'static mut BorderColor>,
    ),
    (
        Without<SwapPromptBanner>,
        Without<hero_picker::HeroCardBadge>,
    ),
>;

type CardBadges<'w, 's> = (
    Query<
        'w,
        's,
        (
            &'static hero_picker::HeroCardBadge,
            &'static mut Node,
            &'static mut BackgroundColor,
        ),
        (Without<Control>, Without<SwapPromptBanner>),
    >,
    Query<
        'w,
        's,
        (
            &'static hero_picker::HeroCardBadgeText,
            &'static mut Text,
            &'static mut TextColor,
        ),
        Without<RoomLabel>,
    >,
);

pub(super) fn update(
    mut commands: Commands,
    mut online: ResMut<Online>,
    (screen, transition, mut next, mut queue): (
        Res<State<Screen>>,
        Res<ViewTransition>,
        ResMut<NextState<Screen>>,
        Option<ResMut<crate::campaign_queue::Queue>>,
    ),
    (keys, mut drop_files, time): (
        Res<ButtonInput<KeyCode>>,
        MessageReader<FileDragAndDrop>,
        Res<Time<Real>>,
    ),
    (sounds, settings): (Option<Res<CombatSounds>>, Option<Res<ClientSettings>>),
    (roots, assets): (Query<Entity, With<RoomOverlay>>, Option<Res<AssetServer>>),
    mut contents: Query<&mut PanelMotion, With<RoomContents>>,
    mut swap_banners: Query<
        &mut Node,
        (
            With<SwapPromptBanner>,
            Without<Control>,
            Without<hero_picker::HeroCardBadge>,
        ),
    >,
    mut text: Query<(&RoomLabel, &mut Text, &mut TextColor)>,
    mut controls: RoomButtons,
    badges: CardBadges,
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
    if let Some(cue) = online.draft_cue.take()
        && let (Some(sounds), Some(settings)) = (sounds.as_deref(), settings.as_deref())
    {
        let master = settings.master_volume();
        match cue {
            DraftAudioCue::Locked => sounds.play_draft_lock(&mut commands, master),
            DraftAudioCue::Rejected => sounds.play_draft_reject(&mut commands, master),
            DraftAudioCue::Swapped => sounds.play_draft_swap(&mut commands, master),
        }
    }

    let local = online
        .roster
        .as_ref()
        .zip(online.player)
        .and_then(|(room, player)| room.seats.get(usize::from(player.0)))
        .copied();
    let phase = online.roster.as_ref().map(|room| room.phase);
    let ready_up = phase == Some(RoomPhase::ReadyUp);
    let draft_info = match phase {
        Some(RoomPhase::Draft {
            stage,
            deadline_tick,
            bans,
        }) => Some((stage, deadline_tick, bans)),
        _ => None,
    };
    let in_hero_select = local.is_some()
        && (ready_up
            || matches!(
                draft_info,
                Some((DraftStage::TeamUniquePick | DraftStage::Finalization, ..))
            ));
    let stage = match phase {
        Some(RoomPhase::ReadyUp | RoomPhase::Draft { .. }) if local.is_some() => {
            RoomStage::HeroSelect
        }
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

    let remaining_secs = online.roster.as_ref().and_then(|roster| {
        draft_remaining_seconds(roster, online.roster_received_at, time.elapsed())
    });
    let clock_label = draft_clock_label(phase, remaining_secs);
    let incoming_swap = online
        .roster
        .as_ref()
        .zip(local)
        .and_then(|(roster, seat)| incoming_swap_for(roster, seat.player));
    let swap_prompt = incoming_swap
        .and_then(|offer| {
            online
                .roster
                .as_ref()
                .map(|roster| swap_prompt_text(roster, offer))
        })
        .unwrap_or_default();

    for mut banner_node in &mut swap_banners {
        banner_node.display = if incoming_swap.is_some() {
            Display::Flex
        } else {
            Display::None
        };
    }

    let status = if online.status.is_empty() {
        "Drop a seat invitation here, or paste its file path.".to_owned()
    } else {
        online.status.clone()
    };

    for (label, mut text, mut color) in &mut text {
        let value = match *label {
            RoomLabel::Heading => heading_label(
                online.managed,
                online.roster.as_ref().map(|room| room.rules.mode),
                phase,
            )
            .into(),
            RoomLabel::Clock => clock_label.clone(),
            RoomLabel::Status => status.clone(),
            RoomLabel::SwapPrompt => swap_prompt.clone(),
            RoomLabel::Ready => ready_button_label(phase, local).into(),
            RoomLabel::SwapButton(slot) => swap_button_label(online.roster.as_ref(), local, slot),
            RoomLabel::Roster(team, slot, field) => roster_label(&online, team, slot, field),
        };
        color.set_if_neq(TextColor(match label {
            RoomLabel::Ready => style::INK,
            RoomLabel::Clock => {
                if matches!(draft_info, Some((DraftStage::Finalization, ..))) {
                    if remaining_secs.is_some_and(|secs| secs <= 3.0) {
                        style::LOSS
                    } else {
                        style::MINT
                    }
                } else if remaining_secs.is_some_and(|secs| secs <= 10.0) {
                    style::LOSS
                } else {
                    style::PEACH
                }
            }
            RoomLabel::SwapPrompt => style::PINK,
            RoomLabel::SwapButton(_) => style::CREAM,
            RoomLabel::Roster(_, _, RosterField::Seat) if value.contains("(you)") => style::PINK,
            RoomLabel::Roster(_, _, RosterField::Readiness) => match value.as_str() {
                "Ready" | "Loaded" | "Locked" => style::MINT,
                "Picking" | "Hovering" | "Drafting" => style::PEACH,
                _ => style::MUTED,
            },
            _ => style::CREAM,
        }));
        text.set_if_neq(Text::new(value));
    }

    // Update hero card badges (locked by teammate / banned / your own lock).
    let (mut badge_nodes, mut badge_texts) = badges;
    for (badge, mut node, mut bg) in &mut badge_nodes {
        let pick = HeroPick::from(badge.0);
        let status_tag = online
            .roster
            .as_ref()
            .zip(local)
            .and_then(|(roster, seat)| hero_card_badge(roster, seat, pick));
        if let Some((_, color)) = status_tag {
            node.display = Display::Flex;
            bg.set_if_neq(BackgroundColor(color));
        } else {
            node.display = Display::None;
        }
    }
    for (badge_text, mut text, mut color) in &mut badge_texts {
        let pick = HeroPick::from(badge_text.0);
        let label = online
            .roster
            .as_ref()
            .zip(local)
            .and_then(|(roster, seat)| hero_card_badge(roster, seat, pick))
            .map_or_else(String::new, |(text, _)| text);
        text.set_if_neq(Text::new(label));
        color.set_if_neq(TextColor(style::INK));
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

    for (entity, &control, pressed, was_disabled, mut motion, mut node, border) in &mut controls {
        let is_pick_disabled = match control {
            Control::Pick(pick) => online
                .roster
                .as_ref()
                .zip(local)
                .is_some_and(|(roster, seat)| hero_is_unavailable(roster, seat, pick)),
            _ => false,
        };
        let shown = match control {
            Control::Paste => can_join,
            Control::Pick(_) => in_hero_select,
            Control::Ready => match (phase, local) {
                (Some(RoomPhase::ReadyUp), Some(seat)) => seat.hero().is_some(),
                (
                    Some(RoomPhase::Draft {
                        stage: DraftStage::TeamUniquePick,
                        ..
                    }),
                    Some(seat),
                ) => !seat.is_locked() && seat.hero().is_some(),
                (
                    Some(RoomPhase::Draft {
                        stage: DraftStage::Finalization,
                        ..
                    }),
                    Some(seat),
                ) => seat.is_locked(),
                _ => false,
            },
            Control::Swap(slot) => online
                .roster
                .as_ref()
                .zip(local)
                .is_some_and(|(roster, seat)| swap_target_for_slot(roster, seat, slot).is_some()),
            Control::AcceptPendingSwap => incoming_swap.is_some(),
            Control::Leave => true,
        };
        node.display = if shown { Display::Flex } else { Display::None };

        if is_pick_disabled && !was_disabled {
            commands.entity(entity).insert(InteractionDisabled);
        } else if !is_pick_disabled && was_disabled {
            commands.entity(entity).remove::<InteractionDisabled>();
        }

        let selected = match control {
            Control::Pick(pick) => local.is_some_and(|seat| seat.hero() == Some(pick)),
            Control::AcceptPendingSwap => incoming_swap.is_some(),
            _ => false,
        };
        motion.select(selected);

        if let Some(mut border) = border {
            let border_color = match control {
                Control::Pick(pick) => {
                    if local.is_some_and(|seat| seat.locked_hero() == Some(pick)) {
                        style::MINT
                    } else if is_pick_disabled {
                        style::LOSS
                    } else if selected {
                        style::PINK
                    } else {
                        style::RULE
                    }
                }
                _ => {
                    if selected {
                        style::PINK
                    } else {
                        style::RULE
                    }
                }
            };
            border.set_if_neq(BorderColor::all(border_color));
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
                Control::Pick(pick) => {
                    if is_pick_disabled {
                        online.draft_cue = Some(DraftAudioCue::Rejected);
                        if let Some((roster, seat)) = online.roster.as_ref().zip(local)
                            && let Some(role) = teammate_locked_role(roster, seat, pick)
                        {
                            online.status = format!(
                                "{} is already locked by your {}.",
                                pick.name(),
                                role.label()
                            );
                        }
                    } else if matches!(phase, Some(RoomPhase::Draft { .. })) {
                        online.outgoing.push(ClientRoomMessage::HoverHero(pick));
                    } else {
                        online.outgoing.push(ClientRoomMessage::Pick(pick));
                    }
                }
                Control::Ready => {
                    if let Some(seat) = local {
                        match phase {
                            Some(RoomPhase::Draft {
                                stage: DraftStage::TeamUniquePick,
                                ..
                            }) => {
                                if let Some(hero) = seat.hero()
                                    && !seat.is_locked()
                                {
                                    online.outgoing.push(ClientRoomMessage::LockHero(hero));
                                }
                            }
                            Some(RoomPhase::Draft {
                                stage: DraftStage::Finalization,
                                ..
                            })
                            | Some(RoomPhase::ReadyUp) => {
                                online.outgoing.push(ClientRoomMessage::Ready(!seat.ready));
                            }
                            _ => {}
                        }
                    }
                }
                Control::Swap(slot) => {
                    if let Some((roster, seat)) = online.roster.as_ref().zip(local)
                        && let Some(ally) = swap_target_for_slot(roster, seat, slot)
                    {
                        let incoming_from_ally = roster
                            .pending_swaps
                            .iter()
                            .any(|offer| offer.from == ally.player && offer.target == seat.player);
                        if incoming_from_ally {
                            online
                                .outgoing
                                .push(ClientRoomMessage::AcceptSwap { from: ally.player });
                        } else {
                            online.outgoing.push(ClientRoomMessage::RequestSwap {
                                target: ally.player,
                            });
                            online.status = format!(
                                "Requested hero swap with {}.",
                                seat_role_label(ally.player)
                            );
                        }
                    }
                }
                Control::AcceptPendingSwap => {
                    if let Some(offer) = incoming_swap {
                        online
                            .outgoing
                            .push(ClientRoomMessage::AcceptSwap { from: offer.from });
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

fn heading_label(managed: bool, mode: Option<RoomMode>, phase: Option<RoomPhase>) -> &'static str {
    match (phase, mode, managed) {
        (
            Some(RoomPhase::Draft {
                stage: DraftStage::Finalization,
                ..
            }),
            _,
            _,
        ) => "Finalizing Teams · Swap Heroes",
        (
            Some(RoomPhase::Draft {
                stage: DraftStage::BanPhase { .. },
                ..
            }),
            _,
            _,
        ) => "Draft · Ban Phase",
        (Some(RoomPhase::Draft { .. }), Some(RoomMode::Coop), _) => {
            "Co-op Bot Match · Draft your hero"
        }
        (Some(RoomPhase::Draft { .. }), _, _) => "Campaign Draft · Lock your hero",
        (_, Some(RoomMode::Coop), _) => "Co-op Bot Match · Choose a hero",
        (_, _, true) => "Choose a hero",
        (_, Some(RoomMode::Arena), false) => "Arena at The Bellring",
        (_, Some(RoomMode::Campaign), false) => "Private Campaign",
        (_, None, false) => "Join private room",
    }
}

fn ready_button_label(phase: Option<RoomPhase>, local: Option<Seat>) -> &'static str {
    match phase {
        Some(RoomPhase::Draft {
            stage: DraftStage::TeamUniquePick,
            ..
        }) => "Lock In",
        Some(RoomPhase::Draft {
            stage: DraftStage::Finalization,
            ..
        }) => {
            if local.is_some_and(|seat| seat.ready) {
                "Waiting for Team"
            } else {
                "Ready to Load"
            }
        }
        _ => {
            if local.is_some_and(|seat| seat.ready) {
                "Unready"
            } else {
                "Ready"
            }
        }
    }
}

fn draft_remaining_seconds(
    roster: &RoomRoster,
    received_at: Duration,
    now: Duration,
) -> Option<f32> {
    let RoomPhase::Draft { deadline_tick, .. } = roster.phase else {
        return None;
    };
    let remaining_ticks = deadline_tick.saturating_sub(roster.server_tick);
    let initial = remaining_ticks as f32 / MATCH_TICK_HZ as f32;
    let elapsed = now.saturating_sub(received_at).as_secs_f32();
    Some((initial - elapsed).max(0.0))
}

fn draft_clock_label(phase: Option<RoomPhase>, remaining_secs: Option<f32>) -> String {
    let (Some(RoomPhase::Draft { stage, .. }), Some(secs)) = (phase, remaining_secs) else {
        return String::new();
    };
    let whole = secs.ceil() as u64;
    match stage {
        DraftStage::TeamUniquePick => format!("Draft closes in {whole}s"),
        DraftStage::Finalization => format!("Match loads in {whole}s · Swap heroes now"),
        DraftStage::BanPhase { .. } => format!("Ban phase closes in {whole}s"),
    }
}

fn teammate_locked_role(roster: &RoomRoster, local: Seat, pick: HeroPick) -> Option<TeamRole> {
    if !matches!(roster.phase, RoomPhase::Draft { .. }) {
        return None;
    }
    roster.seats.iter().find_map(|seat| {
        if seat.team == local.team
            && seat.player != local.player
            && seat.pick == SeatPickState::Locked(pick)
        {
            crosswinds_sim::HeroInstanceId(seat.player.0)
                .team_role()
                .map(|(_, role)| role)
        } else {
            None
        }
    })
}

fn hero_is_unavailable(roster: &RoomRoster, local: Seat, pick: HeroPick) -> bool {
    let RoomPhase::Draft { stage, bans, .. } = roster.phase else {
        return false;
    };
    if stage != DraftStage::TeamUniquePick || local.is_locked() {
        return true;
    }
    bans.contains(&Some(pick)) || teammate_locked_role(roster, local, pick).is_some()
}

fn hero_card_badge(roster: &RoomRoster, local: Seat, pick: HeroPick) -> Option<(String, Color)> {
    let RoomPhase::Draft { bans, .. } = roster.phase else {
        return None;
    };
    if bans.contains(&Some(pick)) {
        return Some(("BANNED".into(), style::LOSS));
    }
    if local.locked_hero() == Some(pick) {
        return Some(("YOUR LOCK".into(), style::MINT));
    }
    if let Some(role) = teammate_locked_role(roster, local, pick) {
        return Some((format!("TAKEN · {}", role.label()), style::LOSS));
    }
    None
}

fn swap_target_for_slot(roster: &RoomRoster, local: Seat, slot: usize) -> Option<Seat> {
    if !matches!(
        roster.phase,
        RoomPhase::Draft {
            stage: DraftStage::TeamUniquePick | DraftStage::Finalization,
            ..
        }
    ) || !local.is_locked()
    {
        return None;
    }
    let ally = roster
        .seats
        .iter()
        .filter(|seat| seat.team == local.team)
        .nth(slot)
        .copied()?;
    if ally.player == local.player || ally.bot || !ally.connected || !ally.is_locked() {
        return None;
    }
    Some(ally)
}

fn swap_button_label(roster: Option<&RoomRoster>, local: Option<Seat>, slot: usize) -> String {
    let (Some(roster), Some(local)) = (roster, local) else {
        return String::new();
    };
    let Some(ally) = swap_target_for_slot(roster, local, slot) else {
        return String::new();
    };
    if roster
        .pending_swaps
        .iter()
        .any(|offer| offer.from == ally.player && offer.target == local.player)
    {
        return format!("Accept {}", TeamRole::ALL[slot].label());
    }
    if roster
        .pending_swaps
        .iter()
        .any(|offer| offer.from == local.player && offer.target == ally.player)
    {
        return format!("Requested {}", TeamRole::ALL[slot].label());
    }
    format!(
        "Swap {} ({})",
        TeamRole::ALL[slot].label(),
        ally.locked_hero().map_or("Hero", HeroPick::name)
    )
}

fn incoming_swap_for(roster: &RoomRoster, player: PlayerId) -> Option<SwapOffer> {
    roster
        .pending_swaps
        .iter()
        .copied()
        .find(|offer| offer.target == player)
}

fn swap_prompt_text(roster: &RoomRoster, offer: SwapOffer) -> String {
    let role = seat_role_label(offer.from);
    let hero = roster
        .seats
        .get(usize::from(offer.from.0))
        .and_then(Seat::locked_hero)
        .map_or("their hero", HeroPick::name);
    format!("{role} ({hero}) wants to swap heroes with you.")
}

fn seat_role_label(player: PlayerId) -> &'static str {
    crosswinds_sim::HeroInstanceId(player.0)
        .team_role()
        .map_or("Teammate", |(_, role)| role.label())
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
    let in_draft = matches!(roster.phase, RoomPhase::Draft { .. });
    let local_team = online
        .player
        .and_then(|player| roster.seats.get(usize::from(player.0)))
        .map(|seat| seat.team);
    let is_enemy_during_draft = in_draft && local_team.is_some_and(|local| local != seat.team);

    match field {
        RosterField::Seat => {
            let is_local = Some(seat.player) == online.player;
            if online.managed || in_draft {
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
        RosterField::Hero if is_enemy_during_draft && (seat.connected || seat.bot) => {
            "Hidden".into()
        }
        RosterField::Hero if seat.connected || seat.bot => match seat.pick {
            SeatPickState::Unpicked => String::new(),
            SeatPickState::Hovered(pick) if in_draft => format!("{} (hover)", hero_name(pick)),
            SeatPickState::Hovered(pick) | SeatPickState::Locked(pick) => hero_name(pick).into(),
        },
        RosterField::Hero => String::new(),
        RosterField::Readiness if seat.bot => "Bot".into(),
        RosterField::Readiness if !seat.connected => "Open".into(),
        RosterField::Readiness if seat.loaded => "Loaded".into(),
        RosterField::Readiness if is_enemy_during_draft => {
            if seat.ready {
                "Locked".into()
            } else {
                "Drafting".into()
            }
        }
        RosterField::Readiness if in_draft => {
            if matches!(
                roster.phase,
                RoomPhase::Draft {
                    stage: DraftStage::Finalization,
                    ..
                }
            ) && seat.ready
            {
                "Ready".into()
            } else {
                match seat.pick {
                    SeatPickState::Locked(_) => "Locked".into(),
                    SeatPickState::Hovered(_) => "Hovering".into(),
                    SeatPickState::Unpicked => "Picking".into(),
                }
            }
        }
        RosterField::Readiness if seat.ready => "Ready".into(),
        RosterField::Readiness => "Picking".into(),
    }
}

fn hero_name(pick: HeroPick) -> &'static str {
    HeroDefinition::roster()
        .iter()
        .find(|hero| hero.id == pick.into())
        .map_or(pick.name(), |hero| {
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
                    panel
                        .spawn(Node {
                            flex_wrap: FlexWrap::Wrap,
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Baseline,
                            column_gap: Val::Px(16.0),
                            row_gap: Val::Px(4.0),
                            ..default()
                        })
                        .with_children(|header| {
                            header.spawn((
                                RoomLabel::Heading,
                                Text::default(),
                                style::heading(32.0),
                                TextColor(style::CREAM),
                            ));
                            header.spawn((
                                RoomLabel::Clock,
                                Text::default(),
                                style::heading(20.0),
                                TextColor(style::PEACH),
                            ));
                        });
                    panel.spawn((
                        Text::default(),
                        RoomLabel::Status,
                        font(15.0),
                        TextColor(style::MUTED),
                    ));
                    panel
                        .spawn((
                            SwapPromptBanner,
                            BackgroundColor(style::SURFACE),
                            BorderColor::all(style::PINK),
                            Node {
                                display: Display::None,
                                flex_wrap: FlexWrap::Wrap,
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::SpaceBetween,
                                column_gap: Val::Px(12.0),
                                row_gap: Val::Px(8.0),
                                padding: UiRect::axes(Val::Px(14.0), Val::Px(10.0)),
                                border: UiRect::all(Val::Px(1.0)),
                                border_radius: BorderRadius::all(Val::Px(10.0)),
                                ..default()
                            },
                        ))
                        .with_children(|banner| {
                            banner.spawn((
                                RoomLabel::SwapPrompt,
                                Text::default(),
                                style::heading(16.0),
                                TextColor(style::PINK),
                            ));
                            banner
                                .spawn((
                                    Control::AcceptPendingSwap,
                                    Button,
                                    style::HoverMotion::button(true),
                                    BackgroundColor(style::control_color(true, false)),
                                    Node {
                                        min_height: Val::Px(32.0),
                                        padding: UiRect::horizontal(Val::Px(12.0)),
                                        align_items: AlignItems::Center,
                                        border_radius: BorderRadius::all(Val::Px(8.0)),
                                        ..default()
                                    },
                                ))
                                .with_children(|button| {
                                    button.spawn((
                                        Text::new("Accept Swap"),
                                        style::heading(15.0),
                                        TextColor(style::INK),
                                    ));
                                });
                        });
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
                                                    GridTrack::px(76.0),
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
                            for slot in 0..TeamRole::ALL.len() {
                                row.spawn((
                                    Control::Swap(slot),
                                    Button,
                                    style::HoverMotion::button(false),
                                    BackgroundColor(style::control_color(false, false)),
                                    Node {
                                        display: Display::None,
                                        min_height: Val::Px(34.0),
                                        padding: UiRect::horizontal(Val::Px(10.0)),
                                        align_items: AlignItems::Center,
                                        border_radius: BorderRadius::all(Val::Px(8.0)),
                                        ..default()
                                    },
                                ))
                                .with_children(|button| {
                                    button.spawn((
                                        RoomLabel::SwapButton(slot),
                                        Text::default(),
                                        style::heading(14.0),
                                        TextColor(style::CREAM),
                                    ));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crosswinds_protocol::{RoomProfiles, RoomRules};

    fn draft_roster(stage: DraftStage, deadline_tick: u64, server_tick: u64) -> RoomRoster {
        RoomRoster {
            phase: RoomPhase::Draft {
                stage,
                deadline_tick,
                bans: [None; 4],
            },
            rules: RoomRules::for_mode(RoomMode::Campaign),
            profiles: RoomProfiles::default(),
            seats: std::array::from_fn(|i| Seat {
                player: PlayerId(i as u8),
                team: if i < 5 { Team::Tide } else { Team::Gale },
                connected: true,
                pick: SeatPickState::Unpicked,
                ready: false,
                loaded: false,
                bot: false,
            }),
            server_tick,
            pending_swaps: Vec::new(),
        }
    }

    #[test]
    fn draft_clock_counts_down_from_server_tick_and_wall_time() {
        let roster = draft_roster(DraftStage::TeamUniquePick, 600, 300);
        let secs =
            draft_remaining_seconds(&roster, Duration::from_secs(10), Duration::from_secs(12))
                .expect("draft clock active");
        assert!((secs - 3.0).abs() < 0.01);
        assert_eq!(
            draft_clock_label(Some(roster.phase), Some(secs)),
            "Draft closes in 3s"
        );
    }

    #[test]
    fn already_locked_teammate_hero_is_disabled_with_role_badge() {
        let mut roster = draft_roster(DraftStage::TeamUniquePick, 2700, 0);
        roster.seats[0].pick = SeatPickState::Locked(HeroPick::Brann); // Tide Top
        roster.seats[1].pick = SeatPickState::Hovered(HeroPick::Sable); // Tide Jungler (local)

        let local = roster.seats[1];
        assert!(hero_is_unavailable(&roster, local, HeroPick::Brann));
        assert!(!hero_is_unavailable(&roster, local, HeroPick::Sable));
        let (badge, _) = hero_card_badge(&roster, local, HeroPick::Brann).expect("taken badge");
        assert_eq!(badge, "TAKEN · Top");
    }

    #[test]
    fn incoming_swap_prompt_describes_role_and_locked_hero() {
        let mut roster = draft_roster(DraftStage::Finalization, 600, 0);
        roster.seats[0].pick = SeatPickState::Locked(HeroPick::Brann);
        roster.seats[1].pick = SeatPickState::Locked(HeroPick::Kestral);
        roster.pending_swaps.push(SwapOffer {
            from: PlayerId(0),
            target: PlayerId(1),
        });

        let offer = incoming_swap_for(&roster, PlayerId(1)).expect("incoming swap");
        assert_eq!(
            swap_prompt_text(&roster, offer),
            "Top (Brann) wants to swap heroes with you."
        );
        assert_eq!(
            swap_button_label(Some(&roster), Some(roster.seats[1]), 0),
            "Accept Top"
        );
    }
}
