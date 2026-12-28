use bevy::{prelude::*, text::FontSize};
use crosswinds_protocol::PlayerId;
use crosswinds_sim::{
    CombatBody, Friend, HeroStats, ItemCatalog, ItemId, MatchState, RelicId, Team, TeamRole,
};

use crate::{
    Game,
    hud_input::CursorMode,
    menu::Screen,
    net::{Online, Playback},
    shoulder::ShoulderLook,
    view_transition::PanelMotion,
};

pub(crate) struct Scoreboard;

impl Plugin for Scoreboard {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn).add_systems(Update, refresh);
    }
}

#[derive(Component)]
struct Board;

#[derive(Clone, Copy, Component)]
pub(crate) enum ScoreboardAction {
    ToggleMute(PlayerId),
}

#[derive(Component)]
enum ScoreText {
    Clock,
    Team(Team),
    Cell(Team, TeamRole, usize),
}

const TEXT: Color = Color::srgb(0.91, 0.95, 0.95);
const MUTED: Color = Color::srgb(0.67, 0.79, 0.81);
const COLUMNS: [(&str, f32); 7] = [
    ("Role / Player", 21.0),
    ("Hero", 15.0),
    ("K / D / A", 11.0),
    ("Minions", 10.0),
    ("Items", 23.0),
    ("HP", 10.0),
    ("MP", 10.0),
];

fn font(size: f32) -> TextFont {
    TextFont {
        font_size: FontSize::Px(size),
        ..default()
    }
}

