use std::f32::consts::FRAC_PI_4;

use glam::{Quat, Vec3};

use crate::{
    AbilityId, AnchorState, CORE_RADIUS, Foe, Friend, HERO_CAPSULE_RADIUS, HeroInstanceId,
    HeroState, HorizontalCollider, MINION_MODEL_LIFT, Minion, Player, TOWER_RADIUS, Team, TeamRole,
    Terrain, Tower, TowerLine,
    modes::arena::BargeStatus,
    navigation::Navigator,
    physics::projectiles::{BASIC_BOLT_SPEED, BOLT_RADIUS, intercept, tracked_velocity},
};

#[derive(Debug)]
pub(crate) struct Bot {
    retreating: bool,
    opening_finished: bool,
    next_decision: f32,
    player_sample: Option<(HeroInstanceId, f32, Vec3)>,
    navigation: Navigator,
    bypass: Option<(Vec3, Vec3)>,
    #[allow(dead_code)]
    rng: crate::SimRng,
}

impl Default for Bot {
    fn default() -> Self {
        Self::with_seed(crate::RandomSeed::from_u64(0))
    }
}

impl Bot {
    pub(crate) fn with_seed(seed: crate::RandomSeed) -> Self {
        Self {
            retreating: false,
            opening_finished: false,
            next_decision: 0.0,
            player_sample: None,
            navigation: Navigator::default(),
            bypass: None,
            rng: seed.rng(),
        }
    }

    pub(crate) fn reset_on_respawn(&mut self) {
        self.retreating = false;
        self.opening_finished = false;
        self.next_decision = 0.0;
        self.player_sample = None;
        self.navigation = Navigator::default();
        self.bypass = None;
    }
}

pub(crate) enum Order {
    Move(Vec3),
    Shoot(Vec3),
    Cast(AbilityId, Vec3),
    Wait,
}

pub(crate) struct Field<'a> {
    pub minions: &'a [Minion],
    pub towers: &'a [Tower],
    pub barge: Option<BargeStatus>,
}

impl Bot {
    pub(crate) fn planned_points(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.navigation.planned_points()
    }

