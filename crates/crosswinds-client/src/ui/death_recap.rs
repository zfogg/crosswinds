//! Death Recap HUD overlay displaying top incoming damage sources, mitigated damage,
//! and total crowd-control duration suffered during the combat window leading to death.

use bevy::{prelude::*, text::FontSize};
use crosswinds_sim::{Combatant, DamageKind, DeathRecap, HeroDefinition, SimEvent, Team};

use crate::{
    Game,
    menu::{LiveMatch, Screen},
    tick,
};

const MAX_RECAP_ROWS: usize = 6;
const PANEL_BG: Color = Color::srgba(0.03, 0.055, 0.085, 0.94);
const ROW_BG: Color = Color::srgba(0.08, 0.13, 0.18, 0.92);
const TEXT_PRIMARY: Color = Color::srgb(0.94, 0.97, 0.98);
const TEXT_MUTED: Color = Color::srgb(0.68, 0.78, 0.84);
const ACCENT_KILLER: Color = Color::srgb(1.0, 0.45, 0.36);

pub(crate) struct DeathRecapOverlay;

impl Plugin for DeathRecapOverlay {
    fn build(&self, app: &mut App) {
        app.init_resource::<DeathRecapUiState>()
            .add_systems(Startup, spawn)
            .add_systems(OnEnter(LiveMatch), reset_for_new_match)
            .add_systems(
                FixedUpdate,
                observe_recap.after(tick).run_if(in_state(LiveMatch)),
            )
            .add_systems(
                Update,
                (toggle_recap.run_if(crate::script::frame_controls), refresh)
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(OnExit(Screen::Playing), hide);
    }
}

#[derive(Default, Resource)]
pub(crate) struct DeathRecapUiState {
    latest: Option<DeathRecap>,
    manual_open: Option<bool>,
    was_alive: bool,
}

impl DeathRecapUiState {
    fn should_show(&self, hero_alive: bool) -> bool {
        if self.latest.is_none() {
            return false;
        }
        self.manual_open.unwrap_or(!hero_alive)
    }

