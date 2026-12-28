//! Macro role strategies mapping [`TeamRole`] to lanes, escorts, rotations, and objectives.

use glam::Vec3;

use crate::{
    AnchorState, CombatBody, HeroInstanceId, TeamRole, TowerLine, modes::arena::BargeStatus,
};

use super::BotContext;

/// High-level macro objective selected by a [`RoleStrategy`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MacroGoal {
    /// Push and farm the specified lane (`"high_road"`, `"stormway"`, `"low_docks"`, or `"arena"`).
    PushLane { lane_id: &'static str },
    /// Rotate to capture or contest the Storm Anchor shrine.
    ContestAnchor,
    /// Rotate to claim, escort, or destroy the Arena Anchor Barge.
    ContestBarge,
    /// Escort and peel for an allied hero (e.g. Support pairing with ADC in Low Docks).
    EscortAlly { ally: HeroInstanceId },
    /// Roam toward a lane to gank an overextended or wounded enemy hero.
    RoamGank { lane_id: &'static str, target: Vec3 },
    /// Defend an allied tower currently under siege.
    DefendTower { position: Vec3 },
    /// Return to defend our team's Core or Arena Gate.
    DefendCore,
    /// Retreat toward our core/spawn to recover health.
    RetreatHome,
}

/// Role-level macro decision strategy dispatched via [`TeamRole::strategy`].
pub trait RoleStrategy: Sync {
    /// Default Campaign lane ID owned by this role, or `None` for roamers (`Jungler`).
    fn assigned_lane(&self) -> Option<&'static str>;

    /// Choose the highest-priority macro goal for the current match state.
    fn choose_goal(&self, ctx: &BotContext<'_>) -> MacroGoal;
}

pub struct TopStrategy;
pub struct JunglerStrategy;
pub struct MidStrategy;
pub struct SupportStrategy;
pub struct AdcStrategy;

static TOP_STRATEGY: TopStrategy = TopStrategy;
static JUNGLER_STRATEGY: JunglerStrategy = JunglerStrategy;
static MID_STRATEGY: MidStrategy = MidStrategy;
static SUPPORT_STRATEGY: SupportStrategy = SupportStrategy;
static ADC_STRATEGY: AdcStrategy = AdcStrategy;

impl TeamRole {
    /// Returns the macro [`RoleStrategy`] governing this team role.
    pub fn strategy(self) -> &'static dyn RoleStrategy {
        match self {
            Self::Top => &TOP_STRATEGY,
            Self::Jungler => &JUNGLER_STRATEGY,
            Self::Mid => &MID_STRATEGY,
            Self::Support => &SUPPORT_STRATEGY,
            Self::Adc => &ADC_STRATEGY,
        }
    }
}

fn core_threatened(ctx: &BotContext<'_>) -> bool {
    let me = ctx.me();
    if let Some(site) = ctx.map.arena_site() {
        let gate = site.gate(me.team);
        return ctx
            .enemy_minions()
            .any(|unit| unit.position.distance_squared(gate) < 12.0 * 12.0);
    }
    let core = ctx.map.core_position(me.team);
    let enemy_near_core = ctx
        .visible_enemies()
        .any(|enemy| enemy.position.distance_squared(core) <= 32.0 * 32.0)
        || ctx
            .enemy_minions()
            .any(|unit| unit.position.distance_squared(core) <= 26.0 * 26.0);
    let guard_falling = ctx.towers.iter().any(|tower| {
        tower.team == me.team
            && tower.line == TowerLine::CoreGuard
            && tower.is_alive()
            && tower.health < 160.0
    });
    enemy_near_core || (guard_falling && me.position.distance_squared(core) <= 90.0 * 90.0)
}

fn threatened_lane_tower(ctx: &BotContext<'_>, lane_id: &str) -> Option<Vec3> {
    let me = ctx.me();
    let lane_index = ctx.resolve_lane_index(lane_id)?;
    let actual_lane = ctx.map.lanes.get(lane_index)?.id.as_str();
    ctx.towers
        .iter()
        .zip(&ctx.map.towers)
        .filter(|(tower, site)| {
            tower.team == me.team && tower.is_alive() && site.lane.as_deref() == Some(actual_lane)
        })
        .find_map(|(tower, _)| {
            let under_siege = ctx.visible_enemies().any(|enemy| {
                enemy.position.distance_squared(tower.position)
                    <= (tower.attack_range() + 4.0).powi(2)
            }) || ctx
                .enemy_minions()
                .filter(|unit| {
                    unit.position.distance_squared(tower.position)
                        <= (tower.attack_range() + 3.0).powi(2)
                })
                .count()
                >= 3;
            let close_enough = me.position.distance_squared(tower.position) <= 65.0 * 65.0;
            (under_siege && close_enough).then_some(tower.position.with_y(tower.position.y))
        })
}

fn arena_goal(ctx: &BotContext<'_>, contest_barge_role: bool) -> MacroGoal {
    if core_threatened(ctx) {
        return MacroGoal::DefendCore;
    }
    let me = ctx.me();
    match ctx.barge {
        Some(BargeStatus::UnderTow { team, .. }) if team != me.team => {
            return MacroGoal::ContestBarge;
        }
        Some(BargeStatus::Available { .. } | BargeStatus::UnderTow { .. })
            if contest_barge_role =>
        {
            return MacroGoal::ContestBarge;
        }
        _ => {}
    }
    if ctx.role == TeamRole::Support
        && let Some(ally) = ctx.allies().min_by(|a, b| {
            a.position
                .distance_squared(me.position)
                .total_cmp(&b.position.distance_squared(me.position))
        })
    {
        return MacroGoal::EscortAlly {
            ally: ally.instance,
        };
    }
    MacroGoal::PushLane { lane_id: "arena" }
}

fn anchor_contested_by_enemy(ctx: &BotContext<'_>) -> bool {
    matches!(
        ctx.anchor,
        AnchorState::Capturing { team, .. } if team != ctx.me().team
    )
}

fn should_secure_anchor(ctx: &BotContext<'_>) -> bool {
    ctx.map.anchor_site().is_some()
        && matches!(
            ctx.anchor,
            AnchorState::Ready | AnchorState::Capturing { .. }
        )
}

fn nearest_lane_id_for_point(ctx: &BotContext<'_>, point: Vec3) -> &'static str {
    let mut best_idx = ctx.map.lanes.len() / 2;
    let mut best_d2 = f32::INFINITY;
    for (idx, lane) in ctx.map.lanes.iter().enumerate() {
        for wp in &lane.waypoints {
            let d2 = Vec3::from_array(*wp).distance_squared(point);
            if d2 < best_d2 {
                best_d2 = d2;
                best_idx = idx;
            }
        }
    }
    if let Some(lane) = ctx.map.lanes.get(best_idx) {
        match lane.id.as_str() {
            "high_road" => return "high_road",
            "stormway" => return "stormway",
            "low_docks" => return "low_docks",
            _ => {}
        }
    }
    match best_idx {
        0 => "high_road",
        idx if idx + 1 == ctx.map.lanes.len() => "low_docks",
        _ => "stormway",
    }
}

impl RoleStrategy for TopStrategy {
    fn assigned_lane(&self) -> Option<&'static str> {
        Some("high_road")
    }

    fn choose_goal(&self, ctx: &BotContext<'_>) -> MacroGoal {
        if ctx.is_arena() {
            return arena_goal(ctx, false);
        }
        if ctx.is_solo_duel() {
            if anchor_contested_by_enemy(ctx) {
                return MacroGoal::ContestAnchor;
            }
            return MacroGoal::PushLane {
                lane_id: "stormway",
            };
        }
        if core_threatened(ctx)
            && ctx
                .me()
                .position
                .distance_squared(ctx.map.core_position(ctx.me().team))
                <= 110.0 * 110.0
        {
            return MacroGoal::DefendCore;
        }
        if let Some(tower) = threatened_lane_tower(ctx, "high_road") {
            return MacroGoal::DefendTower { position: tower };
        }
        MacroGoal::PushLane {
            lane_id: "high_road",
        }
    }
}

impl RoleStrategy for MidStrategy {
    fn assigned_lane(&self) -> Option<&'static str> {
        Some("stormway")
    }

    fn choose_goal(&self, ctx: &BotContext<'_>) -> MacroGoal {
        if ctx.is_arena() {
            return arena_goal(ctx, true);
        }
        if core_threatened(ctx) {
            return MacroGoal::DefendCore;
        }
        if let Some(site) = ctx.map.anchor_site() {
            let shrine = Vec3::from_array(site.position) + Vec3::Y;
            let near_shrine = ctx.me().position.distance_squared(shrine) <= 75.0 * 75.0;
            if anchor_contested_by_enemy(ctx)
                || (should_secure_anchor(ctx) && near_shrine && ctx.time >= 10.0)
            {
                return MacroGoal::ContestAnchor;
            }
        }
        if let Some(tower) = threatened_lane_tower(ctx, "stormway") {
            return MacroGoal::DefendTower { position: tower };
        }
        MacroGoal::PushLane {
            lane_id: "stormway",
        }
    }
}

