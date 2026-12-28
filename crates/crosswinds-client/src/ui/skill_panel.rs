//! Reusable skill and passive strip, tooltip popup, and `?` all-tooltips overlay
//! shared between Character Select and the in-game Combat HUD.

use bevy::{
    picking::hover::Hovered,
    prelude::*,
    ui::{UiScale, UiStack},
    ui_widgets::Button,
    window::PrimaryWindow,
};
use crosswinds_sim::{
    AbilityDefinition, AbilityId, AbilityState, DeliveryTransition, EffectiveStats, HeroDefinition,
    HeroId, HeroState, KestralTransition, MatchState, PassiveMeta, PassiveTriggerKind, Player,
    SimEvent, SkillId, SkillType,
};

use crate::{
    Game, ShoulderLook,
    bindings::Control,
    menu::LiveMatch,
    settings::ClientSettings,
    ui::{
        hud_input::{self, CursorMode, HudPointer},
        tooltip::{self, HoverTooltip, TooltipContent, TooltipProvider},
    },
    ui_style as style,
};

const HOVER_OUT_DELAY_SECS: f32 = 0.12;
const HOVER_FADE_SECS: f32 = 0.18;
const SKILL_TOOLTIP_WIDTH: f32 = 316.0;
const SKILL_TOOLTIP_FALLBACK_HEIGHT: f32 = 152.0;
const SKILL_TOOLTIP_CURSOR_OFFSET: Vec2 = Vec2::new(16.0, 16.0);
const REACH_AMBER: Color = Color::srgb(0.96, 0.78, 0.34);

/// Formatting options for the shared Skill + Passive panel across screens.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SkillPanelFormat {
    pub(crate) show_mana_subline: bool,
    #[allow(dead_code)]
    pub(crate) show_rank_buttons: bool,
    pub(crate) passive_min_width: f32,
    pub(crate) ability_min_width: f32,
    pub(crate) ability_flex_basis_pct: f32,
    pub(crate) require_alt_for_tooltip: bool,
    pub(crate) padding_px: f32,
    pub(crate) gap_px: f32,
}

impl SkillPanelFormat {
    pub(crate) const fn combat_hud() -> Self {
        Self {
            show_mana_subline: false,
            show_rank_buttons: true,
            passive_min_width: 54.0,
            ability_min_width: 72.0,
            ability_flex_basis_pct: 19.5,
            require_alt_for_tooltip: true,
            padding_px: 4.0,
            gap_px: 5.0,
        }
    }

    pub(crate) const fn hero_select() -> Self {
        Self {
            show_mana_subline: true,
            show_rank_buttons: false,
            passive_min_width: 0.0,
            ability_min_width: 0.0,
            ability_flex_basis_pct: 100.0,
            require_alt_for_tooltip: false,
            padding_px: 8.0,
            gap_px: 6.0,
        }
    }
}

/// Shared trait for rendering a skill or passive tooltip entry.
pub(crate) trait SkillSlotDescriptor {
    fn title(&self) -> String;
    fn description(&self) -> &'static str;
    fn stats(&self) -> String;
    #[allow(dead_code)]
    fn badge(&self) -> &'static str;
}

pub(crate) struct PassiveDescriptor {
    pub(crate) meta: &'static PassiveMeta,
    pub(crate) status: String,
}

impl SkillSlotDescriptor for PassiveDescriptor {
    fn title(&self) -> String {
        format!("Passive · {}", self.meta.name)
    }

    fn description(&self) -> &'static str {
        self.meta.description
    }

    fn stats(&self) -> String {
        self.status.clone()
    }

    fn badge(&self) -> &'static str {
        "P"
    }
}

pub(crate) struct AbilityDescriptor<'a> {
    pub(crate) definition: &'a AbilityDefinition,
    pub(crate) state: Option<&'a AbilityState>,
    pub(crate) effective_stats: Option<EffectiveStats>,
    pub(crate) reach: String,
    pub(crate) keybind: String,
}

impl SkillSlotDescriptor for AbilityDescriptor<'_> {
    fn title(&self) -> String {
        format!("[{}] {}", self.keybind, self.definition.name)
    }

    fn description(&self) -> &'static str {
        self.definition.id.meta().tooltip
    }

    fn stats(&self) -> String {
        match self.state {
            Some(state) => {
                let rank_index = state.rank.max(1) - 1;
                let base_cooldown = self
                    .definition
                    .ranks
                    .get(rank_index)
                    .map_or(0.0, |entry| entry.cooldown);
                let cooldown_line = match self.effective_stats {
                    Some(stats) if stats.cooldown_haste > 0.0 => format!(
                        "{:.1}s cooldown (base {base_cooldown:.1}s, +{:.0} haste)",
                        stats.scaled_cooldown(base_cooldown),
                        stats.cooldown_haste
                    ),
                    _ => format!("{base_cooldown:.1}s cooldown"),
                };
                let mut lines = vec![
                    format!("Level {}", state.rank),
                    self.reach.clone(),
                    format!("{:.0} mana", self.definition.mana),
                    cooldown_line,
                ];
                if let Some(stats) = self.effective_stats {
                    if (stats.ability_power_scale - 1.0).abs() > 0.005 {
                        lines.push(format!(
                            "Ability Power: {:.0}%",
                            stats.ability_power_scale * 100.0
                        ));
                    }
                    let mut deltas = Vec::new();
                    if stats.armor.abs() > 0.05 {
                        deltas.push(format!("Armor {:.0}", stats.armor));
                    }
                    if (stats.healing_received_scale - 1.0).abs() > 0.005 {
                        deltas.push(format!(
                            "Healing {:.0}%",
                            stats.healing_received_scale * 100.0
                        ));
                    }
                    if !deltas.is_empty() {
                        lines.push(deltas.join(", "));
                    }
                }
                if state.rank == 0 {
                    let unlock_level = self.definition.ranks.first().map_or(1, |entry| entry.level);
                    if unlock_level > 1 {
                        lines.push(format!("Unlocks at hero level {unlock_level}"));
                    } else {
                        lines.push("Not unlocked".to_owned());
                    }
                } else if state.cooldown > 0.0 {
                    lines.push(format!("{:.1}s remaining", state.cooldown));
                }
                lines.join("\n")
            }
            None => {
                let level = self.definition.ranks.first().map_or(1, |r| r.level);
                let cooldown = self.definition.ranks.first().map_or(0.0, |r| r.cooldown);
                let mut lines = vec![
                    self.reach.clone(),
                    format!("{:.0} mana", self.definition.mana),
                    format!("{cooldown:.1}s cooldown"),
                ];
                if level > 1 {
                    lines.push(format!("Unlocks at hero level {level}"));
                }
                lines.join("\n")
            }
        }
    }

    fn badge(&self) -> &'static str {
        "A"
    }
}

