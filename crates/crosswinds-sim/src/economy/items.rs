//! RON-authored item catalog, hero [`Inventory`] (`StatContributor`), upgrade discounts,
//! and item passive definitions.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::{CatalogEntry, HeroId, RonCatalog, StatContributor, StatModifiers};

pub const MAX_ITEM_SLOTS: usize = 6;
/// Standard sell refund percentage once an item has left base or been used.
pub const SELL_REFUND_PERCENT: u32 = 70;
/// Bonus movable-terrain push transfer granted by the unique `HeavyCleats` passive.
pub const HEAVY_CLEATS_PUSH_BONUS: f32 = 0.15;
/// Healing reduction applied by `AntiHealOnHit` (-40% healing received).
pub const ANTI_HEAL_REDUCTION: f32 = -0.40;
/// Duration of the `AntiHealOnHit` debuff in seconds.
pub const ANTI_HEAL_DURATION_SECONDS: f32 = 4.0;
/// Bonus damage dealt on the next basic attack after casting with `SpellbladeProc`.
pub const SPELLBLADE_BONUS_DAMAGE: f32 = 24.0;
/// Duration the armed Spellblade proc remains active waiting for a basic attack.
pub const SPELLBLADE_WINDOW_SECONDS: f32 = 5.0;
/// Internal cooldown between Spellblade procs.
pub const SPELLBLADE_COOLDOWN_SECONDS: f32 = 1.5;
/// Out-of-combat movement speed multiplier bonus from `BreezeStride`.
pub const BREEZE_STRIDE_MOVE_BONUS: f32 = 0.10;
/// Seconds without taking or dealing combat damage before `BreezeStride` activates.
pub const BREEZE_STRIDE_OOC_SECONDS: f32 = 4.0;

use super::RelicState;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct ItemId(pub u16);

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum ItemCategory {
    Starter,
    Offense,
    Defense,
    Utility,
    Boots,
}

impl ItemCategory {
    pub const ALL: [Self; 5] = [
        Self::Starter,
        Self::Boots,
        Self::Offense,
        Self::Defense,
        Self::Utility,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Starter => "Starter",
            Self::Offense => "Offense",
            Self::Defense => "Defense",
            Self::Utility => "Utility",
            Self::Boots => "Boots",
        }
    }

    /// Bounded telemetry label for OTLP attributes (`item.category`).
    pub const fn telemetry_name(self) -> &'static str {
        match self {
            Self::Starter => "starter",
            Self::Offense => "offense",
            Self::Defense => "defense",
            Self::Utility => "utility",
            Self::Boots => "boots",
        }
    }
}

#[derive(
    Clone, Copy, Debug, Default, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize,
)]
pub enum ItemPassiveId {
    #[default]
    None,
    /// Applies `healing_received_mult = -0.40` to damaged enemy heroes.
    AntiHealOnHit,
    /// Crosswinds signature: extra `push_transfer_bonus` on movable terrain.
    HeavyCleats,
    /// Next basic attack after casting an ability deals bonus shock damage.
    SpellbladeProc,
    /// Out-of-combat movement speed bonus.
    BreezeStride,
}