impl RoleStrategy for SupportStrategy {
    fn assigned_lane(&self) -> Option<&'static str> {
        Some("low_docks")
    }

    fn choose_goal(&self, ctx: &BotContext<'_>) -> MacroGoal {
        if ctx.is_arena() {
            return arena_goal(ctx, true);
        }
        if core_threatened(ctx) {
            return MacroGoal::DefendCore;
        }
        if let Some(tower) = threatened_lane_tower(ctx, "low_docks") {
            return MacroGoal::DefendTower { position: tower };
        }
        let adc_id = TeamRole::Adc.hero(ctx.me().team);
        if let Some(adc) = ctx.heroes.get(adc_id).copied()
            && adc.is_alive()
            && adc.instance != ctx.self_id
        {
            return MacroGoal::EscortAlly { ally: adc_id };
        }
        MacroGoal::PushLane {
            lane_id: "low_docks",
        }
    }
}

impl RoleStrategy for AdcStrategy {
    fn assigned_lane(&self) -> Option<&'static str> {
        Some("low_docks")
    }

    fn choose_goal(&self, ctx: &BotContext<'_>) -> MacroGoal {
        if ctx.is_arena() {
            return arena_goal(ctx, false);
        }
        if core_threatened(ctx)
            && ctx
                .me()
                .position
                .distance_squared(ctx.map.core_position(ctx.me().team))
                <= 110.0 * 110.0
        {
            return MacroGoal::DefendCore;
        }
        if let Some(tower) = threatened_lane_tower(ctx, "low_docks") {
            return MacroGoal::DefendTower { position: tower };
        }
        MacroGoal::PushLane {
            lane_id: "low_docks",
        }
    }
}