fn spawn(mut commands: Commands) {
    commands
        .spawn((
            Board,
            PanelMotion::overlay(0.75),
            Visibility::Hidden,
            GlobalZIndex(50),
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(5.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|overlay| {
            overlay
                .spawn((
                    BackgroundColor(Color::srgba(0.025, 0.065, 0.094, 0.96)),
                    BorderColor::all(Color::srgb(0.22, 0.36, 0.41)),
                    Node {
                        width: Val::Percent(94.0),
                        max_width: Val::Px(820.0),
                        border: UiRect::all(Val::Px(1.0)),
                        padding: UiRect::all(Val::Px(10.0)),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(8.0),
                        ..default()
                    },
                ))
                .with_children(|panel| {
                    panel.spawn((
                        ScoreText::Clock,
                        Text::default(),
                        font(16.0),
                        TextColor(TEXT),
                    ));
                    panel
                        .spawn(Node {
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(10.0),
                            ..default()
                        })
                        .with_children(|teams| {
                            for (team, color) in [
                                (Team::Tide, Color::srgb(0.48, 0.87, 1.0)),
                                (Team::Gale, Color::srgb(1.0, 0.69, 0.52)),
                            ] {
                                teams
                                    .spawn(Node {
                                        flex_direction: FlexDirection::Column,
                                        ..default()
                                    })
                                    .with_children(|table| {
                                        table.spawn((
                                            ScoreText::Team(team),
                                            Text::default(),
                                            font(13.0),
                                            TextColor(color),
                                        ));
                                        table
                                            .spawn(Node {
                                                min_height: Val::Px(18.0),
                                                align_items: AlignItems::Center,
                                                ..default()
                                            })
                                            .with_children(|header| {
                                                for (label, width) in COLUMNS {
                                                    header.spawn((
                                                        Text::new(label),
                                                        font(11.0),
                                                        TextColor(MUTED),
                                                        cell_width(width),
                                                    ));
                                                }
                                            });
                                        for role in TeamRole::ALL {
                                            table
                                                .spawn((
                                                    BorderColor::all(Color::srgb(0.13, 0.24, 0.28)),
                                                    Node {
                                                        min_height: Val::Px(21.0),
                                                        border: UiRect::top(Val::Px(1.0)),
                                                        align_items: AlignItems::Center,
                                                        ..default()
                                                    },
                                                ))
                                                .with_children(|row| {
                                                    for (column, (_, width)) in
                                                        COLUMNS.into_iter().enumerate()
                                                    {
                                                        let mut cell = row.spawn((
                                                            ScoreText::Cell(team, role, column),
                                                            Text::default(),
                                                            font(12.0),
                                                            TextColor(if column == 0 {
                                                                MUTED
                                                            } else {
                                                                TEXT
                                                            }),
                                                            cell_width(width),
                                                        ));
                                                        if column == 0 {
                                                            cell.insert(
                                                                ScoreboardAction::ToggleMute(
                                                                    role.hero(team).into(),
                                                                ),
                                                            );
                                                        }
                                                    }
                                                });
                                        }
                                    });
                            }
                        });
                });
        });
}

fn cell_width(width: f32) -> Node {
    Node {
        width: Val::Percent(width),
        min_width: Val::Px(0.0),
        flex_shrink: 0.0,
        ..default()
    }
}

fn refresh(
    screen: Res<State<Screen>>,
    look: Res<ShoulderLook>,
    game: Res<Game>,
    online: Option<Res<Online>>,
    board: Single<(&mut Visibility, &mut PanelMotion), With<Board>>,
    mut text: Query<(&ScoreText, &mut Text, Option<&ScoreboardAction>)>,
) {
    let game = &game.0;
    let open = *screen.get() == Screen::Playing && look.cursor_mode == CursorMode::Scoreboard;
    let (mut visibility, mut motion) = board.into_inner();
    motion.set_open(open, &mut visibility);
    if !open {
        return;
    }
    let server = online.as_ref().and_then(|online| online.round.as_ref());
    let roster = online.as_ref().and_then(|online| online.roster.as_ref());
    let teams = [Team::Tide, Team::Gale]
        .map(|team| TeamRole::ALL.map(|role| row(game, team, role, server)));
    for (readout, mut text, action) in &mut text {
        let mut value = match *readout {
            ScoreText::Clock => {
                let seconds = game.time as u32;
                format!("Gale Reach   {:02}:{:02}", seconds / 60, seconds % 60)
            }
            ScoreText::Team(team) => team_summary(game, team),
            ScoreText::Cell(team, role, column) => teams[usize::from(team == Team::Gale)]
                [usize::from(role.number() - 1)][column]
                .clone(),
        };
        if let Some(ScoreboardAction::ToggleMute(player)) = action
            && let Some(profile) = roster.and_then(|roster| roster.profile(*player))
        {
            use std::fmt::Write;
            let _ = write!(value, "\n{}", profile.handle());
        }
        if text.0 != value {
            text.0 = value;
        }
    }
}

fn team_summary(game: &MatchState, team: Team) -> String {
    let towers = game
        .towers()
        .iter()
        .filter(|tower| tower.is_friend_of(team) && tower.is_alive())
        .count();
    let (name, core) = match team {
        Team::Tide => ("Tide", game.tide_core),
        Team::Gale => ("Gale", game.gale_core),
    };
    format!("{name}   Core {:.0}   Towers {towers}", core.ceil())
}

fn format_build(
    items: [Option<ItemId>; crosswinds_sim::MAX_ITEM_SLOTS],
    relic: Option<RelicId>,
) -> String {
    let catalog = ItemCatalog::global();
    let mut parts: Vec<&str> = items
        .into_iter()
        .flatten()
        .filter_map(|id| catalog.get(id).map(|def| def.short_tag.as_str()))
        .collect();
    if let Some(relic) = relic {
        parts.push(relic.short_tag());
    }
    if parts.is_empty() {
        empty()
    } else {
        parts.join(" ")
    }
}

pub(crate) fn row(
    game: &MatchState,
    team: Team,
    role: TeamRole,
    server: Option<&Playback>,
) -> [String; 7] {
    let id = role.hero(team);
    let hero = game.hero_instance(id);
    let (stats, vitals, build) = if let Some(server) = server {
        server
            .latest_hero(id.into())
            .map_or((None, None, empty()), |frame| {
                (
                    Some(frame.stats),
                    frame.vitals.map(|vitals| [vitals.health, vitals.mana]),
                    format_build(
                        frame.items.map(|item| item.map(ItemId)),
                        frame.relic.map(|(relic, _)| relic),
                    ),
                )
            })
    } else {
        hero.map_or((None, None, empty()), |hero| {
            (
                Some(hero.stats),
                game.can_scout_hero(game.hero.team, hero)
                    .then_some([hero.health, hero.mana]),
                format_build(hero.inventory.items, hero.inventory.relic.map(|r| r.id)),
            )
        })
    };
    let [health, mana] = vitals.map_or_else(
        || [empty(), empty()],
        |values| values.map(|value| format!("{:.0}", value.ceil())),
    );
    [
        role.label().into(),
        hero.map_or_else(empty, |hero| {
            let name = &hero.definition.name;
            let short_name = name.split_once(',').map_or(name.as_str(), |(name, _)| name);
            format!("{short_name} {}", hero.level)
        }),
        stats.map_or_else(
            empty,
            |HeroStats {
                 kills,
                 deaths,
                 assists,
                 ..
             }| { format!("{kills}/{deaths}/{assists}") },
        ),
        stats.map_or_else(empty, |stats| stats.minion_kills.to_string()),
        build,
        health,
        mana,
    ]
}

fn empty() -> String {
    "-".into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosswinds_sim::HeroId;

    #[test]
    fn tab_shows_both_teams_including_during_respawn_and_closes_in_menus() {
        let mut app = App::new();
        app.insert_resource(State::new(Screen::Playing))
            .insert_resource(Game(MatchState::squad_practice(HeroId::Sable)))
            .init_resource::<ShoulderLook>()
            .add_plugins(Scoreboard);
        app.world_mut().resource_mut::<ShoulderLook>().cursor_mode = CursorMode::Scoreboard;
        app.update();
        let world = app.world_mut();
        let board = world
            .query_filtered::<Entity, With<Board>>()
            .single(world)
            .unwrap();
        assert_eq!(world.get::<Visibility>(board), Some(&Visibility::Visible));
        for team in [Team::Tide, Team::Gale] {
            assert_eq!(
                world
                    .query::<(&ScoreText, &Text)>()
                    .iter(world)
                    .filter(|(cell, text)| matches!(cell, ScoreText::Cell(side, role, 0)
                    if *side == team && text.0 == role.label()))
                    .count(),
                TeamRole::ALL.len()
            );
        }
        for screen in [Screen::EscMenu, Screen::MATCH_SETTINGS] {
            app.insert_resource(State::new(screen));
            app.update();
            assert_eq!(
                app.world().get::<Visibility>(board),
                Some(&Visibility::Hidden)
            );
        }
        app.insert_resource(State::new(Screen::Playing));
        app.world_mut().resource_mut::<Game>().0.hero.health = 0.0;
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(board),
            Some(&Visibility::Visible)
        );
        app.world_mut().resource_mut::<ShoulderLook>().cursor_mode = CursorMode::Aim;
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(board),
            Some(&Visibility::Hidden)
        );
    }

    #[test]
    fn enemy_vitals_follow_any_living_teammate_in_range() {
        let mut game = MatchState::squad_practice(HeroId::Sable);
        let mid = game
            .hero_instance(TeamRole::Mid.hero(Team::Tide))
            .unwrap()
            .position;
        game.hero.position.x += 100.0;
        game.enemy.health = 243.0;
        game.enemy.mana = 89.0;
        assert_eq!(
            &row(&game, Team::Gale, TeamRole::Top, None)[5..],
            &["-", "-"]
        );
        game.enemy.position = mid;
        assert_eq!(
            &row(&game, Team::Gale, TeamRole::Top, None)[5..],
            &["243", "89"]
        );
        game.enemy.position.x += 200.0;
        assert_eq!(
            &row(&game, Team::Gale, TeamRole::Top, None)[5..],
            &["-", "-"]
        );
        assert_ne!(
            &row(&game, Team::Tide, TeamRole::Top, None)[5..],
            &["-", "-"]
        );
    }

    #[test]
    fn scoreboard_displays_equipped_items_and_relic_tags() {
        let mut game = MatchState::squad_practice(HeroId::Sable);
        assert_eq!(row(&game, Team::Tide, TeamRole::Top, None)[4], "-");
        assert!(game.apply_command(crosswinds_sim::MatchCommand::BuyItem { item: ItemId(1) }));
        assert!(
            game.apply_command(crosswinds_sim::MatchCommand::SelectRelic {
                relic: RelicId::PurifyCharm,
            })
        );
        assert_eq!(row(&game, Team::Tide, TeamRole::Top, None)[4], "DBL PUR");
    }
}
