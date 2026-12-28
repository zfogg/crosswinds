//! In-match gold economy, RON item catalog, active relics, and base recall channel.

mod items;
mod relics;

pub use items::{
    ANTI_HEAL_DURATION_SECONDS, ANTI_HEAL_REDUCTION, BREEZE_STRIDE_MOVE_BONUS,
    BREEZE_STRIDE_OOC_SECONDS, HEAVY_CLEATS_PUSH_BONUS, Inventory, ItemCatalog, ItemCategory,
    ItemDefinition, ItemId, ItemPassiveId, MAX_ITEM_SLOTS, SELL_REFUND_PERCENT,
    SPELLBLADE_BONUS_DAMAGE, SPELLBLADE_COOLDOWN_SECONDS, SPELLBLADE_WINDOW_SECONDS,
    recommended_items_for_hero,
};
pub use relics::{
    AEGIS_STASIS_DURATION_SECONDS, PURIFY_IMMUNITY_SECONDS, RelicBehavior, RelicContext,
    RelicExecution, RelicId, RelicState, STORM_BLINK_COMBAT_LOCKOUT_SECONDS, STORM_BLINK_RANGE,
    STORM_LANTERN_RADIUS, STORM_LANTERN_REVEAL_SECONDS,
};

use crate::{ActiveChannel, ChannelAction, ChannelKind, Combatant, InterruptPolicy, WindupClock};

/// Base passive gold drip per second on Gale Reach (Campaign / Coop).
pub const PASSIVE_GOLD_PER_SECOND_CAMPAIGN: f32 = 2.0;
/// Accelerated passive gold drip per second in The Bellring (Arena).
pub const PASSIVE_GOLD_PER_SECOND_ARENA: f32 = 5.0;
/// Starting gold granted to every hero in Campaign / Coop matches.
pub const STARTING_GOLD_CAMPAIGN: u32 = 500;
/// Starting gold granted to every hero in Arena matches.
pub const STARTING_GOLD_ARENA: u32 = 1500;
/// Radius around a hero's healing core or spawn dock where shop transactions are allowed.
pub const SHOP_ACCESS_RADIUS: f32 = 6.0;
/// Duration of a Base Recall channel in seconds.
pub const RECALL_DURATION_SECONDS: f32 = 4.0;

/// Gold payout breakdown awarded on defeating a [`BountySource`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GoldBounty {
    /// Awarded directly to the hero who landed the killing blow.
    pub killer_gold: u32,
    /// Split evenly across nearby allied heroes (or assist participants for hero kills).
    pub assist_pool: u32,
    /// Granted to every member of the killer's team (e.g. towers, barges, neutral bosses).
    pub global_team_gold: u32,
}

/// Shared reward contract for minions, heroes, towers, barges, and neutral jungle camps (#36).
pub trait BountySource {
    fn xp_bounty(&self) -> f32;
    fn gold_bounty(&self) -> GoldBounty;
}

impl BountySource for Combatant {
    fn xp_bounty(&self) -> f32 {
        match self {
            Self::Hero { .. } => 75.0,
            Self::Minion { .. } => 24.0,
            Self::Tower { .. } => 40.0,
            Self::Barge { .. } => 50.0,
        }
    }

    fn gold_bounty(&self) -> GoldBounty {
        match self {
            Self::Hero { .. } => GoldBounty {
                killer_gold: 300,
                assist_pool: 150,
                global_team_gold: 0,
            },
            Self::Minion { .. } => GoldBounty {
                killer_gold: 21,
                assist_pool: 7,
                global_team_gold: 0,
            },
            Self::Tower { .. } => GoldBounty {
                killer_gold: 100,
                assist_pool: 0,
                global_team_gold: 150,
            },
            Self::Barge { .. } => GoldBounty {
                killer_gold: 75,
                assist_pool: 50,
                global_team_gold: 50,
            },
        }
    }
}

/// Compute additional shutdown gold for ending an enemy hero's kill streak.
///
/// Streaks of 3+ kills add +100g per kill above 2, capped at +500g.
pub const fn shutdown_bonus_gold(victim_kill_streak: u32) -> u32 {
    if victim_kill_streak < 3 {
        0
    } else {
        let extra = victim_kill_streak - 2;
        if extra > 5 { 500 } else { extra * 100 }
    }
}

/// Base Recall channel built on [`ChannelAction`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecallChannel {
    clock: WindupClock,
}

impl Default for RecallChannel {
    fn default() -> Self {
        Self::new()
    }
}

impl RecallChannel {
    pub fn new() -> Self {
        Self {
            clock: WindupClock::new(RECALL_DURATION_SECONDS),
        }
    }

    pub fn into_active_channel(self) -> ActiveChannel {
        ActiveChannel {
            kind: self.kind(),
            clock: self.clock,
            policy: self.interrupt_policy(),
        }
    }
}

impl ChannelAction for RecallChannel {
    fn kind(&self) -> ChannelKind {
        ChannelKind::Recall
    }

    fn clock(&self) -> &WindupClock {
        &self.clock
    }

    fn clock_mut(&mut self) -> &mut WindupClock {
        &mut self.clock
    }

    fn interrupt_policy(&self) -> InterruptPolicy {
        InterruptPolicy::recall()
    }
}
