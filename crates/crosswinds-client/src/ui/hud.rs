use bevy::{picking::hover::Hovered, ui::Pressed, ui_widgets::Button};
use bevy::{prelude::*, text::FontSize, window::PrimaryWindow};
use crosswinds_sim::{
    AnchorState, CcMask, CrowdControllable, EffectiveStats, HeroId, ItemCatalog, MAX_ITEM_SLOTS,
    MatchCommand, Player, TargetKind, TowerLine,
};

use crate::{
    Game, MatchHud, PlayerInput,
    bindings::Control,
    hud_input::CursorMode,
    menu::{LiveMatch, Screen},
    settings::ClientSettings,
    shoulder::ShoulderLook,
    ui::skill_panel::{self, SkillPanelFormat},
};

mod ability_feedback;

use ability_feedback::{AbilityFeedback, SustainedSkill};

pub(crate) struct CombatHud;

impl Plugin for CombatHud {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn)
            .init_resource::<ability_feedback::FeedbackMetrics>()
            .add_systems(
                Update,
                ability_feedback::animate.run_if(in_state(LiveMatch)),
            )
            .add_systems(
                Update,
                (refresh, rank_buttons, target_health).run_if(in_state(Screen::Playing)),
            )
            .add_systems(OnExit(Screen::Playing), hide_target)
            .add_systems(OnExit(LiveMatch), ability_feedback::clear);
    }
}

#[derive(Component)]
enum Readout {
    CcBanner,
    RecallLabel,
    Summary,
    Vitals,
    Ability(usize),
    RankBinding(usize),
    Gold,
    ItemSlot(usize),
    Relic,
}

#[derive(Component)]
struct CcBannerContainer;

#[derive(Component)]
struct RecallContainer;

#[derive(Component, Clone, Copy)]
enum Meter {
    Health,
    Mana,
    Experience,
    Recall,
}

#[derive(Component)]
struct RankButton(usize);

#[derive(Component)]
struct AbilityCard(usize);

#[derive(Component)]
struct CombatHudRoot;

#[derive(Component)]
struct TargetPanel;

#[derive(Component)]
struct TargetText;

#[derive(Component)]
struct TargetMeter;

const PANEL: Color = Color::srgba(0.025, 0.065, 0.094, 0.94);
const CARD: Color = Color::srgb(0.082, 0.151, 0.184);
const TEXT: Color = Color::srgb(0.91, 0.95, 0.95);

fn font(size: f32) -> TextFont {
    TextFont {
        font_size: FontSize::Px(size),
        ..default()
    }
}

