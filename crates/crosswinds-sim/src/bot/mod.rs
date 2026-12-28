//! Multi-hero Bot AI engine combining [`RoleStrategy`] macro planning and [`HeroTactics`] micro combat.

pub mod role;
pub mod tactics;

use std::f32::consts::FRAC_PI_4;

use glam::{Quat, Vec3};

use crate::{
    AbilityId, AnchorState, CORE_RADIUS, CombatBody, DeliveryZone, Foe, Friend,
    HERO_CAPSULE_RADIUS, HeroInstanceId, HeroState, HorizontalCollider, MINION_MODEL_LIFT, Minion,
    PlacedZone, Player, PushableWall, RandomSeed, SeatMap, SimRng, StatusEffect, TOWER_RADIUS,
    Team, TeamRole, TempestMooring, Terrain, Tower, TowerLine, concealment_bushes,
    modes::arena::BargeStatus,
    navigation::Navigator,
    physics::projectiles::{BASIC_BOLT_SPEED, BOLT_RADIUS, OrbArc, intercept, tracked_velocity},
};

pub use role::{MacroGoal, RoleStrategy};
pub use tactics::{BotAim, CastPlan, HeroTactics, choose_rank_up};

/// Full 5v5 tactical snapshot passed to [`RoleStrategy`] and [`HeroTactics`].
pub struct BotContext<'a> {
    pub time: f32,
    pub dt: f32,
    pub map: &'a Terrain,
    pub self_id: HeroInstanceId,
    pub role: TeamRole,
    pub heroes: SeatMap<&'a HeroState>,
    pub hero_velocities: SeatMap<Vec3>,
    pub minions: &'a [Minion],
    pub towers: &'a [Tower],
    pub anchor: AnchorState,
    pub barge: Option<BargeStatus>,
    pub pushables: &'a [PushableWall],
    pub delivery_zones: &'a [DeliveryZone],
    pub tempest_moorings: &'a [TempestMooring],
    pub placed_zones: &'a [PlacedZone],
    pub rng: &'a mut SimRng,
}