impl RoleStrategy for JunglerStrategy {
    fn assigned_lane(&self) -> Option<&'static str> {
        None
    }

    fn choose_goal(&self, ctx: &BotContext<'_>) -> MacroGoal {
        if ctx.is_arena() {
            return arena_goal(ctx, true);
        }
        if core_threatened(ctx) {
            return MacroGoal::DefendCore;
        }
        // Primary Campaign objective: contest or capture the Storm Anchor.
        if anchor_contested_by_enemy(ctx) || (should_secure_anchor(ctx) && ctx.time >= 6.0) {
            return MacroGoal::ContestAnchor;
        }
        // Look for an overextended or wounded visible enemy hero to gank.
        let me = ctx.me();
        let own_core = ctx.map.core_position(me.team);
        let enemy_core = ctx.map.core_position(me.team.opponent());
        let gank_target = ctx
            .visible_enemies()
            .filter(|enemy| {
                let on_our_half = enemy.position.distance_squared(own_core)
                    < enemy.position.distance_squared(enemy_core);
                let wounded = enemy.health / enemy.definition.health < 0.65;
                let near_ally = ctx
                    .allies()
                    .any(|ally| ally.position.distance_squared(enemy.position) <= 20.0 * 20.0);
                on_our_half || wounded || near_ally
            })
            .min_by(|a, b| {
                a.position
                    .distance_squared(me.position)
                    .total_cmp(&b.position.distance_squared(me.position))
            });
        if let Some(enemy) = gank_target {
            let lane_id = nearest_lane_id_for_point(ctx, enemy.position);
            return MacroGoal::RoamGank {
                lane_id,
                target: enemy.position,
            };
        }
        // Defend any threatened allied tower before resuming roaming pressure.
        for lane in ["stormway", "high_road", "low_docks"] {
            if let Some(tower) = threatened_lane_tower(ctx, lane) {
                return MacroGoal::DefendTower { position: tower };
            }
        }
        // Alternate pressure across Stormway and High Road until jungle camps (#36) arrive.
        let phase = ((ctx.time / 35.0) as usize) % 2;
        MacroGoal::PushLane {
            lane_id: if phase == 0 { "stormway" } else { "high_road" },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn campaign_roles_map_to_expected_lanes() {
        assert_eq!(TeamRole::Top.strategy().assigned_lane(), Some("high_road"));
        assert_eq!(TeamRole::Mid.strategy().assigned_lane(), Some("stormway"));
        assert_eq!(
            TeamRole::Support.strategy().assigned_lane(),
            Some("low_docks")
        );
        assert_eq!(TeamRole::Adc.strategy().assigned_lane(), Some("low_docks"));
        assert_eq!(TeamRole::Jungler.strategy().assigned_lane(), None);
    }
}
