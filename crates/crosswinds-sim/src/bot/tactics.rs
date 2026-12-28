//! Per-hero tactical brains (`HeroTactics`) for all heroes in `HeroId::ALL`.

use std::f32::consts::FRAC_1_SQRT_2;

use glam::Vec3;

use crate::{
    AbilityId, CombatBody, HeroId, HeroState, MOORING_RADIUS, Player, PushableKind, SkillId,
    SkillType, Slowable, concealment_bushes,
    physics::projectiles::{BASIC_BOLT_SPEED, BOLT_RADIUS},
};

use super::BotContext;

const PIERCING_SHOT_SPEED: f32 = 38.0;
const PARCEL_POST_SPEED: f32 = 26.0;
const CROSS_CUT_RANGE: f32 = 3.8;
const BELAY_RANGE: f32 = 16.0;
const LEEWARD_VAULT_DISTANCE: f32 = 7.5;
const SHOCKWAVE_RANGE: f32 = 7.0;
const SWEEP_RANGE: f32 = 3.4;

/// How a bot aims an ability cast.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BotAim {
    /// Directional aim (`MatchCommand::Aim`).
    Direction(Vec3),
    /// World-space target point (`MatchCommand::AimAt`).
    GroundPoint(Vec3),
}

/// Candidate ability cast returned by [`HeroTactics::choose_cast`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CastPlan {
    pub ability: AbilityId,
    pub aim: BotAim,
    pub utility_score: f32,
}

/// Per-hero tactical brain.
///
/// Every hero in [`HeroId::ALL`] implements this trait and is dispatched via
/// [`HeroId::tactics`], mirroring [`HeroId::kit`].
pub trait HeroTactics: Sync {
    /// Preferred horizontal combat spacing from enemy heroes.
    fn preferred_range(&self) -> f32;

    /// Skill rank-up order expressed as ability slot indices (`0..4`).
    ///
    /// Slot `3` (ultimate) is automatically prioritized at levels 6, 9, 12, and 15.
    fn skill_priority(&self) -> [usize; 4];

    /// Score candidate ability casts given the current multi-hero tactical context.
    fn choose_cast(&self, ctx: &BotContext<'_>) -> Option<CastPlan>;
}

pub struct BrannTactics;
pub struct SableTactics;
pub struct IoneTactics;
pub struct PipTactics;
pub struct KestralTactics;

static BRANN_TACTICS: BrannTactics = BrannTactics;
static SABLE_TACTICS: SableTactics = SableTactics;
static IONE_TACTICS: IoneTactics = IoneTactics;
static PIP_TACTICS: PipTactics = PipTactics;
static KESTRAL_TACTICS: KestralTactics = KestralTactics;

impl HeroId {
    /// Returns the static per-hero tactical brain for bots piloting this hero.
    pub fn tactics(self) -> &'static dyn HeroTactics {
        match self {
            Self::Brann => &BRANN_TACTICS,
            Self::Sable => &SABLE_TACTICS,
            Self::Ione => &IONE_TACTICS,
            Self::Pip => &PIP_TACTICS,
            Self::Kestral => &KESTRAL_TACTICS,
        }
    }
}

/// Picks the next ability to rank up for `hero` using [`HeroTactics::skill_priority`],
/// prioritizing the ultimate (slot 3) whenever unlockable/rankable (levels 6, 9, 12, 15).
pub fn choose_rank_up(hero: &HeroState) -> Option<AbilityId> {
    if hero.skill_points == 0 {
        return None;
    }
    // Always prioritize the ultimate at levels 6, 9, 12, 15.
    if let Some(ult) = hero.definition.abilities.get(3)
        && hero.can_rank_up(ult.id)
    {
        return Some(ult.id);
    }
    let priority = hero.definition.id.tactics().skill_priority();
    // Unlock all three basic abilities (rank 0 -> 1) first in priority order.
    for slot in priority {
        if slot == 3 {
            continue;
        }
        if let Some((def, state)) = hero
            .definition
            .abilities
            .get(slot)
            .zip(hero.ability_states.get(slot))
            && state.rank == 0
            && hero.can_rank_up(def.id)
        {
            return Some(def.id);
        }
    }
    // Then max skills in priority order.
    for slot in priority {
        if let Some(def) = hero.definition.abilities.get(slot)
            && hero.can_rank_up(def.id)
        {
            return Some(def.id);
        }
    }
    None
}

fn consider(best: &mut Option<CastPlan>, candidate: Option<CastPlan>) {
    let Some(plan) = candidate else {
        return;
    };
    if best
        .as_ref()
        .is_none_or(|current| plan.utility_score > current.utility_score)
    {
        *best = Some(plan);
    }
}

fn horizontal_dir(from: Vec3, to: Vec3) -> Option<Vec3> {
    (to - from).with_y(0.0).try_normalize()
}

fn ray_point_distance_sq(origin: Vec3, dir: Vec3, point: Vec3, max_dist: f32) -> Option<f32> {
    let offset = (point - origin).with_y(0.0);
    let proj = offset.dot(dir);
    if proj <= 0.5 || proj > max_dist {
        return None;
    }
    let closest = dir * proj;
    Some((offset - closest).length_squared())
}

fn ability_windup(hero: &HeroState, id: AbilityId) -> f32 {
    hero.definition
        .abilities
        .iter()
        .find(|def| def.id == id)
        .map_or(0.2, |def| def.windup)
}

fn lead_direction(
    ctx: &BotContext<'_>,
    enemy: &HeroState,
    ability: AbilityId,
    speed: f32,
) -> Option<Vec3> {
    let me = ctx.me();
    let windup = ability_windup(me, ability);
    let vel = ctx.enemy_velocity(enemy.instance);
    let lead = ctx.lead_target(enemy.position, vel, windup, speed);
    let target = if ctx.has_line_of_sight(me.position, lead, BOLT_RADIUS) {
        lead
    } else {
        enemy.position
    };
    (target - me.position).try_normalize()
}

fn escape_direction(ctx: &BotContext<'_>, threat_pos: Vec3) -> Vec3 {
    let me = ctx.me();
    let away = horizontal_dir(threat_pos, me.position);
    let to_home = horizontal_dir(me.position, ctx.home_position());
    match (away, to_home) {
        (Some(a), Some(h)) => (a * 0.65 + h * 0.35).normalize_or(a),
        (Some(a), None) => a,
        (None, Some(h)) => h,
        (None, None) => me.facing,
    }
}

fn safe_dash_distance(ctx: &BotContext<'_>, dir: Vec3, distance: f32) -> f32 {
    let me = ctx.me();
    let end = ctx
        .map
        .move_capsule(me.position, dir * distance, false, ctx.bridge_open());
    end.distance(me.position)
}

fn cluster_center(ctx: &BotContext<'_>, anchor_pos: Vec3, radius: f32) -> (Vec3, usize) {
    let mut sum = anchor_pos;
    let mut count = 1usize;
    for other in ctx.visible_enemies() {
        if other.position.distance_squared(anchor_pos) <= radius * radius
            && other.position.distance_squared(anchor_pos) > 0.01
        {
            sum += other.position;
            count += 1;
        }
    }
    (sum / count as f32, count)
}

// ---------------------------------------------------------------------------
// Brann — Vanguard / Melee Bruiser
// ---------------------------------------------------------------------------

impl HeroTactics for BrannTactics {
    fn preferred_range(&self) -> f32 {
        2.3
    }

    fn skill_priority(&self) -> [usize; 4] {
        // Anchor Sweep -> Shoulder Charge -> Guard Stance -> Shockwave
        [2, 0, 1, 3]
    }