impl<'a> BotContext<'a> {
    /// Returns this bot's own [`HeroState`].
    pub fn me(&self) -> &'a HeroState {
        self.heroes.get(self.self_id).copied().expect("bot seat")
    }

    /// Returns whether the current map uses Arena mode rules.
    pub fn is_arena(&self) -> bool {
        self.map.arena_site().is_some()
    }

    /// Returns whether the Storm Anchor shortcut bridge is currently open.
    pub fn bridge_open(&self) -> bool {
        self.anchor.is_open()
    }

    /// Number of hero seats on this bot's team (living or dead).
    pub fn team_seat_count(&self) -> usize {
        let team = self.me().team;
        self.heroes
            .values()
            .filter(|hero| hero.team == team)
            .count()
    }

    /// True for 1v1 Campaign duels (e.g. `MatchState::new` / `on_map`).
    pub fn is_solo_duel(&self) -> bool {
        !self.is_arena() && self.team_seat_count() <= 1
    }

    /// Returns whether `hero` is visible to this bot's team (respecting bush concealment).
    pub fn is_hero_visible(&self, hero: &HeroState) -> bool {
        hero_visible_to_team(self.map, &self.heroes, self.me().team, hero)
    }

    /// Living visible hostile heroes.
    pub fn visible_enemies(&self) -> impl Iterator<Item = &'a HeroState> + '_ {
        let team = self.me().team;
        self.heroes.values().copied().filter(move |hero| {
            hero.is_foe_of(team) && hero.is_alive() && self.is_hero_visible(hero)
        })
    }

    /// Living allied teammates (excluding self).
    pub fn allies(&self) -> impl Iterator<Item = &'a HeroState> + '_ {
        let team = self.me().team;
        let self_id = self.self_id;
        self.heroes.values().copied().filter(move |hero| {
            hero.instance != self_id && hero.is_friend_of(team) && hero.is_alive()
        })
    }

    /// All living heroes on this bot's team (including self).
    pub fn team_heroes(&self) -> impl Iterator<Item = &'a HeroState> + '_ {
        let team = self.me().team;
        self.heroes
            .values()
            .copied()
            .filter(move |hero| hero.is_friend_of(team) && hero.is_alive())
    }

    /// Tracked velocity for `id`, or `Vec3::ZERO` if unavailable.
    pub fn enemy_velocity(&self, id: HeroInstanceId) -> Vec3 {
        self.hero_velocities.get(id).copied().unwrap_or(Vec3::ZERO)
    }

    /// Nearest living visible hostile hero.
    pub fn nearest_visible_enemy(&self) -> Option<&'a HeroState> {
        let origin = self.me().position;
        self.visible_enemies().min_by(|a, b| {
            a.position
                .distance_squared(origin)
                .total_cmp(&b.position.distance_squared(origin))
        })
    }

    /// Living hostile minions.
    pub fn enemy_minions(&self) -> impl Iterator<Item = &'a Minion> + '_ {
        let team = self.me().team;
        self.minions
            .iter()
            .filter(move |unit| unit.is_foe_of(team) && unit.is_alive())
    }

    /// Living allied minions.
    pub fn allied_minions(&self) -> impl Iterator<Item = &'a Minion> + '_ {
        let team = self.me().team;
        self.minions
            .iter()
            .filter(move |unit| unit.is_friend_of(team) && unit.is_alive())
    }

    /// Line-of-sight check between `from` and `to`.
    pub fn has_line_of_sight(&self, from: Vec3, to: Vec3, radius: f32) -> bool {
        let bridge = self.bridge_open() || self.map.on_bridge(from) || self.map.on_bridge(to);
        self.map
            .sphere_cast_in_match(from.to_array(), to.to_array(), radius, bridge)
            .is_none()
    }

    /// Returns whether `ability` can be cast right now by this bot.
    pub fn ability_ready(&self, ability: AbilityId) -> bool {
        let me = self.me();
        if !me.is_alive() || me.ability_action.is_some() || me.pending_attack.is_some() {
            return false;
        }
        let Some((def, state)) = me.abilities().find(|(def, _)| def.id == ability) else {
            return false;
        };
        if state.rank == 0 {
            return false;
        }
        if ability == AbilityId::PipGrandOpening
            && self
                .own_delivery_zone()
                .is_some_and(DeliveryZone::gust_available)
        {
            return true;
        }
        state.cooldown <= 0.0 && me.mana >= def.mana
    }

    /// Validates a ground-targeted ability placement against the same rules as `casting.rs`.
    pub fn ground_target(&self, ability: AbilityId, aim: Vec3) -> Option<Vec3> {
        let me = self.me();
        let bridge = self.bridge_open();
        let center = self.map.ground_point(aim, bridge)?;
        let max_range = if ability == AbilityId::PipFoldaway {
            12.0
        } else {
            16.5
        };
        if center.distance_squared(me.position) > max_range * max_range {
            return None;
        }
        let clear = if ability == AbilityId::IoneArcingOrb {
            OrbArc::new(me.position, center).terrain_clear(self.map, bridge)
        } else {
            self.map
                .sphere_cast_in_match(
                    me.position.to_array(),
                    (center + Vec3::Y * 0.2).to_array(),
                    0.05,
                    bridge,
                )
                .is_none()
        };
        clear.then_some(center)
    }

    /// Pip's own active open folding screen, if deployed.
    pub fn own_folding_screen(&self) -> Option<&'a PushableWall> {
        self.pushables.iter().find(|wall| {
            wall.folding_screen()
                .is_some_and(|screen| screen.owner == self.self_id.0 && screen.is_solid())
        })
    }

    /// Pip's own active Grand Opening delivery banner, if deployed.
    pub fn own_delivery_zone(&self) -> Option<&'a DeliveryZone> {
        self.delivery_zones
            .iter()
            .find(|zone| zone.owner == self.self_id && zone.is_active())
    }

    /// Kestral's own active Tempest Mooring ring, if deployed.
    pub fn own_tempest_mooring(&self) -> Option<&'a TempestMooring> {
        self.tempest_moorings
            .iter()
            .find(|zone| zone.owner == self.self_id && zone.is_active())
    }

    /// Count of living visible hostile heroes within `radius` of `center`.
    pub fn nearby_enemy_hero_count(&self, center: Vec3, radius: f32) -> usize {
        let r2 = radius * radius;
        self.visible_enemies()
            .filter(|enemy| enemy.position.distance_squared(center) <= r2)
            .count()
    }

    /// Count of living hostile minions within `radius` of `center`.
    pub fn nearby_enemy_minion_count(&self, center: Vec3, radius: f32) -> usize {
        let r2 = radius * radius;
        self.enemy_minions()
            .filter(|unit| unit.position.distance_squared(center) <= r2)
            .count()
    }

    /// True if at least one living allied minion is currently inside `tower`'s range.
    pub fn has_ally_minions_under_tower(&self, tower: &Tower) -> bool {
        self.allied_minions()
            .any(|unit| tower.in_attack_range(unit.position))
    }

    /// True if `position` lies inside a living enemy tower's range with no allied minion wave tanking it.
    pub fn under_enemy_tower_without_wave(&self, position: Vec3) -> bool {
        let team = self.me().team;
        self.towers.iter().any(|tower| {
            tower.is_foe_of(team)
                && tower.is_alive()
                && tower.in_attack_range(position)
                && !self.has_ally_minions_under_tower(tower)
        })
    }

    /// Predicts an intercept point for a projectile launched from `me().position`.
    pub fn lead_target(&self, target_pos: Vec3, target_vel: Vec3, windup: f32, speed: f32) -> Vec3 {
        intercept(
            self.me().position,
            target_pos,
            target_vel,
            (windup - self.dt).max(0.0),
            speed,
        )
    }

    /// Safe retreat / recovery destination for this bot.
    pub fn home_position(&self) -> Vec3 {
        let me = self.me();
        if self.is_arena() {
            me.spawn
        } else {
            core_approach(self.map, me.team, FRAC_PI_4)
        }
    }

    /// Maps a canonical lane ID (`"high_road"`, `"stormway"`, `"low_docks"`) to an index in `map.lanes`.
    pub fn resolve_lane_index(&self, preferred: &str) -> Option<usize> {
        if self.map.lanes.is_empty() {
            return None;
        }
        if let Some(exact) = self.map.lanes.iter().position(|lane| lane.id == preferred) {
            return Some(exact);
        }
        let len = self.map.lanes.len();
        Some(match preferred {
            "high_road" => 0,
            "low_docks" => len - 1,
            _ => len / 2,
        })
    }
}

