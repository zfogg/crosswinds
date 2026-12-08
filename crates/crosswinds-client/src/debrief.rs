use bevy::prelude::*;
use crosswinds_sim::{
    MatchState, ObjectiveEvent, ObjectiveKind, Team, TeamRole, Terrain, TowerLine,
};

use crate::{net::Playback, scoreboard, ui_style as style};

#[derive(Component)]
pub(crate) struct ResultSeat(pub usize);

fn score_row() -> Node {
    Node {
        display: Display::Grid,
        grid_template_columns: vec![
            GridTrack::flex(1.0),
            GridTrack::flex(1.0),
            GridTrack::px(68.0),
            GridTrack::px(57.0),
        ],
        column_gap: Val::Px(8.0),
        padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
        border: UiRect::all(Val::Px(1.0)),
        border_radius: BorderRadius::all(Val::Px(7.0)),
        ..default()
    }
}

pub(crate) fn draw(panel: &mut ChildSpawnerCommands, game: &MatchState, online: Option<&Playback>) {
    panel
        .spawn(Node {
            flex_wrap: FlexWrap::Wrap,
            column_gap: Val::Px(20.0),
            row_gap: Val::Px(14.0),
            ..default()
        })
        .with_children(|contents| {
            contents
                .spawn(Node {
                    flex_grow: 2.0,
                    flex_basis: Val::Px(390.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(12.0),
                    ..default()
                })
                .with_children(|scores| {
                    for (team, accent) in [(Team::Tide, style::MINT), (Team::Gale, style::PEACH)] {
                        scores
                            .spawn(Node {
                                flex_direction: FlexDirection::Column,
                                row_gap: Val::Px(4.0),
                                ..default()
                            })
                            .with_children(|table| {
                                table.spawn((
                                    Text::new(team_name(team)),
                                    style::heading(23.0),
                                    TextColor(accent),
                                ));
                                table.spawn(score_row()).with_children(|grid| {
                                    for label in ["Role", "Hero", "K / D / A", "Minions"] {
                                        grid.spawn((
                                            Text::new(label),
                                            style::heading(12.0),
                                            TextColor(style::MUTED),
                                        ));
                                    }
                                });
                                for role in TeamRole::ALL {
                                    let values = scoreboard::row(game, team, role, online);
                                    let seat = role.hero(team);
                                    table
                                        .spawn((
                                            ResultSeat(usize::from(seat.0)),
                                            BackgroundColor(style::CARD),
                                            score_row(),
                                        ))
                                        .with_children(|row| {
                                            for text in values.into_iter().take(4) {
                                                row.spawn((
                                                    Text::new(text),
                                                    style::text(15.0),
                                                    TextColor(if seat == game.hero.instance {
                                                        style::PINK
                                                    } else {
                                                        style::CREAM
                                                    }),
                                                ));
                                            }
                                        });
                                }
                            });
                    }
                });
            contents
                .spawn((
                    BackgroundColor(style::CARD),
                    Node {
                        flex_grow: 1.0,
                        flex_basis: Val::Px(250.0),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(7.0),
                        padding: UiRect::all(Val::Px(13.0)),
                        border_radius: BorderRadius::all(Val::Px(12.0)),
                        ..default()
                    },
                ))
                .with_children(|story| {
                    story.spawn((
                        Text::new("Bridge Stories"),
                        style::heading(22.0),
                        TextColor(style::PINK),
                    ));
                    let events = game.objective_events();
                    let key_events = story_events(events);
                    if key_events.is_empty() {
                        story.spawn((
                            Text::new("No objectives recorded."),
                            style::text(15.0),
                            TextColor(style::MUTED),
                        ));
                    }
                    for event in key_events {
                        story
                            .spawn(Node {
                                column_gap: Val::Px(8.0),
                                align_items: AlignItems::Baseline,
                                ..default()
                            })
                            .with_children(|line| {
                                line.spawn((
                                    Text::new(format!(
                                        "{:02}:{:02}",
                                        event.seconds / 60,
                                        event.seconds % 60
                                    )),
                                    style::heading(12.0),
                                    TextColor(style::PINK),
                                    Node {
                                        flex_shrink: 0.0,
                                        ..default()
                                    },
                                ));
                                line.spawn((
                                    Text::new(describe(event.kind)),
                                    style::text(14.0),
                                    TextColor(style::CREAM),
                                ));
                            });
                    }
                });
        });
}

fn story_events(events: &[ObjectiveEvent]) -> Vec<&ObjectiveEvent> {
    let opening = events.iter().rev().find_map(|event| match event.kind {
        ObjectiveKind::BridgeOpened { opening, .. } => Some(opening),
        _ => None,
    });
    let mut selected: Vec<_> = events
        .iter()
        .filter(|event| match event.kind {
            ObjectiveKind::BridgeOpened { opening: id, .. }
            | ObjectiveKind::FirstCrossing { opening: id, .. }
            | ObjectiveKind::BridgeClosed { opening: id } => opening == Some(id),
            ObjectiveKind::TowerFell { opening: id, .. } => id == opening,
            ObjectiveKind::CoreFell(_) => true,
        })
        .collect();
    if selected.len() > 8 {
        selected.drain(1..selected.len() - 7);
    }
    selected
}

fn team_name(team: Team) -> &'static str {
    match team {
        Team::Tide => "Tide",
        Team::Gale => "Gale",
    }
}

fn describe(kind: ObjectiveKind) -> String {
    match kind {
        ObjectiveKind::BridgeOpened { team, .. } => {
            format!("{} opened the storm bridge.", team_name(team))
        }
        ObjectiveKind::FirstCrossing { team, .. } => {
            format!("{} made their first crossing.", team_name(team))
        }
        ObjectiveKind::BridgeClosed { .. } => "The storm bridge closed.".into(),
        ObjectiveKind::TowerFell { id, team, .. } => {
            if let Some(site) = Terrain::gale_reach().towers.get(id as usize) {
                let tier = match site.line {
                    TowerLine::Outer => "outer tower",
                    TowerLine::Middle => "middle tower",
                    TowerLine::Inner => "inner tower",
                    TowerLine::CoreGuard => "core guard",
                };
                if let Some(lane) = &site.lane {
                    return format!("{} lost their {lane} {tier}.", team_name(team));
                }
                format!("{} lost a {tier}.", team_name(team))
            } else {
                format!("{} lost a tower.", team_name(team))
            }
        }
        ObjectiveKind::CoreFell(team) => format!("{}’s core fell.", team_name(team)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debrief_keeps_the_latest_bridge_opening_and_the_winner() {
        let events = [
            ObjectiveEvent {
                seconds: 50,
                kind: ObjectiveKind::BridgeOpened {
                    opening: 1,
                    team: Team::Tide,
                },
            },
            ObjectiveEvent {
                seconds: 100,
                kind: ObjectiveKind::BridgeOpened {
                    opening: 2,
                    team: Team::Gale,
                },
            },
            ObjectiveEvent {
                seconds: 105,
                kind: ObjectiveKind::FirstCrossing {
                    opening: 2,
                    team: Team::Tide,
                },
            },
            ObjectiveEvent {
                seconds: 160,
                kind: ObjectiveKind::CoreFell(Team::Gale),
            },
        ];
        assert_eq!(story_events(&events), [&events[1], &events[2], &events[3]]);
    }
}