    pub(crate) fn decide(
        &mut self,
        time: f32,
        map: &Terrain,
        anchor: AnchorState,
        [bot, player]: [&HeroState; 2],
        Field {
            minions,
            towers,
            barge,
        }: Field<'_>,
    ) -> Order {
        let previous = self
            .player_sample
            .replace((player.instance, time, player.position))
            .filter(|(id, _, _)| *id == player.instance);
        let dt = previous.map_or(0.0, |(_, at, _)| time - at);
        if bot.health <= 0.0 || time < 4.0 {
            self.bypass = None;
            return Order::Wait;
        }
        let health = bot.health / bot.effective_stats().max_health;
        if health <= 0.3 {
            self.retreating = true;
        } else if health >= 0.7 {
            self.retreating = false;
        }
        if self.retreating {
            // Leave the lane entrance open for outgoing minions while healing.
            let home = if map.arena_site().is_some() {
                bot.spawn
            } else {
                core_approach(map, bot.team, FRAC_PI_4)
            };
            return self.walk_toward(map, anchor, bot, minions, home);
        }
        if map.arena_site().is_some() {
            return self.arena_order(time, map, [bot, player], minions, barge);
        }
        let shrine = Vec3::from_array(map.anchor().position) + Vec3::Y;
        self.opening_finished |= matches!(
            anchor,
            AnchorState::Scheduled { .. } | AnchorState::Open { .. }
        );
        let contest = matches!(
            anchor,
            AnchorState::Capturing { team, .. } if team != bot.team
        );
        let player_distance = bot.position.distance(player.position);
        if contest && bot.position.distance(shrine) > map.anchor().radius * 0.8 {
            return self.walk_toward(map, anchor, bot, minions, shrine);
        }

        let bridge =
            anchor.is_open() || map.on_bridge(bot.position) || map.on_bridge(player.position);
        let visible = |point: Vec3| {
            map.sphere_cast_in_match(
                bot.position.to_array(),
                point.to_array(),
                BOLT_RADIUS,
                bridge,
            )
            .is_none()
        };
        let secure_anchor = !self.opening_finished
            && matches!(anchor, AnchorState::Ready | AnchorState::Capturing { .. });
        let farm = minions
            .iter()
            .filter(|unit| {
                !secure_anchor
                    && unit.is_foe_of(bot.team())
                    && unit.health > 0.0
                    && bot.position.distance_squared(unit.position)
                        <= (bot.definition.attack_range - 1.0).powi(2)
                    && visible(unit.position + Vec3::Y * MINION_MODEL_LIFT)
            })
            .min_by(|a, b| {
                bot.position
                    .distance_squared(a.position)
                    .total_cmp(&bot.position.distance_squared(b.position))
            });
        let defending_team = bot.team.opponent();
        let middle_lane = map.lanes.get(map.lanes.len() / 2);
        let next_tower = towers
            .iter()
            .zip(&map.towers)
            .filter_map(|(tower, site)| {
                if tower.is_foe_of(defending_team) || tower.health <= 0.0 {
                    return None;
                }
                let priority = match tower.line {
                    TowerLine::CoreGuard => 3,
                    _ if site.lane.as_deref() != middle_lane.map(|lane| lane.id.as_str()) => {
                        return None;
                    }
                    TowerLine::Outer => 0,
                    TowerLine::Middle => 1,
                    TowerLine::Inner => 2,
                };
                Some((priority, tower.position))
            })
            .min_by(|(a, a_pos), (b, b_pos)| {
                a.cmp(b).then_with(|| {
                    bot.position
                        .distance_squared(*a_pos)
                        .total_cmp(&bot.position.distance_squared(*b_pos))
                })
            });
        let (siege, ground_height) = next_tower.map_or_else(
            || {
                (
                    map.core_position(defending_team) + Vec3::Y * CORE_RADIUS,
                    CORE_RADIUS,
                )
            },
            |(_, position)| (position, TOWER_RADIUS),
        );
        let attacking_base = next_tower.is_none_or(|(priority, _)| priority == 3);
        let siege_target = (!secure_anchor
            && bot.position.distance_squared(siege)
                <= (bot.definition.attack_range - 0.75).powi(2)
            && visible(siege))
        .then_some((siege, Vec3::ZERO));
        let target = (player.health > 0.0
            && (!attacking_base || player.attack_cooldown > 0.0)
            && player_distance <= 9.0
            && visible(player.position))
        .then(|| {
            let delta = previous.map_or(Vec3::ZERO, |(_, _, last)| player.position - last);
            (player.position, tracked_velocity(delta, dt))
        });
        let farm_target = farm.map(|unit| {
            let delta = unit.position - unit.previous_position();
            (
                unit.position + Vec3::Y * MINION_MODEL_LIFT,
                tracked_velocity(delta, dt),
            )
        });
        // Clear nearby minions before committing shots to a structure behind the wave.
        let siege_target = siege_target.filter(|_| {
            farm_target
                .is_none_or(|(point, _)| bot.position.distance_squared(point) > 9.0_f32.powi(2))
        });
        let target = target.or(siege_target);
        let farming = target.is_none() && farm_target.is_some();
        let target = target.or(farm_target);
        if let Some((point, velocity)) = target {
            if time >= self.next_decision && bot.attack_cooldown <= 0.0 {
                self.next_decision = time + if farming { 0.6 } else { 1.25 };
                let lead = intercept(
                    bot.position,
                    point,
                    velocity,
                    (bot.definition.attack_windup - dt).max(0.0),
                    BASIC_BOLT_SPEED,
                );
                let aim = if lead.distance_squared(bot.position)
                    <= bot.definition.attack_range.powi(2)
                    && visible(lead)
                {
                    lead
                } else {
                    point
                };
                return Order::Shoot(aim - bot.position);
            }
            return Order::Wait;
        }
        let destination = if secure_anchor {
            shrine
        } else if next_tower.is_none() {
            core_approach(map, defending_team, 0.0)
        } else {
            siege + Vec3::Y * (1.0 - ground_height)
        };
        self.walk_toward(map, anchor, bot, minions, destination)
    }

    fn walk_toward(
        &mut self,
        map: &Terrain,
        anchor: AnchorState,
        hero: &HeroState,
        minions: &[Minion],
        destination: Vec3,
    ) -> Order {
        let bridge = anchor.is_open();
        let heading = self
            .navigation
            .heading(map, hero.position, destination, bridge);
        if map.arena_site().is_some() {
            return Order::Move(heading);
        }
        if let Some((goal, point)) = self.bypass.take()
            && goal == destination
            && hero.position.distance_squared(point) > 0.3_f32.powi(2)
        {
            let offset = point - hero.position;
            if map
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
            minions
                .iter()
                .filter(|unit| unit.position.distance_squared(hero.position) <= 3.0_f32.powi(2))
                .filter_map(HorizontalCollider::collision_footprint)
        };
        let can_pass = |step: Vec3| nearby().all(|other| body.sweep(step, other).is_none());
        let probe: f32 = 1.35;
        if can_pass(direction * probe.min(heading.length())) {
            return Order::Move(heading);
        }
        // Leave the marching column when a body blocks the route ahead.
        for angle in [FRAC_PI_4, -FRAC_PI_4, 2.0 * FRAC_PI_4, -2.0 * FRAC_PI_4] {
            let step = Quat::from_rotation_y(angle) * direction * 2.0;
            let end = map.move_capsule(hero.position, step, false, bridge);
            if can_pass(step) && end.distance_squared(hero.position + step) <= 0.15_f32.powi(2) {
                self.bypass = Some((destination, end));
                return Order::Move(step);
            }
        }
        Order::Move(heading)
    }