pub(crate) struct BotTickInput<'a> {
    pub time: f32,
    pub dt: f32,
    pub map: &'a Terrain,
    pub self_id: HeroInstanceId,
    pub role: TeamRole,
    pub heroes: SeatMap<&'a HeroState>,
    pub minions: &'a [Minion],
    pub towers: &'a [Tower],
    pub anchor: AnchorState,
    pub barge: Option<BargeStatus>,
    pub pushables: &'a [PushableWall],
    pub delivery_zones: &'a [DeliveryZone],
    pub tempest_moorings: &'a [TempestMooring],
    pub placed_zones: &'a [PlacedZone],
}

#[derive(Debug, Default)]
struct BotMemory {
    retreating: bool,
    opening_finished: bool,
    next_decision: f32,
    next_cast: f32,
    hero_samples: SeatMap<(f32, Vec3)>,
    navigation: Navigator,
    bypass: Option<(Vec3, Vec3)>,
}

#[derive(Debug)]
pub(crate) struct Bot {
    memory: BotMemory,
    rng: SimRng,
}

impl Default for Bot {
    fn default() -> Self {
        Self::with_seed(RandomSeed::from_u64(0))
    }
}

impl Bot {
    pub(crate) fn with_seed(seed: RandomSeed) -> Self {
        Self {
            memory: BotMemory::default(),
            rng: seed.rng(),
        }
    }

    pub(crate) fn reset_on_respawn(&mut self) {
        self.memory = BotMemory::default();
    }

    pub(crate) fn planned_points(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.memory.navigation.planned_points()
    }

    pub(crate) fn decide(&mut self, input: BotTickInput<'_>) -> Order {
        let Some(me) = input.heroes.get(input.self_id).copied() else {
            return Order::Wait;
        };
        // Track every living visible hero's velocity across ticks so intercept works under both
        // `MatchState::step` and `apply_command + tick` without leaking concealed bush movement.
        let mut hero_velocities = SeatMap::default();
        for (id, hero) in input.heroes.iter() {
            if !hero.is_alive() || !hero_visible_to_team(input.map, &input.heroes, me.team, hero) {
                self.memory.hero_samples.remove(id);
                continue;
            }
            let previous = self
                .memory
                .hero_samples
                .insert(id, (input.time, hero.position));
            if let Some((prev_time, prev_pos)) = previous {
                let sample_dt = input.time - prev_time;
                hero_velocities.insert(id, tracked_velocity(hero.position - prev_pos, sample_dt));
            }
        }

        if !me.is_alive() || input.time < 4.0 {
            self.memory.bypass = None;
            return Order::Wait;
        }
        if me.ability_action.is_some() || me.pending_attack.is_some() {
            return Order::Wait;
        }

        let mut ctx = BotContext {
            time: input.time,
            dt: input.dt,
            map: input.map,
            self_id: input.self_id,
            role: input.role,
            heroes: input.heroes,
            hero_velocities,
            minions: input.minions,
            towers: input.towers,
            anchor: input.anchor,
            barge: input.barge,
            pushables: input.pushables,
            delivery_zones: input.delivery_zones,
            tempest_moorings: input.tempest_moorings,
            placed_zones: input.placed_zones,
            rng: &mut self.rng,
        };

        let health_ratio = me.health / me.definition.health;
        if health_ratio <= 0.30 {
            self.memory.retreating = true;
        } else if health_ratio >= 0.70 {
            self.memory.retreating = false;
        }
        if self.memory.retreating {
            // Allow high-priority defensive/escape casts while retreating under immediate pursuit.
            if ctx.time >= self.memory.next_cast
                && let Some(plan) = me.definition.id.tactics().choose_cast(&ctx)
                && plan.utility_score >= 0.80
                && is_defensive_or_escape(plan.ability)
            {
                self.memory.next_cast = ctx.time + 0.55;
                self.memory.next_decision = ctx.time + 0.45;
                return Order::Cast(plan.ability, plan.aim);
            }
            let home = ctx.home_position();
            return self.memory.walk_toward(&ctx, home);
        }

        if ctx.is_arena() {
            return self.memory.decide_arena(&mut ctx);
        }

        self.memory.decide_campaign(&mut ctx)
    }
}

