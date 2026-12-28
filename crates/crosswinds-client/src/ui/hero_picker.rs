use bevy::{
    input::mouse::{MouseScrollUnit, MouseWheel},
    input_focus::InputFocus,
    picking::hover::Hovered,
    prelude::*,
    ui::UiStack,
    ui_widgets::Button,
};
use crosswinds_sim::{HeroDefinition, HeroId};

use crate::{
    ui::skill_panel::{self, SkillPanelFormat},
    ui_style as style,
};

#[derive(Component)]
#[require(Hovered)]
pub(crate) struct ScrollPanel;

/// Optional status pill rendered in the top-left corner of a hero card (e.g. `TAKEN · Top`,
/// `YOUR LOCK`, `BANNED` during online draft). Hidden by default.
#[derive(Clone, Copy, Component)]
pub(crate) struct HeroCardBadge(pub(crate) HeroId);

#[derive(Clone, Copy, Component)]
pub(crate) struct HeroCardBadgeText(pub(crate) HeroId);

pub(crate) fn scroll_panels(
    mut wheel: MessageReader<MouseWheel>,
    keys: Res<ButtonInput<KeyCode>>,
    (stack, focus, parents): (Res<UiStack>, Res<InputFocus>, Query<&ChildOf>),
    mut panels: Query<(&ComputedNode, &Hovered, &mut ScrollPosition), With<ScrollPanel>>,
) {
    let mut delta: f32 = wheel
        .read()
        .map(|event| match event.unit {
            MouseScrollUnit::Line => -event.y * 36.0,
            MouseScrollUnit::Pixel => -event.y,
        })
        .sum();
    delta += 170.0
        * (i32::from(keys.just_pressed(KeyCode::PageDown))
            - i32::from(keys.just_pressed(KeyCode::PageUp))) as f32;
    if delta == 0.0 {
        return;
    }
    let focused = (keys.just_pressed(KeyCode::PageDown) || keys.just_pressed(KeyCode::PageUp))
        .then(|| focus.get())
        .flatten()
        .and_then(|entity| {
            std::iter::once(entity)
                .chain(parents.iter_ancestors(entity))
                .find(|id| panels.contains(*id))
        });
    let target = focused
        .or_else(|| {
            stack
                .uinodes
                .iter()
                .rev()
                .copied()
                .find(|id| panels.get(*id).is_ok_and(|(_, hovered, _)| hovered.get()))
        })
        .or_else(|| {
            stack
                .uinodes
                .iter()
                .copied()
                .find(|id| panels.contains(*id))
        });
    let Some(target) = target else { return };
    for id in std::iter::once(target).chain(parents.iter_ancestors(target)) {
        let Ok((node, _, mut scroll)) = panels.get_mut(id) else {
            continue;
        };
        let max = (node.content_size().y - node.size().y).max(0.0) * node.inverse_scale_factor();
        let next = (scroll.0.y + delta).clamp(0.0, max);
        if (next - scroll.0.y).abs() > 0.001 {
            scroll.0.y = next;
            break;
        }
    }
}

pub(crate) fn list() -> Node {
    Node {
        column_gap: Val::Px(12.0),
        row_gap: Val::Px(10.0),
        flex_wrap: FlexWrap::Wrap,
        ..default()
    }
}

/// Equal-width responsive card grid so trailing hero cards keep the same width as every other card.
pub(crate) fn card_grid() -> Node {
    Node {
        display: Display::Grid,
        width: Val::Percent(100.0),
        grid_template_columns: vec![RepeatedGridTrack::minmax(
            GridTrackRepetition::AutoFill,
            MinTrackSizingFunction::Px(248.0),
            MaxTrackSizingFunction::Fraction(1.0),
        )],
        column_gap: Val::Px(14.0),
        row_gap: Val::Px(14.0),
        align_items: AlignItems::Stretch,
        ..default()
    }
}