    fn choose_cast(&self, ctx: &BotContext<'_>) -> Option<CastPlan> {
        let me = ctx.me();
        let hp_ratio = me.health / me.definition.health;
        let mut best = None;

        // 1. Guard Stance: raise shield when taking pressure in a fight.
        if ctx.ability_ready(AbilityId::BrannGuardStance) && me.shield_amount() < 15.0 {
            let close_enemies = ctx.nearby_enemy_hero_count(me.position, 8.5);
            let close_minions = ctx.nearby_enemy_minion_count(me.position, 5.5);
            let under_fire = (close_enemies >= 1 && hp_ratio < 0.78)
                || close_enemies >= 2
                || (hp_ratio < 0.55 && close_minions >= 2);
            if under_fire {
                let score = 0.74
                    + (1.0 - hp_ratio) * 0.22
                    + (close_enemies.saturating_sub(1) as f32) * 0.08;
                consider(
                    &mut best,
                    Some(CastPlan {
                        ability: AbilityId::BrannGuardStance,
                        aim: BotAim::Direction(me.facing),
                        utility_score: score,
                    }),
                );
            }
        }

        // 2. Shockwave (Ult): high-value radial knockback in grouped fights or close duels.
        if ctx.ability_ready(AbilityId::BrannShockwave) {
            let mut hero_hits = 0usize;
            let mut low_enemy = false;
            let mut nearest_dir = me.facing;
            let mut nearest_d2 = f32::INFINITY;
            for enemy in ctx.visible_enemies() {
                let d2 = enemy.position.distance_squared(me.position);
                if d2 <= SHOCKWAVE_RANGE * SHOCKWAVE_RANGE
                    && (enemy.position.y - me.position.y).abs() <= 1.8
                    && ctx.has_line_of_sight(me.position, enemy.position, 0.06)
                {
                    hero_hits += 1;
                    if enemy.health / enemy.definition.health < 0.5 {
                        low_enemy = true;
                    }
                    if d2 < nearest_d2 {
                        nearest_d2 = d2;
                        if let Some(dir) = horizontal_dir(me.position, enemy.position) {
                            nearest_dir = dir;
                        }
                    }
                }
            }
            if hero_hits >= 2 || (hero_hits == 1 && (low_enemy || nearest_d2 <= 5.5 * 5.5)) {
                let score = if hero_hits >= 2 {
                    0.93 + (hero_hits.saturating_sub(2) as f32) * 0.06
                } else {
                    0.80
                };
                consider(
                    &mut best,
                    Some(CastPlan {
                        ability: AbilityId::BrannShockwave,
                        aim: BotAim::Direction(nearest_dir),
                        utility_score: score,
                    }),
                );
            }
        }

        // 3. Anchor Sweep: wide melee cleave against heroes or dense minion waves.
        if ctx.ability_ready(AbilityId::BrannAnchorSweep) {
            for enemy in ctx.visible_enemies() {
                let dist = (enemy.position - me.position).with_y(0.0).length();
                if dist <= SWEEP_RANGE + 0.55
                    && (enemy.position.y - me.position.y).abs() <= 1.5
                    && ctx.has_line_of_sight(me.position, enemy.position, 0.06)
                    && let Some(dir) = horizontal_dir(me.position, enemy.position)
                {
                    let arc_heroes = ctx
                        .visible_enemies()
                        .filter(|other| {
                            let off = (other.position - me.position).with_y(0.0);
                            off.length() <= SWEEP_RANGE + 0.55
                                && dir.dot(off.normalize_or_zero()) >= FRAC_1_SQRT_2
                        })
                        .count();
                    let arc_minions = ctx
                        .enemy_minions()
                        .filter(|unit| {
                            let off = (unit.position - me.position).with_y(0.0);
                            off.length() <= SWEEP_RANGE + 0.4
                                && dir.dot(off.normalize_or_zero()) >= FRAC_1_SQRT_2
                        })
                        .count();
                    let score = 0.78
                        + (arc_heroes.saturating_sub(1) as f32) * 0.12
                        + (arc_minions.min(3) as f32) * 0.03;
                    consider(
                        &mut best,
                        Some(CastPlan {
                            ability: AbilityId::BrannAnchorSweep,
                            aim: BotAim::Direction(dir),
                            utility_score: score,
                        }),
                    );
                }
            }
            if me.mana >= me.definition.mana * 0.45 {
                let nearby_minions: Vec<_> = ctx
                    .enemy_minions()
                    .filter(|unit| {
                        (unit.position - me.position).with_y(0.0).length() <= SWEEP_RANGE + 0.35
                    })
                    .collect();
                if nearby_minions.len() >= 2
                    && let Some(dir) = horizontal_dir(me.position, nearby_minions[0].position)
                {
                    consider(
                        &mut best,
                        Some(CastPlan {
                            ability: AbilityId::BrannAnchorSweep,
                            aim: BotAim::Direction(dir),
                            utility_score: 0.58 + (nearby_minions.len().min(4) as f32) * 0.03,
                        }),
                    );
                }
            }
        }

        // 4. Shoulder Charge: peel enemies off low allies, close gap onto targets, or disengage.
        if ctx.ability_ready(AbilityId::BrannShoulderCharge) {
            if hp_ratio < 0.35
                && let Some(threat) = ctx.nearest_visible_enemy()
                && threat.position.distance_squared(me.position) <= 5.5 * 5.5
            {
                let dir = escape_direction(ctx, threat.position);
                if safe_dash_distance(ctx, dir, 3.0) >= 1.5 {
                    consider(
                        &mut best,
                        Some(CastPlan {
                            ability: AbilityId::BrannShoulderCharge,
                            aim: BotAim::Direction(dir),
                            utility_score: 0.84,
                        }),
                    );
                }
            } else if hp_ratio >= 0.38 {
                for enemy in ctx.visible_enemies() {
                    let dist = (enemy.position - me.position).with_y(0.0).length();
                    if (2.0..=6.5).contains(&dist)
                        && (enemy.position.y - me.position.y).abs() <= 1.2
                        && !ctx.under_enemy_tower_without_wave(enemy.position)
                        && let Some(dir) = horizontal_dir(me.position, enemy.position)
                        && safe_dash_distance(ctx, dir, 3.0) >= 1.4
                    {
                        let peeling_ally = ctx.allies().any(|ally| {
                            ally.health / ally.definition.health < 0.65
                                && ally.position.distance_squared(enemy.position) <= 5.5 * 5.5
                        });
                        let score = if peeling_ally { 0.88 } else { 0.74 };
                        consider(
                            &mut best,
                            Some(CastPlan {
                                ability: AbilityId::BrannShoulderCharge,
                                aim: BotAim::Direction(dir),
                                utility_score: score,
                            }),
                        );
                    }
                }
            }
        }

        best
    }
}

// ---------------------------------------------------------------------------
// Sable — Marksman / Kiter
// ---------------------------------------------------------------------------

impl HeroTactics for SableTactics {
    fn preferred_range(&self) -> f32 {
        13.5
    }

    fn skill_priority(&self) -> [usize; 4] {
        // Piercing Shot -> Snaring Line -> Sidestep -> Volley
        [0, 2, 1, 3]
    }