impl BotMemory {
    fn decide_campaign(&mut self, ctx: &mut BotContext<'_>) -> Order {
        let me = ctx.me();
        let tactics = me.definition.id.tactics();
        self.opening_finished |= matches!(
            ctx.anchor,
            AnchorState::Scheduled { .. } | AnchorState::Open { .. }
        );

        let mut goal = ctx.role.strategy().choose_goal(ctx);
        // Solo 1v1 duel bots secure the opening anchor before pushing Stormway.
        if ctx.is_solo_duel()
            && !self.opening_finished
            && ctx.map.anchor_site().is_some()
            && matches!(
                ctx.anchor,
                AnchorState::Ready | AnchorState::Capturing { .. }
            )
        {
            goal = MacroGoal::ContestAnchor;
        }

        let shrine = ctx
            .map
            .anchor_site()
            .map(|site| Vec3::from_array(site.position) + Vec3::Y);
        let secure_anchor = matches!(goal, MacroGoal::ContestAnchor)
            && shrine.is_some_and(|s| {
                let radius = ctx.map.anchor().radius;
                me.position.distance(s) > radius * 0.8
            });

        // If contesting/securing the anchor and no enemy hero is right on top of us, walk there directly.
        if secure_anchor {
            let immediate_enemy = ctx
                .nearest_visible_enemy()
                .is_some_and(|e| e.position.distance_squared(me.position) <= 9.0 * 9.0);
            if !immediate_enemy && let Some(shrine) = shrine {
                return self.walk_toward(ctx, shrine);
            }
        }

        // Minion-aggro awareness: if taking heavy minion aggro while hurt and trading, step back.
        let health_ratio = me.health / me.definition.health;
        if ctx.nearby_enemy_minion_count(me.position, 4.5) >= 3
            && health_ratio < 0.58
            && ctx
                .nearest_visible_enemy()
                .is_some_and(|e| e.health / e.definition.health > health_ratio + 0.15)
        {
            let home = ctx.home_position();
            return self.walk_toward(ctx, home);
        }

        // Per-hero tactical ability cast evaluation.
        if ctx.time >= self.next_cast
            && ctx.time >= self.next_decision
            && let Some(plan) = tactics.choose_cast(ctx)
        {
            let min_score = if secure_anchor { 0.78 } else { 0.55 };
            if plan.utility_score >= min_score {
                let jitter = ctx.rng.next_f32() * 0.18;
                self.next_cast = ctx.time + 0.55 + jitter;
                self.next_decision = ctx.time + 0.45 + jitter * 0.5;
                return Order::Cast(plan.ability, plan.aim);
            }
        }

        // Select lane for siege / tower progression.
        let lane_id = match goal {
            MacroGoal::PushLane { lane_id } | MacroGoal::RoamGank { lane_id, .. } => lane_id,
            _ if ctx.is_solo_duel() => "stormway",
            _ => ctx.role.strategy().assigned_lane().unwrap_or("stormway"),
        };
        let next_tower = next_enemy_tower_in_lane(ctx, lane_id);
        let defending_team = me.team.opponent();
        let (siege, ground_height) = next_tower.map_or_else(
            || {
                (
                    ctx.map.core_position(defending_team) + Vec3::Y * CORE_RADIUS,
                    CORE_RADIUS,
                )
            },
            |(_, tower)| (tower.position, TOWER_RADIUS),
        );
        let attacking_base = next_tower.is_none_or(|(priority, _)| priority == 3);

        // Combat targets: visible enemy hero, enemy minions, enemy tower/core.
        let engage_range = me
            .definition
            .attack_range
            .min(if tactics.preferred_range() <= 4.0 {
                me.definition.attack_range
            } else {
                13.5
            });
        let enemy_hero = ctx
            .visible_enemies()
            .filter(|enemy| {
                let dist = enemy.position.distance(me.position);
                dist <= engage_range
                    && (!attacking_base || enemy.attack_cooldown > 0.0 || dist <= 9.0)
                    && ctx.has_line_of_sight(me.position, enemy.position, BOLT_RADIUS)
            })
            .min_by(|a, b| {
                let a_score =
                    a.position.distance(me.position) + (a.health / a.definition.health) * 4.0;
                let b_score =
                    b.position.distance(me.position) + (b.health / b.definition.health) * 4.0;
                a_score.total_cmp(&b_score)
            });

        let farm_minion = (!secure_anchor)
            .then(|| {
                ctx.enemy_minions()
                    .filter(|unit| {
                        let lift = unit.position + Vec3::Y * MINION_MODEL_LIFT;
                        me.position.distance_squared(unit.position)
                            <= (me.definition.attack_range - 0.5).max(1.8).powi(2)
                            && ctx.has_line_of_sight(me.position, lift, BOLT_RADIUS)
                    })
                    .min_by(|a, b| {
                        me.position
                            .distance_squared(a.position)
                            .total_cmp(&me.position.distance_squared(b.position))
                    })
            })
            .flatten();

        let siege_target = (!secure_anchor
            && me.position.distance_squared(siege)
                <= (me.definition.attack_range - 0.75).max(2.0).powi(2)
            && ctx.has_line_of_sight(me.position, siege, BOLT_RADIUS))
        .then_some((siege, Vec3::ZERO));

        let hero_target = enemy_hero.map(|enemy| {
            let vel = ctx.enemy_velocity(enemy.instance);
            (enemy.position, vel)
        });
        let farm_target = farm_minion.map(|unit| {
            let vel = tracked_velocity(unit.position - unit.previous_position(), ctx.dt);
            (unit.position + Vec3::Y * MINION_MODEL_LIFT, vel)
        });

        // Clear close minions before committing shots to a structure behind the wave.
        let siege_target = siege_target.filter(|_| {
            farm_target
                .is_none_or(|(point, _)| me.position.distance_squared(point) > 9.0_f32.powi(2))
        });

        let primary_target = hero_target.or(siege_target);
        let farming = primary_target.is_none() && farm_target.is_some();
        let combat_target = primary_target.or(farm_target);

        if let Some((point, velocity)) = combat_target {
            if ctx.time >= self.next_decision && me.attack_cooldown <= 0.0 {
                let jitter = ctx.rng.next_f32() * 0.14;
                self.next_decision = ctx.time + if farming { 0.55 } else { 0.95 } + jitter;
                let lead = ctx.lead_target(
                    point,
                    velocity,
                    me.definition.attack_windup,
                    BASIC_BOLT_SPEED,
                );
                let aim = if lead.distance_squared(me.position)
                    <= me.definition.attack_range.powi(2)
                    && ctx.has_line_of_sight(me.position, lead, BOLT_RADIUS)
                {
                    lead
                } else {
                    point
                };
                return Order::Shoot(aim - me.position);
            }
            // Between attacks, ranged heroes gently kite back if an enemy hero closes too tightly.
            if let Some(enemy) = enemy_hero
                && tactics.preferred_range() > 5.0
                && enemy.position.distance(me.position) < tactics.preferred_range() * 0.52
                && let Some(away) = (me.position - enemy.position).with_y(0.0).try_normalize()
            {
                let step = away * 2.0;
                let dest = ctx
                    .map
                    .move_capsule(me.position, step, false, ctx.bridge_open());
                if dest.distance_squared(me.position) > 0.25 {
                    return Order::Move(dest - me.position);
                }
            }
            return Order::Wait;
        }

        // Melee heroes close into attack range on nearby visible enemies (when safe from tower).
        if tactics.preferred_range() <= 4.5
            && let Some(enemy) = ctx.nearest_visible_enemy()
            && enemy.position.distance_squared(me.position) <= 13.0 * 13.0
            && !ctx.under_enemy_tower_without_wave(enemy.position)
        {
            return self.walk_toward(ctx, enemy.position);
        }

        // Navigation destination based on MacroGoal.
        let destination = match goal {
            MacroGoal::ContestAnchor => shrine.unwrap_or(siege),
            MacroGoal::DefendCore => {
                let core = ctx.map.core_position(me.team);
                ctx.visible_enemies()
                    .filter(|e| e.position.distance_squared(core) <= 36.0 * 36.0)
                    .min_by(|a, b| {
                        a.position
                            .distance_squared(core)
                            .total_cmp(&b.position.distance_squared(core))
                    })
                    .map(|e| e.position)
                    .or_else(|| {
                        ctx.enemy_minions()
                            .filter(|u| u.position.distance_squared(core) <= 30.0 * 30.0)
                            .min_by(|a, b| {
                                a.position
                                    .distance_squared(core)
                                    .total_cmp(&b.position.distance_squared(core))
                            })
                            .map(|u| u.position.with_y(u.position.y + 0.5))
                    })
                    .unwrap_or_else(|| core_approach(ctx.map, me.team, 0.0))
            }
            MacroGoal::DefendTower { position } => position + Vec3::Y * (1.0 - TOWER_RADIUS),
            MacroGoal::RoamGank { target, .. } => target,
            MacroGoal::EscortAlly { ally } => {
                if let Some(teammate) = ctx.heroes.get(ally).copied().filter(|h| h.is_alive()) {
                    let offset_dir = (ctx.map.core_position(me.team) - teammate.position)
                        .with_y(0.0)
                        .normalize_or(Vec3::NEG_X);
                    let side = offset_dir.cross(Vec3::Y).normalize_or(Vec3::Z);
                    teammate.position + offset_dir * 2.5 + side * 1.4
                } else {
                    lane_advance_destination(ctx, lane_id, next_tower, siege, ground_height)
                }
            }
            MacroGoal::RetreatHome => ctx.home_position(),
            MacroGoal::PushLane { lane_id } => {
                lane_advance_destination(ctx, lane_id, next_tower, siege, ground_height)
            }
            MacroGoal::ContestBarge => siege + Vec3::Y * (1.0 - ground_height),
        };

        // Tower-aggro awareness for melee bots: wait briefly outside tower range if an allied
        // minion wave is marching up right behind us and not yet inside tower range.
        if tactics.preferred_range() <= 4.5
            && let Some((_, tower)) = next_tower
            && !ctx.has_ally_minions_under_tower(tower)
            && tower.health > 80.0
            && me.position.distance(tower.position) <= tower.attack_range() + 3.0
        {
            let wave_approaching = ctx.allied_minions().any(|unit| {
                let d = unit.position.distance(tower.position);
                d > tower.attack_range() && d <= tower.attack_range() + 18.0
            });
            if wave_approaching {
                let stand_dir = (me.position - tower.position)
                    .with_y(0.0)
                    .normalize_or(Vec3::X);
                let hold_point = tower.position + stand_dir * (tower.attack_range() + 1.8);
                if me.position.distance_squared(hold_point) > 1.5 * 1.5 {
                    return self.walk_toward(ctx, hold_point.with_y(me.position.y));
                }
                return Order::Wait;
            }
        }

        self.walk_toward(ctx, destination)
    }