impl ItemPassiveId {
    pub const fn label(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::AntiHealOnHit => Some("Anti-Heal"),
            Self::HeavyCleats => Some("Heavy Cleats"),
            Self::SpellbladeProc => Some("Spellblade"),
            Self::BreezeStride => Some("Breeze Stride"),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ItemDefinition {
    pub id: ItemId,
    pub slug: String,
    pub name: String,
    pub short_tag: String,
    pub category: ItemCategory,
    pub cost: u32,
    pub builds_from: Vec<ItemId>,
    pub stats: StatModifiers,
    pub passive: ItemPassiveId,
    pub tooltip: String,
}

impl CatalogEntry for ItemDefinition {
    type Id = ItemId;

    fn id(&self) -> Self::Id {
        self.id
    }

    fn slug(&self) -> &str {
        &self.slug
    }
}

/// Embedded RON catalog for all in-match items.
pub struct ItemCatalog;

impl ItemCatalog {
    pub fn global() -> &'static RonCatalog<ItemDefinition> {
        static CATALOG: LazyLock<RonCatalog<ItemDefinition>> = LazyLock::new(|| {
            RonCatalog::from_ron_str(include_str!("../../../../assets/items.ron"))
        });
        &CATALOG
    }
}

/// Recommended build path per hero for the Item Shop modal and bot AI (#38).
pub fn recommended_items_for_hero(hero: HeroId) -> &'static [ItemId] {
    match hero {
        HeroId::Brann => &[
            ItemId(3),  // Dockside Buckler
            ItemId(4),  // Rigger's Boots
            ItemId(5),  // Iron Cleats
            ItemId(11), // Oak Bulwark
            ItemId(14), // Anchor Harness
            ItemId(12), // Aegis Plate
            ItemId(13), // Brine Mantle
        ],
        HeroId::Sable => &[
            ItemId(1),  // Deckhand's Blade
            ItemId(4),  // Rigger's Boots
            ItemId(6),  // Gale Striders
            ItemId(7),  // Boarding Cutlass
            ItemId(8),  // Storm Glaive
            ItemId(9),  // Saltblade
            ItemId(18), // Wind Compass
        ],
        HeroId::Ione => &[
            ItemId(2),  // Squall Charm
            ItemId(4),  // Rigger's Boots
            ItemId(6),  // Gale Striders
            ItemId(15), // Brass Chronometer
            ItemId(10), // Tempest Focus
            ItemId(17), // Blight Vial
            ItemId(16), // Tide Censer
        ],
        HeroId::Pip => &[
            ItemId(1),  // Deckhand's Blade
            ItemId(4),  // Rigger's Boots
            ItemId(5),  // Iron Cleats
            ItemId(7),  // Boarding Cutlass
            ItemId(8),  // Storm Glaive
            ItemId(18), // Wind Compass
            ItemId(14), // Anchor Harness
        ],
        HeroId::Kestral => &[
            ItemId(1),  // Deckhand's Blade
            ItemId(4),  // Rigger's Boots
            ItemId(6),  // Gale Striders
            ItemId(7),  // Boarding Cutlass
            ItemId(8),  // Storm Glaive
            ItemId(9),  // Saltblade
            ItemId(13), // Brine Mantle
        ],
    }
}

/// Outcome of a successful purchase returned to the simulation for telemetry & events.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PurchaseOutcome {
    pub item: ItemId,
    pub slot: usize,
    pub gold_spent: u32,
}

/// Outcome of a successful sale returned to the simulation for telemetry & events.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SaleOutcome {
    pub item: ItemId,
    pub slot: usize,
    pub gold_refunded: u32,
    pub full_undo: bool,
}

/// Fixed-point subunits per whole gold (divisible by 60 Hz and 100) for drift-free passive drip.
const GOLD_SUBUNITS_PER_GOLD: u64 = 6_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inventory {
    pub gold: u32,
    pub items: [Option<ItemId>; MAX_ITEM_SLOTS],
    pub relic: Option<RelicState>,
    gold_subunits: u64,
    /// Tracks exact refundable gold if the slot was bought during the current base visit and
    /// has not yet been used outside base (`Some(amount)` => 100% undo of new spend).
    undo_refund: [Option<u32>; MAX_ITEM_SLOTS],
    /// Remaining window (seconds) during which the next basic attack triggers Spellblade.
    spellblade_ready_remaining: f32,
    /// Remaining internal cooldown (seconds) before Spellblade can arm again.
    spellblade_cooldown: f32,
}

impl Inventory {
    pub fn with_starting_gold(gold: u32) -> Self {
        Self {
            gold,
            ..Self::default()
        }
    }

