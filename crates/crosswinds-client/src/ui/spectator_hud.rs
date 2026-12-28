use bevy::{picking::hover::Hovered, prelude::*, ui::Pressed, ui_widgets::Button};
use crosswinds_protocol::spectator::{SpectatorEvent, SpectatorEventKind};
use crosswinds_sim::{CombatBody, Friend, HeroId, Player, Team, TeamRole};

use crate::{
    Game,
    hud_input::CursorMode,
    menu::Screen,
    shoulder::ShoulderLook,
    spectator::{SpectatorCameraMode, SpectatorState},
    ui_style as style,
};

pub(crate) struct SpectatorHud;

impl Plugin for SpectatorHud {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn).add_systems(
            Update,
            (
                handle_buttons,
                handle_timeline_scrub,
                refresh_visibility_and_ribbon,
                refresh_team_cards,
                refresh_transport_and_events,
            )
                .chain(),
        );
    }
}

#[derive(Component)]
struct SpectatorRoot;

#[derive(Clone, Copy, Component)]
enum Control {
    FollowHero(Team, usize),
    TogglePause,
    StepBack,
    StepForward,
    Speed(u8),
    GoLive,
    CameraMode(CameraButton),
    CycleFog,
    ToggleScoreboard,
    JumpEvent(usize),
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum CameraButton {
    Free,
    Follow,
    Auto,
}

#[derive(Component)]
enum RibbonText {
    TideScore,
    Center,
    GaleScore,
    Details,
    PolicyBadge,
}

#[derive(Component)]
struct PolicyBadgeBg;

#[derive(Component)]
struct TeamCard {
    team: Team,
    role_idx: usize,
}

#[derive(Component)]
struct HeroNameText(Team, usize);

#[derive(Component)]
struct HeroKdaText(Team, usize);

#[derive(Component)]
struct HeroHpBar(Team, usize);

#[derive(Component)]
struct HeroMpBar(Team, usize);

#[derive(Component)]
struct HeroUltDot(Team, usize);

#[derive(Component)]
struct HeroRespawnBadge(Team, usize);

#[derive(Component)]
struct PauseLabel;

#[derive(Component)]
struct SpeedChip(u8);

#[derive(Component)]
struct ModeChip(CameraButton);

#[derive(Component)]
struct FogLabel;

#[derive(Component)]
struct EventChip(usize);

#[derive(Component)]
struct EventChipText(usize);

#[derive(Component)]
struct TimelineTooltip;

#[derive(Component)]
struct TimelineTrack;

#[derive(Component)]
struct TimelineProgress;

#[derive(Component)]
struct TimelinePip(usize);

const SPEEDS: [f32; 4] = [0.5, 1.0, 2.0, 4.0];
const SPEED_LABELS: [&str; 4] = ["0.5×", "1×", "2×", "4×"];

fn spawn(mut commands: Commands, assets: Option<Res<AssetServer>>, game: Option<Res<Game>>) {
    let hero_portrait = |team: Team, role_idx: usize| -> Option<Handle<Image>> {
        let assets = assets.as_ref()?;
        let game = game.as_ref()?;
        let role = TeamRole::ALL[role_idx];
        let hero = game.0.hero_instance(role.hero(team))?;
        let slug = match hero.definition().id {
            HeroId::Brann => "brann",
            HeroId::Sable => "sable",
            HeroId::Ione => "ione",
            HeroId::Pip => "pip",
            HeroId::Kestral => "kestral",
            HeroId::Vesper => "vesper",
        };
        Some(assets.load(format!("embedded://heroes/{slug}-portrait.png")))
    };

    commands
        .spawn((
            SpectatorRoot,
            Visibility::Hidden,
            Pickable::IGNORE,
            GlobalZIndex(18),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
        ))
        .with_children(|root| {
            // Top-center match ribbon
            root.spawn((
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    top: Val::Px(14.0),
                    left: Val::ZERO,
                    right: Val::ZERO,
                    justify_content: JustifyContent::Center,
                    ..default()
                },
            ))
            .with_children(|holder| {
                holder
                    .spawn((
                        BackgroundColor(style::PANEL.with_alpha(0.92)),
                        BorderColor::all(style::RULE),
                        Node {
                            min_width: Val::Px(376.0),
                            padding: UiRect::axes(Val::Px(16.0), Val::Px(8.0)),
                            flex_direction: FlexDirection::Column,
                            align_items: AlignItems::Center,
                            row_gap: Val::Px(4.0),
                            border: UiRect::all(Val::Px(1.0)),
                            border_radius: BorderRadius::all(Val::Px(12.0)),
                            ..default()
                        },
                    ))
                    .with_children(|ribbon| {
                        ribbon
                            .spawn(Node {
                                width: Val::Percent(100.0),
                                justify_content: JustifyContent::SpaceBetween,
                                align_items: AlignItems::Baseline,
                                column_gap: Val::Px(18.0),
                                ..default()
                            })
                            .with_children(|row| {
                                row.spawn((
                                    RibbonText::TideScore,
                                    Text::new("Tide 0"),
                                    style::heading(20.0),
                                    TextColor(style::MINT),
                                ));
                                row.spawn((
                                    RibbonText::Center,
                                    Text::new("Gale Reach · 00:00"),
                                    style::heading(16.0),
                                    TextColor(style::CREAM),
                                ));
                                row.spawn((
                                    RibbonText::GaleScore,
                                    Text::new("0 Gale"),
                                    style::heading(20.0),
                                    TextColor(style::PEACH),
                                ));
                            });
                        ribbon.spawn((
                            Node {
                                width: Val::Percent(100.0),
                                height: Val::Px(1.0),
                                ..default()
                            },
                            BackgroundColor(style::RULE),
                        ));
                        ribbon
                            .spawn(Node {
                                align_items: AlignItems::Center,
                                column_gap: Val::Px(10.0),
                                ..default()
                            })
                            .with_children(|sub| {
                                sub.spawn((
                                    RibbonText::Details,
                                    Text::new("Towers 6–6 · Cores 100% / 100%"),
                                    style::text(12.0),
                                    TextColor(style::MUTED),
                                ));
                                sub.spawn((
                                    PolicyBadgeBg,
                                    BackgroundColor(style::MINT),
                                    Node {
                                        padding: UiRect::axes(Val::Px(7.0), Val::Px(2.0)),
                                        border_radius: BorderRadius::all(Val::Px(5.0)),
                                        ..default()
                                    },
                                ))
                                .with_children(|badge| {
                                    badge.spawn((
                                        RibbonText::PolicyBadge,
                                        Text::new("LIVE"),
                                        style::heading(10.5),
                                        TextColor(style::INK),
                                    ));
                                });
                            });
                    });
            });

            // Flanking team strips (Tide left F1-F5, Gale right 6-0)
            for (team, is_left) in [(Team::Tide, true), (Team::Gale, false)] {
                let accent = if is_left { style::MINT } else { style::PEACH };
                root.spawn((
                    Pickable::IGNORE,
                    Node {
                        position_type: PositionType::Absolute,
                        top: Val::Px(20.0),
                        left: if is_left { Val::Px(14.0) } else { Val::Auto },
                        right: if is_left { Val::Auto } else { Val::Px(14.0) },
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(7.0),
                        ..default()
                    },
                ))
                .with_children(|strip| {
                    for role_idx in 0..5 {
                        let hotkey = if is_left {
                            format!("F{}", role_idx + 1)
                        } else {
                            format!("{}", (role_idx + 6) % 10)
                        };
                        let portrait = hero_portrait(team, role_idx);
                        strip
                            .spawn((
                                Button,
                                Hovered::default(),
                                TeamCard { team, role_idx },
                                Control::FollowHero(team, role_idx),
                                BackgroundColor(style::PANEL.with_alpha(0.90)),
                                BorderColor::all(style::RULE),
                                Node {
                                    width: Val::Px(202.0),
                                    padding: UiRect::all(Val::Px(7.0)),
                                    column_gap: Val::Px(8.0),
                                    align_items: AlignItems::Center,
                                    flex_direction: if is_left {
                                        FlexDirection::Row
                                    } else {
                                        FlexDirection::RowReverse
                                    },
                                    border: UiRect::all(Val::Px(1.0)),
                                    border_radius: BorderRadius::all(Val::Px(10.0)),
                                    ..default()
                                },
                            ))
                            .with_children(|card| {
                                // Portrait + hotkey badge
                                card.spawn((
                                    BackgroundColor(style::CARD),
                                    Node {
                                        width: Val::Px(40.0),
                                        height: Val::Px(40.0),
                                        flex_shrink: 0.0,
                                        border_radius: BorderRadius::all(Val::Px(7.0)),
                                        overflow: Overflow::clip(),
                                        ..default()
                                    },
                                ))
                                .with_children(|box_node| {
                                    if let Some(handle) = portrait {
                                        box_node.spawn((
                                            ImageNode::new(handle),
                                            Node {
                                                width: Val::Percent(100.0),
                                                height: Val::Percent(100.0),
                                                ..default()
                                            },
                                        ));
                                    }
                                    box_node
                                        .spawn((
                                            BackgroundColor(style::INK.with_alpha(0.88)),
                                            Node {
                                                position_type: PositionType::Absolute,
                                                top: Val::Px(2.0),
                                                left: Val::Px(2.0),
                                                padding: UiRect::axes(Val::Px(4.0), Val::Px(1.0)),
                                                border_radius: BorderRadius::all(Val::Px(4.0)),
                                                ..default()
                                            },
                                        ))
                                        .with_children(|hk| {
                                            hk.spawn((
                                                Text::new(hotkey),
                                                style::heading(9.5),
                                                TextColor(style::CREAM),
                                            ));
                                        });
                                    box_node.spawn((
                                        HeroRespawnBadge(team, role_idx),
                                        Text::default(),
                                        style::heading(14.0),
                                        TextColor(style::PEACH),
                                        Node {
                                            position_type: PositionType::Absolute,
                                            bottom: Val::Px(2.0),
                                            right: Val::Px(3.0),
                                            ..default()
                                        },
                                    ));
                                });

                                // Name + ult dot + bars + K/D/A
                                card.spawn(Node {
                                    flex_grow: 1.0,
                                    min_width: Val::Px(0.0),
                                    flex_direction: FlexDirection::Column,
                                    row_gap: Val::Px(4.0),
                                    ..default()
                                })
                                .with_children(|info| {
                                    info.spawn(Node {
                                        width: Val::Percent(100.0),
                                        justify_content: JustifyContent::SpaceBetween,
                                        align_items: AlignItems::Center,
                                        ..default()
                                    })
                                    .with_children(|top| {
                                        top.spawn((
                                            HeroNameText(team, role_idx),
                                            Text::new(TeamRole::ALL[role_idx].label()),
                                            style::heading(13.0),
                                            TextColor(style::CREAM),
                                        ));
                                        top.spawn((
                                            HeroUltDot(team, role_idx),
                                            BackgroundColor(accent),
                                            Node {
                                                width: Val::Px(8.0),
                                                height: Val::Px(8.0),
                                                border_radius: BorderRadius::all(Val::Px(4.0)),
                                                ..default()
                                            },
                                        ));
                                    });
                                    // HP bar
                                    info.spawn((
                                        BackgroundColor(style::CARD),
                                        Node {
                                            width: Val::Percent(100.0),
                                            height: Val::Px(5.0),
                                            border_radius: BorderRadius::all(Val::Px(2.0)),
                                            ..default()
                                        },
                                    ))
                                    .with_children(|track| {
                                        track.spawn((
                                            HeroHpBar(team, role_idx),
                                            BackgroundColor(accent),
                                            Node {
                                                width: Val::Percent(100.0),
                                                height: Val::Percent(100.0),
                                                border_radius: BorderRadius::all(Val::Px(2.0)),
                                                ..default()
                                            },
                                        ));
                                    });
                                    // MP bar + KDA
                                    info.spawn(Node {
                                        width: Val::Percent(100.0),
                                        align_items: AlignItems::Center,
                                        column_gap: Val::Px(6.0),
                                        ..default()
                                    })
                                    .with_children(|bottom| {
                                        bottom
                                            .spawn((
                                                BackgroundColor(style::CARD),
                                                Node {
                                                    flex_grow: 1.0,
                                                    height: Val::Px(4.0),
                                                    border_radius: BorderRadius::all(Val::Px(2.0)),
                                                    ..default()
                                                },
                                            ))
                                            .with_children(|track| {
                                                track.spawn((
                                                    HeroMpBar(team, role_idx),
                                                    BackgroundColor(Color::srgb(0.36, 0.65, 0.96)),
                                                    Node {
                                                        width: Val::Percent(100.0),
                                                        height: Val::Percent(100.0),
                                                        border_radius: BorderRadius::all(Val::Px(
                                                            2.0,
                                                        )),
                                                        ..default()
                                                    },
                                                ));
                                            });
                                        bottom.spawn((
                                            HeroKdaText(team, role_idx),
                                            Text::new("0/0/0"),
                                            style::text(11.0),
                                            TextColor(style::MUTED),
                                        ));
                                    });
                                });
                            });
                    }
                });
            }

            // Bottom-left event chips & hotkey hint
            root.spawn((
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    bottom: Val::Px(16.0),
                    left: Val::Px(14.0),
                    max_width: Val::Px(296.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(5.0),
                    ..default()
                },
            ))
            .with_children(|left| {
                for slot in 0..2 {
                    let accent = if slot == 0 { style::PEACH } else { style::LOSS };
                    left.spawn((
                        Button,
                        Hovered::default(),
                        EventChip(slot),
                        Control::JumpEvent(slot),
                        BackgroundColor(style::PANEL.with_alpha(0.92)),
                        BorderColor::all(style::RULE),
                        Node {
                            display: Display::None,
                            padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(8.0),
                            border: UiRect::all(Val::Px(1.0)),
                            border_radius: BorderRadius::all(Val::Px(8.0)),
                            ..default()
                        },
                    ))
                    .with_children(|chip| {
                        chip.spawn((
                            BackgroundColor(accent),
                            Node {
                                width: Val::Px(8.0),
                                height: Val::Px(8.0),
                                border_radius: BorderRadius::all(Val::Px(4.0)),
                                ..default()
                            },
                        ));
                        chip.spawn((
                            EventChipText(slot),
                            Text::default(),
                            style::text(12.0),
                            TextColor(style::CREAM),
                        ));
                        chip.spawn((
                            Text::new(if slot == 0 { "F" } else { "G" }),
                            style::heading(11.0),
                            TextColor(style::PINK),
                        ));
                    });
                }
                left.spawn((
                    BackgroundColor(style::PANEL.with_alpha(0.82)),
                    Node {
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::Wrap,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(8.0),
                        row_gap: Val::Px(2.0),
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                        border_radius: BorderRadius::all(Val::Px(8.0)),
                        ..default()
                    },
                ))
                .with_children(|hints| {
                    for (key, desc) in [
                        ("WASD/Arrows", "pan"),
                        ("M-drag", "pan"),
                        ("R-drag", "orbit"),
                        ("Wheel", "zoom"),
                        ("Shift", "boost"),
                        ("1-5/F1-F5", "Tide"),
                        ("6-0", "Gale"),
                        ("V", "chase"),
                        ("Space", "lock"),
                        ("C", "auto"),
                        ("F/G/,/.", "events"),
                        ("-/=", "speed"),
                        ("L", "live"),
                        ("H/U", "UI"),
                    ] {
                        hints
                            .spawn(Node {
                                align_items: AlignItems::Center,
                                column_gap: Val::Px(3.0),
                                ..default()
                            })
                            .with_children(|pair| {
                                pair.spawn((
                                    Text::new(key),
                                    style::heading(10.0),
                                    TextColor(style::PINK),
                                ));
                                pair.spawn((
                                    Text::new(desc),
                                    style::text(10.0),
                                    TextColor(style::CREAM.with_alpha(0.78)),
                                ));
                            });
                    }
                });
            });

            // Bottom-center transport & timeline dock
            root.spawn((
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    bottom: Val::Px(16.0),
                    left: Val::ZERO,
                    right: Val::ZERO,
                    justify_content: JustifyContent::Center,
                    ..default()
                },
            ))
            .with_children(|holder| {
                holder
                    .spawn((
                        BackgroundColor(style::PANEL.with_alpha(0.94)),
                        BorderColor::all(style::RULE),
                        Node {
                            width: Val::Px(640.0),
                            max_width: Val::Percent(52.0),
                            padding: UiRect::axes(Val::Px(11.0), Val::Px(8.0)),
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(10.0),
                            border: UiRect::all(Val::Px(1.0)),
                            border_radius: BorderRadius::all(Val::Px(14.0)),
                            ..default()
                        },
                    ))
                    .with_children(|dock| {
                        // Left cluster: transport + speed + LIVE
                        dock.spawn(Node {
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(5.0),
                            flex_shrink: 0.0,
                            ..default()
                        })
                        .with_children(|left| {
                            left.spawn(Node {
                                column_gap: Val::Px(4.0),
                                align_items: AlignItems::Center,
                                ..default()
                            })
                            .with_children(|row| {
                                small_btn(row, Control::TogglePause, PauseLabel, "Pause");
                                small_btn_plain(row, Control::StepBack, "<");
                                small_btn_plain(row, Control::StepForward, ">");
                                small_btn_plain(row, Control::GoLive, "LIVE");
                            });
                            left.spawn(Node {
                                column_gap: Val::Px(3.0),
                                ..default()
                            })
                            .with_children(|row| {
                                for (idx, label) in SPEED_LABELS.into_iter().enumerate() {
                                    row.spawn((
                                        Button,
                                        Hovered::default(),
                                        SpeedChip(idx as u8),
                                        Control::Speed(idx as u8),
                                        BackgroundColor(if idx == 1 {
                                            style::PINK
                                        } else {
                                            style::SURFACE
                                        }),
                                        Node {
                                            padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
                                            border_radius: BorderRadius::all(Val::Px(5.0)),
                                            ..default()
                                        },
                                    ))
                                    .with_children(|chip| {
                                        chip.spawn((
                                            Text::new(label),
                                            style::heading(10.5),
                                            TextColor(if idx == 1 {
                                                style::INK
                                            } else {
                                                style::CREAM
                                            }),
                                        ));
                                    });
                                }
                            });
                        });

                        // Center cluster: timeline scrubber + pips + tooltip
                        dock.spawn(Node {
                            flex_grow: 1.0,
                            min_width: Val::Px(140.0),
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(5.0),
                            ..default()
                        })
                        .with_children(|center| {
                            center.spawn((
                                TimelineTooltip,
                                Text::default(),
                                style::text(11.0),
                                TextColor(style::CREAM),
                            ));
                            center
                                .spawn((
                                    Button,
                                    Hovered::default(),
                                    TimelineTrack,
                                    BackgroundColor(style::SURFACE),
                                    Node {
                                        width: Val::Percent(100.0),
                                        height: Val::Px(10.0),
                                        border_radius: BorderRadius::all(Val::Px(5.0)),
                                        ..default()
                                    },
                                ))
                                .with_children(|track| {
                                    track.spawn((
                                        TimelineProgress,
                                        BackgroundColor(style::PINK),
                                        Node {
                                            width: Val::Percent(100.0),
                                            height: Val::Percent(100.0),
                                            border_radius: BorderRadius::all(Val::Px(3.0)),
                                            ..default()
                                        },
                                    ));
                                    for i in 0..8 {
                                        track.spawn((
                                            Button,
                                            Hovered::default(),
                                            TimelinePip(i),
                                            BackgroundColor(style::LOSS),
                                            Node {
                                                display: Display::None,
                                                position_type: PositionType::Absolute,
                                                top: Val::Px(-2.0),
                                                left: Val::Percent(0.0),
                                                width: Val::Px(12.0),
                                                height: Val::Px(12.0),
                                                border_radius: BorderRadius::all(Val::Px(6.0)),
                                                ..default()
                                            },
                                        ));
                                    }
                                });
                        });

                        // Right cluster: camera modes + fog + scoreboard
                        dock.spawn(Node {
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(5.0),
                            flex_shrink: 0.0,
                            ..default()
                        })
                        .with_children(|right| {
                            right
                                .spawn(Node {
                                    column_gap: Val::Px(4.0),
                                    ..default()
                                })
                                .with_children(|row| {
                                    for (mode, label) in [
                                        (CameraButton::Free, "Free"),
                                        (CameraButton::Follow, "Follow"),
                                        (CameraButton::Auto, "Auto"),
                                    ] {
                                        row.spawn((
                                            Button,
                                            Hovered::default(),
                                            ModeChip(mode),
                                            Control::CameraMode(mode),
                                            BackgroundColor(style::SURFACE),
                                            Node {
                                                padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
                                                border_radius: BorderRadius::all(Val::Px(6.0)),
                                                ..default()
                                            },
                                        ))
                                        .with_children(
                                            |chip| {
                                                chip.spawn((
                                                    Text::new(label),
                                                    style::heading(11.0),
                                                    TextColor(style::CREAM),
                                                ));
                                            },
                                        );
                                    }
                                });
                            right
                                .spawn(Node {
                                    column_gap: Val::Px(4.0),
                                    ..default()
                                })
                                .with_children(|row| {
                                    small_btn(row, Control::CycleFog, FogLabel, "Fog: Both");
                                    small_btn_plain(row, Control::ToggleScoreboard, "Tab Board");
                                });
                        });
                    });
            });
        });
}