    fn choose_cast(&self, ctx: &BotContext<'_>) -> Option<CastPlan> {
        let me = ctx.me();
        let hp_ratio = me.health / me.definition.health;
        let max_range = me.definition.attack_range - 0.5;
        let mut best = None;

        // 1. Sidestep: kite away from close melee threats.
        // Note: SableSidestep dashes along `aim.cross(Vec3::Y)`, so to dash along `escape`
        // we aim along `Vec3::Y.cross(escape)`.
        if ctx.ability_ready(AbilityId::SableSidestep)
            && let Some(threat) = ctx.nearest_visible_enemy()
        {
            let dist = threat.position.distance(me.position);
            if dist <= 5.8 || (dist <= 8.0 && hp_ratio < 0.45) {
                let desired = escape_direction(ctx, threat.position);
                let perpendicular = desired.cross(Vec3::Y).normalize_or(Vec3::X);
                let best_escape = [desired, perpendicular, -perpendicular]
                    .into_iter()
                    .find(|&dir| safe_dash_distance(ctx, dir, 3.0) >= 1.6);
                if let Some(escape) = best_escape {
                    let aim_dir = Vec3::Y.cross(escape).normalize_or(me.facing);
                    let score = if dist <= 4.2 || hp_ratio < 0.42 {
                        0.95
                    } else {
                        0.75
                    };
                    consider(
                        &mut best,
                        Some(CastPlan {
                            ability: AbilityId::SableSidestep,
                            aim: BotAim::Direction(aim_dir),
                            utility_score: score,
                        }),
                    );
                }
            }
        }

        // 2. Volley (Ult): wide cone finisher or multi-target burst.
        if ctx.ability_ready(AbilityId::SableVolley) {
            for enemy in ctx.visible_enemies() {
                let dist = enemy.position.distance(me.position);
                if dist <= max_range.min(15.5)
                    && ctx.has_line_of_sight(me.position, enemy.position, BOLT_RADIUS)
                    && let Some(dir) =
                        lead_direction(ctx, enemy, AbilityId::SableVolley, BASIC_BOLT_SPEED)
                {
                    let flat_dir = dir.with_y(0.0).normalize_or(me.facing);
                    let cone_heroes = ctx
                        .visible_enemies()
                        .filter(|other| {
                            let off = (other.position - me.position).with_y(0.0);
                            off.length() <= max_range
                                && flat_dir.dot(off.normalize_or_zero()) >= 0.90
                        })
                        .count();
                    let enemy_hp = enemy.health / enemy.definition.health;
                    let score = if cone_heroes >= 2 {
                        (0.90 + (cone_heroes.saturating_sub(2) as f32) * 0.02).min(0.93)
                    } else if enemy_hp < 0.48 || enemy.is_slowed() || dist <= 11.5 {
                        0.82
                    } else {
                        0.72
                    };
                    consider(
                        &mut best,
                        Some(CastPlan {
                            ability: AbilityId::SableVolley,
                            aim: BotAim::Direction(dir),
                            utility_score: score,
                        }),
                    );
                }
            }
        }

        // 3. Snaring Line: bind unslowed enemies to trigger Tailwind & Twin-Rig.
        if ctx.ability_ready(AbilityId::SableSnaringLine) {
            for enemy in ctx.visible_enemies() {
                let dist = enemy.position.distance(me.position);
                if dist <= max_range.min(16.0)
                    && !enemy.is_slowed()
                    && ctx.has_line_of_sight(me.position, enemy.position, BOLT_RADIUS)
                    && let Some(dir) =
                        lead_direction(ctx, enemy, AbilityId::SableSnaringLine, BASIC_BOLT_SPEED)
                {
                    let score = if dist <= 9.0 { 0.85 } else { 0.76 };
                    consider(
                        &mut best,
                        Some(CastPlan {
                            ability: AbilityId::SableSnaringLine,
                            aim: BotAim::Direction(dir),
                            utility_score: score,
                        }),
                    );
                }
            }
        }

        // 4. Piercing Shot: high-velocity piercing lineups on heroes and waves.
        if ctx.ability_ready(AbilityId::SablePiercingShot) {
            for enemy in ctx.visible_enemies() {
                let dist = enemy.position.distance(me.position);
                if dist <= max_range
                    && ctx.has_line_of_sight(me.position, enemy.position, BOLT_RADIUS)
                    && let Some(dir) = lead_direction(
                        ctx,
                        enemy,
                        AbilityId::SablePiercingShot,
                        PIERCING_SHOT_SPEED,
                    )
                {
                    let flat_dir = dir.with_y(0.0).normalize_or(me.facing);
                    let lined_heroes = ctx
                        .visible_enemies()
                        .filter(|other| {
                            ray_point_distance_sq(me.position, flat_dir, other.position, max_range)
                                .is_some_and(|d2| d2 <= 1.1 * 1.1)
                        })
                        .count();
                    let lined_minions = ctx
                        .enemy_minions()
                        .filter(|unit| {
                            ray_point_distance_sq(me.position, flat_dir, unit.position, max_range)
                                .is_some_and(|d2| d2 <= 0.9 * 0.9)
                        })
                        .count();
                    let bonus = if enemy.is_slowed() { 0.06 } else { 0.0 }
                        + if enemy.health / enemy.definition.health < 0.45 {
                            0.06
                        } else {
                            0.0
                        };
                    let score = 0.73
                        + (lined_heroes.saturating_sub(1) as f32) * 0.14
                        + (lined_minions.min(3) as f32) * 0.02
                        + bonus;
                    consider(
                        &mut best,
                        Some(CastPlan {
                            ability: AbilityId::SablePiercingShot,
                            aim: BotAim::Direction(dir),
                            utility_score: score,
                        }),
                    );
                }
            }
            if best.is_none() && me.mana >= me.definition.mana * 0.50 {
                for unit in ctx.enemy_minions() {
                    let dist = unit.position.distance(me.position);
                    if dist <= max_range - 1.0
                        && ctx.has_line_of_sight(me.position, unit.position, BOLT_RADIUS)
                        && let Some(dir) = horizontal_dir(me.position, unit.position)
                    {
                        let lined = ctx
                            .enemy_minions()
                            .filter(|other| {
                                ray_point_distance_sq(me.position, dir, other.position, max_range)
                                    .is_some_and(|d2| d2 <= 0.9 * 0.9)
                            })
                            .count();
                        if lined >= 2 {
                            consider(
                                &mut best,
                                Some(CastPlan {
                                    ability: AbilityId::SablePiercingShot,
                                    aim: BotAim::Direction(dir),
                                    utility_score: 0.56 + (lined.min(4) as f32) * 0.02,
                                }),
                            );
                        }
                    }
                }
            }
        }

        best
    }
}

// ---------------------------------------------------------------------------
// Ione — Storm Mage / Zone Controller
// ---------------------------------------------------------------------------

impl HeroTactics for IoneTactics {
    fn preferred_range(&self) -> f32 {
        12.5
    }

    fn skill_priority(&self) -> [usize; 4] {
        // Arcing Orb -> Ground Slow -> Shield -> Storm Zone
        [0, 1, 2, 3]
    }