    fn decide_arena(&mut self, ctx: &mut BotContext<'_>) -> Order {
        let me = ctx.me();
        let tactics = me.definition.id.tactics();
        let site = ctx.map.arena_site().expect("Arena bot terrain");
        let home_gate = site.gate(me.team);
        let away_gate = site.gate(me.team.opponent());
        let forward = (away_gate - home_gate).normalize();
        let goal = ctx.role.strategy().choose_goal(ctx);

        // Per-hero tactical ability cast evaluation in Arena.
        if ctx.time >= self.next_cast
            && ctx.time >= self.next_decision
            && let Some(plan) = tactics.choose_cast(ctx)
            && plan.utility_score >= 0.58
        {
            let jitter = ctx.rng.next_f32() * 0.16;
            self.next_cast = ctx.time + 0.55 + jitter;
            self.next_decision = ctx.time + 0.45 + jitter * 0.5;
            return Order::Cast(plan.ability, plan.aim);
        }

        let defense = ctx
            .enemy_minions()
            .filter(|unit| unit.position.distance_squared(home_gate) < 12.0 * 12.0)
            .min_by(|a, b| {
                a.position
                    .distance_squared(home_gate)
                    .total_cmp(&b.position.distance_squared(home_gate))
            });
        let visible_in_range = |point: Vec3| {
            (point - me.position).length_squared()
                <= (me.definition.attack_range - 0.25).max(1.8).powi(2)
                && ctx.has_line_of_sight(me.position, point, BOLT_RADIUS)
        };
        let hostile_tow = match ctx.barge {
            Some(BargeStatus::UnderTow { team, position, .. }) if team != me.team => {
                Some(Vec3::from_array(position))
            }
            _ => None,
        };
        let enemy_hero = ctx
            .visible_enemies()
            .filter(|enemy| visible_in_range(enemy.position))
            .min_by(|a, b| {
                a.position
                    .distance_squared(me.position)
                    .total_cmp(&b.position.distance_squared(me.position))
            });
        let wave_target = ctx
            .enemy_minions()
            .filter(|unit| visible_in_range(unit.position + Vec3::Y * MINION_MODEL_LIFT))
            .min_by(|a, b| a.health.total_cmp(&b.health));

        let target = defense
            .map(|unit| (unit.position + Vec3::Y * MINION_MODEL_LIFT, Vec3::ZERO))
            .filter(|(point, _)| visible_in_range(*point))
            .or_else(|| {
                hostile_tow
                    .filter(|point| visible_in_range(*point))
                    .map(|p| (p, Vec3::ZERO))
            })
            .or_else(|| enemy_hero.map(|e| (e.position, ctx.enemy_velocity(e.instance))))
            .or_else(|| {
                wave_target.map(|unit| (unit.position + Vec3::Y * MINION_MODEL_LIFT, Vec3::ZERO))
            });

        if let Some((point, vel)) = target {
            if ctx.time >= self.next_decision && me.attack_cooldown <= 0.0 {
                let lead =
                    ctx.lead_target(point, vel, me.definition.attack_windup, BASIC_BOLT_SPEED);
                let aim = if visible_in_range(lead) { lead } else { point };
                let jitter = ctx.rng.next_f32() * 0.14;
                self.next_decision = ctx.time + 0.70 + jitter;
                return Order::Shoot(aim - me.position);
            }
            if let Some(enemy) = enemy_hero
                && tactics.preferred_range() > 5.0
                && enemy.position.distance(me.position) < tactics.preferred_range() * 0.50
                && let Some(away) = (me.position - enemy.position).with_y(0.0).try_normalize()
            {
                let dest = ctx.map.move_capsule(me.position, away * 2.0, false, false);
                if dest.distance_squared(me.position) > 0.25 {
                    return Order::Move(dest - me.position);
                }
            }
            return Order::Wait;
        }

        // Melee heroes close in on visible Arena enemies within skirmish range.
        if tactics.preferred_range() <= 4.5
            && let Some(enemy) = ctx.nearest_visible_enemy()
            && enemy.position.distance_squared(me.position) <= 14.0 * 14.0
        {
            return Order::Move(self.navigation.heading(
                ctx.map,
                me.position,
                enemy.position.with_y(1.0),
                false,
            ));
        }

        let spread = (f32::from(ctx.role.number()) - 3.0) * 5.0;
        let escort = ctx
            .allied_minions()
            .filter(|unit| unit.position.dot(forward) > -2.0)
            .max_by(|a, b| a.position.dot(forward).total_cmp(&b.position.dot(forward)));

        let destination = match goal {
            MacroGoal::DefendCore => defense
                .map(|threat| threat.position.with_y(1.0))
                .unwrap_or_else(|| home_gate.with_y(1.0)),
            MacroGoal::ContestBarge => match ctx.barge {
                Some(BargeStatus::UnderTow { position, team, .. }) => {
                    let pos = Vec3::from_array(position);
                    if team == me.team {
                        pos + Vec3::Z * spread
                    } else {
                        pos
                    }
                }
                Some(BargeStatus::Available { .. }) => {
                    Vec3::from_array(site.tow_point) + Vec3::Y + Vec3::Z * spread
                }
                _ => Vec3::new(0.0, 1.0, spread),
            },
            MacroGoal::EscortAlly { ally } => ctx
                .heroes
                .get(ally)
                .copied()
                .filter(|h| h.is_alive())
                .map(|h| (h.position - forward * 2.0 + Vec3::Z * 1.5).with_y(1.0))
                .unwrap_or_else(|| Vec3::new(0.0, 1.0, spread)),
            _ => {
                if let Some(lead) = escort {
                    (lead.position - forward * 1.6).with_y(1.0) + Vec3::Z * spread
                } else {
                    Vec3::new(0.0, 1.0, spread)
                }
            }
        };

        Order::Move(
            self.navigation
                .heading(ctx.map, me.position, destination, false),
        )
    }

