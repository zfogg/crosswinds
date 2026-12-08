use super::*;
use crosswinds_protocol::{
    Team,
    campaign_result::{MatchSeat, MatchSummary, PlayerRelationship, Relationships},
};

const BESTIES: Color = Color::srgb(0.34, 0.88, 0.85);
const HATERS: Color = Color::srgb(0.92, 0.48, 0.76);
const BESTIES_PANEL: Color = Color::srgb(0.07, 0.15, 0.19);
const HATERS_PANEL: Color = Color::srgb(0.19, 0.09, 0.19);

fn columns() -> Node {
    Node {
        flex_wrap: FlexWrap::Wrap,
        column_gap: Val::Px(12.0),
        row_gap: Val::Px(12.0),
        ..default()
    }
}

fn column() -> Node {
    Node {
        flex_basis: Val::Px(280.0),
        flex_grow: 1.0,
        min_width: Val::Px(0.0),
        ..style::card()
    }
}

fn player_line(
    panel: &mut ChildSpawnerCommands,
    public_tag: Option<&str>,
    handle: &str,
    detail: String,
) {
    let mut row = panel.spawn(Node {
        align_items: AlignItems::Center,
        column_gap: Val::Px(8.0),
        padding: UiRect::all(Val::Px(7.0)),
        border: UiRect::all(Val::Px(1.0)),
        border_radius: BorderRadius::all(Val::Px(7.0)),
        ..default()
    });
    if let Some(tag) = public_tag {
        row.insert((
            Button,
            PlayerTarget::new(tag, handle),
            Control::Open(Page::Player(tag.to_owned())),
            style::HoverMotion::data(),
            BackgroundColor(style::CARD),
        ));
    }
    row.with_children(|row| {
        if let Some(tag) = public_tag {
            row.spawn(crate::player_avatar::PlayerAvatar::icon(tag, 30.0));
        }
        row.spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(3.0),
            min_width: Val::Px(0.0),
            ..default()
        })
        .with_children(|identity| {
            identity.spawn((
                Text::new(handle),
                style::heading(15.0),
                TextColor(style::CREAM),
            ));
            identity.spawn((
                Text::new(detail),
                style::text(13.0),
                TextColor(style::MUTED),
            ));
        });
    });
}

pub(super) fn relationship_cards(panel: &mut ChildSpawnerCommands, relationships: &Relationships) {
    section_heading(panel, "Connections");
    panel.spawn((
        Text::new("Campaign and parties from the last 180 days. Recent play counts more."),
        style::text(14.0),
        TextColor(style::MUTED),
    ));
    panel.spawn(columns()).with_children(|cards| {
        for (title, ink, surface, rows, besties) in [
            (
                "Besties",
                BESTIES,
                BESTIES_PANEL,
                &relationships.besties,
                true,
            ),
            ("Haters", HATERS, HATERS_PANEL, &relationships.haters, false),
        ] {
            cards
                .spawn((column(), BackgroundColor(surface)))
                .with_children(|card| {
                    card.spawn((Text::new(title), style::heading(21.0), TextColor(ink)));
                    if rows.is_empty() {
                        card.spawn((
                            Text::new(if besties {
                                "No shared assists or parties yet."
                            } else {
                                "No recent opponents yet."
                            }),
                            style::text(14.0),
                            TextColor(style::MUTED),
                        ));
                    }
                    for row in rows {
                        player_line(
                            card,
                            Some(&row.public_tag),
                            &row.handle,
                            relationship_detail(row, besties),
                        );
                    }
                });
        }
    });
}

fn relationship_detail(row: &PlayerRelationship, besties: bool) -> String {
    if besties {
        format!(
            "{} shared assists · {} parties",
            row.shared_assists, row.party_occasions
        )
    } else {
        format!(
            "{} matches against · {} kills / {} deaths",
            row.opposing_matches, row.kills, row.deaths
        )
    }
}

pub(super) fn history_row(panel: &mut ChildSpawnerCommands, game: &MatchSummary) {
    let (outcome, color) = match game.player_won {
        Some(true) => ("Victory".to_owned(), style::MINT),
        Some(false) => ("Defeat".to_owned(), style::LOSS),
        None => (format!("{:?} won", game.winner), style::MUTED),
    };
    let metadata = format!(
        "{} · {} · {}",
        game.map_name.as_deref().unwrap_or("Map unavailable"),
        game.hero_name.as_deref().unwrap_or("Hero unavailable"),
        game.recorded_at
    );
    data_link(
        panel,
        Control::Open(Page::Match(game.match_id.clone())),
        &outcome,
        color,
    )
    .with_child((
        Text::new(metadata),
        style::text(14.0),
        TextColor(style::MUTED),
    ));
}

pub(super) fn details(panel: &mut ChildSpawnerCommands, game: &PublicMatch, viewer: Option<&str>) {
    let summary = &game.summary;
    let metadata = [
        summary.map_name.as_deref().unwrap_or("Map unavailable"),
        &summary.recorded_at,
    ]
    .join(" · ");
    line(panel, metadata);
    section_heading(panel, "Players");
    panel.spawn(columns()).with_children(|rosters| {
        for (team, name) in [(Team::Tide, "Tide"), (Team::Gale, "Gale")] {
            let won = team == summary.winner;
            rosters
                .spawn((column(), BackgroundColor(style::PANEL)))
                .with_children(|card| {
                    card.spawn((
                        Text::new(format!(
                            "{name} · {}",
                            if won { "Victory" } else { "Defeat" }
                        )),
                        style::heading(21.0),
                        TextColor(if won { style::MINT } else { style::LOSS }),
                    ));
                    let mut seats = game
                        .seats
                        .iter()
                        .filter(|seat| seat.team == team)
                        .peekable();
                    if seats.peek().is_none() {
                        line(card, "No roster available.");
                    }
                    for seat in seats {
                        let handle = seat.handle.as_deref().unwrap_or("Unclaimed player");
                        let mut detail = seat_detail(seat);
                        if viewer.is_some() && seat.player.as_deref() == viewer {
                            detail.insert_str(0, "You · ");
                        }
                        player_line(card, seat.player.as_deref(), handle, detail);
                    }
                });
        }
    });
    style::bridge_card(
        panel,
        Node {
            padding: UiRect::all(Val::Px(20.0)),
            ..style::card()
        },
        |card| {
            for text in bridge_lines(game) {
                line(card, text);
            }
        },
    );
}

fn seat_detail(seat: &MatchSeat) -> String {
    let mut parts = Vec::new();
    parts.extend(seat.role.iter().cloned());
    parts.push(
        seat.hero_name
            .as_deref()
            .unwrap_or("Hero unavailable")
            .to_owned(),
    );
    if let Some(kda) = &seat.kda {
        parts.push(format!(
            "{}/{}/{} K/D/A",
            kda.kills, kda.deaths, kda.assists
        ));
    }
    if let Some((after, before)) = seat.score_after.zip(seat.score_before) {
        parts.push(format!("{:+} score", after - before));
    }
    parts.join(" · ")
}