    fn arena_order(
        &mut self,
        time: f32,
        map: &Terrain,
        [bot, opponent]: [&HeroState; 2],
        minions: &[Minion],
        barge: Option<BargeStatus>,
    ) -> Order {
        let site = map.arena_site().expect("Arena bot terrain");
        let home_gate = site.gate(bot.team);
        let away_gate = site.gate(bot.team.opponent());
        let forward = (away_gate - home_gate).normalize();
        let defense = minions
            .iter()
            .filter(|unit| unit.is_foe_of(bot.team()) && unit.health > 0.0)
            .filter(|unit| unit.position.distance_squared(home_gate) < 10.0_f32.powi(2))
            .min_by(|a, b| {
                a.position
                    .distance_squared(home_gate)
                    .total_cmp(&b.position.distance_squared(home_gate))
            });
        let visible = |point: Vec3| {
            (point - bot.position).length_squared() <= (bot.definition.attack_range - 0.25).powi(2)
                && map
                    .sphere_cast_in_match(
                        bot.position.to_array(),
                        point.to_array(),
                        BOLT_RADIUS,
                        false,
                    )
                    .is_none()
        };
        let role = bot
            .instance
            .team_role()
            .map_or(TeamRole::Mid, |(_, role)| role);
        let hostile_tow = match barge {
            Some(BargeStatus::UnderTow { team, position, .. }) if team != bot.team => {
                Some(Vec3::from_array(position))
            }
            _ => None,
        };
        let wave_target = minions
            .iter()
            .filter(|unit| unit.is_foe_of(bot.team()) && unit.health > 0.0)
            .filter(|unit| visible(unit.position + Vec3::Y * MINION_MODEL_LIFT))
            .min_by(|a, b| a.health.total_cmp(&b.health));
        let target = defense
            .map(|unit| unit.position + Vec3::Y * MINION_MODEL_LIFT)
            .filter(|point| visible(*point))
            .or_else(|| hostile_tow.filter(|point| visible(*point)))
            .or_else(|| {
                (opponent.health > 0.0 && visible(opponent.position)).then_some(opponent.position)
            })
            .or_else(|| wave_target.map(|unit| unit.position + Vec3::Y * MINION_MODEL_LIFT));
        if let Some(point) = target {
            if time < self.next_decision || bot.attack_cooldown > 0.0 {
                return Order::Wait;
            }
            self.next_decision = time + 0.8;
            let offensive = bot.abilities().find(|(ability, state)| {
                matches!(
                    ability.id,
                    AbilityId::BrannAnchorSweep
                        | AbilityId::SablePiercingShot
                        | AbilityId::IoneArcingOrb
                        | AbilityId::VesperTollingBolt
                ) && state.rank > 0
                    && state.cooldown <= 0.0
                    && bot.mana >= ability.mana
            });
            return offensive.map_or_else(
                || Order::Shoot(point - bot.position),
                |(ability, _)| Order::Cast(ability.id, point),
            );
        }

        let spread = (f32::from(role.number()) - 3.0) * 5.0;
        let escort = minions
            .iter()
            .filter(|unit| {
                unit.health > 0.0
                    && unit.is_friend_of(bot.team())
                    && unit.position.dot(forward) > -2.0
            })
            .max_by(|a, b| a.position.dot(forward).total_cmp(&b.position.dot(forward)));
        let destination = if let Some(threat) = defense {
            threat.position.with_y(1.0)
        } else if let Some(BargeStatus::UnderTow { position, team, .. }) = barge
            && matches!(role, TeamRole::Mid | TeamRole::Support)
        {
            let position = Vec3::from_array(position);
            if team == bot.team {
                position + Vec3::Z * spread
            } else {
                position
            }
        } else if matches!(barge, Some(BargeStatus::Available { .. }))
            && matches!(role, TeamRole::Mid | TeamRole::Support)
        {
            Vec3::from_array(site.tow_point) + Vec3::Y + Vec3::Z * spread
        } else if let Some(lead) = escort {
            (lead.position - forward * 1.6).with_y(1.0) + Vec3::Z * spread
        } else {
            Vec3::new(0.0, 1.0, spread)
        };
        Order::Move(
            self.navigation
                .heading(map, bot.position, destination, false),
        )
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