    fn choose_cast(&self, ctx: &BotContext<'_>) -> Option<CastPlan> {
        let me = ctx.me();
        let hp_ratio = me.health / me.definition.health;
        let mut best = None;

        // 1. Shield: defensive ward when enemies threaten Ione.
        if ctx.ability_ready(AbilityId::IoneShield) && me.shield_amount() < 15.0 {
            let near_enemy = ctx
                .nearest_visible_enemy()
                .map_or(f32::INFINITY, |e| e.position.distance(me.position));
            if near_enemy <= 5.5 || (near_enemy <= 13.0 && hp_ratio < 0.72) {
                let score = if near_enemy <= 5.5 || hp_ratio < 0.45 {
                    0.88
                } else {
                    0.74
                };
                consider(
                    &mut best,
                    Some(CastPlan {
                        ability: AbilityId::IoneShield,
                        aim: BotAim::Direction(me.facing),
                        utility_score: score,
                    }),
                );
            }
        }

        // 2. Storm Zone (Ult): anchor tempest on clustered or primed enemies.
        if ctx.ability_ready(AbilityId::IoneStormZone) {
            for enemy in ctx.visible_enemies() {
                if enemy.position.distance_squared(me.position) > 15.8 * 15.8 {
                    continue;
                }
                let (center, count) = cluster_center(ctx, enemy.position, 4.2);
                let Some(ground) = ctx
                    .ground_target(AbilityId::IoneStormZone, center)
                    .or_else(|| ctx.ground_target(AbilityId::IoneStormZone, enemy.position))
                else {
                    continue;
                };
                let stacks = me
                    .ione_state()
                    .map_or(0, |state| state.stacks_for(enemy.instance, ctx.time));
                let enemy_hp = enemy.health / enemy.definition.health;
                if count >= 2 || enemy.is_slowed() || stacks >= 2 || enemy_hp < 0.65 {
                    let score = if count >= 2 {
                        0.94 + (count.saturating_sub(2) as f32) * 0.05
                    } else {
                        0.82 + if stacks >= 2 { 0.06 } else { 0.0 }
                    };
                    consider(
                        &mut best,
                        Some(CastPlan {
                            ability: AbilityId::IoneStormZone,
                            aim: BotAim::GroundPoint(ground),
                            utility_score: score,
                        }),
                    );
                }
            }
        }

        // 3. Ground Slow: zone control on clusters or unslowed enemies.
        if ctx.ability_ready(AbilityId::IoneGroundSlow) {
            for enemy in ctx.visible_enemies() {
                let dist = enemy.position.distance(me.position);
                if dist > 15.8 {
                    continue;
                }
                let (center, count) = cluster_center(ctx, enemy.position, 3.8);
                let Some(ground) = ctx
                    .ground_target(AbilityId::IoneGroundSlow, center)
                    .or_else(|| ctx.ground_target(AbilityId::IoneGroundSlow, enemy.position))
                else {
                    continue;
                };
                if count >= 2 || !enemy.is_slowed() {
                    let score = 0.74
                        + (count.saturating_sub(1) as f32) * 0.12
                        + if dist <= 8.5 { 0.08 } else { 0.0 };
                    consider(
                        &mut best,
                        Some(CastPlan {
                            ability: AbilityId::IoneGroundSlow,
                            aim: BotAim::GroundPoint(ground),
                            utility_score: score,
                        }),
                    );
                }
            }
        }

        // 4. Arcing Orb: burst + Arc Flash detonation on 2-stack targets + wave clear.
        if ctx.ability_ready(AbilityId::IoneArcingOrb) {
            for enemy in ctx.visible_enemies() {
                if enemy.position.distance_squared(me.position) > 16.0 * 16.0 {
                    continue;
                }
                let vel = ctx.enemy_velocity(enemy.instance);
                let predicted = enemy.position + vel.with_y(0.0) * 0.40;
                let Some(ground) = ctx
                    .ground_target(AbilityId::IoneArcingOrb, predicted)
                    .or_else(|| ctx.ground_target(AbilityId::IoneArcingOrb, enemy.position))
                else {
                    continue;
                };
                let stacks = me
                    .ione_state()
                    .map_or(0, |state| state.stacks_for(enemy.instance, ctx.time));
                let splash_enemies = ctx.nearby_enemy_hero_count(ground, 2.8);
                let score = 0.75
                    + if stacks >= 2 { 0.14 } else { 0.0 }
                    + if enemy.is_slowed() { 0.06 } else { 0.0 }
                    + (splash_enemies.saturating_sub(1) as f32) * 0.10;
                consider(
                    &mut best,
                    Some(CastPlan {
                        ability: AbilityId::IoneArcingOrb,
                        aim: BotAim::GroundPoint(ground),
                        utility_score: score,
                    }),
                );
            }
            if best.is_none() && me.mana >= me.definition.mana * 0.45 {
                for unit in ctx.enemy_minions() {
                    if unit.position.distance_squared(me.position) > 15.5 * 15.5 {
                        continue;
                    }
                    let clustered = ctx.nearby_enemy_minion_count(unit.position, 2.6);
                    if clustered >= 2
                        && let Some(ground) =
                            ctx.ground_target(AbilityId::IoneArcingOrb, unit.position)
                    {
                        consider(
                            &mut best,
                            Some(CastPlan {
                                ability: AbilityId::IoneArcingOrb,
                                aim: BotAim::GroundPoint(ground),
                                utility_score: 0.56 + (clustered.min(4) as f32) * 0.02,
                            }),
                        );
                    }
                }
            }
        }

        best
    }
}

// ---------------------------------------------------------------------------
// Pip — Courier Skirmisher / Utility Support
// ---------------------------------------------------------------------------

impl HeroTactics for PipTactics {
    fn preferred_range(&self) -> f32 {
        11.5
    }

    fn skill_priority(&self) -> [usize; 4] {
        // Parcel Post -> Foldaway -> Express Route -> Grand Opening
        [2, 0, 1, 3]
    }