    fn toggle(&mut self, hero_alive: bool) {
        if self.latest.is_none() {
            return;
        }
        let currently_shown = self.should_show(hero_alive);
        self.manual_open = Some(!currently_shown);
    }
}

#[derive(Component)]
struct DeathRecapRoot;

#[derive(Component)]
struct RecapHeaderText;

#[derive(Component)]
struct RecapSummaryText;

#[derive(Component)]
struct RecapRowRoot(usize);

#[derive(Component)]
struct RecapRowLabel(usize);

#[derive(Component)]
struct RecapRowStats(usize);

#[derive(Component)]
struct RecapRowBar(usize);

fn font(size: f32) -> TextFont {
    TextFont {
        font_size: FontSize::Px(size),
        ..default()
    }
}

fn spawn(mut commands: Commands) {
    commands
        .spawn((
            DeathRecapRoot,
            Visibility::Hidden,
            BackgroundColor(PANEL_BG),
            GlobalZIndex(23),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(16.0),
                bottom: Val::Px(16.0),
                width: Val::Px(340.0),
                max_width: Val::Percent(42.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                padding: UiRect::all(Val::Px(12.0)),
                ..default()
            },
        ))
        .with_children(|panel| {
            panel.spawn((
                RecapHeaderText,
                Text::default(),
                font(15.0),
                TextColor(ACCENT_KILLER),
            ));
            panel.spawn((
                RecapSummaryText,
                Text::default(),
                font(12.0),
                TextColor(TEXT_MUTED),
            ));
            for index in 0..MAX_RECAP_ROWS {
                panel
                    .spawn((
                        RecapRowRoot(index),
                        BackgroundColor(ROW_BG),
                        Node {
                            display: Display::None,
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(3.0),
                            padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                            ..default()
                        },
                    ))
                    .with_children(|row| {
                        row.spawn((
                            RecapRowLabel(index),
                            Text::default(),
                            font(12.5),
                            TextColor(TEXT_PRIMARY),
                        ));
                        row.spawn((
                            RecapRowStats(index),
                            Text::default(),
                            font(11.0),
                            TextColor(TEXT_MUTED),
                        ));
                        row.spawn((
                            BackgroundColor(PANEL_BG),
                            Node {
                                width: Val::Percent(100.0),
                                height: Val::Px(4.0),
                                ..default()
                            },
                        ))
                        .with_children(|track| {
                            track.spawn((
                                RecapRowBar(index),
                                BackgroundColor(ACCENT_KILLER),
                                Node {
                                    width: Val::Percent(0.0),
                                    height: Val::Percent(100.0),
                                    ..default()
                                },
                            ));
                        });
                    });
            }
        });
}

fn reset_for_new_match(mut state: ResMut<DeathRecapUiState>, game: Res<Game>) {
    if game.0.time == 0.0 {
        *state = DeathRecapUiState {
            latest: None,
            manual_open: None,
            was_alive: true,
        };
    }
}

fn observe_recap(
    game: Res<Game>,
    mut state: ResMut<DeathRecapUiState>,
    seats: Option<Res<crate::script::ScriptSeats>>,
) {
    let controlled = seats.as_ref().map_or(game.0.hero.instance, |seats| {
        seats.controlled(&game.0).instance
    });
    for event in &game.0.events {
        if let SimEvent::DeathRecapAvailable { victim, .. } = *event
            && victim == controlled
            && let Some(recap) = game.0.last_death_recap(victim)
        {
            state.latest = Some(recap.clone());
            // Auto-open on fresh death.
            state.manual_open = None;
        }
    }
}

fn toggle_recap(
    keys: Res<ButtonInput<KeyCode>>,
    game: Res<Game>,
    mut state: ResMut<DeathRecapUiState>,
    seats: Option<Res<crate::script::ScriptSeats>>,
    console: Option<Res<crate::script::console::Interactive>>,
) {
    let hero = seats
        .as_ref()
        .map_or(&game.0.hero, |seats| seats.controlled(&game.0));
    let alive = hero.health > 0.0;
    if alive && !state.was_alive {
        // Auto-collapse on respawn unless user manually toggles it back open with Y.
        state.manual_open = None;
    }
    state.was_alive = alive;
    if !console.is_some_and(|console| console.open) && keys.just_pressed(KeyCode::KeyY) {
        state.toggle(alive);
    }
}

#[allow(clippy::type_complexity)]
fn refresh(
    game: Res<Game>,
    state: Res<DeathRecapUiState>,
    spectator: Option<Res<crate::spectator::SpectatorState>>,
    seats: Option<Res<crate::script::ScriptSeats>>,
    mut root: Query<&mut Visibility, With<DeathRecapRoot>>,
    mut header: Query<
        &mut Text,
        (
            With<RecapHeaderText>,
            Without<RecapSummaryText>,
            Without<RecapRowLabel>,
            Without<RecapRowStats>,
        ),
    >,
    mut summary: Query<
        &mut Text,
        (
            With<RecapSummaryText>,
            Without<RecapHeaderText>,
            Without<RecapRowLabel>,
            Without<RecapRowStats>,
        ),
    >,
    mut row_roots: Query<(&RecapRowRoot, &mut Node), Without<RecapRowBar>>,
    mut row_labels: Query<
        (&RecapRowLabel, &mut Text),
        (
            Without<RecapHeaderText>,
            Without<RecapSummaryText>,
            Without<RecapRowStats>,
        ),
    >,
    mut row_stats: Query<
        (&RecapRowStats, &mut Text),
        (
            Without<RecapHeaderText>,
            Without<RecapSummaryText>,
            Without<RecapRowLabel>,
        ),
    >,
    mut row_bars: Query<(&RecapRowBar, &mut Node, &mut BackgroundColor), Without<RecapRowRoot>>,
) {
    let Ok(mut visibility) = root.single_mut() else {
        return;
    };
    if spectator.is_some_and(|s| s.active) {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    }
    let hero = seats
        .as_ref()
        .map_or(&game.0.hero, |seats| seats.controlled(&game.0));
    let show = state.should_show(hero.health > 0.0);
    visibility.set_if_neq(if show {
        Visibility::Visible
    } else {
        Visibility::Hidden
    });
    let Some(recap) = state.latest.as_ref().filter(|_| show) else {
        return;
    };

    if let Ok(mut text) = header.single_mut() {
        let updated = format!(
            "DEATH RECAP  [Y]   ·   Eliminated by {}",
            combatant_label(recap.killer)
        );
        if **text != updated {
            **text = updated;
        }
    }

    let total_damage = recap.total_damage();
    let total_mitigated = recap.total_mitigated();
    if let Ok(mut text) = summary.single_mut() {
        let updated = format_summary(recap, total_damage, total_mitigated);
        if **text != updated {
            **text = updated;
        }
    }

    for (row, mut node) in &mut row_roots {
        let display = if row.0 < recap.breakdown.len() {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
    let denom = total_damage.max(1.0);
    for (row, mut text) in &mut row_labels {
        if let Some(entry) = recap.breakdown.get(row.0) {
            let updated = format!(
                "{}  ·  {}  (x{})",
                combatant_label(entry.source),
                entry.kind.label(),
                entry.hit_count
            );
            if **text != updated {
                **text = updated;
            }
        }
    }
    for (row, mut text) in &mut row_stats {
        if let Some(entry) = recap.breakdown.get(row.0) {
            let pct = (entry.total_damage / denom * 100.0).clamp(0.0, 100.0);
            let updated = if entry.total_mitigated >= 0.5 {
                format!(
                    "{:.0} dmg ({:.0}%)  ·  {:.0} mitigated",
                    entry.total_damage, pct, entry.total_mitigated
                )
            } else {
                format!("{:.0} dmg ({:.0}%)", entry.total_damage, pct)
            };
            if **text != updated {
                **text = updated;
            }
        }
    }
    for (row, mut node, mut color) in &mut row_bars {
        if let Some(entry) = recap.breakdown.get(row.0) {
            let pct = (entry.total_damage / denom * 100.0).clamp(0.0, 100.0);
            let width = Val::Percent(pct);
            if node.width != width {
                node.width = width;
            }
            let tint = kind_color(entry.kind);
            if color.0 != tint {
                color.0 = tint;
            }
        }
    }
}

fn hide(mut root: Query<&mut Visibility, With<DeathRecapRoot>>) {
    if let Ok(mut visibility) = root.single_mut() {
        *visibility = Visibility::Hidden;
    }
}

fn format_summary(recap: &DeathRecap, total_damage: f32, total_mitigated: f32) -> String {
    let mut parts = vec![
        format!("Window {:.1}s", recap.window_seconds),
        format!("Taken {:.0}", total_damage),
    ];
    if total_mitigated >= 0.5 {
        parts.push(format!("Mitigated {:.0}", total_mitigated));
    }
    if recap.total_cc_seconds > 0.05 {
        parts.push(format!("CC {:.1}s", recap.total_cc_seconds));
    }
    parts.join("   ·   ")
}

fn kind_color(kind: DamageKind) -> Color {
    match kind {
        DamageKind::BasicAttack => Color::srgb(0.95, 0.65, 0.30),
        DamageKind::Ability(_) => Color::srgb(0.98, 0.40, 0.32),
        DamageKind::Passive(_) => Color::srgb(0.70, 0.48, 0.98),
        DamageKind::Tower => Color::srgb(0.90, 0.25, 0.28),
        DamageKind::Minion => Color::srgb(0.76, 0.58, 0.42),
        DamageKind::Environment => Color::srgb(0.45, 0.78, 0.85),
    }
}

pub(crate) fn combatant_label(combatant: Combatant) -> String {
    let team = match combatant.team() {
        Team::Tide => "Tide",
        Team::Gale => "Gale",
    };
    match combatant {
        Combatant::Hero { hero, .. } => {
            let definition = HeroDefinition::roster()
                .iter()
                .find(|definition| definition.id == hero);
            format!(
                "{team} {}",
                definition.map_or("Hero", |definition| definition
                    .name
                    .split(',')
                    .next()
                    .unwrap_or(&definition.name))
            )
        }
        Combatant::Minion { .. } => format!("{team} Minion"),
        Combatant::Tower { .. } => format!("{team} Tower"),
        Combatant::Barge { .. } => format!("{team} Barge"),
    }
}

#[cfg(test)]
mod tests {
    use crosswinds_sim::{AbilityId, DeathRecapEntry, HeroId, HeroInstanceId};

    use super::*;

    fn sample_recap() -> DeathRecap {
        DeathRecap {
            victim: HeroInstanceId(0),
            killer: Combatant::Hero {
                id: HeroInstanceId(1),
                team: Team::Gale,
                hero: HeroId::Brann,
            },
            window_seconds: 4.5,
            total_cc_seconds: 1.25,
            breakdown: vec![
                DeathRecapEntry {
                    source: Combatant::Hero {
                        id: HeroInstanceId(1),
                        team: Team::Gale,
                        hero: HeroId::Brann,
                    },
                    kind: DamageKind::Ability(AbilityId::BrannShockwave),
                    total_damage: 140.0,
                    total_mitigated: 35.0,
                    hit_count: 1,
                },
                DeathRecapEntry {
                    source: Combatant::Tower {
                        team: Team::Gale,
                        id: 2,
                    },
                    kind: DamageKind::Tower,
                    total_damage: 60.0,
                    total_mitigated: 0.0,
                    hit_count: 2,
                },
            ],
        }
    }

    #[test]
    fn recap_auto_shows_while_dead_and_toggles_with_y() {
        let mut state = DeathRecapUiState::default();
        assert!(!state.should_show(false));
        assert!(!state.should_show(true));

        state.latest = Some(sample_recap());
        // Dead -> auto-open; alive -> auto-hidden
        assert!(state.should_show(false));
        assert!(!state.should_show(true));

        // Manual toggle while dead closes it; toggle while alive opens it.
        state.toggle(false);
        assert!(!state.should_show(false));
        state.toggle(true);
        assert!(state.should_show(true));
    }

    #[test]
    fn summary_formats_window_damage_mitigated_and_cc_duration() {
        let recap = sample_recap();
        let line = format_summary(&recap, recap.total_damage(), recap.total_mitigated());
        assert!(line.contains("Window 4.5s"), "{line}");
        assert!(line.contains("Taken 200"), "{line}");
        assert!(line.contains("Mitigated 35"), "{line}");
        assert!(
            line.contains("CC 1.2s") || line.contains("CC 1.3s"),
            "{line}"
        );
    }
}