    /// Add whole gold directly (e.g. bounties or refunds).
    pub fn add_gold(&mut self, amount: u32) {
        self.gold = self.gold.saturating_add(amount);
    }

    /// Accumulate fractional passive gold drip deterministically across fixed ticks
    /// using integer fixed-point subunits so 60 Hz steps never drift below whole integers.
    pub fn add_passive_gold(&mut self, amount: f32) -> u32 {
        if amount <= 0.0 || !amount.is_finite() {
            return 0;
        }
        let added = (f64::from(amount) * GOLD_SUBUNITS_PER_GOLD as f64).round() as u64;
        self.gold_subunits = self.gold_subunits.saturating_add(added);
        let whole = (self.gold_subunits / GOLD_SUBUNITS_PER_GOLD) as u32;
        if whole > 0 {
            self.gold_subunits %= GOLD_SUBUNITS_PER_GOLD;
            self.add_gold(whole);
        }
        whole
    }

    pub fn has_passive(&self, passive: ItemPassiveId) -> bool {
        if passive == ItemPassiveId::None {
            return false;
        }
        let catalog = ItemCatalog::global();
        self.items
            .into_iter()
            .flatten()
            .any(|id| catalog.get(id).is_some_and(|def| def.passive == passive))
    }

    /// Calculate the net gold cost and component slots consumed if buying `item`.
    /// Returns `None` if `item` does not exist in the catalog or inventory cannot hold it.
    pub fn purchase_plan(&self, item: ItemId) -> Option<(u32, [bool; MAX_ITEM_SLOTS], usize)> {
        let catalog = ItemCatalog::global();
        let def = catalog.get(item)?;
        let mut consumed = [false; MAX_ITEM_SLOTS];
        let mut discount = 0u32;
        for &component_id in &def.builds_from {
            if let Some((slot, _)) = self
                .items
                .iter()
                .enumerate()
                .find(|&(slot, held)| !consumed[slot] && *held == Some(component_id))
            {
                consumed[slot] = true;
                if let Some(comp_def) = catalog.get(component_id) {
                    discount = discount.saturating_add(comp_def.cost);
                }
            }
        }
        let target_slot = consumed
            .iter()
            .position(|&used| used)
            .or_else(|| self.items.iter().position(Option::is_none))?;
        let net_cost = def.cost.saturating_sub(discount);
        Some((net_cost, consumed, target_slot))
    }

    /// Effective upgrade cost of `item` given currently owned components.
    pub fn effective_cost(&self, item: ItemId) -> Option<u32> {
        let catalog = ItemCatalog::global();
        let def = catalog.get(item)?;
        let mut consumed = [false; MAX_ITEM_SLOTS];
        let mut discount = 0u32;
        for &component_id in &def.builds_from {
            if let Some((slot, _)) = self
                .items
                .iter()
                .enumerate()
                .find(|&(slot, held)| !consumed[slot] && *held == Some(component_id))
            {
                consumed[slot] = true;
                if let Some(comp_def) = catalog.get(component_id) {
                    discount = discount.saturating_add(comp_def.cost);
                }
            }
        }
        Some(def.cost.saturating_sub(discount))
    }

    /// Attempt to purchase `item`, applying component discounts automatically.
    pub fn try_buy(&mut self, item: ItemId) -> Option<PurchaseOutcome> {
        let catalog = ItemCatalog::global();
        let (net_cost, consumed, target_slot) = self.purchase_plan(item)?;
        if self.gold < net_cost {
            return None;
        }
        // Compute fair undo refund so upgrading a previously-used component cannot
        // convert a 70% sellable component into a 100% refund exploit.
        let mut carried_refund = net_cost;
        for (slot, used) in consumed.into_iter().enumerate() {
            if used {
                let comp_refund = self.undo_refund[slot].unwrap_or_else(|| {
                    self.items[slot]
                        .and_then(|id| catalog.get(id))
                        .map_or(0, |def| def.cost * SELL_REFUND_PERCENT / 100)
                });
                carried_refund = carried_refund.saturating_add(comp_refund);
                self.items[slot] = None;
                self.undo_refund[slot] = None;
            }
        }
        self.gold -= net_cost;
        self.items[target_slot] = Some(item);
        self.undo_refund[target_slot] = Some(carried_refund);
        Some(PurchaseOutcome {
            item,
            slot: target_slot,
            gold_spent: net_cost,
        })
    }