    fn choose_cast(&self, ctx: &BotContext<'_>) -> Option<CastPlan> {
        let me = ctx.me();
        let hp_ratio = me.health / me.definition.health;
        let mut best = None;

        // 1. Grand Opening (Ult): recast directional gust on active banner OR plant banner.
        if let Some(banner) = ctx.own_delivery_zone()
            && banner.gust_available()
            && ctx.ability_ready(AbilityId::PipGrandOpening)
        {
            if let Some(enemy) = ctx
                .visible_enemies()
                .filter(|enemy| {
                    enemy.position.distance_squared(banner.center) <= (banner.radius + 2.0).powi(2)
                })
                .min_by(|a, b| {
                    a.position
                        .distance_squared(banner.center)
                        .total_cmp(&b.position.distance_squared(banner.center))
                })
                && let Some(gust_dir) = horizontal_dir(banner.center, enemy.position)
                    .or_else(|| horizontal_dir(me.position, enemy.position))
            {
                consider(
                    &mut best,
                    Some(CastPlan {
                        ability: AbilityId::PipGrandOpening,
                        aim: BotAim::Direction(gust_dir),
                        utility_score: 0.90,
                    }),
                );
            }
        } else if ctx.own_delivery_zone().is_none() && ctx.ability_ready(AbilityId::PipGrandOpening)
        {
            let nearby_enemies = ctx.nearby_enemy_hero_count(me.position, 13.0);
            let nearby_allies = ctx
                .allies()
                .filter(|ally| ally.position.distance_squared(me.position) <= 13.0 * 13.0)
                .count();
            if nearby_enemies >= 1 && (nearby_allies >= 1 || nearby_enemies >= 2 || hp_ratio < 0.85)
            {
                let anchor = ctx
                    .allies()
                    .find(|ally| ally.position.distance_squared(me.position) <= 10.0 * 10.0)
                    .map(|ally| me.position.lerp(ally.position, 0.5))
                    .unwrap_or(me.position + me.facing * 2.5);
                if let Some(ground) = ctx
                    .ground_target(AbilityId::PipGrandOpening, anchor)
                    .or_else(|| ctx.ground_target(AbilityId::PipGrandOpening, me.position))
                {
                    let score = if nearby_allies >= 1 || nearby_enemies >= 2 {
                        0.87
                    } else {
                        0.76
                    };
                    consider(
                        &mut best,
                        Some(CastPlan {
                            ability: AbilityId::PipGrandOpening,
                            aim: BotAim::GroundPoint(ground),
                            utility_score: score,
                        }),
                    );
                }
            }
        }

        // 2. Parcel Post: shield/hasten wounded allies OR slow/damage enemies.
        if ctx.ability_ready(AbilityId::PipParcelPost) {
            let max_range = me.definition.attack_range - 0.5;
            // Ally shield branch
            for ally in ctx.allies() {
                let dist = ally.position.distance(me.position);
                let ally_hp = ally.health / ally.definition.health;
                let ally_in_danger = ally_hp < 0.72
                    || (ally_hp < 0.88 && ctx.nearby_enemy_hero_count(ally.position, 8.5) >= 1);
                if dist <= max_range
                    && ally_in_danger
                    && ally.shield_amount() < 20.0
                    && ctx.has_line_of_sight(me.position, ally.position, BOLT_RADIUS)
                    && let Some(dir) =
                        lead_direction(ctx, ally, AbilityId::PipParcelPost, PARCEL_POST_SPEED)
                {
                    // Ensure no closer enemy intercepts the parcel before our ally.
                    let flat_dir = dir.with_y(0.0).normalize_or(me.facing);
                    let blocked_by_enemy = ctx.visible_enemies().any(|enemy| {
                        let d = enemy.position.distance(me.position);
                        d < dist - 0.5
                            && ray_point_distance_sq(me.position, flat_dir, enemy.position, dist)
                                .is_some_and(|r2| r2 <= 0.9 * 0.9)
                    });
                    if !blocked_by_enemy {
                        let score = 0.84 + (1.0 - ally_hp) * 0.14;
                        consider(
                            &mut best,
                            Some(CastPlan {
                                ability: AbilityId::PipParcelPost,
                                aim: BotAim::Direction(dir),
                                utility_score: score,
                            }),
                        );
                    }
                }
            }
            // Enemy damage/slow branch
            for enemy in ctx.visible_enemies() {
                let dist = enemy.position.distance(me.position);
                if dist <= max_range
                    && ctx.has_line_of_sight(me.position, enemy.position, BOLT_RADIUS)
                    && let Some(dir) =
                        lead_direction(ctx, enemy, AbilityId::PipParcelPost, PARCEL_POST_SPEED)
                {
                    let flat_dir = dir.with_y(0.0).normalize_or(me.facing);
                    let blocked_by_ally = ctx.allies().any(|ally| {
                        let d = ally.position.distance(me.position);
                        d < dist - 0.5
                            && ray_point_distance_sq(me.position, flat_dir, ally.position, dist)
                                .is_some_and(|r2| r2 <= 0.9 * 0.9)
                    });
                    if !blocked_by_ally {
                        let score = 0.77 + if !enemy.is_slowed() { 0.06 } else { 0.0 };
                        consider(
                            &mut best,
                            Some(CastPlan {
                                ability: AbilityId::PipParcelPost,
                                aim: BotAim::Direction(dir),
                                utility_score: score,
                            }),
                        );
                    }
                }
            }
        }

        // 3. Foldaway: recall stale screen for cooldown refund OR deploy tactical cover screen.
        if let Some(screen) = ctx.own_folding_screen() {
            let center = Vec3::from_array(screen.bounds().center);
            let dist_to_pip = center.distance(me.position);
            let enemy_near_screen = ctx
                .visible_enemies()
                .any(|e| e.position.distance_squared(center) <= 13.0 * 13.0);
            if !enemy_near_screen
                && (2.0..=16.0).contains(&dist_to_pip)
                && ctx.has_line_of_sight(me.position, center, 0.03)
                && me.ability_action.is_none()
                && me.pending_attack.is_none()
            {
                consider(
                    &mut best,
                    Some(CastPlan {
                        ability: AbilityId::PipFoldaway,
                        aim: BotAim::GroundPoint(center),
                        utility_score: 0.64,
                    }),
                );
            }
        } else if ctx.ability_ready(AbilityId::PipFoldaway)
            && let Some(enemy) = ctx.nearest_visible_enemy()
        {
            let dist = enemy.position.distance(me.position);
            if (3.5..=14.5).contains(&dist)
                && let Some(dir) = horizontal_dir(me.position, enemy.position)
            {
                let priority_ready =
                    me.skill_is_ready(SkillId::PipPriorityParcel, SkillType::SkillPassive);
                let side = dir.cross(Vec3::Y).normalize_or(Vec3::X);
                let candidates = [
                    me.position + dir * (dist * 0.45).clamp(2.8, 7.0),
                    me.position + dir * 2.6 + side * 2.2,
                    me.position + dir * 2.6 - side * 2.2,
                    me.position + dir * (dist * 0.70).clamp(3.0, 9.5),
                    me.position + dir * 4.5 + side * 2.6,
                    me.position + dir * 4.5 - side * 2.6,
                ];
                for candidate in candidates {
                    if candidate.distance_squared(me.position) > 11.5 * 11.5 {
                        continue;
                    }
                    let Some(ground) = ctx.ground_target(AbilityId::PipFoldaway, candidate) else {
                        continue;
                    };
                    if screen_spot_clear(ctx, me.position, ground) {
                        let score = 0.72
                            + if priority_ready { 0.08 } else { 0.0 }
                            + if hp_ratio < 0.72 { 0.06 } else { 0.0 };
                        consider(
                            &mut best,
                            Some(CastPlan {
                                ability: AbilityId::PipFoldaway,
                                aim: BotAim::GroundPoint(ground),
                                utility_score: score,
                            }),
                        );
                        break;
                    }
                }
            }
        }

        // 4. Express Route: escape dash, thread own folding screen / shove cover, or create wind ribbon.
        if ctx.ability_ready(AbilityId::PipExpressRoute)
            && let Some(threat) = ctx.nearest_visible_enemy()
        {
            let dist = threat.position.distance(me.position);
            if hp_ratio < 0.45 && dist <= 7.0 {
                let dir = escape_direction(ctx, threat.position);
                if safe_dash_distance(ctx, dir, 4.5) >= 2.0 {
                    consider(
                        &mut best,
                        Some(CastPlan {
                            ability: AbilityId::PipExpressRoute,
                            aim: BotAim::Direction(dir),
                            utility_score: 0.86,
                        }),
                    );
                }
            } else if let Some(screen) = ctx.own_folding_screen()
                && Vec3::from_array(screen.bounds().center).distance_squared(me.position)
                    <= 5.0 * 5.0
                && let Some(dir) =
                    horizontal_dir(me.position, Vec3::from_array(screen.bounds().center))
                && safe_dash_distance(ctx, dir, 4.5) >= 1.8
            {
                // Thread own folding screen for a boosted wind ribbon.
                consider(
                    &mut best,
                    Some(CastPlan {
                        ability: AbilityId::PipExpressRoute,
                        aim: BotAim::Direction(dir),
                        utility_score: 0.75,
                    }),
                );
            } else if let Some(wall) = ctx.pushables.iter().find(|wall| {
                wall.is_sliding()
                    && Vec3::from_array(wall.bounds().center).distance_squared(me.position)
                        <= 4.5 * 4.5
            }) && let Some(dir) =
                horizontal_dir(me.position, Vec3::from_array(wall.bounds().center))
            {
                consider(
                    &mut best,
                    Some(CastPlan {
                        ability: AbilityId::PipExpressRoute,
                        aim: BotAim::Direction(dir),
                        utility_score: 0.70,
                    }),
                );
            } else if dist <= 13.5
                && hp_ratio >= 0.65
                && let Some(to_enemy) = horizontal_dir(me.position, threat.position)
            {
                // Strafe/reposition laterally to lay down a haste wind ribbon.
                let side = to_enemy.cross(Vec3::Y).normalize_or(Vec3::X);
                if safe_dash_distance(ctx, side, 4.5) >= 2.4 {
                    consider(
                        &mut best,
                        Some(CastPlan {
                            ability: AbilityId::PipExpressRoute,
                            aim: BotAim::Direction(side),
                            utility_score: 0.66,
                        }),
                    );
                }
            }
        }

        best
    }
}

fn screen_spot_clear(ctx: &BotContext<'_>, origin: Vec3, ground: Vec3) -> bool {
    let dir = (ground - origin).with_y(0.0).normalize_or(Vec3::X);
    let half = if dir.x.abs() > dir.z.abs() {
        Vec3::new(1.75, 0.0, 2.8)
    } else {
        Vec3::new(2.8, 0.0, 1.75)
    };
    // Verify the full hero-clearance ring around the screen is supported on a single deck
    // (or the Arena floor) so `can_deploy_folding_screen` succeeds cleanly.
    let supported = if ctx.is_arena() {
        ctx.map.on_arena_floor(ground, half.x.max(half.z))
    } else {
        let corners = [
            ground + Vec3::new(-half.x, 0.0, -half.z),
            ground + Vec3::new(-half.x, 0.0, half.z),
            ground + Vec3::new(half.x, 0.0, -half.z),
            ground + Vec3::new(half.x, 0.0, half.z),
        ];
        ctx.map.decks().iter().any(|deck| {
            corners.iter().all(|&corner| {
                deck.height_at(corner)
                    .is_some_and(|height| (height - ground.y).abs() <= 0.4)
            })
        })
    };
    if !supported {
        return false;
    }
    let clear_heroes = ctx
        .heroes
        .values()
        .all(|hero| !hero.is_alive() || hero.position.distance_squared(ground) > 2.2 * 2.2);
    let clear_minions = ctx
        .minions
        .iter()
        .all(|unit| !unit.is_alive() || unit.position.distance_squared(ground) > 2.0 * 2.0);
    let clear_towers = ctx
        .towers
        .iter()
        .all(|tower| !tower.is_alive() || tower.position.distance_squared(ground) > 3.8 * 3.8);
    let clear_walls = ctx
        .pushables
        .iter()
        .all(|wall| Vec3::from_array(wall.bounds().center).distance_squared(ground) > 3.2 * 3.2);
    clear_heroes && clear_minions && clear_towers && clear_walls
}

// ---------------------------------------------------------------------------
// Kestral — Melee Assassin / Rig-Dancer
// ---------------------------------------------------------------------------

impl HeroTactics for KestralTactics {
    fn preferred_range(&self) -> f32 {
        2.5
    }

    fn skill_priority(&self) -> [usize; 4] {
        // Cross-Cut -> Belay Line -> Leeward Vault -> Tempest Mooring
        [1, 0, 2, 3]
    }