    fn walk_toward(&mut self, ctx: &BotContext<'_>, destination: Vec3) -> Order {
        let hero = ctx.me();
        let bridge = ctx.bridge_open();
        let heading = self
            .navigation
            .heading(ctx.map, hero.position, destination, bridge);
        if ctx.is_arena() {
            return Order::Move(heading);
        }
        if let Some((goal, point)) = self.bypass.take()
            && goal == destination
            && hero.position.distance_squared(point) > 0.3_f32.powi(2)
        {
            let offset = point - hero.position;
            if ctx
                .map
                .move_capsule(hero.position, offset, false, bridge)
                .distance_squared(point)
                <= 0.15_f32.powi(2)
            {
                self.bypass = Some((goal, point));
                return Order::Move(offset);
            }
        }
        let Some(direction) = heading.with_y(0.0).try_normalize() else {
            return Order::Wait;
        };
        let body = hero.collision_footprint().expect("living bot");
        let nearby = || {
            ctx.minions
                .iter()
                .filter(|unit| unit.position.distance_squared(hero.position) <= 3.0_f32.powi(2))
                .filter_map(HorizontalCollider::collision_footprint)
                .chain(
                    ctx.heroes
                        .values()
                        .filter(|other| {
                            other.instance != hero.instance
                                && other.is_alive()
                                && other.position.distance_squared(hero.position) <= 2.5_f32.powi(2)
                        })
                        .filter_map(|other| other.collision_footprint()),
                )
        };
        let can_pass = |step: Vec3| nearby().all(|other| body.sweep(step, other).is_none());
        let probe: f32 = 1.35;
        if can_pass(direction * probe.min(heading.length())) {
            return Order::Move(heading);
        }
        // Leave the marching column when a body blocks the route ahead.
        for angle in [FRAC_PI_4, -FRAC_PI_4, 2.0 * FRAC_PI_4, -2.0 * FRAC_PI_4] {
            let step = Quat::from_rotation_y(angle) * direction * 2.0;
            let end = ctx.map.move_capsule(hero.position, step, false, bridge);
            if can_pass(step) && end.distance_squared(hero.position + step) <= 0.15_f32.powi(2) {
                self.bypass = Some((destination, end));
                return Order::Move(step);
            }
        }
        Order::Move(heading)
    }
}