fn spawn(mut commands: Commands, game: Option<Res<Game>>, assets: Option<Res<AssetServer>>) {
    let initial_hero = game
        .as_ref()
        .map_or(HeroId::Brann, |g| g.0.hero.definition.id);
    commands
        .spawn((
            CombatHudRoot,
            MatchHud,
            Visibility::Hidden,
            BackgroundColor(PANEL),
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(12.0),
                left: Val::Px(12.0),
                width: Val::Percent(64.0),
                max_width: Val::Px(654.0),
                padding: UiRect::all(Val::Px(10.0)),
                row_gap: Val::Px(5.0),
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .with_children(|panel| {
            panel
                .spawn((
                    CcBannerContainer,
                    BackgroundColor(Color::srgba(0.68, 0.16, 0.14, 0.92)),
                    Node {
                        display: Display::None,
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
                        justify_content: JustifyContent::Center,
                        ..default()
                    },
                ))
                .with_children(|banner| {
                    banner.spawn((
                        Readout::CcBanner,
                        Text::default(),
                        font(13.0),
                        TextColor(Color::srgb(1.0, 0.96, 0.84)),
                    ));
                });
            panel
                .spawn((
                    RecallContainer,
                    BackgroundColor(Color::srgba(0.08, 0.24, 0.34, 0.94)),
                    Node {
                        display: Display::None,
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
                        row_gap: Val::Px(2.0),
                        ..default()
                    },
                ))
                .with_children(|recall| {
                    recall.spawn((
                        Readout::RecallLabel,
                        Text::default(),
                        font(12.0),
                        TextColor(Color::srgb(0.84, 0.96, 1.0)),
                    ));
                    recall
                        .spawn((
                            BackgroundColor(PANEL),
                            Node {
                                height: Val::Px(4.0),
                                ..default()
                            },
                        ))
                        .with_children(|strip| {
                            strip.spawn((
                                Meter::Recall,
                                BackgroundColor(Color::srgb(0.32, 0.88, 1.0)),
                                Node {
                                    width: Val::Percent(0.0),
                                    ..default()
                                },
                            ));
                        });
                });
            panel.spawn((
                Readout::Summary,
                Text::default(),
                font(16.0),
                TextColor(TEXT),
            ));
            for (meter, color) in [
                (Meter::Health, Color::srgb(0.24, 0.76, 0.65)),
                (Meter::Mana, Color::srgb(0.34, 0.61, 0.94)),
                (Meter::Experience, Color::srgb(0.95, 0.68, 0.29)),
            ] {
                panel
                    .spawn((
                        BackgroundColor(CARD),
                        Node {
                            height: Val::Px(4.0),
                            ..default()
                        },
                    ))
                    .with_children(|strip| {
                        strip.spawn((
                            meter,
                            BackgroundColor(color),
                            Node {
                                width: Val::Percent(0.0),
                                ..default()
                            },
                        ));
                    });
            }
            panel.spawn((
                Readout::Vitals,
                Text::default(),
                font(12.0),
                TextColor(TEXT),
            ));
            skill_panel::spawn_combat_hud_strip(
                panel,
                initial_hero,
                assets.as_deref(),
                SkillPanelFormat::combat_hud(),
                CARD,
                PANEL,
                TEXT,
                |card, index| {
                    card.insert((AbilityCard(index), AbilityFeedback::default()));
                },
                |card, index| {
                    card.spawn((
                        Readout::Ability(index),
                        Text::default(),
                        font(12.0),
                        TextColor(TEXT),
                    ));
                    card.spawn((
                        Button,
                        Hovered::default(),
                        RankButton(index),
                        BackgroundColor(PANEL),
                        Node {
                            display: Display::None,
                            justify_content: JustifyContent::Center,
                            padding: UiRect::vertical(Val::Px(2.0)),
                            ..default()
                        },
                    ))
                    .with_children(|button| {
                        button.spawn((
                            Readout::RankBinding(index),
                            Text::default(),
                            font(11.0),
                            TextColor(TEXT),
                        ));
                    });
                },
            );
            panel
                .spawn(Node {
                    column_gap: Val::Px(5.0),
                    align_items: AlignItems::Center,
                    padding: UiRect::top(Val::Px(3.0)),
                    ..default()
                })
                .with_children(|bar| {
                    bar.spawn((
                        BackgroundColor(CARD),
                        Node {
                            padding: UiRect::axes(Val::Px(7.0), Val::Px(3.0)),
                            ..default()
                        },
                    ))
                    .with_children(|gold| {
                        gold.spawn((
                            Readout::Gold,
                            Text::default(),
                            font(12.0),
                            TextColor(Color::srgb(0.98, 0.82, 0.36)),
                        ));
                    });
                    for slot in 0..MAX_ITEM_SLOTS {
                        bar.spawn((
                            BackgroundColor(CARD),
                            Node {
                                min_width: Val::Px(38.0),
                                justify_content: JustifyContent::Center,
                                padding: UiRect::axes(Val::Px(5.0), Val::Px(3.0)),
                                ..default()
                            },
                        ))
                        .with_children(|box_node| {
                            box_node.spawn((
                                Readout::ItemSlot(slot),
                                Text::default(),
                                font(11.0),
                                TextColor(TEXT),
                            ));
                        });
                    }
                    bar.spawn((
                        BackgroundColor(Color::srgb(0.11, 0.21, 0.27)),
                        Node {
                            flex_grow: 1.0,
                            justify_content: JustifyContent::Center,
                            padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                            ..default()
                        },
                    ))
                    .with_children(|relic| {
                        relic.spawn((
                            Readout::Relic,
                            Text::default(),
                            font(11.0),
                            TextColor(Color::srgb(0.84, 0.96, 1.0)),
                        ));
                    });
                });
        });
    commands
        .spawn((
            TargetPanel,
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                top: Val::Px(14.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|row| {
            row.spawn((
                BackgroundColor(PANEL),
                Node {
                    width: Val::Px(236.0),
                    max_width: Val::Percent(46.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(4.0),
                    padding: UiRect::all(Val::Px(8.0)),
                    ..default()
                },
            ))
            .with_children(|panel| {
                panel.spawn((TargetText, Text::default(), font(14.0), TextColor(TEXT)));
                panel
                    .spawn((
                        BackgroundColor(CARD),
                        Node {
                            height: Val::Px(5.0),
                            ..default()
                        },
                    ))
                    .with_children(|strip| {
                        strip.spawn((
                            TargetMeter,
                            BackgroundColor(Color::srgb(0.97, 0.37, 0.25)),
                            Node {
                                width: Val::Percent(0.0),
                                ..default()
                            },
                        ));
                    });
            });
        });
}

#[cfg(test)]
use crosswinds_sim::{AbilityDefinition, AbilityState};

#[cfg(test)]
fn tooltip_lines(ability: &AbilityDefinition, state: &AbilityState) -> [String; 3] {
    let description = ability.id.meta().tooltip;
    let rank = ability.ranks.get(state.rank.saturating_sub(1));
    let stats = rank.map_or_else(
        || format!("{:.0} mana", ability.mana),
        |rank| {
            let status = if state.rank == 0 {
                format!("Unlocks at level {}", rank.level)
            } else if state.cooldown > 0.0 {
                format!("{:.1}s remaining", state.cooldown)
            } else {
                format!("Rank {}", state.rank)
            };
            format!(
                "{:.0} mana · {:.1}s cooldown\n{status}",
                ability.mana, rank.cooldown
            )
        },
    );
    [ability.name.clone(), description.into(), stats]
}

#[cfg(test)]
#[test]
fn tooltip_uses_the_ability_definition_and_current_rank() {
    let game = crosswinds_sim::MatchState::new(crosswinds_sim::HeroId::Sable);
    let (ability, _) = game.hero.abilities().nth(3).unwrap();
    let locked = tooltip_lines(
        ability,
        &AbilityState {
            rank: 0,
            cooldown: 0.0,
        },
    );
    assert_eq!(locked[0], "Volley");
    assert_eq!(
        locked[1],
        "Fan five feathered bolts across the wind, raking a wide cone with rapid piercing fire."
    );
    assert_eq!(locked[2], "100 mana · 20.0s cooldown\nUnlocks at level 6");
    let casting = tooltip_lines(
        ability,
        &AbilityState {
            rank: 2,
            cooldown: 3.2,
        },
    );
    assert_eq!(casting[2], "100 mana · 19.0s cooldown\n3.2s remaining");
}

fn cc_badge_label(mask: CcMask) -> Option<String> {
    let mut tags = Vec::new();
    if mask.stunned {
        tags.push("STUNNED");
    }
    if mask.rooted {
        tags.push("ROOTED");
    }
    if mask.silenced {
        tags.push("SILENCED");
    }
    if mask.cc_immune {
        tags.push("CC IMMUNE");
    }
    (!tags.is_empty()).then(|| tags.join(" · "))
}

pub(crate) fn format_effective_stats_summary(stats: EffectiveStats) -> String {
    let mut parts = vec![
        format!("AD {:.0}", stats.attack_damage),
        format!("ARM {:.0}", stats.armor),
    ];
    if stats.cooldown_haste > 0.0 {
        parts.push(format!("AH {:.0}", stats.cooldown_haste));
    }
    if (stats.ability_power_scale - 1.0).abs() > 0.005 {
        parts.push(format!("AP {:.0}%", stats.ability_power_scale * 100.0));
    }
    if (stats.healing_received_scale - 1.0).abs() > 0.005 {
        parts.push(format!("HEAL {:.0}%", stats.healing_received_scale * 100.0));
    }
    parts.join("  ")
}

fn refresh(
    game: Res<Game>,
    settings: Res<ClientSettings>,
    spectator: Option<Res<crate::spectator::SpectatorState>>,
    mut root: Query<&mut Visibility, With<CombatHudRoot>>,
    mut cc_banner: Query<(&mut Node, &mut BackgroundColor), With<CcBannerContainer>>,
    mut recall_bar: Query<
        &mut Node,
        (
            With<RecallContainer>,
            Without<CcBannerContainer>,
            Without<Meter>,
        ),
    >,
    mut labels: Query<(&Readout, &mut Text)>,
    mut meters: Query<(&Meter, &mut Node), (Without<CcBannerContainer>, Without<RecallContainer>)>,
    seats: Option<Res<crate::script::ScriptSeats>>,
) {
    if spectator.is_some_and(|s| s.active) {
        for mut visibility in &mut root {
            visibility.set_if_neq(Visibility::Hidden);
        }
        return;
    }
    let game = &game.0;
    let hero = seats
        .as_ref()
        .map_or(&game.hero, |seats| seats.controlled(game));
    let stats = hero.effective_stats();
    let cc = hero.cc_mask();
    let cc_text = (hero.health > 0.0).then(|| cc_badge_label(cc)).flatten();
    if let Ok((mut banner_node, mut banner_bg)) = cc_banner.single_mut() {
        let display = if cc_text.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if banner_node.display != display {
            banner_node.display = display;
        }
        let color = if cc.stunned {
            Color::srgba(0.84, 0.56, 0.10, 0.94)
        } else if cc.silenced {
            Color::srgba(0.50, 0.18, 0.68, 0.94)
        } else if cc.rooted {
            Color::srgba(0.72, 0.22, 0.14, 0.94)
        } else {
            Color::srgba(0.24, 0.52, 0.44, 0.94)
        };
        if banner_bg.0 != color {
            banner_bg.0 = color;
        }
    }
    let recall_progress = (hero.health > 0.0)
        .then(|| hero.recall_progress())
        .flatten();
    if let Ok(mut recall_node) = recall_bar.single_mut() {
        let display = if recall_progress.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if recall_node.display != display {
            recall_node.display = display;
        }
    }
    let threshold = hero.xp_goal();
    for (meter, mut node) in &mut meters {
        let ratio = match meter {
            Meter::Health => hero.health / stats.max_health.max(1.0),
            Meter::Mana => {
                if stats.max_mana > 0.0 {
                    hero.mana / stats.max_mana
                } else {
                    0.0
                }
            }
            Meter::Experience => hero.xp / threshold,
            Meter::Recall => recall_progress.unwrap_or(0.0),
        };
        let width = Val::Percent(ratio.clamp(0.0, 1.0) * 100.0);
        if node.width != width {
            node.width = width;
        }
    }
    let catalog = ItemCatalog::global();
    for (readout, mut text) in &mut labels {
        let updated = match *readout {
            Readout::CcBanner => cc_text.clone().unwrap_or_default(),
            Readout::RecallLabel => recall_progress.map_or_else(String::new, |p| {
                let remaining = ((1.0 - p) * crosswinds_sim::RECALL_DURATION_SECONDS).max(0.0);
                format!("RECALLING TO BASE  {remaining:.1}s")
            }),
            Readout::Summary if game.arena_tickets().is_some() => format!("LV {}", hero.level),
            Readout::Summary => {
                let anchor = match game.anchor {
                    AnchorState::Ready => "Anchor ready".into(),
                    AnchorState::Scheduled { .. } => "Bridge opening".into(),
                    AnchorState::Capturing { remaining, .. } => {
                        format!("Capturing {remaining:.1}s")
                    }
                    AnchorState::Open { remaining }
                        if remaining < crate::storm_bridge::WARNING_SECONDS =>
                    {
                        format!("Closing {remaining:.1}s")
                    }
                    AnchorState::Open { remaining } => format!("Bridge {remaining:.1}s"),
                    AnchorState::Cooling { remaining } => format!("Anchor {remaining:.1}s"),
                };
                format!(
                    "LV {}   {}   Cores {:.0} / {:.0}",
                    hero.level, anchor, game.tide_core, game.gale_core
                )
            }
            Readout::Vitals => {
                let status = if hero.health <= 0.0 {
                    format!("Respawn {:.1}s", hero.respawn_time_remaining(game.time))
                } else if hero.skill_points > 0 {
                    format!("{} SP", hero.skill_points)
                } else {
                    format!("XP {:.0}/{threshold:.0}", hero.xp)
                };
                let mut vitals = format!(
                    "HP {:.0}/{:.0}   Mana {:.0}/{:.0}   {status}   {}",
                    hero.health,
                    stats.max_health,
                    hero.mana,
                    stats.max_mana,
                    format_effective_stats_summary(stats)
                );
                if hero.health > 0.0 {
                    let shield = hero.shield_amount();
                    if shield > 0.0 {
                        use std::fmt::Write;
                        let _ = write!(vitals, "   Shield {:.0}", shield.ceil());
                    }
                    if cc.slowed {
                        vitals.push_str("   Slowed");
                    }
                }
                vitals
            }
            Readout::Ability(slot) => {
                hero.abilities()
                    .nth(slot)
                    .map_or_else(String::new, |(definition, state)| {
                        let status = if state.rank == 0 {
                            definition.ranks.first().map_or_else(
                                || "Locked".into(),
                                |rank| {
                                    if hero.level >= rank.level {
                                        "Locked".into()
                                    } else {
                                        format!("Lv {}", rank.level)
                                    }
                                },
                            )
                        } else if cc.stunned {
                            "STUNNED".to_owned()
                        } else if cc.silenced {
                            "SILENCED".to_owned()
                        } else if game
                            .cast_view_for(hero.instance, 0.0)
                            .is_some_and(|cast| cast.ability == definition.id && cast.windup)
                        {
                            "Windup".to_owned()
                        } else if definition.id.active_in(game, hero) == Some(true) {
                            if state.cooldown > 0.0 {
                                format!("Active · CD {:.1}s", state.cooldown)
                            } else {
                                "Active".to_owned()
                            }
                        } else if state.cooldown > 0.0 {
                            format!("R{}  {:.1}s", state.rank, state.cooldown)
                        } else {
                            format!("R{}  {:.0} MP", state.rank, definition.mana)
                        };
                        format!(
                            "{} {}\n{status}",
                            settings.bindings().get(Control::Ability(slot)).label(),
                            definition.name
                        )
                    })
            }
            Readout::RankBinding(slot) => {
                format!(
                    "+ Rank  {}",
                    settings.bindings().get(Control::Rank(slot)).label()
                )
            }
            Readout::Gold => {
                let shop_key = settings.bindings().get(Control::Shop).label();
                format!("{}g [{shop_key}]", hero.inventory.gold)
            }
            Readout::ItemSlot(slot) => hero
                .inventory
                .items
                .get(slot)
                .and_then(|item| *item)
                .and_then(|id| catalog.get(id))
                .map_or_else(|| "·".into(), |def| def.short_tag.clone()),
            Readout::Relic => {
                let relic_key = settings.bindings().get(Control::Relic).label();
                match hero.inventory.relic {
                    Some(relic) if relic.cooldown > 0.0 => {
                        format!(
                            "[{relic_key}] {} {:.0}s",
                            relic.id.short_tag(),
                            relic.cooldown.ceil()
                        )
                    }
                    Some(relic) => format!("[{relic_key}] {}", relic.id.short_tag()),
                    None => format!("[{relic_key}] Relic"),
                }
            }
        };
        if **text != updated {
            **text = updated;
        }
    }
}

type RankButtons<'w, 's> = Query<
    'w,
    's,
    (
        &'static RankButton,
        &'static Hovered,
        Option<Ref<'static, Pressed>>,
        &'static mut Node,
        &'static mut BackgroundColor,
    ),
>;

fn rank_buttons(
    game: Res<Game>,
    look: Res<ShoulderLook>,
    mut input: ResMut<PlayerInput>,
    mut buttons: RankButtons,
    seats: Option<Res<crate::script::ScriptSeats>>,
) {
    let hero = seats
        .as_ref()
        .map_or(&game.0.hero, |seats| seats.controlled(&game.0));
    for (button, hovered, pressed, mut node, mut color) in &mut buttons {
        let Some((ability, _)) = hero.abilities().nth(button.0) else {
            continue;
        };
        let eligible = hero.can_rank_up(ability.id);
        let display = if eligible {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
        let tint = if look.cursor_mode == CursorMode::CombatHud
            && eligible
            && (hovered.get() || pressed.is_some())
        {
            Color::srgb(0.20, 0.43, 0.46)
        } else {
            PANEL
        };
        if color.0 != tint {
            color.0 = tint;
        }
        if look.cursor_mode == CursorMode::CombatHud
            && eligible
            && pressed.is_some_and(|state| state.is_added())
        {
            input.pending.push(MatchCommand::RankUp {
                ability: ability.id,
            });
        }
    }
}

fn target_health(
    (game, look): (Res<Game>, Res<ShoulderLook>),
    (previous, fixed): (Res<crate::PreviousPositions>, Res<Time<Fixed>>),
    window: Query<&Window, With<PrimaryWindow>>,
    mut root: Query<(&mut Visibility, &mut Node), With<TargetPanel>>,
    mut label: Query<&mut Text, With<TargetText>>,
    mut fill: Query<&mut Node, (With<TargetMeter>, Without<TargetPanel>)>,
    (seats, online): (
        Option<Res<crate::script::ScriptSeats>>,
        Option<Res<crate::net::Online>>,
    ),
) {
    let Ok((mut visible, mut root)) = root.single_mut() else {
        return;
    };
    let compact = window.single().is_ok_and(|window| window.width() < 820.0);
    let alignment = if compact {
        JustifyContent::FlexStart
    } else {
        JustifyContent::Center
    };
    if root.justify_content != alignment {
        root.justify_content = alignment;
        root.padding.left = Val::Px(if compact { 12.0 } else { 0.0 });
    }
    let hero = seats
        .as_ref()
        .map_or(&game.0.hero, |seats| seats.controlled(&game.0));
    let aiming_from_view = seats
        .as_ref()
        .is_none_or(|seats| seats.viewed(&game.0).instance == hero.instance);
    let round = online.as_ref().and_then(|online| online.round.as_ref());
    let target = (look.captured && !look.orbiting() && aiming_from_view)
        .then(|| {
            let position =
                crate::camera_subject_position(&game.0, hero, &previous, fixed.overstep_fraction());
            crate::aim_at_position(&game.0, position, &look)
        })
        .and_then(|contact| contact.target)
        .and_then(|mut target| {
            if let (TargetKind::Hero(id), Some(round)) = (target.kind, round) {
                let vitals = round.latest_hero(id.into())?.vitals?;
                target.health = vitals.health;
                if vitals.max_health > 0.0 {
                    target.max_health = vitals.max_health;
                }
            }
            Some(target)
        });
    visible.set_if_neq(if target.is_some() {
        Visibility::Visible
    } else {
        Visibility::Hidden
    });
    let (Some(target), Ok(mut label), Ok(mut fill)) =
        (target, label.single_mut(), fill.single_mut())
    else {
        return;
    };
    let (name, target_cc) = match target.kind {
        TargetKind::Hero(id) => game
            .0
            .hero_instance(id)
            .map_or(("Enemy hero", None), |hero| {
                (
                    hero.definition.name.as_str(),
                    cc_badge_label(hero.cc_mask()),
                )
            }),
        TargetKind::Minion => ("Gale minion", None),
        TargetKind::Tower(TowerLine::Outer) => ("Outer tower", None),
        TargetKind::Tower(TowerLine::Middle) => ("Middle tower", None),
        TargetKind::Tower(TowerLine::Inner) => ("Inner tower", None),
        TargetKind::Tower(TowerLine::CoreGuard) => ("Core guard", None),
        TargetKind::Barge => ("Anchor barge", None),
        TargetKind::Core { protected: true } => ("Core / Shielded", None),
        TargetKind::Core { protected: false } => ("Core", None),
    };
    let text = match target_cc {
        Some(badge) => format!(
            "{name} [{badge}]\n{:.0} / {:.0}",
            target.health, target.max_health
        ),
        None => format!("{name}\n{:.0} / {:.0}", target.health, target.max_health),
    };
    if **label != text {
        **label = text;
    }
    let width = Val::Percent((target.health / target.max_health).clamp(0.0, 1.0) * 100.0);
    if fill.width != width {
        fill.width = width;
    }
}

fn hide_target(mut root: Query<&mut Visibility, With<TargetPanel>>) {
    if let Ok(mut root) = root.single_mut() {
        *root = Visibility::Hidden;
    }
}

#[cfg(test)]
mod tests {
    use crosswinds_sim::{HeroId, MatchState};

    use super::*;

    #[test]
    fn match_enter_shows_the_panel_while_rank_buttons_collapse() {
        let mut app = App::new();
        app.add_systems(Startup, (spawn, crate::show_match_hud).chain());
        app.update();
        let world = app.world_mut();
        let (root, visibility) = world
            .query_filtered::<(&Node, &Visibility), With<MatchHud>>()
            .single(world)
            .unwrap();
        assert_eq!(root.display, Display::Flex);
        assert_eq!(*visibility, Visibility::Visible);
        assert!(
            world
                .query_filtered::<&Node, With<RankButton>>()
                .iter(world)
                .all(|node| node.display == Display::None)
        );
    }

    #[test]
    fn clicking_a_rank_button_sends_a_command_only_with_the_hud_cursor() {
        let game = MatchState::new(HeroId::Sable);
        let ability = game.hero.definition.abilities[0].id;
        let mut app = App::new();
        app.insert_resource(Game(game))
            .init_resource::<PlayerInput>()
            .init_resource::<ShoulderLook>()
            .add_systems(Update, rank_buttons);
        let button = app
            .world_mut()
            .spawn((
                RankButton(0),
                Hovered::default(),
                Pressed,
                Node::default(),
                BackgroundColor(PANEL),
            ))
            .id();
        app.update();
        assert!(app.world().resource::<PlayerInput>().pending.is_empty());

        app.world_mut().resource_mut::<ShoulderLook>().cursor_mode = CursorMode::CombatHud;
        app.world_mut().entity_mut(button).remove::<Pressed>();
        app.world_mut().entity_mut(button).insert(Pressed);
        app.update();
        let commands = std::mem::take(&mut app.world_mut().resource_mut::<PlayerInput>().pending);
        assert_eq!(commands.len(), 1);
        assert!(
            matches!(commands[0], MatchCommand::RankUp { ability: actual } if actual == ability)
        );
        let mut game = app.world_mut().resource_mut::<Game>();
        assert!(game.0.apply_command(commands[0]));
        assert_eq!(game.0.hero.skill_points, 0);
    }

    #[test]
    fn cc_badge_and_effective_stats_summary_reflect_active_states() {
        assert_eq!(cc_badge_label(CcMask::default()), None);
        assert_eq!(
            cc_badge_label(CcMask {
                stunned: true,
                rooted: true,
                ..Default::default()
            }),
            Some("STUNNED · ROOTED".into())
        );
        assert_eq!(
            cc_badge_label(CcMask {
                silenced: true,
                ..Default::default()
            }),
            Some("SILENCED".into())
        );

        let mut game = MatchState::new(HeroId::Brann);
        game.hero.add_stat_mod(
            "hud_test",
            crosswinds_sim::StatModifiers {
                flat_attack_damage: 20.0,
                armor: 50.0,
                cooldown_haste: 25.0,
                ability_power_mult: 0.20,
                healing_received_mult: -0.40,
                ..Default::default()
            },
            5.0,
        );
        let summary = format_effective_stats_summary(game.hero.effective_stats());
        assert!(summary.contains("AD 75"), "summary: {summary}");
        assert!(summary.contains("ARM 50"), "summary: {summary}");
        assert!(summary.contains("AH 25"), "summary: {summary}");
        assert!(summary.contains("AP 120%"), "summary: {summary}");
        assert!(summary.contains("HEAL 60%"), "summary: {summary}");
    }
}