    fn choose_cast(&self, ctx: &BotContext<'_>) -> Option<CastPlan> {
        let me = ctx.me();
        let hp_ratio = me.health / me.definition.health;
        let mut best = None;

        // 1. Tempest Mooring (Ult): trap enemies inside capstan ring.
        if ctx.own_tempest_mooring().is_none()
            && ctx.ability_ready(AbilityId::KestralTempestMooring)
        {
            for enemy in ctx.visible_enemies() {
                if enemy.position.distance_squared(me.position) > 14.5 * 14.5 {
                    continue;
                }
                let (center, count) = cluster_center(ctx, enemy.position, MOORING_RADIUS * 0.85);
                let Some(ground) = ctx
                    .ground_target(AbilityId::KestralTempestMooring, center)
                    .or_else(|| {
                        ctx.ground_target(AbilityId::KestralTempestMooring, enemy.position)
                    })
                else {
                    continue;
                };
                if count >= 2 || enemy.position.distance_squared(me.position) <= 9.5 * 9.5 {
                    let score = if count >= 2 {
                        0.93 + (count.saturating_sub(2) as f32) * 0.05
                    } else {
                        0.81
                    };
                    consider(
                        &mut best,
                        Some(CastPlan {
                            ability: AbilityId::KestralTempestMooring,
                            aim: BotAim::GroundPoint(ground),
                            utility_score: score,
                        }),
                    );
                }
            }
        }

        // 2. Cross-Cut: melee slash + auto-attack reset + Wall-Spark off nearby cover/walls.
        if ctx.ability_ready(AbilityId::KestralCrossCut) {
            for enemy in ctx.visible_enemies() {
                let dist = (enemy.position - me.position).with_y(0.0).length();
                if dist <= CROSS_CUT_RANGE
                    && let Some(dir) = horizontal_dir(me.position, enemy.position)
                {
                    let reset_bonus = if me.attack_cooldown > 0.08 { 0.09 } else { 0.0 };
                    let wall_spark_bonus = if cross_cut_triggers_wall_spark(ctx, me.position, dir) {
                        0.08
                    } else {
                        0.0
                    };
                    let score = 0.80 + reset_bonus + wall_spark_bonus;
                    consider(
                        &mut best,
                        Some(CastPlan {
                            ability: AbilityId::KestralCrossCut,
                            aim: BotAim::Direction(dir),
                            utility_score: score,
                        }),
                    );
                } else if (CROSS_CUT_RANGE..=10.0).contains(&dist)
                    && let Some(to_enemy) = horizontal_dir(me.position, enemy.position)
                {
                    // Wall-Spark poke: slash a nearby wall/pushable whose rebound shoots toward the enemy.
                    let slash_dir = -to_enemy;
                    if cross_cut_triggers_wall_spark(ctx, me.position, slash_dir) {
                        consider(
                            &mut best,
                            Some(CastPlan {
                                ability: AbilityId::KestralCrossCut,
                                aim: BotAim::Direction(slash_dir),
                                utility_score: 0.72,
                            }),
                        );
                    }
                }
            }
            if best.is_none() && me.mana >= me.definition.mana * 0.45 {
                let nearby_minions: Vec<_> = ctx
                    .enemy_minions()
                    .filter(|unit| {
                        (unit.position - me.position).with_y(0.0).length() <= CROSS_CUT_RANGE
                    })
                    .collect();
                if nearby_minions.len() >= 2
                    && let Some(dir) = horizontal_dir(me.position, nearby_minions[0].position)
                {
                    consider(
                        &mut best,
                        Some(CastPlan {
                            ability: AbilityId::KestralCrossCut,
                            aim: BotAim::Direction(dir),
                            utility_score: 0.57 + (nearby_minions.len().min(4) as f32) * 0.02,
                        }),
                    );
                }
            }
        }

        // 3. Belay Line: clash enemy hero, yank movable cover, or wall-zip to prime Ambush Lash.
        if ctx.ability_ready(AbilityId::KestralBelayLine) {
            // Hero clash
            if hp_ratio >= 0.40 {
                for enemy in ctx.visible_enemies() {
                    let dist = (enemy.position - me.position).with_y(0.0).length();
                    if (3.8..=BELAY_RANGE - 0.5).contains(&dist)
                        && !ctx.under_enemy_tower_without_wave(enemy.position)
                        && ctx.has_line_of_sight(me.position, enemy.position, 0.16)
                        && let Some(dir) = horizontal_dir(me.position, enemy.position)
                    {
                        consider(
                            &mut best,
                            Some(CastPlan {
                                ability: AbilityId::KestralBelayLine,
                                aim: BotAim::Direction(dir),
                                utility_score: 0.83,
                            }),
                        );
                    }
                }
            }
            // Movable-cover yank
            for wall in ctx.pushables {
                if !wall.is_sliding() {
                    continue;
                }
                let center = Vec3::from_array(wall.bounds().center);
                let dist = (center - me.position).with_y(0.0).length();
                let enemy_near = ctx
                    .visible_enemies()
                    .any(|e| e.position.distance_squared(center) <= 5.5 * 5.5);
                if (3.0..=BELAY_RANGE - 1.0).contains(&dist)
                    && enemy_near
                    && let Some(dir) = horizontal_dir(me.position, center)
                {
                    consider(
                        &mut best,
                        Some(CastPlan {
                            ability: AbilityId::KestralBelayLine,
                            aim: BotAim::Direction(dir),
                            utility_score: 0.74,
                        }),
                    );
                }
            }
            // Wall-zip engage or escape
            if let Some(enemy) = ctx.nearest_visible_enemy() {
                let dist = enemy.position.distance(me.position);
                if hp_ratio < 0.38 && dist <= 7.0 {
                    let dir = escape_direction(ctx, enemy.position);
                    let end = me.position + dir * BELAY_RANGE;
                    if let Some(t) = ctx.map.sphere_cast_in_match(
                        me.position.to_array(),
                        end.to_array(),
                        0.14,
                        ctx.bridge_open(),
                    ) && (0.20..=0.90).contains(&t)
                    {
                        consider(
                            &mut best,
                            Some(CastPlan {
                                ability: AbilityId::KestralBelayLine,
                                aim: BotAim::Direction(dir),
                                utility_score: 0.78,
                            }),
                        );
                    }
                } else if (7.0..=15.0).contains(&dist)
                    && let Some(dir) = horizontal_dir(me.position, enemy.position)
                {
                    let end = me.position + dir * BELAY_RANGE;
                    if let Some(t) = ctx.map.sphere_cast_in_match(
                        me.position.to_array(),
                        end.to_array(),
                        0.14,
                        ctx.bridge_open(),
                    ) && (0.20..=0.85).contains(&t)
                    {
                        consider(
                            &mut best,
                            Some(CastPlan {
                                ability: AbilityId::KestralBelayLine,
                                aim: BotAim::Direction(dir),
                                utility_score: 0.71,
                            }),
                        );
                    }
                }
            }
        }

        // 4. Leeward Vault: bush-slip escape or gap-closing vault over cover.
        if ctx.ability_ready(AbilityId::KestralLeewardVault)
            && let Some(enemy) = ctx.nearest_visible_enemy()
        {
            let dist = (enemy.position - me.position).with_y(0.0).length();
            if hp_ratio < 0.40 && dist <= 7.5 {
                // Prefer slipping into a concealment bush within vault distance.
                let bush_dir = concealment_bushes(ctx.map)
                    .filter(|bush| {
                        bush.center.distance_squared(me.position)
                            <= LEEWARD_VAULT_DISTANCE * LEEWARD_VAULT_DISTANCE
                            && bush.center.distance_squared(enemy.position)
                                > me.position.distance_squared(enemy.position) * 0.75
                    })
                    .min_by(|a, b| {
                        a.center
                            .distance_squared(me.position)
                            .total_cmp(&b.center.distance_squared(me.position))
                    })
                    .and_then(|bush| horizontal_dir(me.position, bush.center));
                let dir = bush_dir.unwrap_or_else(|| escape_direction(ctx, enemy.position));
                if safe_dash_distance(ctx, dir, LEEWARD_VAULT_DISTANCE) >= 2.0 {
                    consider(
                        &mut best,
                        Some(CastPlan {
                            ability: AbilityId::KestralLeewardVault,
                            aim: BotAim::Direction(dir),
                            utility_score: 0.87,
                        }),
                    );
                }
            } else if hp_ratio >= 0.45
                && (4.0..=10.5).contains(&dist)
                && !ctx.under_enemy_tower_without_wave(enemy.position)
                && let Some(dir) = horizontal_dir(me.position, enemy.position)
            {
                let vaults_cover = ctx.pushables.iter().any(|wall| {
                    matches!(
                        wall.kind(),
                        PushableKind::Planter
                            | PushableKind::HollowLog
                            | PushableKind::CourierCart
                            | PushableKind::FoldingScreen
                    ) && wall
                        .sphere_cast(me.position, me.position + dir * LEEWARD_VAULT_DISTANCE, 0.5)
                        .is_some()
                });
                let ambush_unprimed =
                    !me.skill_is_ready(SkillId::KestralAmbushLash, SkillType::SkillPassive);
                let score = 0.73
                    + if vaults_cover { 0.11 } else { 0.0 }
                    + if ambush_unprimed { 0.04 } else { 0.0 };
                consider(
                    &mut best,
                    Some(CastPlan {
                        ability: AbilityId::KestralLeewardVault,
                        aim: BotAim::Direction(dir),
                        utility_score: score,
                    }),
                );
            }
        }

        best
    }
}