pub(crate) enum Order {
    Move(Vec3),
    Shoot(Vec3),
    Cast(AbilityId, BotAim),
    Wait,
}

fn hero_visible_to_team(
    map: &Terrain,
    heroes: &SeatMap<&HeroState>,
    team: Team,
    hero: &HeroState,
) -> bool {
    const SCOUT_RANGE: f32 = 24.0;
    if hero.hidden_from_viewer {
        return false;
    }
    if hero.is_friend_of(team)
        || hero.statuses.iter().any(|status| {
            matches!(
                status,
                StatusEffect::Revealed { to, remaining } if *to == team && *remaining > 0.0
            )
        })
    {
        return true;
    }
    let Some(bush) = concealment_bushes(map).find(|bush| bush.contains(hero.position)) else {
        return true;
    };
    heroes.values().copied().any(|ally| {
        ally.is_friend_of(team)
            && ally.is_alive()
            && ally.position.distance_squared(hero.position) <= SCOUT_RANGE * SCOUT_RANGE
            && bush.contains(ally.position)
    })
}

fn is_defensive_or_escape(ability: AbilityId) -> bool {
    matches!(
        ability,
        AbilityId::BrannGuardStance
            | AbilityId::BrannShoulderCharge
            | AbilityId::IoneShield
            | AbilityId::SableSidestep
            | AbilityId::PipExpressRoute
            | AbilityId::KestralLeewardVault
            | AbilityId::KestralBelayLine
    )
}