impl<T: SkillSlotDescriptor> TooltipProvider for T {
    fn tooltip_content(&self) -> TooltipContent {
        TooltipContent::new(self.title(), self.description(), self.stats())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SkillTooltipEntry {
    pub(crate) title: String,
    pub(crate) description: String,
    pub(crate) stats: String,
}

impl SkillTooltipEntry {
    pub(crate) fn from_descriptor(desc: &dyn TooltipProvider) -> Self {
        let content = desc.tooltip_content();
        Self {
            title: content.title,
            description: content.body.unwrap_or_default(),
            stats: content.footer.unwrap_or_default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SkillSlotKind {
    Passive,
    Ability(usize),
}

#[derive(Component, Clone, Copy, Debug)]
#[require(Hovered)]
pub(crate) struct SkillSlotCard {
    pub(crate) hero: HeroId,
    pub(crate) kind: SkillSlotKind,
    pub(crate) require_alt: bool,
}

impl HoverTooltip for SkillSlotCard {
    fn requires_alt(&self) -> bool {
        self.require_alt
    }

    fn cursor_offset(&self) -> Vec2 {
        SKILL_TOOLTIP_CURSOR_OFFSET
    }
}

#[derive(Component)]
pub(crate) struct PassiveCardBadge;

#[derive(Component)]
pub(crate) struct PassiveCardLabel;

#[derive(Component, Default)]
pub(crate) struct PassiveActivationAnim {
    pub(crate) timer: f32,
}

#[derive(Component)]
pub(crate) struct AbilityCardSlot;

#[derive(Component)]
pub(crate) struct SkillTooltipRoot;

#[derive(Component)]
pub(crate) struct SkillSingleTooltip;

#[derive(Component)]
pub(crate) struct SkillAllTooltipsOverlay;

#[derive(Component)]
struct SkillAllTooltipCard(usize);

#[derive(Resource, Default)]
pub(crate) struct SkillTooltipState {
    pub(crate) active_hero: Option<HeroId>,
    pub(crate) hovered: Option<SkillTooltipEntry>,
    pub(crate) last_shown: Option<SkillTooltipEntry>,
    pub(crate) last_cursor_ui: Option<Vec2>,
    pub(crate) last_offset: Option<Vec2>,
    pub(crate) delay_remaining: f32,
    pub(crate) fade_remaining: f32,
    pub(crate) alpha: f32,
}

impl SkillTooltipState {
    pub(crate) fn step(&mut self, hovered: Option<SkillTooltipEntry>, dt: f32) {
        if let Some(entry) = hovered {
            self.hovered = Some(entry.clone());
            self.last_shown = Some(entry);
            self.delay_remaining = HOVER_OUT_DELAY_SECS;
            self.fade_remaining = HOVER_FADE_SECS;
            self.alpha = 1.0;
            return;
        }
        self.hovered = None;
        if self.last_shown.is_none() {
            self.alpha = 0.0;
            return;
        }
        if self.delay_remaining > 0.0 {
            let remaining_after_delay = dt - self.delay_remaining;
            self.delay_remaining = (self.delay_remaining - dt).max(0.0);
            if remaining_after_delay <= 0.0 {
                self.alpha = 1.0;
                return;
            }
            self.fade_remaining = (self.fade_remaining - remaining_after_delay).max(0.0);
            self.alpha = (self.fade_remaining / HOVER_FADE_SECS).clamp(0.0, 1.0);
            if self.fade_remaining <= 0.0 {
                self.last_shown = None;
            }
        } else if self.fade_remaining > 0.0 {
            self.fade_remaining = (self.fade_remaining - dt).max(0.0);
            self.alpha = (self.fade_remaining / HOVER_FADE_SECS).clamp(0.0, 1.0);
        } else {
            self.alpha = 0.0;
            self.last_shown = None;
        }
    }
}

pub(crate) struct SkillPanelPlugin;

impl Plugin for SkillPanelPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SkillTooltipState>()
            .add_systems(Startup, spawn_tooltip_overlay)
            .add_systems(
                Update,
                (
                    update_skill_tooltips,
                    animate_passive_cards.run_if(in_state(LiveMatch)),
                ),
            );
    }
}

pub(crate) fn reach_label(hero: &HeroDefinition, ability: AbilityId) -> String {
    ability.meta().reach.label(hero.attack_range)
}

/// Optional per-hero custom passive icon path (`assets/ui/passives/<slug>.png`).
/// Returns `None` if no custom image file is bundled yet so the badge renders cleanly.
pub(crate) fn passive_icon_image(
    assets: Option<&AssetServer>,
    slug: &str,
) -> Option<Handle<Image>> {
    let server = assets?;
    Some(server.load(format!("embedded://ui/passives/{slug}.png")))
}

/// Spawns a compact Passive badge/card for Character Select (`hero_picker.rs`).
pub(crate) fn spawn_hero_select_skills(
    parent: &mut ChildSpawnerCommands,
    hero: &HeroDefinition,
    assets: Option<&AssetServer>,
    accent: Color,
    format: SkillPanelFormat,
) {
    let passive = hero.id.kit().passive();
    let passive_bg = Color::srgba(0.11, 0.16, 0.21, 0.90);
    let passive_hover_bg = Color::srgba(0.16, 0.22, 0.29, 0.96);
    let passive_border = accent.with_alpha(0.45);
    let passive_hover_border = accent.with_alpha(0.90);
    parent
        .spawn((
            SkillSlotCard {
                hero: hero.id,
                kind: SkillSlotKind::Passive,
                require_alt: format.require_alt_for_tooltip,
            },
            style::HoverMotion::card(
                passive_bg,
                passive_hover_bg,
                passive_border,
                passive_hover_border,
            ),
            BackgroundColor(passive_bg),
            BorderColor::all(passive_border),
            Node {
                padding: UiRect::all(Val::Px(format.padding_px)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                column_gap: Val::Px(8.0),
                align_items: AlignItems::Center,
                margin: UiRect::bottom(Val::Px(format.gap_px)),
                ..default()
            },
        ))
        .with_children(|row| {
            spawn_passive_icon_badge(row, passive, assets, accent, 24.0);
            row.spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(1.0),
                ..default()
            })
            .with_children(|col| {
                col.spawn((
                    Text::new(format!("Passive · {}", passive.name)),
                    style::heading(12.0),
                    TextColor(style::CREAM),
                ));
                col.spawn((
                    Text::new("Hover or hold ? for details"),
                    style::text(11.0),
                    TextColor(style::MUTED),
                ));
            });
        });

    let ability_bg = Color::srgba(0.08, 0.11, 0.15, 0.72);
    let ability_hover_bg = Color::srgba(0.14, 0.18, 0.25, 0.92);
    let ability_hover_border = accent.with_alpha(0.75);
    for (index, ability) in hero.abilities.iter().enumerate() {
        let level = ability.ranks.first().map_or(1, |rank| rank.level);
        parent
            .spawn((
                SkillSlotCard {
                    hero: hero.id,
                    kind: SkillSlotKind::Ability(index),
                    require_alt: format.require_alt_for_tooltip,
                },
                style::HoverMotion::card(
                    ability_bg,
                    ability_hover_bg,
                    style::RULE,
                    ability_hover_border,
                ),
                BackgroundColor(ability_bg),
                BorderColor::all(style::RULE),
                Node {
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::axes(
                        Val::Px(format.padding_px + 3.0),
                        Val::Px(format.padding_px),
                    ),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    row_gap: Val::Px(2.0),
                    ..default()
                },
            ))
            .with_children(|card| {
                card.spawn((
                    Text::new(ability.name.clone()),
                    style::heading(13.0),
                    TextColor(style::CREAM),
                ))
                .with_children(|line| {
                    line.spawn((
                        TextSpan::new(format!(" • {}", reach_label(hero, ability.id))),
                        style::text(11.0),
                        TextColor(REACH_AMBER),
                    ));
                });
                if format.show_mana_subline {
                    card.spawn((
                        Text::new(format!("{:.0} mana · Lv {level}", ability.mana)),
                        style::text(12.0),
                        TextColor(style::MUTED),
                    ));
                }
            });
    }
}

pub(crate) fn spawn_passive_icon_badge(
    parent: &mut ChildSpawnerCommands,
    passive: &'static PassiveMeta,
    assets: Option<&AssetServer>,
    accent: Color,
    size_px: f32,
) {
    let initial = passive
        .name
        .chars()
        .next()
        .map_or("P".to_owned(), |c| c.to_string());
    let mut badge = parent.spawn((
        PassiveCardBadge,
        BackgroundColor(accent.with_alpha(0.22)),
        BorderColor::all(accent.with_alpha(0.75)),
        Node {
            width: Val::Px(size_px),
            height: Val::Px(size_px),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(5.0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
    ));
    if let Some(image) = passive_icon_image(assets, passive.icon_slug) {
        badge.with_children(|slot| {
            slot.spawn((
                ImageNode::new(image),
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
            ));
        });
    } else {
        badge.with_children(|slot| {
            slot.spawn((
                Text::new(initial),
                style::heading((size_px * 0.55).round()),
                TextColor(style::CREAM),
            ));
        });
    }
}

/// Spawns the in-game HUD skill strip (smaller Passive card + 4 Ability cards).
pub(crate) fn spawn_combat_hud_strip(
    panel: &mut ChildSpawnerCommands,
    hero_id: HeroId,
    assets: Option<&AssetServer>,
    format: SkillPanelFormat,
    card_bg: Color,
    panel_bg: Color,
    text_color: Color,
    mut on_ability_card: impl FnMut(&mut EntityCommands, usize),
    mut spawn_ability_children: impl FnMut(&mut ChildSpawnerCommands, usize),
) {
    let passive = hero_id.kit().passive();
    let accent = hero_accent(hero_id);
    panel
        .spawn(Node {
            column_gap: Val::Px(format.gap_px),
            row_gap: Val::Px(format.gap_px),
            flex_wrap: FlexWrap::Wrap,
            align_items: AlignItems::Stretch,
            ..default()
        })
        .with_children(|row| {
            row.spawn((
                SkillSlotCard {
                    hero: hero_id,
                    kind: SkillSlotKind::Passive,
                    require_alt: format.require_alt_for_tooltip,
                },
                PassiveActivationAnim::default(),
                BackgroundColor(card_bg),
                BorderColor::all(accent.with_alpha(0.55)),
                Node {
                    flex_basis: Val::Px(format.passive_min_width),
                    min_width: Val::Px(format.passive_min_width),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    padding: UiRect::all(Val::Px(format.padding_px)),
                    border: UiRect::all(Val::Px(1.0)),
                    row_gap: Val::Px(3.0),
                    ..default()
                },
            ))
            .with_children(|card| {
                spawn_passive_icon_badge(card, passive, assets, accent, 20.0);
                card.spawn((
                    PassiveCardLabel,
                    Text::new("Passive"),
                    style::text(10.0),
                    TextColor(text_color),
                ));
            });

            for index in 0..4 {
                let mut card = row.spawn((
                    SkillSlotCard {
                        hero: hero_id,
                        kind: SkillSlotKind::Ability(index),
                        require_alt: format.require_alt_for_tooltip,
                    },
                    AbilityCardSlot,
                    BackgroundColor(card_bg),
                    BorderColor::all(Color::NONE),
                    Node {
                        flex_basis: Val::Percent(format.ability_flex_basis_pct),
                        flex_grow: 1.0,
                        min_width: Val::Px(format.ability_min_width),
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::all(Val::Px(format.padding_px)),
                        border: UiRect::all(Val::Px(1.0)),
                        row_gap: Val::Px(4.0),
                        ..default()
                    },
                ));
                on_ability_card(&mut card, index);
                card.with_children(|inner| spawn_ability_children(inner, index));
                let _ = panel_bg;
                let _ = Button;
            }
        });
}

pub(crate) fn hero_accent(hero: HeroId) -> Color {
    match hero {
        HeroId::Brann => Color::srgb(0.92, 0.68, 0.30),
        HeroId::Sable => Color::srgb(0.45, 0.80, 0.94),
        HeroId::Ione => Color::srgb(0.56, 0.72, 0.98),
        HeroId::Pip => Color::srgb(0.96, 0.60, 0.32),
        HeroId::Kestral => Color::srgb(0.32, 0.82, 0.72),
        HeroId::Vesper => Color::srgb(0.94, 0.78, 0.36),
    }
}

fn spawn_tooltip_overlay(mut commands: Commands) {
    commands
        .spawn((
            SkillTooltipRoot,
            Pickable::IGNORE,
            GlobalZIndex(60),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
        ))
        .with_children(|root| {
            // Single cursor-following hover / Alt+hover tooltip popup box
            root.spawn((
                SkillSingleTooltip,
                Pickable::IGNORE,
                Visibility::Hidden,
                BackgroundColor(style::PANEL),
                BorderColor::all(style::RULE),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Px(SKILL_TOOLTIP_WIDTH),
                    max_width: Val::Px(SKILL_TOOLTIP_WIDTH),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(Val::Px(11.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(8.0)),
                    row_gap: Val::Px(4.0),
                    ..default()
                },
            ))
            .with_children(|tooltip| {
                for (font, color) in [
                    (style::heading(15.0), style::CREAM),
                    (style::text(13.0), style::CREAM),
                    (style::text(12.0), style::MUTED),
                ] {
                    tooltip.spawn((Pickable::IGNORE, Text::default(), font, TextColor(color)));
                }
            });

            // Non-overlapping all-tooltips grid shown while holding `?` (Shift + /)
            root.spawn((
                SkillAllTooltipsOverlay,
                Pickable::IGNORE,
                Visibility::Hidden,
                Node {
                    position_type: PositionType::Absolute,
                    bottom: Val::Px(132.0),
                    left: Val::Px(24.0),
                    right: Val::Px(24.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::FlexEnd,
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: Val::Px(10.0),
                    row_gap: Val::Px(10.0),
                    ..default()
                },
            ))
            .with_children(|grid| {
                for slot in 0..5 {
                    grid.spawn((
                        SkillAllTooltipCard(slot),
                        Pickable::IGNORE,
                        BackgroundColor(style::PANEL.with_alpha(0.96)),
                        BorderColor::all(style::RULE),
                        Node {
                            width: Val::Px(244.0),
                            flex_direction: FlexDirection::Column,
                            padding: UiRect::all(Val::Px(10.0)),
                            border: UiRect::all(Val::Px(1.0)),
                            border_radius: BorderRadius::all(Val::Px(8.0)),
                            row_gap: Val::Px(4.0),
                            ..default()
                        },
                    ))
                    .with_children(|card| {
                        for (font, color) in [
                            (style::heading(14.0), style::CREAM),
                            (style::text(12.0), style::CREAM),
                            (style::text(11.0), style::MUTED),
                        ] {
                            card.spawn((Pickable::IGNORE, Text::default(), font, TextColor(color)));
                        }
                    });
                }
            });
        });
}

fn question_mark_held(keys: &ButtonInput<KeyCode>) -> bool {
    (keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight))
        && keys.pressed(KeyCode::Slash)
}

fn alt_held(keys: &ButtonInput<KeyCode>, look: Option<&ShoulderLook>) -> bool {
    keys.pressed(KeyCode::AltLeft)
        || keys.pressed(KeyCode::AltRight)
        || look.is_some_and(|look| look.cursor_mode == CursorMode::CombatHud)
}

fn update_skill_tooltips(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    stack: Res<UiStack>,
    pointer: HudPointer,
    windows: Query<&Window, With<PrimaryWindow>>,
    ui_scale: Option<Res<UiScale>>,
    settings: Option<Res<ClientSettings>>,
    game: Option<Res<Game>>,
    look: Option<Res<ShoulderLook>>,
    seats: Option<Res<crate::script::ScriptSeats>>,
    cards: Query<(
        Entity,
        &SkillSlotCard,
        &Hovered,
        &InheritedVisibility,
        &ComputedNode,
        &UiGlobalTransform,
    )>,
    mut state: ResMut<SkillTooltipState>,
    mut single: Query<
        (
            &mut Visibility,
            &mut Node,
            &ComputedNode,
            &mut BackgroundColor,
            &mut BorderColor,
            &Children,
        ),
        (With<SkillSingleTooltip>, Without<SkillAllTooltipsOverlay>),
    >,
    mut overlay: Query<
        &mut Visibility,
        (With<SkillAllTooltipsOverlay>, Without<SkillSingleTooltip>),
    >,
    all_cards: Query<(&SkillAllTooltipCard, &Children)>,
    mut texts: Query<(&mut Text, &mut TextColor)>,
) {
    let live_game = game.as_ref().map(|g| &g.0);
    let live_hero = live_game.map(|g| seats.as_ref().map_or(&g.hero, |seats| seats.controlled(g)));
    let has_visible_cards = cards.iter().any(|(_, _, _, vis, _, _)| vis.get());
    let has_visible_hud_cards = cards
        .iter()
        .any(|(_, card, _, vis, _, _)| vis.get() && card.requires_alt());
    if has_visible_hud_cards && let Some(hero) = live_hero {
        state.active_hero = Some(hero.definition.id);
    }

    let alt_active = alt_held(&keys, look.as_deref());
    let pointer_pos = pointer.position();
    let hovered_card = stack
        .uinodes
        .iter()
        .rev()
        .find_map(|id| {
            cards
                .get(*id)
                .ok()
                .filter(|(_, _, h, vis, _, _)| h.get() && vis.get())
        })
        .or_else(|| {
            pointer_pos.and_then(|pos| {
                cards.iter().find(|(_, _, _, vis, node, transform)| {
                    vis.get() && hud_input::hit(pos, node, transform).is_some_and(hud_input::inside)
                })
            })
        });

    let is_hud_context = hovered_card.is_some_and(|(_, card, _, _, _, _)| card.requires_alt())
        || (live_hero.is_some() && has_visible_hud_cards);
    let tooltip_game = is_hud_context.then_some(live_game).flatten();
    let tooltip_hero = is_hud_context.then_some(live_hero).flatten();

    let scale = ui_scale.map_or(1.0, |scale| scale.0).max(0.1);
    let cursor_ui = pointer.ui_position(scale);
    let hovered_entry = hovered_card.and_then(|(_, card, _, _, _, _)| {
        let hero_id = if card.requires_alt() {
            live_hero.map_or(card.hero, |h| h.definition.id)
        } else {
            card.hero
        };
        state.active_hero = Some(hero_id);
        if card.requires_alt() && !alt_active {
            return None;
        }
        if let Some(pos) = cursor_ui {
            state.last_cursor_ui = Some(pos);
        }
        state.last_offset = Some(card.cursor_offset());
        build_entry(
            hero_id,
            card.kind,
            tooltip_game,
            tooltip_hero,
            settings.as_deref(),
        )
    });

    let show_all = question_mark_held(&keys);
    if show_all {
        state.step(None, time.delta_secs());
    } else {
        state.step(hovered_entry, time.delta_secs());
    }

    if let Ok(mut overlay_vis) = overlay.single_mut() {
        let target_hero = if is_hud_context {
            live_hero.map(|h| h.definition.id)
        } else {
            None
        }
        .or(state.active_hero)
        .unwrap_or(HeroId::Brann);
        if show_all && has_visible_cards {
            overlay_vis.set_if_neq(Visibility::Inherited);
            let entries =
                all_entries_for_hero(target_hero, tooltip_game, tooltip_hero, settings.as_deref());
            for (slot, children) in &all_cards {
                if let Some(entry) = entries.get(slot.0) {
                    apply_entry_to_children(children, entry, 1.0, &mut texts);
                }
            }
        } else {
            overlay_vis.set_if_neq(Visibility::Hidden);
        }
    }

    if let Ok((mut vis, mut single_node, computed, mut bg, mut border, children)) =
        single.single_mut()
    {
        if show_all || state.alpha <= 0.01 {
            vis.set_if_neq(Visibility::Hidden);
        } else if let Some(entry) = &state.last_shown {
            if let Ok(window) = windows.single()
                && let Some(anchor) = state.last_cursor_ui.or(cursor_ui)
            {
                let viewport = tooltip::ui_viewport(window, scale);
                let max_width = tooltip::max_width_for_viewport(
                    viewport.x,
                    SKILL_TOOLTIP_WIDTH,
                    tooltip::DEFAULT_EDGE_MARGIN,
                );
                single_node.width = Val::Px(max_width);
                single_node.max_width = Val::Px(max_width);
                let tip_size = tooltip::measured_ui_size(
                    computed,
                    Vec2::new(max_width, SKILL_TOOLTIP_FALLBACK_HEIGHT),
                );
                let offset = state.last_offset.unwrap_or(SKILL_TOOLTIP_CURSOR_OFFSET);
                let placement = tooltip::place_tooltip_around_cursor(
                    anchor,
                    tip_size,
                    viewport,
                    offset,
                    tooltip::DEFAULT_EDGE_MARGIN,
                );
                single_node.left = Val::Px(placement.position.x);
                single_node.top = Val::Px(placement.position.y);
            }
            vis.set_if_neq(Visibility::Inherited);
            bg.0 = style::PANEL.with_alpha(0.96 * state.alpha);
            *border = BorderColor::all(style::RULE.with_alpha(state.alpha));
            apply_entry_to_children(children, entry, state.alpha, &mut texts);
        } else {
            vis.set_if_neq(Visibility::Hidden);
        }
    }
}

fn apply_entry_to_children(
    children: &Children,
    entry: &SkillTooltipEntry,
    alpha: f32,
    texts: &mut Query<(&mut Text, &mut TextColor)>,
) {
    let lines = [&entry.title, &entry.description, &entry.stats];
    let colors = [style::CREAM, style::CREAM, style::MUTED];
    for ((entity, line), base_color) in children.iter().zip(lines).zip(colors) {
        if let Ok((mut text, mut color)) = texts.get_mut(entity) {
            text.set_if_neq(Text::new(line.as_str()));
            color.0 = base_color.with_alpha(alpha);
        }
    }
}

pub(crate) fn build_entry(
    hero_id: HeroId,
    kind: SkillSlotKind,
    live_game: Option<&MatchState>,
    controlled_hero: Option<&HeroState>,
    settings: Option<&ClientSettings>,
) -> Option<SkillTooltipEntry> {
    let def = HeroDefinition::roster()
        .iter()
        .find(|hero| hero.id == hero_id)?;
    let live_hero = controlled_hero
        .filter(|hero| hero.definition.id == hero_id)
        .or_else(|| live_game.and_then(|g| (g.hero.definition.id == hero_id).then_some(&g.hero)));
    match kind {
        SkillSlotKind::Passive => {
            let meta = hero_id.kit().passive();
            let status = live_game.zip(live_hero).map_or_else(
                || "Innate Passive".to_owned(),
                |(g, h)| passive_status_line(g, h),
            );
            let desc = PassiveDescriptor { meta, status };
            Some(SkillTooltipEntry::from_descriptor(&desc))
        }
        SkillSlotKind::Ability(slot) => {
            let ability = def.abilities.get(slot)?;
            let state = live_hero.and_then(|h| h.abilities().nth(slot).map(|(_, s)| s));
            let keybind = settings.map_or_else(
                || format!("{}", slot + 1),
                |s| s.bindings().get(Control::Ability(slot)).label().to_owned(),
            );
            let desc = AbilityDescriptor {
                definition: ability,
                state,
                effective_stats: live_hero.map(HeroState::effective_stats),
                reach: reach_label(def, ability.id),
                keybind,
            };
            Some(SkillTooltipEntry::from_descriptor(&desc))
        }
    }
}

fn all_entries_for_hero(
    hero_id: HeroId,
    live_game: Option<&MatchState>,
    controlled_hero: Option<&HeroState>,
    settings: Option<&ClientSettings>,
) -> Vec<SkillTooltipEntry> {
    let mut out = Vec::with_capacity(5);
    if let Some(passive) = build_entry(
        hero_id,
        SkillSlotKind::Passive,
        live_game,
        controlled_hero,
        settings,
    ) {
        out.push(passive);
    }
    for slot in 0..4 {
        if let Some(ability) = build_entry(
            hero_id,
            SkillSlotKind::Ability(slot),
            live_game,
            controlled_hero,
            settings,
        ) {
            out.push(ability);
        }
    }
    out
}

fn passive_status_line(game: &MatchState, hero: &HeroState) -> String {
    match hero.definition.id {
        HeroId::Brann => {
            if hero.skill_is_ready(SkillId::BrannDeadweightMomentum, SkillType::SkillPassive) {
                "Anchor Slam READY (3/3 Ballast)".to_owned()
            } else {
                let stacks = game.brann_ballast_stacks(hero.instance);
                format!("Ballast stacks: {stacks}/3")
            }
        }
        HeroId::Sable => {
            if hero.skill_is_ready(SkillId::SableRiggingRhythm, SkillType::SkillPassive) {
                "Twin-Rig Shot ARMED".to_owned()
            } else {
                "Cast an ability to arm Twin-Rig".to_owned()
            }
        }
        HeroId::Ione => {
            if hero.is_in_own_zone(game, SkillId::IoneStaticCharge) {
                "Zone Empowered · 1.35x Bolt Speed".to_owned()
            } else {
                "3 hits trigger Arc Flash".to_owned()
            }
        }
        HeroId::Pip => {
            if hero.skill_is_ready(SkillId::PipPriorityParcel, SkillType::SkillPassive) {
                "Priority Parcel READY".to_owned()
            } else {
                "2 hero hits prime Priority Parcel".to_owned()
            }
        }
        HeroId::Kestral => {
            if hero.skill_is_ready(SkillId::KestralAmbushLash, SkillType::SkillPassive) {
                "Ambush Lash READY".to_owned()
            } else {
                "Bush, drop, or vault primes Ambush Lash".to_owned()
            }
        }
        HeroId::Vesper => {
            let stacks = game.vesper_chime_stacks(hero.instance);
            if hero.skill_is_ready(SkillId::VesperResonantChime, SkillType::SkillPassive) {
                format!("Resonant Chime ({stacks}/3) · Crescendo READY")
            } else {
                format!("Resonant Chime ({stacks}/3) · casts chime & heal")
            }
        }
    }
}

fn animate_passive_cards(
    time: Res<Time<Real>>,
    game: Res<Game>,
    seats: Option<Res<crate::script::ScriptSeats>>,
    mut cards: Query<(
        &SkillSlotCard,
        &mut PassiveActivationAnim,
        &mut BackgroundColor,
        &mut BorderColor,
        &Children,
    )>,
    mut labels: Query<&mut Text, With<PassiveCardLabel>>,
) {
    let hero = seats
        .as_ref()
        .map_or(&game.0.hero, |seats| seats.controlled(&game.0));
    let triggered = game.0.events.iter().any(|event| match event {
        SimEvent::PassiveTriggered {
            owner: who,
            kind:
                PassiveTriggerKind::BrannAnchorSlam
                | PassiveTriggerKind::SableTwinRigArmed
                | PassiveTriggerKind::SableTailwind
                | PassiveTriggerKind::IoneArcFlash
                | PassiveTriggerKind::VesperResonantChime,
            ..
        } => *who == hero.instance,
        SimEvent::PriorityParcel {
            owner: who,
            transition: DeliveryTransition::Ready | DeliveryTransition::Hit,
            ..
        } => *who == hero.instance,
        SimEvent::Kestral(KestralTransition::AmbushPrimed) => {
            hero.skill_is_ready(SkillId::KestralAmbushLash, SkillType::SkillPassive)
        }
        _ => false,
    });
    let ready = hero.skill_is_ready(
        hero.definition.id.kit().passive_skill(),
        SkillType::SkillPassive,
    ) || hero.is_in_own_zone(&game.0, SkillId::IoneStaticCharge);
    let short_status = match hero.definition.id {
        HeroId::Brann => {
            if hero.skill_is_ready(SkillId::BrannDeadweightMomentum, SkillType::SkillPassive) {
                "Slam!".into()
            } else {
                format!("{}/3", game.0.brann_ballast_stacks(hero.instance))
            }
        }
        HeroId::Sable => {
            if hero.skill_is_ready(SkillId::SableRiggingRhythm, SkillType::SkillPassive) {
                "Twin!".into()
            } else {
                "Passive".into()
            }
        }
        HeroId::Ione => {
            if hero.is_in_own_zone(&game.0, SkillId::IoneStaticCharge) {
                "1.35x".into()
            } else {
                "Static".into()
            }
        }
        HeroId::Pip => {
            if hero.skill_is_ready(SkillId::PipPriorityParcel, SkillType::SkillPassive) {
                "Ready!".into()
            } else {
                "Parcel".into()
            }
        }
        HeroId::Kestral => {
            if hero.skill_is_ready(SkillId::KestralAmbushLash, SkillType::SkillPassive) {
                "Lash!".into()
            } else {
                "Ambush".into()
            }
        }
        HeroId::Vesper => {
            let stacks = game.0.vesper_chime_stacks(hero.instance);
            if hero.skill_is_ready(SkillId::VesperResonantChime, SkillType::SkillPassive) {
                "Chime!".into()
            } else {
                format!("{stacks}/3")
            }
        }
    };

    for (card, mut anim, mut bg, mut border, children) in &mut cards {
        if card.kind != SkillSlotKind::Passive {
            continue;
        }
        if triggered {
            anim.timer = 0.65;
        } else if anim.timer > 0.0 {
            anim.timer = (anim.timer - time.delta_secs()).max(0.0);
        }
        let accent = hero_accent(hero.definition.id);
        let pulse = if anim.timer > 0.0 {
            (anim.timer / 0.65).clamp(0.0, 1.0)
        } else if ready {
            0.45 + 0.25 * (time.elapsed_secs() * 5.0).sin().abs()
        } else {
            0.0
        };
        bg.0 = Color::srgb(0.07, 0.11, 0.14).mix(&accent, pulse * 0.35);
        *border = BorderColor::all(accent.with_alpha(0.45 + pulse * 0.55));
        for child in children.iter() {
            if let Ok(mut text) = labels.get_mut(child) {
                text.set_if_neq(Text::new(short_status.as_str()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_state_delays_then_fades_and_cancels_on_rehover() {
        let entry = SkillTooltipEntry {
            title: "Test".into(),
            description: "Desc".into(),
            stats: "Stats".into(),
        };
        let mut state = SkillTooltipState::default();
        state.step(Some(entry.clone()), 0.016);
        assert_eq!(state.alpha, 1.0);

        // During debounce/delay (0.12s), alpha stays 1.0
        state.step(None, 0.08);
        assert_eq!(state.alpha, 1.0);

        // Past delay into fadeout
        state.step(None, 0.13);
        assert!(state.alpha < 1.0 && state.alpha > 0.0);

        // Re-hovering cancels fade immediately
        state.step(Some(entry), 0.016);
        assert_eq!(state.alpha, 1.0);
    }

    #[test]
    fn all_heroes_have_five_skill_entries() {
        for hero in HeroId::ALL {
            let entries = all_entries_for_hero(hero, None, None, None);
            assert_eq!(
                entries.len(),
                5,
                "expected 1 passive + 4 abilities for {hero:?}"
            );
            assert!(entries[1].title.starts_with("[1] "));
            assert!(entries[4].title.starts_with("[4] "));
            let def = HeroDefinition::roster()
                .iter()
                .find(|def| def.id == hero)
                .unwrap();
            for ability in &def.abilities {
                let label = reach_label(def, ability.id);
                assert!(
                    label.contains('(') && label.ends_with(')'),
                    "expected '<shape> (<detail>)' reach label for {:?}, got {label:?}",
                    ability.id
                );
                assert!(
                    !label.contains("placement"),
                    "reach label should describe 3D shape instead of 'placement': {label:?}"
                );
            }
        }
    }

    #[test]
    fn build_entry_uses_controlled_seat_hero_and_live_passive_status() {
        let mut game = MatchState::new(HeroId::Kestral);
        let kestral_before = build_entry(
            HeroId::Kestral,
            SkillSlotKind::Passive,
            Some(&game),
            Some(&game.hero),
            None,
        )
        .expect("kestral passive entry");
        assert!(kestral_before.stats.contains("primes Ambush Lash"));

        let bush = crosswinds_sim::concealment_bushes(game.terrain())
            .next()
            .expect("campaign bush");
        game.hero.position = bush.center.with_y(bush.center.y + 1.0);
        game.step_campaign([]);
        assert!(
            game.hero
                .skill_is_ready(SkillId::KestralAmbushLash, SkillType::SkillPassive)
        );
        let kestral_ready = build_entry(
            HeroId::Kestral,
            SkillSlotKind::Passive,
            Some(&game),
            Some(&game.hero),
            None,
        )
        .expect("kestral ready passive entry");
        assert_eq!(kestral_ready.stats, "Ambush Lash READY");

        // Unranked skills report "Level 0" in-game before spending a skill point.
        let hero_locked = build_entry(
            HeroId::Kestral,
            SkillSlotKind::Ability(0),
            Some(&game),
            Some(&game.hero),
            None,
        )
        .expect("hero locked ability entry");
        assert!(hero_locked.stats.starts_with("Level 0\n"));

        // Passing an alternate controlled hero (e.g. enemy seat) reads that hero's live state.
        let enemy_hero_id = game.enemy.definition.id;
        let enemy_ability_id = game.enemy.definition.abilities[1].id;
        game.enemy.skill_points = 1;
        game.step_campaign([(
            game.enemy.instance,
            crosswinds_sim::MatchCommand::RankUp {
                ability: enemy_ability_id,
            },
        )]);
        let enemy_ability = build_entry(
            enemy_hero_id,
            SkillSlotKind::Ability(1),
            Some(&game),
            Some(&game.enemy),
            None,
        )
        .expect("enemy seat ability entry");
        assert!(enemy_ability.stats.starts_with("Level 1\n"));
        assert!(!enemy_ability.stats.contains(" · "));
    }

    #[test]
    fn skill_tooltip_follows_cursor_and_flips_at_edges_for_hud_alt_hover() {
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<UiStack>()
            .init_resource::<SkillTooltipState>()
            .add_systems(Startup, spawn_tooltip_overlay)
            .add_systems(Update, update_skill_tooltips);

        let mut window = Window::default();
        window.resolution.set_physical_resolution(1280, 720);
        window.set_cursor_position(Some(Vec2::new(1120.0, 660.0)));
        app.world_mut().spawn((window, PrimaryWindow));

        let card = app
            .world_mut()
            .spawn((
                SkillSlotCard {
                    hero: HeroId::Brann,
                    kind: SkillSlotKind::Passive,
                    require_alt: true,
                },
                Hovered(true),
                InheritedVisibility::VISIBLE,
                ComputedNode::default(),
                UiGlobalTransform::default(),
            ))
            .id();
        app.world_mut().resource_mut::<UiStack>().uinodes.push(card);

        // Without Alt held, HUD card tooltip stays hidden.
        app.update();
        let (vis, _) = app
            .world_mut()
            .query_filtered::<(&Visibility, &Node), With<SkillSingleTooltip>>()
            .single(app.world())
            .unwrap();
        assert_eq!(*vis, Visibility::Hidden);

        // Hold Alt while hovering near the bottom-right corner: tooltip flips left and above cursor.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::AltLeft);
        app.update();
        let (vis, node) = app
            .world_mut()
            .query_filtered::<(&Visibility, &Node), With<SkillSingleTooltip>>()
            .single(app.world())
            .unwrap();
        assert_eq!(*vis, Visibility::Inherited);
        let Val::Px(left) = node.left else {
            panic!("expected pixel left coordinate");
        };
        let Val::Px(top) = node.top else {
            panic!("expected pixel top coordinate");
        };
        assert!(
            left < 1120.0,
            "expected tooltip to flip left of cursor, got {left}"
        );
        assert!(
            top < 660.0,
            "expected tooltip to flip above cursor, got {top}"
        );
        assert!(left >= tooltip::DEFAULT_EDGE_MARGIN);
        assert!(top >= tooltip::DEFAULT_EDGE_MARGIN);
    }

    #[test]
    fn ability_tooltip_displays_cooldown_haste_and_effective_stat_modifiers() {
        let mut game = MatchState::new(HeroId::Sable);
        assert!(game.apply_command(crosswinds_sim::MatchCommand::RankUp {
            ability: AbilityId::SablePiercingShot,
        }));
        game.hero.add_stat_mod(
            "haste_test",
            crosswinds_sim::StatModifiers {
                cooldown_haste: 100.0,
                ability_power_mult: 0.25,
                armor: 40.0,
                ..Default::default()
            },
            10.0,
        );
        let entry = build_entry(
            HeroId::Sable,
            SkillSlotKind::Ability(0),
            Some(&game),
            Some(&game.hero),
            None,
        )
        .expect("sable ability entry");
        assert!(
            entry
                .stats
                .contains("2.5s cooldown (base 5.0s, +100 haste)"),
            "stats: {}",
            entry.stats
        );
        assert!(
            entry.stats.contains("Ability Power: 125%"),
            "stats: {}",
            entry.stats
        );
        assert!(entry.stats.contains("Armor 40"), "stats: {}", entry.stats);
    }
}