pub(crate) fn card(
    row: &mut ChildSpawnerCommands,
    hero: &HeroDefinition,
    assets: Option<&AssetServer>,
    control: impl Component,
    shortcut: &str,
) {
    let (portrait, accent, role) = match hero.id {
        HeroId::Brann => (
            "heroes/brann-portrait.png",
            style::MINT,
            "Frontline • Disrupt",
        ),
        HeroId::Sable => (
            "heroes/sable-portrait.png",
            style::PINK,
            "Ranged • Skirmish",
        ),
        HeroId::Ione => (
            "heroes/ione-portrait.png",
            style::PEACH,
            "Control • Protect",
        ),
        HeroId::Pip => ("heroes/pip-portrait.png", style::MINT, "Support • Waymaker"),
        HeroId::Kestral => (
            "heroes/kestral-portrait.png",
            style::MINT,
            "Skirmisher • Rig-Dancer",
        ),
    };
    let (name, title) = hero.name.split_once(", ").unwrap_or((&hero.name, ""));
    row.spawn((
        control,
        Button,
        style::HoverMotion::button(false),
        BackgroundColor(style::SURFACE),
        BorderColor::all(style::RULE),
        Node {
            width: Val::Percent(100.0),
            min_width: Val::Px(0.0),
            flex_direction: FlexDirection::Column,
            overflow: Overflow::clip(),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(13.0)),
            ..default()
        },
    ))
    .with_children(|card| {
        card.spawn((
            BackgroundColor(accent),
            Node {
                height: Val::Px(95.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .with_children(|illustration| {
            if let Some(assets) = assets {
                illustration.spawn((
                    ImageNode::new(assets.load(format!("embedded://{portrait}"))),
                    Node {
                        height: Val::Px(105.0),
                        width: Val::Px(148.0),
                        ..default()
                    },
                    Pickable::IGNORE,
                ));
            }
            if !shortcut.is_empty() {
                illustration.spawn((
                    Text::new(shortcut.to_owned()),
                    style::heading(13.0),
                    TextColor(style::INK),
                    Node {
                        position_type: PositionType::Absolute,
                        top: Val::Px(7.0),
                        right: Val::Px(9.0),
                        ..default()
                    },
                ));
            }
            illustration
                .spawn((
                    HeroCardBadge(hero.id),
                    BackgroundColor(style::PANEL),
                    Node {
                        display: Display::None,
                        position_type: PositionType::Absolute,
                        top: Val::Px(6.0),
                        left: Val::Px(8.0),
                        padding: UiRect::axes(Val::Px(7.0), Val::Px(2.0)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|badge| {
                    badge.spawn((
                        HeroCardBadgeText(hero.id),
                        Text::default(),
                        style::heading(11.0),
                        TextColor(style::CREAM),
                        Pickable::IGNORE,
                    ));
                });
        });
        card.spawn(Node {
            padding: UiRect::all(Val::Px(14.0)),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(5.0),
            ..default()
        })
        .with_children(|body| {
            body.spawn((
                Text::new(name.to_owned()),
                style::heading(24.0),
                TextColor(style::CREAM),
            ));
            body.spawn((
                Text::new(title.to_owned()),
                style::text(13.0),
                TextColor(style::MUTED),
            ));
            body.spawn((
                Text::new(role),
                style::heading(13.0),
                TextColor(accent),
                Node {
                    margin: UiRect::bottom(Val::Px(6.0)),
                    ..default()
                },
            ));
            skill_panel::spawn_hero_select_skills(
                body,
                hero,
                assets,
                accent,
                SkillPanelFormat::hero_select(),
            );
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Component)]
    struct TestCard;

    #[test]
    fn card_grid_gives_every_hero_card_the_same_column_layout() {
        let grid = card_grid();
        assert_eq!(grid.display, Display::Grid);
        assert_eq!(grid.grid_template_columns.len(), 1);

        let mut world = World::new();
        let parent = world.spawn(grid).id();
        world.commands().entity(parent).with_children(|cards| {
            for hero in HeroDefinition::roster() {
                card(cards, hero, None, TestCard, "");
            }
        });
        world.flush();

        let mut query = world.query_filtered::<&Node, With<TestCard>>();
        let nodes: Vec<&Node> = query.iter(&world).collect();
        assert_eq!(nodes.len(), HeroDefinition::roster().len());
        for node in nodes {
            assert_eq!(node.flex_grow, 0.0);
            assert_eq!(node.width, Val::Percent(100.0));
        }
    }
}