fn small_btn<M: Component>(
    parent: &mut ChildSpawnerCommands,
    control: Control,
    marker: M,
    label: &str,
) {
    parent
        .spawn((
            Button,
            Hovered::default(),
            control,
            BackgroundColor(style::SURFACE),
            Node {
                padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                ..default()
            },
        ))
        .with_children(|btn| {
            btn.spawn((
                marker,
                Text::new(label),
                style::text(11.0),
                TextColor(style::CREAM),
            ));
        });
}

fn small_btn_plain(parent: &mut ChildSpawnerCommands, control: Control, label: &str) {
    parent
        .spawn((
            Button,
            Hovered::default(),
            control,
            BackgroundColor(style::SURFACE),
            Node {
                padding: UiRect::axes(Val::Px(7.0), Val::Px(3.0)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                ..default()
            },
        ))
        .with_children(|btn| {
            btn.spawn((Text::new(label), style::text(11.0), TextColor(style::CREAM)));
        });
}

fn handle_timeline_scrub(
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    track: Single<(&ComputedNode, &bevy::ui::UiGlobalTransform, &Hovered), With<TimelineTrack>>,
    pips: Query<&Hovered, (With<TimelinePip>, Without<TimelineTrack>)>,
    mut spectator: ResMut<SpectatorState>,
) {
    if !spectator.active || !mouse.pressed(MouseButton::Left) {
        return;
    }
    if pips.iter().any(|hovered| hovered.get()) {
        return;
    }
    let (node, transform, hovered) = *track;
    if !hovered.get() && !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let Ok(window) = windows.single() else {
        return;
    };
    let Some(cursor_logical) = window.cursor_position() else {
        return;
    };
    let scale = window.scale_factor();
    let cursor = cursor_logical * scale;
    let size = node.size();
    if size.x <= 1.0 {
        return;
    }
    let center_x = transform.translation.x;
    let left_x = center_x - size.x * 0.5;
    if !hovered.get() && (cursor.x < left_x || cursor.x > center_x + size.x * 0.5) {
        return;
    }
    let fraction = ((cursor.x - left_x) / size.x).clamp(0.0, 1.0);
    spectator.scrub_fraction = fraction;
    spectator.playback.seek_fraction(fraction);
}

fn handle_buttons(
    game: Res<Game>,
    mut spectator: ResMut<SpectatorState>,
    mut look: ResMut<ShoulderLook>,
    buttons: Query<(&Control, Option<Ref<Pressed>>), With<Button>>,
) {
    if !spectator.active {
        return;
    }
    for (control, pressed) in &buttons {
        if !pressed.is_some_and(|state| state.is_added()) {
            continue;
        }
        match *control {
            Control::FollowHero(team, role_idx) => {
                let hero = TeamRole::ALL[role_idx].hero(team);
                spectator.set_mode(SpectatorCameraMode::Follow(hero));
            }
            Control::TogglePause => {
                spectator.paused = !spectator.paused;
            }
            Control::StepBack => {
                spectator.step_playback(false);
            }
            Control::StepForward => {
                spectator.step_playback(true);
            }
            Control::Speed(idx) => {
                spectator.speed = SPEEDS[usize::from(idx).min(SPEEDS.len() - 1)];
            }
            Control::GoLive => {
                spectator.go_live();
            }
            Control::CameraMode(CameraButton::Free) => {
                spectator.set_mode(SpectatorCameraMode::Free);
            }
            Control::CameraMode(CameraButton::Follow) => {
                let hero = spectator.last_followed;
                spectator.set_mode(SpectatorCameraMode::Follow(hero));
            }
            Control::CameraMode(CameraButton::Auto) => {
                spectator.set_mode(SpectatorCameraMode::Auto);
            }
            Control::CycleFog => {
                spectator.cycle_fog();
            }
            Control::ToggleScoreboard => {
                look.cursor_mode = if look.cursor_mode == CursorMode::Scoreboard {
                    CursorMode::Menu
                } else {
                    CursorMode::Scoreboard
                };
            }
            Control::JumpEvent(slot) => {
                let target = latest_events(&spectator).get(slot).map(|e| (*e).clone());
                let max_time = spectator
                    .timeline
                    .iter()
                    .next_back()
                    .map_or(game.0.time, |e| e.time_seconds.max(game.0.time))
                    .max(1.0);
                if let Some(event) = target {
                    spectator.jump_to(event, max_time);
                }
            }
        }
    }
}

fn latest_events(spectator: &SpectatorState) -> Vec<&SpectatorEvent> {
    let mut out = Vec::new();
    if let Some(tower) = spectator.timeline.latest_of_kind(&[
        SpectatorEventKind::TowerAttack,
        SpectatorEventKind::TowerFall,
    ]) {
        out.push(tower);
    }
    if let Some(fight) = spectator
        .timeline
        .latest_of_kind(&[SpectatorEventKind::Fight, SpectatorEventKind::Kill])
    {
        out.push(fight);
    }
    out
}

fn refresh_visibility_and_ribbon(
    screen: Res<State<Screen>>,
    game: Res<Game>,
    spectator: Res<SpectatorState>,
    mut root: Single<&mut Visibility, With<SpectatorRoot>>,
    mut ribbon_text: Query<(&RibbonText, &mut Text)>,
    mut policy_bg: Single<&mut BackgroundColor, With<PolicyBadgeBg>>,
) {
    let visible = *screen.get() == Screen::Playing && spectator.active && !spectator.hud_hidden;
    root.set_if_neq(if visible {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if !visible {
        return;
    }

    let total_secs = game.0.time.max(1.0) as u32;
    let map_name = if game.0.arena_tickets().is_some() {
        "The Bellring"
    } else {
        "Gale Reach"
    };
    let tide_kills: u32 = TeamRole::ALL
        .iter()
        .filter_map(|role| game.0.hero_instance(role.hero(Team::Tide)))
        .map(|h| h.stats().kills)
        .sum();
    let gale_kills: u32 = TeamRole::ALL
        .iter()
        .filter_map(|role| game.0.hero_instance(role.hero(Team::Gale)))
        .map(|h| h.stats().kills)
        .sum();
    let tide_towers = game
        .0
        .towers()
        .iter()
        .filter(|t| t.is_friend_of(Team::Tide) && t.is_alive())
        .count();
    let gale_towers = game
        .0
        .towers()
        .iter()
        .filter(|t| t.is_friend_of(Team::Gale) && t.is_alive())
        .count();
    let (badge_text, is_live) = spectator.policy_badge();
    policy_bg.0 = if is_live { style::MINT } else { style::PEACH };

    for (field, mut text) in &mut ribbon_text {
        let next = if let Some(tickets) = game.0.arena_tickets() {
            match field {
                RibbonText::TideScore => format!("Tide {}", tickets.tide),
                RibbonText::Center => {
                    format!(
                        "The Bellring · {:02}:{:02}",
                        total_secs / 60,
                        total_secs % 60
                    )
                }
                RibbonText::GaleScore => format!("{} Gale", tickets.gale),
                RibbonText::Details => {
                    if tickets.sudden_death {
                        "Sudden death · Barge live".into()
                    } else {
                        "Arena Tickets · Barge objective".into()
                    }
                }
                RibbonText::PolicyBadge => badge_text.clone(),
            }
        } else {
            let anchor_note = match game.0.anchor {
                crosswinds_sim::AnchorState::Ready => "Anchor ready",
                crosswinds_sim::AnchorState::Capturing { .. } => "Anchor capturing",
                crosswinds_sim::AnchorState::Scheduled { .. } => "Bridge opening",
                crosswinds_sim::AnchorState::Open { .. } => "Bridge open",
                crosswinds_sim::AnchorState::Cooling { .. } => "Anchor cooling",
            };
            match field {
                RibbonText::TideScore => format!("Tide {tide_kills}"),
                RibbonText::Center => {
                    format!("{map_name} · {:02}:{:02}", total_secs / 60, total_secs % 60)
                }
                RibbonText::GaleScore => format!("{gale_kills} Gale"),
                RibbonText::Details => format!(
                    "Towers {tide_towers}–{gale_towers} · Cores {:.0}% / {:.0}% · {anchor_note}",
                    (game.0.tide_core / 10.0).clamp(0.0, 100.0),
                    (game.0.gale_core / 10.0).clamp(0.0, 100.0),
                ),
                RibbonText::PolicyBadge => badge_text.clone(),
            }
        };
        text.set_if_neq(Text::new(next));
    }
}

fn refresh_team_cards(
    screen: Res<State<Screen>>,
    game: Res<Game>,
    spectator: Res<SpectatorState>,
    mut team_cards: Query<(&TeamCard, &mut BorderColor)>,
    mut names: Query<(&HeroNameText, &mut Text)>,
    mut kdas: Query<(&HeroKdaText, &mut Text), Without<HeroNameText>>,
    mut hp_bars: Query<(&HeroHpBar, &mut Node)>,
    mut mp_bars: Query<(&HeroMpBar, &mut Node), Without<HeroHpBar>>,
    mut ult_dots: Query<(&HeroUltDot, &mut BackgroundColor)>,
    mut respawns: Query<
        (&HeroRespawnBadge, &mut Text),
        (Without<HeroNameText>, Without<HeroKdaText>),
    >,
) {
    if *screen.get() != Screen::Playing || !spectator.active || spectator.hud_hidden {
        return;
    }

    for (card, mut border) in &mut team_cards {
        let hero_id = TeamRole::ALL[card.role_idx].hero(card.team);
        let present = game.0.hero_instance(hero_id).is_some();
        let followed = present && spectator.camera_mode == SpectatorCameraMode::Follow(hero_id);
        border.set_if_neq(BorderColor::all(if followed {
            style::PINK
        } else if present {
            style::RULE
        } else {
            style::RULE.with_alpha(0.32)
        }));
    }

    for (HeroNameText(team, idx), mut text) in &mut names {
        let id = TeamRole::ALL[*idx].hero(*team);
        if let Some(hero) = game.0.hero_instance(id) {
            let short = hero
                .definition()
                .name
                .split_once(',')
                .map_or(hero.definition().name.as_str(), |(name, _)| name);
            text.set_if_neq(Text::new(short));
        } else {
            text.set_if_neq(Text::new("—"));
        }
    }

    for (HeroKdaText(team, idx), mut text) in &mut kdas {
        let id = TeamRole::ALL[*idx].hero(*team);
        if let Some(hero) = game.0.hero_instance(id) {
            let s = hero.stats();
            text.set_if_neq(Text::new(format!("{}/{}/{}", s.kills, s.deaths, s.assists)));
        }
    }

    for (HeroHpBar(team, idx), mut node) in &mut hp_bars {
        let id = TeamRole::ALL[*idx].hero(*team);
        let pct = game.0.hero_instance(id).map_or(0.0, |h| {
            let max_hp = h.effective_stats().max_health;
            if max_hp > 0.0 {
                (h.health() / max_hp * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            }
        });
        node.width = Val::Percent(pct);
    }

    for (HeroMpBar(team, idx), mut node) in &mut mp_bars {
        let id = TeamRole::ALL[*idx].hero(*team);
        let pct = game.0.hero_instance(id).map_or(0.0, |h| {
            let max_mp = h.effective_stats().max_mana;
            if max_mp > 0.0 {
                (h.mana().unwrap_or(0.0) / max_mp * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            }
        });
        node.width = Val::Percent(pct);
    }

    for (HeroUltDot(team, idx), mut bg) in &mut ult_dots {
        let id = TeamRole::ALL[*idx].hero(*team);
        let ready = game.0.hero_instance(id).is_some_and(|h| {
            h.is_alive()
                && h.abilities()
                    .next_back()
                    .is_some_and(|(_, ab)| ab.rank > 0 && ab.cooldown <= 0.0)
        });
        bg.0 = if ready {
            if *team == Team::Tide {
                style::MINT
            } else {
                style::PEACH
            }
        } else {
            style::SURFACE
        };
    }

    for (HeroRespawnBadge(team, idx), mut text) in &mut respawns {
        let id = TeamRole::ALL[*idx].hero(*team);
        let label = game.0.hero_instance(id).map_or_else(String::new, |h| {
            if h.is_alive() {
                String::new()
            } else {
                format!("{:.0}s", h.respawn_time_remaining(game.0.time).ceil())
            }
        });
        text.set_if_neq(Text::new(label));
    }
}

fn refresh_transport_and_events(
    screen: Res<State<Screen>>,
    game: Res<Game>,
    mut spectator: ResMut<SpectatorState>,
    mut pause_label: Single<&mut Text, With<PauseLabel>>,
    mut fog_label: Single<&mut Text, (With<FogLabel>, Without<PauseLabel>)>,
    mut speed_chips: Query<(&SpeedChip, &mut BackgroundColor, &Children)>,
    mut mode_chips: Query<(&ModeChip, &mut BackgroundColor, &Children), Without<SpeedChip>>,
    mut chip_texts: Query<
        &mut TextColor,
        (
            Without<PauseLabel>,
            Without<FogLabel>,
            Without<EventChipText>,
            Without<TimelineTooltip>,
        ),
    >,
    mut event_chips: Query<(&EventChip, &mut Node)>,
    mut event_texts: Query<(&EventChipText, &mut Text), (Without<PauseLabel>, Without<FogLabel>)>,
    mut tooltip: Single<
        &mut Text,
        (
            With<TimelineTooltip>,
            Without<EventChipText>,
            Without<PauseLabel>,
            Without<FogLabel>,
        ),
    >,
    mut progress: Single<&mut Node, (With<TimelineProgress>, Without<EventChip>)>,
    mut pips: Query<
        (
            &TimelinePip,
            &mut Node,
            &mut BackgroundColor,
            &Hovered,
            Option<Ref<Pressed>>,
        ),
        (
            Without<TimelineProgress>,
            Without<EventChip>,
            Without<SpeedChip>,
            Without<ModeChip>,
        ),
    >,
) {
    if *screen.get() != Screen::Playing || !spectator.active || spectator.hud_hidden {
        return;
    }

    pause_label.set_if_neq(Text::new(if spectator.paused { "Play" } else { "Pause" }));
    let fog_text = if spectator.can_cycle_fog() {
        spectator.fog_view.label()
    } else {
        "Fog: Locked"
    };
    fog_label.set_if_neq(Text::new(fog_text));

    for (chip, mut bg, children) in &mut speed_chips {
        let active = (spectator.speed - SPEEDS[usize::from(chip.0)]).abs() < 0.01;
        bg.0 = if active { style::PINK } else { style::SURFACE };
        let ink = if active { style::INK } else { style::CREAM };
        for child in children.iter() {
            if let Ok(mut color) = chip_texts.get_mut(child) {
                color.set_if_neq(TextColor(ink));
            }
        }
    }

    for (chip, mut bg, children) in &mut mode_chips {
        let active = matches!(
            (chip.0, spectator.camera_mode),
            (CameraButton::Free, SpectatorCameraMode::Free)
                | (CameraButton::Follow, SpectatorCameraMode::Follow(_))
                | (CameraButton::Auto, SpectatorCameraMode::Auto)
        );
        bg.0 = if active { style::PINK } else { style::SURFACE };
        let ink = if active { style::INK } else { style::CREAM };
        for child in children.iter() {
            if let Ok(mut color) = chip_texts.get_mut(child) {
                color.set_if_neq(TextColor(ink));
            }
        }
    }

    let alert_events = latest_events(&spectator);
    for (chip, mut node) in &mut event_chips {
        node.display = if chip.0 < alert_events.len() {
            Display::Flex
        } else {
            Display::None
        };
    }
    for (text_slot, mut text) in &mut event_texts {
        if let Some(event) = alert_events.get(text_slot.0) {
            text.set_if_neq(Text::new(format!("{} · {}", event.label, event.location)));
        }
    }

    let max_time = spectator
        .timeline
        .iter()
        .next_back()
        .map_or(game.0.time, |e| e.time_seconds.max(game.0.time))
        .max(1.0);
    if let Some(event) = spectator
        .hovered_event
        .as_ref()
        .or_else(|| spectator.timeline.iter().next_back())
    {
        let secs = event.time_seconds as u32;
        tooltip.set_if_neq(Text::new(format!(
            "{} · {} · {:02}:{:02}  [Jump]",
            event.label,
            event.location,
            secs / 60,
            secs % 60
        )));
    } else {
        tooltip.set_if_neq(Text::new("Timeline · live"));
    }

    progress.width = Val::Percent((spectator.scrub_fraction * 100.0).clamp(0.0, 100.0));
    let timeline_events: Vec<_> = spectator.timeline.iter().rev().take(8).collect();
    let mut hovered_pip_event = None;
    let mut clicked_pip_event = None;
    for (pip, mut node, mut bg, hovered, pressed) in &mut pips {
        if let Some(event) = timeline_events.get(pip.0) {
            node.display = Display::Flex;
            node.left = Val::Percent(((event.time_seconds / max_time) * 96.0).clamp(0.0, 96.0));
            bg.0 = match event.kind {
                SpectatorEventKind::Fight | SpectatorEventKind::Kill => style::LOSS,
                SpectatorEventKind::TowerAttack | SpectatorEventKind::TowerFall => style::PEACH,
                SpectatorEventKind::Objective => style::MINT,
            };
            if hovered.get() {
                hovered_pip_event = Some((*event).clone());
            }
            if pressed.is_some_and(|p| p.is_added()) {
                clicked_pip_event = Some((*event).clone());
            }
        } else {
            node.display = Display::None;
        }
    }
    if let Some(event) = clicked_pip_event {
        spectator.jump_to(event, max_time);
    } else if let Some(event) = hovered_pip_event {
        spectator.hovered_event = Some(event);
    }
}