fn cross_cut_triggers_wall_spark(ctx: &BotContext<'_>, origin: Vec3, dir: Vec3) -> bool {
    let probe_end = origin + dir * CROSS_CUT_RANGE;
    let hits_wall = ctx
        .pushables
        .iter()
        .any(|wall| wall.sphere_contact(origin, probe_end, 0.15).is_some());
    let hits_terrain = ctx
        .map
        .sphere_cast_in_match(
            origin.to_array(),
            probe_end.to_array(),
            0.15,
            ctx.bridge_open(),
        )
        .is_some();
    hits_wall || hits_terrain
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU16;

    use glam::Vec3;

    use crate::{
        AbilityId, HeroId, HeroInstanceId, MATCH_TICK_SECONDS, MatchCommand, MatchState, Player,
        RandomSeed, SimEvent, Team, TeamRole, TerrainBox, modes::arena::ArenaTuning, test_arena,
    };

    const DT: f32 = MATCH_TICK_SECONDS;

    #[test]
    fn every_hero_has_distinct_tactics_and_valid_skill_priority() {
        for hero in HeroId::ALL {
            let tactics = hero.tactics();
            assert!(tactics.preferred_range() > 0.0);
            let mut slots = tactics.skill_priority();
            slots.sort_unstable();
            assert_eq!(slots, [0, 1, 2, 3], "invalid priority for {hero:?}");
        }
    }

    #[test]
    fn bot_automatically_ranks_up_skills_in_priority_order_including_ult_at_level_6() {
        for hero_id in HeroId::ALL {
            let seed = RandomSeed::parse("bot-auto-rank-up").unwrap();
            let mut game = MatchState::campaign_with_seed([HeroId::Sable; 5], [hero_id; 5], seed);
            let bot_id = TeamRole::Top.hero(Team::Gale);
            game.give_control_to_bot(bot_id);

            // Level 1 -> priority[0] unlocked via MatchCommand::RankUp.
            game.tick(DT);
            let priority = hero_id.tactics().skill_priority();
            let bot = game.hero_instance(bot_id).unwrap();
            assert_eq!(bot.skill_points, 0);
            assert_eq!(bot.ability_states()[priority[0]].rank, 1);
            assert!(game.recent_actions().iter().any(|(id, cmd)| {
                *id == bot_id
                    && matches!(
                        cmd,
                        MatchCommand::RankUp { ability }
                            if *ability == bot.definition.abilities[priority[0]].id
                    )
            }));

            // Grant enough XP to reach level 6 (100 + 200 + 300 + 400 + 500 = 1500 XP).
            game.hero_instance_mut(bot_id).unwrap().gain_xp(1500.0);
            assert_eq!(game.hero_instance(bot_id).unwrap().level, 6);
            game.tick(DT);

            let bot = game.hero_instance(bot_id).unwrap();
            assert_eq!(bot.skill_points, 0, "{hero_id:?} left unspent skill points");
            assert_eq!(
                bot.ability_states()[3].rank,
                1,
                "{hero_id:?} did not learn ultimate at level 6"
            );
            for slot in 0..3 {
                assert!(
                    bot.ability_states()[slot].rank >= 1,
                    "{hero_id:?} left basic slot {slot} unranked at level 6"
                );
            }

            // Level up to max (level 16) and confirm ultimate reaches rank 4 and all points spend.
            game.hero_instance_mut(bot_id).unwrap().gain_xp(20_000.0);
            game.tick(DT);
            let bot = game.hero_instance(bot_id).unwrap();
            assert_eq!(bot.level, crate::MAX_HERO_LEVEL);
            assert_eq!(bot.skill_points, 0);
            assert_eq!(
                bot.ability_states()[3].rank,
                4,
                "{hero_id:?} ult should max at level 16"
            );
        }
    }

    fn collect_bot_casts_in_skirmish(
        hero_id: HeroId,
        seed_label: &str,
        setup: impl FnOnce(&mut MatchState, HeroInstanceId),
        ticks: usize,
    ) -> Vec<AbilityId> {
        let seed = RandomSeed::parse(seed_label).unwrap();
        let mut game = MatchState::arena_on_map_with_seed(
            [
                HeroId::Brann,
                HeroId::Sable,
                HeroId::Ione,
                HeroId::Pip,
                HeroId::Kestral,
            ],
            [
                hero_id,
                HeroId::Brann,
                HeroId::Ione,
                HeroId::Sable,
                HeroId::Pip,
            ],
            test_arena(),
            ArenaTuning {
                starting_tickets: NonZeroU16::new(200).unwrap(),
                ..ArenaTuning::default()
            },
            seed.as_u64(),
        );
        let bot_id = TeamRole::Top.hero(Team::Gale);
        game.give_control_to_bot(bot_id);
        {
            let bot = game.hero_instance_mut(bot_id).unwrap();
            bot.level = 6;
            bot.skill_points = 6;
        }
        setup(&mut game, bot_id);
        game.time = 4.0;

        let mut released = Vec::new();
        for _ in 0..ticks {
            game.tick(DT);
            for event in &game.events {
                if let SimEvent::CastEnded {
                    caster,
                    ability,
                    released: true,
                } = *event
                    && caster == bot_id
                    && !released.contains(&ability)
                {
                    released.push(ability);
                }
            }
        }
        released
    }

    #[test]
    fn all_five_heroes_cast_their_kit_abilities_tactically() {
        // 1. Brann: Guard Stance, Anchor Sweep, Shoulder Charge, Shockwave
        let brann_casts = collect_bot_casts_in_skirmish(
            HeroId::Brann,
            "tactics-brann",
            |game, bot_id| {
                let bot = game.hero_instance_mut(bot_id).unwrap();
                bot.position = Vec3::new(0.0, 1.0, 0.0);
                bot.health = bot.definition.health * 0.55;
                game.hero.position = Vec3::new(-2.8, 1.0, 0.0);
                let tide_mid = TeamRole::Mid.hero(Team::Tide);
                game.hero_instance_mut(tide_mid).unwrap().position = Vec3::new(-4.5, 1.0, 1.2);
            },
            60 * 10,
        );
        assert!(
            brann_casts.contains(&AbilityId::BrannGuardStance),
            "Brann should cast Guard Stance under pressure; got {brann_casts:?}"
        );
        assert!(
            brann_casts.contains(&AbilityId::BrannShockwave),
            "Brann should cast Shockwave in grouped fight; got {brann_casts:?}"
        );
        assert!(
            brann_casts.contains(&AbilityId::BrannAnchorSweep)
                || brann_casts.contains(&AbilityId::BrannShoulderCharge),
            "Brann should cast Sweep or Charge; got {brann_casts:?}"
        );

        // 2. Sable: Sidestep, Snaring Line, Piercing Shot, Volley
        let sable_casts = collect_bot_casts_in_skirmish(
            HeroId::Sable,
            "tactics-sable",
            |game, bot_id| {
                let bot = game.hero_instance_mut(bot_id).unwrap();
                bot.position = Vec3::new(4.0, 1.0, -5.0);
                game.hero.position = Vec3::new(0.5, 1.0, -5.0);
                let tide_mid = TeamRole::Mid.hero(Team::Tide);
                game.hero_instance_mut(tide_mid).unwrap().position = Vec3::new(-3.5, 1.0, -5.0);
            },
            60 * 10,
        );
        assert!(
            sable_casts.contains(&AbilityId::SableSidestep),
            "Sable should Sidestep away from close enemy; got {sable_casts:?}"
        );
        assert!(
            sable_casts.contains(&AbilityId::SableVolley),
            "Sable should cast Volley on lined enemies; got {sable_casts:?}"
        );
        assert!(
            sable_casts.contains(&AbilityId::SableSnaringLine)
                && sable_casts.contains(&AbilityId::SablePiercingShot),
            "Sable should cast Snaring Line and Piercing Shot; got {sable_casts:?}"
        );

        // 3. Ione: Shield, Storm Zone, Ground Slow, Arcing Orb
        let ione_casts = collect_bot_casts_in_skirmish(
            HeroId::Ione,
            "tactics-ione",
            |game, bot_id| {
                let bot = game.hero_instance_mut(bot_id).unwrap();
                bot.position = Vec3::new(6.0, 1.0, -5.0);
                bot.health = bot.definition.health * 0.55;
                game.hero.position = Vec3::new(-2.0, 1.0, -5.0);
                let tide_mid = TeamRole::Mid.hero(Team::Tide);
                game.hero_instance_mut(tide_mid).unwrap().position = Vec3::new(-2.5, 1.0, -3.5);
            },
            60 * 10,
        );
        assert!(
            ione_casts.contains(&AbilityId::IoneShield),
            "Ione should cast Shield when hurt near enemies; got {ione_casts:?}"
        );
        assert!(
            ione_casts.contains(&AbilityId::IoneStormZone),
            "Ione should cast Storm Zone on clustered enemies; got {ione_casts:?}"
        );
        assert!(
            ione_casts.contains(&AbilityId::IoneGroundSlow)
                && ione_casts.contains(&AbilityId::IoneArcingOrb),
            "Ione should cast Ground Slow and Arcing Orb; got {ione_casts:?}"
        );

        // 4. Pip: Grand Opening (+ gust recast), Parcel Post (ally shield), Foldaway, Express Route
        let mut saw_pip_ally_shield = false;
        let mut saw_pip_gust = false;
        let seed = RandomSeed::parse("tactics-pip").unwrap();
        let mut pip_game = MatchState::arena_on_map_with_seed(
            [
                HeroId::Brann,
                HeroId::Sable,
                HeroId::Ione,
                HeroId::Pip,
                HeroId::Kestral,
            ],
            [
                HeroId::Pip,
                HeroId::Brann,
                HeroId::Ione,
                HeroId::Sable,
                HeroId::Kestral,
            ],
            test_arena(),
            ArenaTuning {
                starting_tickets: NonZeroU16::new(200).unwrap(),
                ..ArenaTuning::default()
            },
            seed.as_u64(),
        );
        let pip_id = TeamRole::Top.hero(Team::Gale);
        let ally_id = TeamRole::Jungler.hero(Team::Gale);
        pip_game.give_control_to_bot(pip_id);
        {
            let pip = pip_game.hero_instance_mut(pip_id).unwrap();
            pip.level = 6;
            pip.skill_points = 6;
            pip.position = Vec3::new(6.0, 1.0, -5.5);
        }
        {
            let ally = pip_game.hero_instance_mut(ally_id).unwrap();
            ally.position = Vec3::new(2.0, 1.0, -5.5);
            ally.health = ally.definition.health * 0.45;
        }
        pip_game.hero.position = Vec3::new(-3.0, 1.0, -5.5);
        pip_game.time = 4.0;
        let mut pip_casts = Vec::new();
        for _ in 0..60 * 12 {
            pip_game.tick(DT);
            if pip_game.hero_instance(ally_id).unwrap().shield_amount() > 0.0 {
                saw_pip_ally_shield = true;
            }
            for event in &pip_game.events {
                match *event {
                    SimEvent::CastEnded {
                        caster,
                        ability,
                        released: true,
                    } if caster == pip_id => {
                        if !pip_casts.contains(&ability) {
                            pip_casts.push(ability);
                        }
                    }
                    SimEvent::DeliveryZone(crate::DeliveryZoneTransition::GustStarted) => {
                        saw_pip_gust = true;
                    }
                    _ => {}
                }
            }
        }
        assert!(
            pip_casts.contains(&AbilityId::PipParcelPost) && saw_pip_ally_shield,
            "Pip should shield wounded ally with Parcel Post; casts={pip_casts:?}, shielded={saw_pip_ally_shield}"
        );
        assert!(
            pip_casts.contains(&AbilityId::PipGrandOpening) && saw_pip_gust,
            "Pip should plant Grand Opening and recast Gust; casts={pip_casts:?}, gust={saw_pip_gust}"
        );
        assert!(
            pip_casts.contains(&AbilityId::PipFoldaway),
            "Pip should deploy Foldaway screen; got {pip_casts:?}"
        );
        assert!(
            pip_casts.contains(&AbilityId::PipExpressRoute),
            "Pip should cast Express Route; got {pip_casts:?}"
        );

        // 5. Kestral: Cross-Cut (+ Wall-Spark), Belay Line, Leeward Vault, Tempest Mooring
        let mut saw_wall_spark = false;
        let kestral_seed = RandomSeed::parse("tactics-kestral").unwrap();
        let mut kestral_game = MatchState::arena_on_map_with_seed(
            [
                HeroId::Brann,
                HeroId::Sable,
                HeroId::Ione,
                HeroId::Pip,
                HeroId::Kestral,
            ],
            [
                HeroId::Kestral,
                HeroId::Brann,
                HeroId::Ione,
                HeroId::Sable,
                HeroId::Pip,
            ],
            test_arena(),
            ArenaTuning {
                starting_tickets: NonZeroU16::new(200).unwrap(),
                ..ArenaTuning::default()
            },
            kestral_seed.as_u64(),
        );
        let kestral_id = TeamRole::Top.hero(Team::Gale);
        kestral_game.give_control_to_bot(kestral_id);
        {
            let kestral = kestral_game.hero_instance_mut(kestral_id).unwrap();
            kestral.level = 6;
            kestral.skill_points = 6;
            kestral.position = Vec3::new(3.0, 1.0, 0.0);
        }
        let _ = kestral_game.add_pushable_wall(
            TerrainBox {
                center: [0.5, 1.0, 0.0],
                size: [1.0, 1.2, 2.0],
            },
            0.3,
        );
        kestral_game.hero.position = Vec3::new(-4.5, 1.0, 0.0);
        let tide_mid = TeamRole::Mid.hero(Team::Tide);
        kestral_game.hero_instance_mut(tide_mid).unwrap().position = Vec3::new(-4.0, 1.0, 1.8);
        kestral_game.time = 4.0;

        let mut kestral_casts = Vec::new();
        for _ in 0..60 * 12 {
            kestral_game.tick(DT);
            for event in &kestral_game.events {
                match *event {
                    SimEvent::CastEnded {
                        caster,
                        ability,
                        released: true,
                    } if caster == kestral_id => {
                        if !kestral_casts.contains(&ability) {
                            kestral_casts.push(ability);
                        }
                    }
                    SimEvent::Kestral(crate::KestralTransition::CrossCutWallSpark) => {
                        saw_wall_spark = true;
                    }
                    _ => {}
                }
            }
        }
        assert!(
            kestral_casts.contains(&AbilityId::KestralTempestMooring),
            "Kestral should plant Tempest Mooring; got {kestral_casts:?}"
        );
        assert!(
            kestral_casts.contains(&AbilityId::KestralCrossCut),
            "Kestral should cast Cross-Cut; got {kestral_casts:?}"
        );
        assert!(
            kestral_casts.contains(&AbilityId::KestralBelayLine)
                || kestral_casts.contains(&AbilityId::KestralLeewardVault),
            "Kestral should use Belay Line or Leeward Vault; got {kestral_casts:?}"
        );
        assert!(
            saw_wall_spark,
            "Kestral Cross-Cut near cover should trigger Wall-Spark; casts={kestral_casts:?}"
        );
    }
}
