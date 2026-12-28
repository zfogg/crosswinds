use bevy::{picking::hover::Hovered, prelude::*, text::FontSize, ui::Pressed, ui_widgets::Button};
use crosswinds_sim::{
    ItemCatalog, ItemCategory, ItemDefinition, ItemId, MAX_ITEM_SLOTS, MatchCommand, RelicId,
    recommended_items_for_hero,
};

use crate::{
    Game, PlayerInput, bindings::Control, hud_input::MatchModal, menu::Screen,
    settings::ClientSettings, view_transition::PanelMotion,
};

pub(crate) struct ItemShop;

impl Plugin for ItemShop {
    fn build(&self, app: &mut App) {
        app.init_resource::<ShopState>()
            .add_systems(Startup, spawn)
            .add_systems(
                Update,
                (toggle_shop, handle_buttons, refresh)
                    .chain()
                    .run_if(in_state(Screen::Playing)),
            )
            .add_systems(OnExit(Screen::Playing), close_on_exit);
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum ShopTab {
    #[default]
    Recommended,
    Category(ItemCategory),
    Relics,
}

impl ShopTab {
    const ALL: [Self; 7] = [
        Self::Recommended,
        Self::Category(ItemCategory::Starter),
        Self::Category(ItemCategory::Boots),
        Self::Category(ItemCategory::Offense),
        Self::Category(ItemCategory::Defense),
        Self::Category(ItemCategory::Utility),
        Self::Relics,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Recommended => "Recommended",
            Self::Category(category) => category.label(),
            Self::Relics => "Relics",
        }
    }
}

#[derive(Resource, Default)]
pub(crate) struct ShopState {
    pub(crate) open: bool,
    pub(crate) tab: ShopTab,
    modal_entity: Option<Entity>,
}

const MAX_CATALOG_CARDS: usize = 8;

#[derive(Component)]
struct ShopOverlay;

#[derive(Component)]
enum ShopText {
    Header,
    Status,
    CardTitle(usize),
    CardDetail(usize),
    SlotLabel(usize),
    RelicSummary,
}

#[derive(Clone, Copy, Component)]
enum ShopButton {
    Close,
    Tab(ShopTab),
    CatalogCard(usize),
    SellSlot(usize),
}

#[derive(Component)]
struct CatalogCardNode(usize);

const PANEL: Color = Color::srgba(0.025, 0.065, 0.094, 0.97);
const CARD: Color = Color::srgb(0.075, 0.145, 0.180);
const CARD_AFFORDABLE: Color = Color::srgb(0.095, 0.215, 0.245);
const CARD_ACTIVE: Color = Color::srgb(0.18, 0.38, 0.42);
const CARD_HOVER: Color = Color::srgb(0.15, 0.32, 0.36);
const BORDER: Color = Color::srgb(0.22, 0.36, 0.41);
const TEXT: Color = Color::srgb(0.91, 0.95, 0.95);
const MUTED: Color = Color::srgb(0.67, 0.79, 0.81);
const GOLD: Color = Color::srgb(0.98, 0.82, 0.36);

fn font(size: f32) -> TextFont {
    TextFont {
        font_size: FontSize::Px(size),
        ..default()
    }
}

fn spawn(mut commands: Commands) {
    commands
        .spawn((
            ShopOverlay,
            PanelMotion::overlay(0.75),
            Visibility::Hidden,
            GlobalZIndex(60),
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(6.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|overlay| {
            overlay
                .spawn((
                    BackgroundColor(PANEL),
                    BorderColor::all(BORDER),
                    Node {
                        width: Val::Percent(92.0),
                        max_width: Val::Px(820.0),
                        border: UiRect::all(Val::Px(1.0)),
                        padding: UiRect::all(Val::Px(12.0)),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(8.0),
                        ..default()
                    },
                ))
                .with_children(|panel| {
                    panel
                        .spawn(Node {
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            ..default()
                        })
                        .with_children(|header| {
                            header.spawn((
                                ShopText::Header,
                                Text::new("Item Shop"),
                                font(17.0),
                                TextColor(GOLD),
                            ));
                            header.spawn((
                                ShopText::Status,
                                Text::default(),
                                font(12.0),
                                TextColor(MUTED),
                            ));
                            header
                                .spawn((
                                    Button,
                                    Hovered::default(),
                                    ShopButton::Close,
                                    BackgroundColor(CARD),
                                    Node {
                                        padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                                        ..default()
                                    },
                                ))
                                .with_children(|btn| {
                                    btn.spawn((
                                        Text::new("Close [Esc]"),
                                        font(12.0),
                                        TextColor(TEXT),
                                    ));
                                });
                        });

                    // Category tabs
                    panel
                        .spawn(Node {
                            column_gap: Val::Px(6.0),
                            flex_wrap: FlexWrap::Wrap,
                            ..default()
                        })
                        .with_children(|tabs| {
                            for tab in ShopTab::ALL {
                                tabs.spawn((
                                    Button,
                                    Hovered::default(),
                                    ShopButton::Tab(tab),
                                    BackgroundColor(CARD),
                                    Node {
                                        padding: UiRect::axes(Val::Px(9.0), Val::Px(4.0)),
                                        ..default()
                                    },
                                ))
                                .with_children(|btn| {
                                    btn.spawn((
                                        Text::new(tab.label()),
                                        font(12.0),
                                        TextColor(TEXT),
                                    ));
                                });
                            }
                        });

                    // Catalog grid
                    panel
                        .spawn(Node {
                            display: Display::Grid,
                            grid_template_columns: RepeatedGridTrack::flex(2, 1.0),
                            column_gap: Val::Px(8.0),
                            row_gap: Val::Px(6.0),
                            ..default()
                        })
                        .with_children(|grid| {
                            for index in 0..MAX_CATALOG_CARDS {
                                grid.spawn((
                                    Button,
                                    Hovered::default(),
                                    ShopButton::CatalogCard(index),
                                    CatalogCardNode(index),
                                    BackgroundColor(CARD),
                                    BorderColor::all(BORDER),
                                    Node {
                                        border: UiRect::all(Val::Px(1.0)),
                                        padding: UiRect::all(Val::Px(8.0)),
                                        flex_direction: FlexDirection::Column,
                                        row_gap: Val::Px(3.0),
                                        ..default()
                                    },
                                ))
                                .with_children(|card| {
                                    card.spawn((
                                        ShopText::CardTitle(index),
                                        Text::default(),
                                        font(13.0),
                                        TextColor(TEXT),
                                    ));
                                    card.spawn((
                                        ShopText::CardDetail(index),
                                        Text::default(),
                                        font(11.0),
                                        TextColor(MUTED),
                                    ));
                                });
                            }
                        });

                    // Equipped inventory + sell/undo footer
                    panel
                        .spawn(Node {
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(4.0),
                            padding: UiRect::top(Val::Px(4.0)),
                            ..default()
                        })
                        .with_children(|footer| {
                            footer.spawn((
                                ShopText::RelicSummary,
                                Text::default(),
                                font(12.0),
                                TextColor(GOLD),
                            ));
                            footer
                                .spawn(Node {
                                    column_gap: Val::Px(6.0),
                                    ..default()
                                })
                                .with_children(|slots| {
                                    for slot in 0..MAX_ITEM_SLOTS {
                                        slots
                                            .spawn((
                                                Button,
                                                Hovered::default(),
                                                ShopButton::SellSlot(slot),
                                                BackgroundColor(CARD),
                                                BorderColor::all(BORDER),
                                                Node {
                                                    flex_grow: 1.0,
                                                    border: UiRect::all(Val::Px(1.0)),
                                                    padding: UiRect::axes(
                                                        Val::Px(6.0),
                                                        Val::Px(5.0),
                                                    ),
                                                    justify_content: JustifyContent::Center,
                                                    ..default()
                                                },
                                            ))
                                            .with_children(|btn| {
                                                btn.spawn((
                                                    ShopText::SlotLabel(slot),
                                                    Text::default(),
                                                    font(11.0),
                                                    TextColor(TEXT),
                                                ));
                                            });
                                    }
                                });
                        });
                });
        });
}

fn sync_modal_marker(commands: &mut Commands, shop: &mut ShopState) {
    if shop.open {
        if shop.modal_entity.is_none() {
            shop.modal_entity = Some(commands.spawn(MatchModal::ItemShop).id());
        }
    } else if let Some(entity) = shop.modal_entity.take() {
        commands.entity(entity).despawn();
    }
}

fn close_on_exit(mut commands: Commands, mut shop: ResMut<ShopState>) {
    shop.open = false;
    sync_modal_marker(&mut commands, &mut shop);
}

fn toggle_shop(
    mut commands: Commands,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    settings: Res<ClientSettings>,
    mut shop: ResMut<ShopState>,
    spectator: Option<Res<crate::spectator::SpectatorState>>,
    console: Option<Res<crate::script::console::Interactive>>,
) {
    if spectator.is_some_and(|s| s.active) || console.is_some_and(|c| c.open) {
        if shop.open {
            shop.open = false;
            sync_modal_marker(&mut commands, &mut shop);
        }
        return;
    }
    let bindings = settings.bindings();
    let shop_pressed = bindings.get(Control::Shop).just_pressed(&keys)
        || (keys.just_pressed(KeyCode::KeyP)
            && !crate::bindings::ALL
                .into_iter()
                .any(|control| bindings.get(control).label() == "P"));
    if shop_pressed {
        shop.open = !shop.open;
    } else if shop.open && keys.just_pressed(KeyCode::Escape) {
        shop.open = false;
        keys.clear_just_pressed(KeyCode::Escape);
    }
    sync_modal_marker(&mut commands, &mut shop);
}

fn visible_items(tab: ShopTab, hero_id: crosswinds_sim::HeroId) -> Vec<&'static ItemDefinition> {
    let catalog = ItemCatalog::global();
    match tab {
        ShopTab::Recommended => recommended_items_for_hero(hero_id)
            .iter()
            .filter_map(|&id| catalog.get(id))
            .take(MAX_CATALOG_CARDS)
            .collect(),
        ShopTab::Category(category) => catalog
            .iter()
            .filter(|def| def.category == category)
            .take(MAX_CATALOG_CARDS)
            .collect(),
        ShopTab::Relics => Vec::new(),
    }
}

fn format_item_stats(def: &ItemDefinition) -> String {
    let s = def.stats;
    let mut parts = Vec::new();
    if s.flat_health > 0.0 {
        parts.push(format!("+{:.0} HP", s.flat_health));
    }
    if s.flat_mana > 0.0 {
        parts.push(format!("+{:.0} MP", s.flat_mana));
    }
    if s.flat_mana_regen > 0.0 {
        parts.push(format!("+{:.1} MP/s", s.flat_mana_regen));
    }
    if s.flat_attack_damage > 0.0 {
        parts.push(format!("+{:.0} AD", s.flat_attack_damage));
    }
    if s.ability_power_mult > 0.0 {
        parts.push(format!("+{:.0}% AP", s.ability_power_mult * 100.0));
    }
    if s.armor > 0.0 {
        parts.push(format!("+{:.0} ARM", s.armor));
    }
    if s.cooldown_haste > 0.0 {
        parts.push(format!("+{:.0} AH", s.cooldown_haste));
    }
    if s.move_speed_mult > 0.0 {
        parts.push(format!("+{:.0}% MS", s.move_speed_mult * 100.0));
    }
    if s.push_transfer_bonus > 0.0 {
        parts.push(format!("+{:.0}% Push", s.push_transfer_bonus * 100.0));
    }
    if let Some(passive) = def.passive.label() {
        parts.push(format!("[{passive}]"));
    }
    parts.join(" · ")
}

type ShopButtons<'w, 's> = Query<
    'w,
    's,
    (
        &'static ShopButton,
        &'static Hovered,
        Option<Ref<'static, Pressed>>,
        &'static mut BackgroundColor,
    ),
>;

fn handle_buttons(
    mut commands: Commands,
    game: Res<Game>,
    mut shop: ResMut<ShopState>,
    mut input: ResMut<PlayerInput>,
    mut buttons: ShopButtons,
    seats: Option<Res<crate::script::ScriptSeats>>,
) {
    if !shop.open {
        return;
    }
    let hero = seats
        .as_ref()
        .map_or(&game.0.hero, |seats| seats.controlled(&game.0));
    let can_shop = hero.can_access_shop(game.0.terrain());
    let items = visible_items(shop.tab, hero.definition.id);
    let mut close_requested = false;
    let mut next_tab = shop.tab;

    for (button, hovered, pressed, mut color) in &mut buttons {
        let clicked = pressed.is_some_and(|state| state.is_added());
        let base_color = match *button {
            ShopButton::Tab(tab) if tab == shop.tab => CARD_ACTIVE,
            ShopButton::CatalogCard(index) => match shop.tab {
                ShopTab::Relics => {
                    let relic = RelicId::ALL.get(index).copied();
                    if relic.is_some() && hero.inventory.relic.map(|r| r.id) == relic {
                        CARD_ACTIVE
                    } else if can_shop && relic.is_some() {
                        CARD_AFFORDABLE
                    } else {
                        CARD
                    }
                }
                _ => items
                    .get(index)
                    .and_then(|def| {
                        let (cost, _, _) = hero.inventory.purchase_plan(def.id)?;
                        (can_shop && hero.inventory.gold >= cost).then_some(CARD_AFFORDABLE)
                    })
                    .unwrap_or(CARD),
            },
            _ => CARD,
        };
        let tint = if hovered.get() {
            CARD_HOVER
        } else {
            base_color
        };
        if color.0 != tint {
            color.0 = tint;
        }
        if !clicked {
            continue;
        }
        match *button {
            ShopButton::Close => close_requested = true,
            ShopButton::Tab(tab) => next_tab = tab,
            ShopButton::CatalogCard(index) => match shop.tab {
                ShopTab::Relics => {
                    if let Some(&relic) = RelicId::ALL.get(index) {
                        input.pending.push(MatchCommand::SelectRelic { relic });
                    }
                }
                _ => {
                    if let Some(def) = items.get(index) {
                        input.pending.push(MatchCommand::BuyItem { item: def.id });
                    }
                }
            },
            ShopButton::SellSlot(slot) => {
                if hero
                    .inventory
                    .items
                    .get(slot)
                    .and_then(|item| *item)
                    .is_some()
                {
                    input
                        .pending
                        .push(MatchCommand::SellItem { slot: slot as u8 });
                }
            }
        }
    }

    shop.tab = next_tab;
    if close_requested {
        shop.open = false;
        sync_modal_marker(&mut commands, &mut shop);
    }
}

fn refresh(
    game: Res<Game>,
    settings: Res<ClientSettings>,
    shop: Res<ShopState>,
    overlay: Single<(&mut Visibility, &mut PanelMotion), With<ShopOverlay>>,
    mut cards: Query<(&CatalogCardNode, &mut Node)>,
    mut labels: Query<(&ShopText, &mut Text)>,
    seats: Option<Res<crate::script::ScriptSeats>>,
) {
    let (mut visibility, mut motion) = overlay.into_inner();
    motion.set_open(shop.open, &mut visibility);
    if !shop.open {
        return;
    }
    let hero = seats
        .as_ref()
        .map_or(&game.0.hero, |seats| seats.controlled(&game.0));
    let can_shop = hero.can_access_shop(game.0.terrain());
    let items = visible_items(shop.tab, hero.definition.id);
    let visible_count = match shop.tab {
        ShopTab::Relics => RelicId::ALL.len(),
        _ => items.len(),
    };

    for (card, mut node) in &mut cards {
        let display = if card.0 < visible_count {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }

    let catalog = ItemCatalog::global();
    let recall_key = settings.bindings().get(Control::Recall).label();
    let relic_key = settings.bindings().get(Control::Relic).label();

    for (kind, mut text) in &mut labels {
        let updated = match *kind {
            ShopText::Header => format!("ITEM SHOP   {}g", hero.inventory.gold),
            ShopText::Status => {
                if can_shop {
                    "At Base — Click an item to buy/upgrade, or a slot below to sell".into()
                } else {
                    format!("Outside Base — Press [{recall_key}] to Recall before buying/selling")
                }
            }
            ShopText::CardTitle(index) => match shop.tab {
                ShopTab::Relics => RelicId::ALL.get(index).map_or_else(String::new, |&relic| {
                    let b = relic.behavior();
                    let equipped = if hero.inventory.relic.map(|r| r.id) == Some(relic) {
                        " [EQUIPPED]"
                    } else {
                        ""
                    };
                    format!("{}  ({:.0}s CD){equipped}", b.name(), b.cooldown())
                }),
                _ => items.get(index).map_or_else(String::new, |def| {
                    let net = hero.inventory.effective_cost(def.id).unwrap_or(def.cost);
                    if net < def.cost {
                        format!("{}  —  {net}g (upgrade from {}g)", def.name, def.cost)
                    } else {
                        format!("{}  —  {}g", def.name, def.cost)
                    }
                }),
            },
            ShopText::CardDetail(index) => match shop.tab {
                ShopTab::Relics => RelicId::ALL
                    .get(index)
                    .map_or_else(String::new, |&relic| relic.behavior().tooltip().into()),
                _ => items.get(index).map_or_else(String::new, |def| {
                    format!("{}\n{}", format_item_stats(def), def.tooltip)
                }),
            },
            ShopText::SlotLabel(slot) => match hero.inventory.items[slot] {
                Some(ItemId(id)) => {
                    let name = catalog
                        .get(ItemId(id))
                        .map_or("Item", |def| def.short_tag.as_str());
                    match hero.inventory.sell_value(slot) {
                        Some((refund, true)) => format!("{name}\nUndo +{refund}g"),
                        Some((refund, false)) => format!("{name}\nSell +{refund}g"),
                        None => name.into(),
                    }
                }
                None => format!("Slot {}\nEmpty", slot + 1),
            },
            ShopText::RelicSummary => match hero.inventory.relic {
                Some(relic) if relic.cooldown > 0.0 => format!(
                    "Equipped Relic [{relic_key}]: {} ({:.1}s CD)   ·   Inventory (click slot to sell):",
                    relic.id.behavior().name(),
                    relic.cooldown
                ),
                Some(relic) => format!(
                    "Equipped Relic [{relic_key}]: {} (Ready)   ·   Inventory (click slot to sell):",
                    relic.id.behavior().name()
                ),
                None => format!(
                    "Equipped Relic [{relic_key}]: None (open Relics tab to choose)   ·   Inventory:"
                ),
            },
        };
        if text.0 != updated {
            text.0 = updated;
        }
    }
}

#[cfg(test)]
mod tests {
    use crosswinds_sim::{HeroId, MatchState};

    use super::*;

    #[test]
    fn shop_toggles_with_i_p_and_closes_on_escape_while_managing_modal_cursor() {
        let mut app = App::new();
        app.insert_resource(State::new(Screen::Playing))
            .insert_resource(Game(MatchState::new(HeroId::Sable)))
            .init_resource::<ClientSettings>()
            .init_resource::<PlayerInput>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_plugins(ItemShop);
        app.update();
        assert!(!app.world().resource::<ShopState>().open);
        assert_eq!(
            app.world_mut()
                .query_filtered::<Entity, With<MatchModal>>()
                .iter(app.world())
                .count(),
            0
        );

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyI);
        app.update();
        assert!(app.world().resource::<ShopState>().open);
        assert_eq!(
            app.world_mut()
                .query_filtered::<Entity, With<MatchModal>>()
                .iter(app.world())
                .count(),
            1
        );

        // Escape closes the shop and consumes KeyCode::Escape so EscMenu stays closed.
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::Escape);
        app.update();
        assert!(!app.world().resource::<ShopState>().open);
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .just_pressed(KeyCode::Escape)
        );
        assert_eq!(
            app.world_mut()
                .query_filtered::<Entity, With<MatchModal>>()
                .iter(app.world())
                .count(),
            0
        );

        // P also opens the shop.
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::KeyP);
        app.update();
        assert!(app.world().resource::<ShopState>().open);
    }
}