    /// Refund value if selling `slot` right now (`(amount, is_full_undo)`).
    pub fn sell_value(&self, slot: usize) -> Option<(u32, bool)> {
        let item = (*self.items.get(slot)?)?;
        let def = ItemCatalog::global().get(item)?;
        if let Some(undo) = self.undo_refund[slot] {
            Some((undo, true))
        } else {
            Some((def.cost * SELL_REFUND_PERCENT / 100, false))
        }
    }

    /// Attempt to sell the item in `slot`.
    pub fn try_sell(&mut self, slot: usize) -> Option<SaleOutcome> {
        let (gold_refunded, full_undo) = self.sell_value(slot)?;
        let item = self.items[slot].take()?;
        self.undo_refund[slot] = None;
        self.add_gold(gold_refunded);
        Some(SaleOutcome {
            item,
            slot,
            gold_refunded,
            full_undo,
        })
    }

    /// Lock in all equipped items once the hero leaves the base shop or takes combat actions.
    pub fn clear_undo_window(&mut self) {
        self.undo_refund = [None; MAX_ITEM_SLOTS];
    }

    /// Advance relic cooldown and Spellblade timers by `dt` seconds.
    pub fn tick(&mut self, dt: f32) {
        if let Some(relic) = &mut self.relic {
            relic.cooldown = (relic.cooldown - dt).max(0.0);
        }
        self.spellblade_ready_remaining = (self.spellblade_ready_remaining - dt).max(0.0);
        self.spellblade_cooldown = (self.spellblade_cooldown - dt).max(0.0);
    }

    /// Arm the Spellblade proc when an ability is released.
    pub fn on_ability_cast(&mut self) {
        if self.spellblade_cooldown <= 0.0 && self.has_passive(ItemPassiveId::SpellbladeProc) {
            self.spellblade_ready_remaining = SPELLBLADE_WINDOW_SECONDS;
            self.spellblade_cooldown = SPELLBLADE_COOLDOWN_SECONDS;
        }
    }

    /// Consume an armed Spellblade proc on basic attack release, returning bonus damage.
    pub fn consume_spellblade_bonus(&mut self) -> f32 {
        if self.spellblade_ready_remaining > 0.0 && self.has_passive(ItemPassiveId::SpellbladeProc)
        {
            self.spellblade_ready_remaining = 0.0;
            SPELLBLADE_BONUS_DAMAGE
        } else {
            0.0
        }
    }

    pub fn is_spellblade_ready(&self) -> bool {
        self.spellblade_ready_remaining > 0.0
    }

    /// Apply replicated economy state on a client replica.
    pub(crate) fn apply_replica(
        &mut self,
        gold: u32,
        items: [Option<ItemId>; MAX_ITEM_SLOTS],
        relic: Option<RelicState>,
    ) {
        self.gold = gold;
        self.items = items;
        self.relic = relic;
    }
}

impl StatContributor for Inventory {
    fn contribute_stats(&self, out: &mut StatModifiers) {
        let catalog = ItemCatalog::global();
        let mut has_heavy_cleats = false;
        for item_id in self.items.into_iter().flatten() {
            if let Some(def) = catalog.get(item_id) {
                out.accumulate(&def.stats);
                if def.passive == ItemPassiveId::HeavyCleats {
                    has_heavy_cleats = true;
                }
            }
        }
        if has_heavy_cleats {
            out.push_transfer_bonus += HEAVY_CLEATS_PUSH_BONUS;
        }
    }
}