fn next_enemy_tower_in_lane<'a>(ctx: &BotContext<'a>, lane_id: &str) -> Option<(u8, &'a Tower)> {
    let me = ctx.me();
    let defending_team = me.team.opponent();
    let lane_index = ctx.resolve_lane_index(lane_id);
    let actual_lane = lane_index.and_then(|idx| ctx.map.lanes.get(idx).map(|l| l.id.as_str()));
    ctx.towers
        .iter()
        .zip(&ctx.map.towers)
        .filter_map(|(tower, site)| {
            if tower.is_foe_of(defending_team) || !tower.is_alive() {
                return None;
            }
            let priority = match tower.line {
                TowerLine::CoreGuard => 3,
                _ if site.lane.as_deref() != actual_lane => return None,
                TowerLine::Outer => 0,
                TowerLine::Middle => 1,
                TowerLine::Inner => 2,
            };
            Some((priority, tower))
        })
        .min_by(|(a, a_tower), (b, b_tower)| {
            a.cmp(b).then_with(|| {
                me.position
                    .distance_squared(a_tower.position)
                    .total_cmp(&me.position.distance_squared(b_tower.position))
            })
        })
}

/// Computes the next navigation waypoint along `lane_id` so side-lane bots (High Road, Low Docks)
/// walk down their assigned lane rather than shortcutting through Stormway.
fn lane_advance_destination(
    ctx: &BotContext<'_>,
    lane_id: &str,
    next_tower: Option<(u8, &Tower)>,
    siege: Vec3,
    ground_height: f32,
) -> Vec3 {
    let me = ctx.me();
    let defending_team = me.team.opponent();
    let final_target = if next_tower.is_none() {
        core_approach(ctx.map, defending_team, 0.0)
    } else {
        siege + Vec3::Y * (1.0 - ground_height)
    };

    // For short maps (like combat_arena) or when already attacking base CoreGuard/Core,
    // head straight to the siege target.
    if next_tower.is_none_or(|(priority, _)| priority == 3) {
        return final_target;
    }
    let Some(lane_index) = ctx.resolve_lane_index(lane_id) else {
        return final_target;
    };
    let lane = &ctx.map.lanes[lane_index];
    if lane.waypoints.len() <= 2 {
        return final_target;
    }

    // Ordered lane waypoints from our team's side toward the enemy side.
    let waypoints: Vec<Vec3> = if me.team == Team::Tide {
        lane.waypoints
            .iter()
            .map(|p| Vec3::from_array(*p) + Vec3::Y)
            .collect()
    } else {
        lane.waypoints
            .iter()
            .rev()
            .map(|p| Vec3::from_array(*p) + Vec3::Y)
            .collect()
    };

    // Determine which waypoint index corresponds to the next enemy tower.
    let tower_wp_idx = waypoints
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            a.distance_squared(final_target)
                .total_cmp(&b.distance_squared(final_target))
        })
        .map_or(waypoints.len() - 1, |(idx, _)| idx);

    // Project the bot onto the lane polyline up to `tower_wp_idx` so it never turns back
    // midway along a long causeway segment between two waypoints.
    if tower_wp_idx == 0 {
        return final_target;
    }
    let mut best_seg = 0usize;
    let mut best_d2 = f32::INFINITY;
    let mut best_proj = waypoints[0];
    for i in 0..tower_wp_idx {
        let a = waypoints[i];
        let b = waypoints[i + 1];
        let ab = b - a;
        let len_sq = ab.length_squared();
        let t = if len_sq > 0.0001 {
            ((me.position - a).dot(ab) / len_sq).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let proj = a + ab * t;
        let d2 = me.position.distance_squared(proj);
        if d2 < best_d2 {
            best_d2 = d2;
            best_seg = i;
            best_proj = proj;
        }
    }

    // If off-lane (e.g. leaving base or returning from the Storm Anchor), rejoin the lane first.
    if best_d2 > 20.0 * 20.0 {
        let entry = waypoints[..=tower_wp_idx]
            .iter()
            .copied()
            .min_by(|a, b| {
                a.distance_squared(best_proj)
                    .total_cmp(&b.distance_squared(best_proj))
            })
            .unwrap_or(waypoints[0]);
        return entry;
    }

    // Advance toward the next waypoint ahead along the lane until reaching the target enemy tower.
    let mut next_idx = best_seg + 1;
    if next_idx < tower_wp_idx && me.position.distance_squared(waypoints[next_idx]) <= 8.0 * 8.0 {
        next_idx += 1;
    }
    if next_idx < tower_wp_idx {
        waypoints[next_idx]
    } else {
        final_target
    }
}

fn core_approach(map: &Terrain, team: Team, angle: f32) -> Vec3 {
    let core = map.core_position(team);
    let entrance = map
        .lanes
        .get(map.lanes.len() / 2)
        .and_then(|lane| match team {
            Team::Tide => lane.waypoints.first(),
            Team::Gale => lane.waypoints.last(),
        })
        .map(|point| Vec3::from_array(*point))
        .unwrap_or_else(|| map.hero_spawn(team));
    let outward = Quat::from_rotation_y(angle) * (entrance - core).with_y(0.0).normalize_or_zero();
    // The healing radius extends beyond the pedestal and the widest hero.
    core + Vec3::Y + outward * (CORE_RADIUS + HERO_CAPSULE_RADIUS + 0.05)
}
