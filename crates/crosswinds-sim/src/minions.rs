use std::collections::HashMap;

use glam::{IVec2, Vec3, Vec3Swizzles};

use crate::{
    CollisionFootprint, CombatBody, Combatant, Damage, HeroInstanceId, HeroState,
    HorizontalCollider, Hurtbox, SimEvent, Team, Terrain, Tower, TowerLine,
    collision::GroundedBody, locomotion::BodyInteraction,
};

const WAVE_INTERVAL: f32 = 12.0;
const ARENA_SPAWN_SPACING: f32 = 0.75;
const ROW_DELAY: f32 = 1.0;
const FORMATION_RUNOUT: f32 = 11.0;
const ROW_WIDTH: u8 = 3;
const COLUMN_SPACING: f32 = 1.18;
const RANGED_RETREAT_DISTANCE: f32 = 2.65;
const RANGED_STANDOFF: f32 = 3.25;
const MARCH_SPACING: f32 = MINION_RADIUS * 2.0 + 0.10;
const WAVE_ENGAGEMENT_RANGE: f32 = 5.2;
const MINION_SPEED: f32 = 2.7;

const ATTACK_WINDUP: f32 = 0.21;
const ATTACK_CADENCE: f32 = 0.80;
const AGGRO_RANGE: f32 = 7.5;
const DEFEND_RANGE: f32 = 9.0;
const AGGRO_LEASH: f32 = 6.0;
const AGGRO_SECONDS: f32 = 5.0;
const LOST_SIGHT_GRACE: f32 = 0.45;
const CHASE_FOOTING_TOLERANCE: f32 = 0.24;
pub const MINION_RADIUS: f32 = 0.45;
pub const CORE_RADIUS: f32 = 1.15;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub enum MinionKind {
    Melee,
    Mage,
    Archer,
}

impl MinionKind {
    fn reach(self) -> f32 {
        match self {
            Self::Melee => 1.2,
            Self::Mage | Self::Archer => 4.8,
        }
    }

    fn damage_multiplier(self) -> f32 {
        match self {
            Self::Melee => 1.25,
            Self::Mage => 1.0,
            Self::Archer => 0.85,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct WaveSlot {
    kind: MinionKind,
    column: f32,
}

impl WaveSlot {
    fn new(index: u8, mage_majority: bool) -> Self {
        let kind = match index % 6 {
            0..=2 => MinionKind::Melee,
            3 => MinionKind::Mage,
            4 => MinionKind::Archer,
            _ if mage_majority => MinionKind::Mage,
            _ => MinionKind::Archer,
        };
        let column = [0.0, -COLUMN_SPACING, COLUMN_SPACING][usize::from(index % ROW_WIDTH)];
        Self { kind, column }
    }
}

/// Pick among the nearest target and up to four farther targets. Unavailable
/// alternatives give their probability back to the nearest target.
fn target_rank(roll: u32, count: usize) -> usize {
    let rank = match roll {
        0..=71 => 0,
        72..=85 => 1,
        86..=93 => 2,
        94..=97 => 3,
        _ => 4,
    };
    if rank < count { rank } else { 0 }
}

fn target_roll(id: u32, strike: u32) -> u32 {
    let mut value = id.wrapping_add(strike.wrapping_mul(0x9e37_79b9));
    value = (value ^ (value >> 16)).wrapping_mul(0x7feb_352d);
    value = (value ^ (value >> 15)).wrapping_mul(0x846c_a68b);
    (value ^ (value >> 16)) % 100
}

#[derive(Debug)]
pub struct Minion {
    pub(crate) id: u32,
    pub(crate) slow_remaining: f32,
    pub position: Vec3,
    pub facing: Vec3,
    pub team: Team,
    pub health: f32,
    pub kind: MinionKind,
    column: f32,
    strike_count: u32,
    previous: Vec3,
    previous_facing: Vec3,
    lane: usize,
    waypoint: usize,
    march_destination: Option<(usize, Vec3)>,
    attack_cooldown: f32,
    attack: Option<(WaveTarget, f32)>,
    replica_pose: Option<f32>,
    focus: Option<HeroFocus>,
    rally: Option<Vec3>,
}

impl Minion {
    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn previous_position(&self) -> Vec3 {
        self.previous
    }

    pub fn previous_facing(&self) -> Vec3 {
        self.previous_facing
    }

    /// Negative while drawing back, one at release, zero at rest.
    pub fn attack_pose(&self, seconds_before_tick: f32) -> f32 {
        if let Some(pose) = self.replica_pose {
            return pose;
        }
        if self.attack_cooldown <= 0.0 {
            return 0.0;
        }
        let elapsed = (ATTACK_CADENCE - self.attack_cooldown - seconds_before_tick).max(0.0);
        if elapsed < ATTACK_WINDUP {
            let phase = elapsed / ATTACK_WINDUP;
            let load = (phase / 0.55).min(1.0);
            let strike = ((phase - 0.55) / 0.45).max(0.0);
            -0.55 * load * load * (3.0 - 2.0 * load) + 1.55 * strike.powi(2)
        } else {
            (1.0 - (elapsed - ATTACK_WINDUP) / 0.25).max(0.0).powi(2)
        }
    }

    pub(crate) fn replica(frame: crate::presentation::MinionView) -> Self {
        Self {
            id: frame.id,
            slow_remaining: if frame.slowed { 1.0 } else { 0.0 },
            position: frame.position,
            previous: frame.previous,
            facing: frame.facing,
            previous_facing: frame.facing,
            team: frame.team,
            health: frame.health,
            kind: frame.kind,
            column: 0.0,
            strike_count: 0,
            lane: 0,
            waypoint: 0,
            march_destination: None,
            attack_cooldown: 0.0,
            attack: None,
            replica_pose: Some(frame.pose),
            focus: None,
            rally: None,
        }
    }

    pub fn focused_hero(&self) -> Option<Team> {
        self.focus.map(|focus| focus.team)
    }

    pub fn is_slowed(&self) -> bool {
        self.slow_remaining > 0.0
    }

    fn steer(
        &mut self,
        map: &Terrain,
        destination: Vec3,
        dt: f32,
        blockers: impl Iterator<Item = CollisionFootprint> + Clone,
    ) {
        self.position = self.walk_step(map, destination, dt, blockers);
        self.turn(self.position - self.previous);
    }

    fn steer_around(
        &mut self,
        map: &Terrain,
        destination: Vec3,
        dt: f32,
        blockers: impl Iterator<Item = CollisionFootprint> + Clone,
    ) {
        let start = self.position;
        let step = |point| self.walk_step(map, point, dt, blockers.clone());
        let direct = step(destination);
        let minimum_step = (dt * MINION_SPEED * 0.25).powi(2);
        self.position = if direct.distance_squared(start) >= minimum_step {
            direct
        } else {
            // Go around bodies in our path, favoring the side of our marching column.
            let forward = (destination - start).with_y(0.0).normalize_or_zero();
            let side = Vec3::Y.cross(forward) * if self.column < 0.0 { -1.0 } else { 1.0 };
            [side, -side]
                .into_iter()
                .map(|direction| step(start + direction))
                .find(|point| point.distance_squared(start) >= minimum_step)
                .unwrap_or(direct)
        };
        self.turn(self.position - self.previous);
    }

    fn walk_step(
        &self,
        map: &Terrain,
        destination: Vec3,
        dt: f32,
        blockers: impl Iterator<Item = CollisionFootprint> + Clone,
    ) -> Vec3 {
        let speed = MINION_SPEED * if self.is_slowed() { 0.45 } else { 1.0 };
        map.move_with_bodies(
            CollisionFootprint::minion(self.position),
            (destination - self.position).clamp_length_max(speed * dt),
            true,
            false,
            GroundedBody::Minion,
            BodyInteraction::Block,
            blockers,
        )
    }

    fn can_chase(&self, map: &Terrain, target: Vec3, ground_offset: f32) -> bool {
        if map
            .sphere_cast(self.position.to_array(), target.to_array(), 0.03)
            .is_some()
        {
            return false;
        }
        let destination = target - Vec3::Y * (ground_offset - MINION_RADIUS);
        // A clear line of sight can still cross an open gap or a different lane elevation.
        map.move_minion(self.position, destination - self.position, false)
            .distance_squared(destination)
            <= CHASE_FOOTING_TOLERANCE.powi(2)
    }

    fn turn(&mut self, forward: Vec3) {
        if let Some(heading) = forward.with_y(0.0).try_normalize() {
            self.facing = heading;
        }
    }
}

impl CombatBody for Minion {
    fn facing(&self) -> Vec3 {
        self.facing
    }

    fn combatant(&self) -> Combatant {
        Combatant::Minion {
            team: self.team,
            id: self.id,
        }
    }

    fn hurtbox(&self) -> Hurtbox {
        Hurtbox {
            position: self.position,
            radius: MINION_RADIUS,
            team: self.team,
        }
    }

    fn health(&self) -> f32 {
        self.health
    }

    fn is_alive(&self) -> bool {
        self.health > 0.0
    }

    fn take_damage(&mut self, amount: f32) -> f32 {
        let previous = self.health;
        self.health = (self.health - amount).max(0.0);
        previous - self.health
    }
}

#[derive(Default)]
pub(crate) struct WaveDamage {
    pub tide_core: f32,
    pub gale_core: f32,
}

#[derive(Clone, Copy, Debug)]
enum WaveTarget {
    Minion(u32),
    Hero(HeroInstanceId),
    Tower(usize),
    Core(Team),
}

#[derive(Clone, Copy, Debug)]
struct HeroFocus {
    hero: HeroInstanceId,
    team: Team,
    expires_in: f32,
    unseen_for: f32,
}

#[derive(Debug)]
pub(crate) struct Waves {
    pub units: Vec<Minion>,
    until_next: f32,
    spawned_in_wave: u8,
    attacks: Vec<(Combatant, WaveTarget, f32, f32)>,
    pending_spawns: Vec<(usize, Team, WaveSlot)>,
    mage_majority: bool,
    next_id: u32,
}

impl Default for Waves {
    fn default() -> Self {
        Self {
            units: Vec::new(),
            until_next: 2.0,
            spawned_in_wave: 0,
            attacks: Vec::new(),
            pending_spawns: Vec::new(),
            mage_majority: true,
            next_id: 0,
        }
    }
}

impl Waves {
    pub fn defend_hero(&mut self, map: &Terrain, damage: Damage, attacker_position: Vec3) {
        let (
            Combatant::Hero {
                id, team: attacker, ..
            },
            Combatant::Hero { team: defender, .. },
        ) = (damage.source, damage.target)
        else {
            return;
        };
        if attacker == defender {
            return;
        }
        for unit in &mut self.units {
            if unit.team == defender
                && unit.is_alive()
                && unit.position.distance_squared(damage.position) <= DEFEND_RANGE.powi(2)
                && unit.position.distance_squared(attacker_position) <= AGGRO_RANGE.powi(2)
                && unit.can_chase(map, attacker_position, 1.0)
            {
                unit.focus = Some(HeroFocus {
                    hero: id,
                    team: attacker,
                    expires_in: AGGRO_SECONDS,
                    unseen_for: 0.0,
                });
                unit.rally.get_or_insert(unit.position);
            }
        }
    }

    pub fn remember_positions(&mut self) {
        for unit in &mut self.units {
            unit.previous = unit.position;
            unit.previous_facing = unit.facing;
        }
    }

    #[cfg(test)]
    fn tick(
        &mut self,
        dt: f32,
        map: &Terrain,
        heroes: &mut [&mut HeroState],
        events: &mut Vec<SimEvent>,
        towers: &mut [Tower],
        walls: &[crate::PushableWall],
    ) -> WaveDamage {
        self.remember_positions();
        self.advance(dt, map, heroes, events, towers, walls)
    }

    pub fn advance(
        &mut self,
        dt: f32,
        map: &Terrain,
        heroes: &mut [&mut HeroState],
        events: &mut Vec<SimEvent>,
        towers: &mut [Tower],
        walls: &[crate::PushableWall],
    ) -> WaveDamage {
        self.until_next -= dt;
        let count = map.minions_per_wave.get();
        let arena = map.arena_site();
        let interval = arena.map_or(WAVE_INTERVAL, |site| site.wave_interval);
        let row_width = if arena.is_some() { 1 } else { ROW_WIDTH };
        let rows = count.div_ceil(row_width);
        let spacing = if arena.is_some() {
            ARENA_SPAWN_SPACING
        } else {
            ROW_DELAY
        }
        .min(interval * 0.5 / f32::from(rows));
        if self.until_next <= 0.0 {
            let end = self.spawned_in_wave.saturating_add(row_width).min(count);
            for index in self.spawned_in_wave..end {
                let slot = if arena.is_some() {
                    WaveSlot {
                        kind: MinionKind::Melee,
                        column: 0.0,
                    }
                } else {
                    WaveSlot::new(index, self.mage_majority)
                };
                for lane in 0..map.lanes.len() {
                    for team in [Team::Tide, Team::Gale] {
                        self.pending_spawns.push((lane, team, slot));
                    }
                }
            }
            self.spawned_in_wave = end;
            if end == count {
                self.until_next += interval - spacing * f32::from(rows - 1);
                self.spawned_in_wave = 0;
                self.mage_majority = !self.mage_majority;
            } else {
                self.until_next += spacing;
            }
        }
        self.pending_spawns.retain(|&(lane, team, slot)| {
            let origin = map.wave_endpoint(team) + Vec3::Y * MINION_RADIUS;
            let blockers = heroes
                .iter()
                .filter_map(|hero| hero.collision_footprint())
                .chain(self.units.iter().filter_map(Minion::collision_footprint))
                .chain(towers.iter().filter_map(Tower::collision_footprint))
                .chain(
                    walls
                        .iter()
                        .filter_map(HorizontalCollider::collision_footprint),
                );
            let entry = map.lane_route(lane, team).nth(1).unwrap_or(origin);
            let preferred = if arena.is_some() {
                origin
            } else {
                let approach = (entry - origin).with_y(0.0);
                let outward = approach.normalize_or_zero();
                // Give neighboring lanes room to separate before spawning an entire row abreast.
                let core_clearance = CORE_RADIUS + MINION_RADIUS + 0.2;
                let runout = if count >= ROW_WIDTH {
                    FORMATION_RUNOUT
                        .min(approach.length() * 0.5)
                        .max(core_clearance)
                } else {
                    core_clearance
                };
                map.move_minion(
                    origin,
                    outward * runout + Vec3::Y.cross(outward) * slot.column,
                    false,
                )
            };
            let Some(position) = map.clear_spawn(
                CollisionFootprint::minion(preferred),
                GroundedBody::Minion,
                blockers,
            ) else {
                return true;
            };
            let facing = (entry - position).with_y(0.0).normalize_or_zero();
            self.units.push(Minion {
                id: self.next_id,
                slow_remaining: 0.0,
                position,
                facing,
                previous: position,
                previous_facing: facing,
                team,
                health: map.minion_health,
                kind: slot.kind,
                column: slot.column,
                strike_count: 0,
                lane,
                waypoint: 1,
                march_destination: None,
                attack_cooldown: 0.0,
                attack: None,
                replica_pose: None,
                focus: None,
                rally: None,
            });
            self.next_id += 1;
            false
        });

        let cell = |position: Vec3| (position.xz() / WAVE_ENGAGEMENT_RANGE).floor().as_ivec2();
        let mut grid: HashMap<_, Vec<usize>> = HashMap::new();
        for (index, unit) in self.units.iter().enumerate() {
            if unit.is_alive() {
                grid.entry(cell(unit.position)).or_default().push(index);
            }
        }
        // Resolve minion damage together so the iteration order cannot favor either team.
        self.attacks.clear();
        let mut damage = WaveDamage::default();
        let mut reachable = Vec::new();
        for i in 0..self.units.len() {
            let unit = &self.units[i];
            if !unit.is_alive() {
                continue;
            }
            let nearby = || {
                let origin = cell(unit.position);
                (-1..=1)
                    .flat_map(move |z| (-1..=1).map(move |x| origin + IVec2::new(x, z)))
                    .filter_map(|cell| grid.get(&cell))
                    .flatten()
                    .map(|&index| &self.units[index])
            };
            let in_reach = |body: Hurtbox| {
                let reach = unit.kind.reach() - MINION_RADIUS + body.radius;
                body.team != unit.team
                    && unit.position.distance_squared(body.position) <= reach * reach
                    && map
                        .sphere_cast(unit.position.to_array(), body.position.to_array(), 0.03)
                        .is_none()
            };
            let body_at = |target: WaveTarget| -> Option<Hurtbox> {
                match target {
                    WaveTarget::Minion(id) => {
                        let index = self.units.binary_search_by_key(&id, |unit| unit.id).ok()?;
                        let other = &self.units[index];
                        other.is_alive().then(|| Hurtbox {
                            position: other.previous,
                            ..other.hurtbox()
                        })
                    }
                    WaveTarget::Hero(id) => heroes
                        .iter()
                        .find(|hero| hero.instance == id && hero.is_alive())
                        .map(|hero| hero.hurtbox()),
                    WaveTarget::Tower(index) => towers
                        .get(index)
                        .filter(|tower| tower.is_alive())
                        .map(Tower::hurtbox),
                    WaveTarget::Core(team) => Some(Hurtbox {
                        position: map.core_position(team) + Vec3::Y * MINION_RADIUS,
                        radius: CORE_RADIUS,
                        team,
                    }),
                }
            };
            let focus = unit.focus.and_then(|mut focus| {
                let body = body_at(WaveTarget::Hero(focus.hero))?;
                let within_leash = unit.position.distance_squared(body.position)
                    <= AGGRO_RANGE * AGGRO_RANGE
                    && unit.rally.is_none_or(|rally| {
                        rally.distance_squared(unit.position) < AGGRO_LEASH * AGGRO_LEASH
                    });
                if !within_leash {
                    return None;
                }
                let reachable = unit.can_chase(map, body.position, 1.0);
                focus.unseen_for = if reachable {
                    0.0
                } else {
                    focus.unseen_for + dt
                };
                focus.expires_in = if reachable && in_reach(body) {
                    AGGRO_SECONDS
                } else {
                    focus.expires_in - dt
                };
                (focus.expires_in > 0.0 && focus.unseen_for < LOST_SIGHT_GRACE)
                    .then_some((focus, reachable.then_some(body.position)))
            });
            let core = map.core_position(unit.team.opponent());
            let waypoint = unit
                .march_destination
                .filter(|&(index, _)| index == unit.waypoint)
                .map(|(_, point)| point)
                .or_else(|| {
                    let mut route = map
                        .lane_route(unit.lane, unit.team)
                        .skip(unit.waypoint.saturating_sub(1));
                    let segment_start = route.next()?;
                    let point = route.next().filter(|point| *point != core)?;
                    let forward = (point - segment_start).with_y(0.0).normalize_or_zero();
                    let center = point + Vec3::Y * MINION_RADIUS;
                    Some(map.move_minion(center, Vec3::Y.cross(forward) * unit.column, false))
                });
            let nearest_guard = (arena.is_none() && waypoint.is_none())
                .then(|| {
                    towers
                        .iter()
                        .enumerate()
                        .filter(|(_, tower)| {
                            tower.team != unit.team
                                && tower.line == TowerLine::CoreGuard
                                && tower.is_alive()
                        })
                        .min_by(|(_, a), (_, b)| {
                            unit.position
                                .distance_squared(a.position)
                                .total_cmp(&unit.position.distance_squared(b.position))
                        })
                })
                .flatten();
            let ranged = unit.kind != MinionKind::Melee;
            reachable.clear();
            let mut closest_chase = None;
            let mut closest_threat = None;
            if focus.is_none() {
                for other in nearby().filter(|other| other.team != unit.team) {
                    let gap = unit.position.distance_squared(other.previous);
                    let body = Hurtbox {
                        position: other.previous,
                        ..other.hurtbox()
                    };
                    if in_reach(body) {
                        reachable.push((gap, other.id));
                        if ranged
                            && gap < RANGED_RETREAT_DISTANCE.powi(2)
                            && closest_threat.is_none_or(|(distance, _)| gap < distance)
                        {
                            closest_threat = Some((gap, body.position));
                        }
                    } else if other.lane == unit.lane
                        && gap <= WAVE_ENGAGEMENT_RANGE.powi(2)
                        && closest_chase.is_none_or(|best| (gap, other.id) < best)
                        && unit.can_chase(map, body.position, MINION_RADIUS)
                    {
                        closest_chase = Some((gap, other.id));
                    }
                }
            }
            reachable.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            let rank = target_rank(target_roll(unit.id, unit.strike_count), reachable.len());
            let target = if let Some((focus, _)) = focus {
                Some(WaveTarget::Hero(focus.hero))
            } else {
                reachable
                    .get(rank)
                    .map(|&(_, id)| WaveTarget::Minion(id))
                    .or_else(|| closest_chase.map(|(_, id)| WaveTarget::Minion(id)))
                    .or_else(|| {
                        towers
                            .iter()
                            .position(|tower| {
                                !tower.spawn_guard && tower.is_alive() && in_reach(tower.hurtbox())
                            })
                            .map(WaveTarget::Tower)
                    })
                    .or_else(|| nearest_guard.map(|(index, _)| WaveTarget::Tower(index)))
                    .or_else(|| {
                        (arena.is_none() && waypoint.is_none())
                            .then_some(WaveTarget::Core(unit.team.opponent()))
                    })
            };
            let in_range = target.and_then(|kind| {
                if focus.is_some_and(|(_, destination)| destination.is_none()) {
                    return None;
                }
                body_at(kind)
                    .filter(|body| in_reach(*body))
                    .map(|body| (kind, body.position))
            });
            let wave_chase = target
                .filter(|target| in_range.is_none() && matches!(target, WaveTarget::Minion(_)))
                .and_then(body_at)
                .map(|body| body.position);
            let attack = unit.attack.filter(|(kind, _)| match (kind, focus) {
                (WaveTarget::Hero(locked), Some((focus, _))) => *locked == focus.hero,
                (WaveTarget::Hero(_), None) | (_, Some(_)) => false,
                (_, None) => true,
            });
            let aim = attack.and_then(|(kind, _)| {
                body_at(kind).map(|body| {
                    let reachable = focus.is_none_or(|(_, destination)| destination.is_some());
                    (body, reachable && in_reach(body))
                })
            });
            let queued = attack.is_none()
                && in_range.is_none()
                && focus.is_none()
                && unit.rally.is_none()
                && waypoint.is_some_and(|point| {
                    let forward = (point - unit.position).with_y(0.0);
                    nearby().any(|other| {
                        let gap = other.previous - unit.position;
                        other.team == unit.team
                            && other.lane == unit.lane
                            && gap.length_squared() < MARCH_SPACING.powi(2)
                            && gap.dot(forward.normalize_or_zero()) > gap.length() * 0.8
                    })
                });

            let position = unit.position;
            // Include a possible retreat followed by a sidestep in the same tick.
            let blocker_reach = dt * MINION_SPEED * 2.0 + 2.0 * MINION_RADIUS;
            let (before, tail) = self.units.split_at_mut(i);
            let (unit, after) = tail.split_first_mut().expect("active minion");
            let blockers = before
                .iter()
                .chain(after.iter())
                .filter(|other| {
                    other.position.xz().distance_squared(position.xz()) <= blocker_reach.powi(2)
                })
                .filter_map(Minion::collision_footprint)
                .chain(heroes.iter().filter_map(|hero| hero.collision_footprint()))
                .chain(towers.iter().filter_map(Tower::collision_footprint))
                .chain(
                    walls
                        .iter()
                        .filter_map(HorizontalCollider::collision_footprint),
                );
            unit.march_destination = waypoint.map(|point| (unit.waypoint, point));
            unit.focus = focus.map(|(focus, _)| focus);
            unit.slow_remaining = (unit.slow_remaining - dt).max(0.0);
            unit.attack_cooldown = (unit.attack_cooldown - dt).max(0.0);
            if unit.attack.is_some() && attack.is_none() {
                unit.attack = None;
                unit.attack_cooldown = 0.0;
            }
            if let Some((kind, remaining)) = attack {
                unit.attack = (remaining > dt).then_some((kind, remaining - dt));
                if let Some((body, _)) = aim {
                    unit.turn(body.position - unit.position);
                }
                if remaining <= dt {
                    let tick_fraction = (remaining / dt).clamp(0.0, 1.0);
                    let contact = aim.filter(|(_, reaches)| *reaches);
                    events.push(SimEvent::MinionStrike {
                        id: unit.id,
                        position: contact.map_or(unit.position, |(body, _)| body.position),
                        landed: contact.is_some(),
                        tick_fraction,
                    });
                    if contact.is_some() {
                        self.attacks.push((
                            unit.combatant(),
                            kind,
                            tick_fraction,
                            unit.kind.damage_multiplier(),
                        ));
                    }
                }
                continue;
            }
            if let Some((_, threat)) = closest_threat {
                let away = (unit.position - threat).with_y(0.0).normalize_or_zero();
                let start = unit.position;
                unit.steer(
                    map,
                    threat.with_y(start.y) + away * RANGED_STANDOFF,
                    dt,
                    blockers.clone(),
                );
                if unit.position.distance_squared(start) > 0.001_f32.powi(2) {
                    unit.turn(threat - unit.position);
                    continue;
                }
            }
            if let Some((kind, aim)) = in_range {
                unit.turn(aim - unit.position);
                if unit.attack_cooldown <= 0.0 {
                    unit.strike_count = unit.strike_count.wrapping_add(1);
                    unit.attack = Some((kind, ATTACK_WINDUP));
                    unit.attack_cooldown = ATTACK_CADENCE;
                }
                continue;
            }
            if let Some((_, position)) = focus {
                if let Some(position) = position {
                    unit.steer(map, position, dt, blockers);
                }
            } else if let Some(position) = wave_chase {
                unit.steer_around(map, position, dt, blockers);
            } else if let Some(rally) = unit.rally {
                if unit.position.distance_squared(rally) <= 0.08 * 0.08 {
                    unit.rally = None;
                } else {
                    unit.steer(map, rally, dt, blockers);
                }
            } else if let Some(waypoint) = waypoint {
                if unit.position.distance_squared(waypoint) <= 0.06 * 0.06 {
                    unit.waypoint += 1;
                } else if !queued {
                    unit.steer_around(map, waypoint, dt, blockers);
                }
            } else if let Some((_, guard)) = nearest_guard {
                unit.steer(map, guard.position, dt, blockers);
            } else {
                unit.steer(map, core + Vec3::Y * MINION_RADIUS, dt, blockers);
            }
        }
        self.attacks.sort_by(|a, b| a.2.total_cmp(&b.2));
        for (source, target, tick_fraction, multiplier) in self.attacks.drain(..) {
            match target {
                WaveTarget::Minion(id) => {
                    if let Ok(index) = self.units.binary_search_by_key(&id, |unit| unit.id) {
                        self.units[index].receive_hit_at(
                            source,
                            30.0 * multiplier,
                            tick_fraction,
                            events,
                        );
                    }
                }
                WaveTarget::Hero(id) => {
                    if let Some(target) = heroes.iter_mut().find(|hero| hero.instance == id) {
                        target.receive_hit_at(source, 12.0 * multiplier, tick_fraction, events);
                    }
                }
                WaveTarget::Tower(index) => {
                    towers[index].receive_hit_at(source, 30.0 * multiplier, tick_fraction, events)
                }
                WaveTarget::Core(Team::Tide) => damage.tide_core += 45.0 * multiplier,
                WaveTarget::Core(Team::Gale) => damage.gale_core += 45.0 * multiplier,
            }
        }
        damage
    }
}

#[cfg(test)]
mod tests {
    use crate::{AnchorState, HeroId, MATCH_TICK_HZ, MatchState, test_arena};

    use super::*;

    #[test]
    fn full_waves_alternate_three_melee_and_two_ranged_layouts_per_lane() {
        let map = Terrain::gale_reach();
        let mut waves = Waves::default();
        let mut events = Vec::new();
        let dt = 1.0 / 60.0;
        for expected in [[3, 2, 1], [3, 1, 2]] {
            let first_id = waves.next_id;
            for _ in 0..780 {
                waves.tick(dt, map, &mut [], &mut events, &mut [], &[]);
                if waves.next_id == first_id + 36 {
                    break;
                }
            }
            for lane in 0..map.lanes.len() {
                for team in [Team::Tide, Team::Gale] {
                    let row = |kind| {
                        waves
                            .units
                            .iter()
                            .filter(|unit| {
                                unit.id >= first_id
                                    && unit.team == team
                                    && unit.lane == lane
                                    && unit.kind == kind
                            })
                            .count()
                    };
                    assert_eq!(
                        [
                            row(MinionKind::Melee),
                            row(MinionKind::Mage),
                            row(MinionKind::Archer)
                        ],
                        expected,
                    );
                }
            }
        }
    }

    #[test]
    fn ranged_minions_fire_at_a_distance_and_back_away_from_close_targets() {
        let map = test_arena();
        let mut waves = Waves::default();
        let mut events = Vec::new();
        waves.tick(2.0, map, &mut [], &mut events, &mut [], &[]);
        waves.units.retain(|unit| unit.lane == 1);
        waves.units[0].kind = MinionKind::Mage;
        waves.units[1].kind = MinionKind::Archer;
        waves.units[0].position = Vec3::new(-2.0, MINION_RADIUS, 0.0);
        waves.units[1].position = Vec3::new(2.0, MINION_RADIUS, 0.0);
        let starting_positions = [waves.units[0].position, waves.units[1].position];
        let dt = 1.0 / 60.0;
        for _ in 0..16 {
            waves.tick(dt, map, &mut [], &mut events, &mut [], &[]);
        }
        assert_eq!(waves.units[0].position, starting_positions[0]);
        assert_eq!(waves.units[1].position, starting_positions[1]);
        assert_eq!(waves.units[0].health, 64.5);
        assert_eq!(waves.units[1].health, 60.0);

        waves.units[0].position.x = -0.6;
        waves.units[1].position.x = 0.6;
        for _ in 0..20 {
            waves.tick(dt, map, &mut [], &mut events, &mut [], &[]);
        }
        assert!(waves.units[0].position.x < -1.3);
        assert!(waves.units[1].position.x > 1.3);
    }

    #[test]
    fn opposing_waves_fight_in_separate_front_and_back_rows() {
        let arena = include_str!("../testdata/combat_arena.ron")
            .replace("minions_per_wave: 1", "minions_per_wave: 6")
            .replace("minion_health: 90.0", "minion_health: 900.0");
        let map = &Terrain::from_ron(&arena).unwrap();
        let mut waves = Waves::default();
        let mut events = Vec::new();
        let dt = 1.0 / 60.0;
        let mut saw_strikes = [[false; 2]; 2];
        for tick in 0..560 {
            waves.tick(dt, map, &mut [], &mut events, &mut [], &[]);
            let mid: Vec<_> = waves.units.iter().filter(|unit| unit.lane == 1).collect();
            for (i, unit) in mid.iter().enumerate() {
                for other in &mid[i + 1..] {
                    assert!(
                        !unit
                            .collision_footprint()
                            .unwrap()
                            .overlaps(other.collision_footprint().unwrap()),
                        "overlap at {tick}: {unit:?} and {other:?}",
                    );
                }
            }
            for event in events.drain(..) {
                if let SimEvent::MinionStrike {
                    id,
                    position,
                    landed: true,
                    ..
                } = event
                    && let Some(unit) = mid.iter().find(|unit| unit.id == id)
                {
                    let team = usize::from(unit.team == Team::Gale);
                    let ranged = unit.kind != MinionKind::Melee;
                    saw_strikes[team][usize::from(ranged)] = true;
                    if ranged {
                        assert!(unit.position.distance(position) >= RANGED_RETREAT_DISTANCE - 0.2);
                    }
                }
            }
        }
        assert_eq!(saw_strikes, [[true; 2]; 2]);
        for team in [Team::Tide, Team::Gale] {
            let melee_front = waves
                .units
                .iter()
                .filter(|unit| {
                    unit.lane == 1 && unit.team == team && unit.kind == MinionKind::Melee
                })
                .map(|unit| unit.position.x.abs())
                .fold(f32::INFINITY, f32::min);
            for ranged in waves.units.iter().filter(|unit| {
                unit.lane == 1 && unit.team == team && unit.kind != MinionKind::Melee
            }) {
                assert!(ranged.position.x.abs() > melee_front + 1.5, "{ranged:?}");
            }
        }
    }

    #[test]
    fn alternate_target_ranks_fall_off_and_can_converge_on_a_teammates_target() {
        let mut counts = [0; 5];
        for roll in 0..100 {
            counts[target_rank(roll, 5)] += 1;
        }
        assert_eq!(counts, [72, 14, 8, 4, 2]);
        assert_eq!(target_rank(99, 3), 0);

        let mut used = [false; 5];
        for strike in 0..128 {
            used[target_rank(target_roll(17, strike), 5)] = true;
        }
        assert_eq!(used, [true; 5]);

        // Adjacent columns can prefer different opponents and still pick a shared target.
        let first = [11, 12, 13, 14, 15];
        let second = [12, 11, 13, 14, 15];
        assert!((0..128).any(|strike| {
            first[target_rank(target_roll(17, strike), 5)]
                == second[target_rank(target_roll(18, strike), 5)]
        }));
    }

    #[test]
    fn minion_steering_stops_at_a_hero_without_pushing() {
        let map = test_arena();
        let mut game = MatchState::on_map(HeroId::Sable, map);
        game.hero.position = Vec3::new(0.0, 1.0, 4.0);
        game.hero.facing = Vec3::X;
        let hero = game.hero.collision_footprint().unwrap();
        let mut waves = Waves::default();
        waves.advance(2.0, map, &mut [], &mut Vec::new(), &mut [], &[]);
        let minion = &mut waves.units[0];
        minion.position = Vec3::new(-2.0, MINION_RADIUS, 4.0);
        for _ in 0..120 {
            minion.steer(map, hero.position, 1.0 / 60.0, std::iter::once(hero));
        }
        assert_eq!(game.hero.position, hero.position);
        assert!((-0.682..=-0.680).contains(&minion.position.x));
        assert!(!minion.collision_footprint().unwrap().overlaps(hero));
    }

    #[test]
    fn minions_can_attack_a_core_from_outside_its_footprint() {
        let map = test_arena();
        let mut waves = Waves::default();
        let mut events = Vec::new();
        waves.advance(2.0, map, &mut [], &mut events, &mut [], &[]);
        waves.units.truncate(1);
        let unit = &mut waves.units[0];
        let team = unit.team;
        let core = map.core_position(team.opponent());
        unit.position = core + Vec3::new(-3.0, MINION_RADIUS, 0.0);
        unit.waypoint = map.lane_route(unit.lane, team).count() - 1;
        let mut dealt = 0.0;
        for _ in 0..100 {
            let damage = waves.advance(1.0 / 60.0, map, &mut [], &mut events, &mut [], &[]);
            dealt += if team == Team::Tide {
                damage.gale_core
            } else {
                damage.tide_core
            };
        }
        let unit = &waves.units[0];
        assert!(dealt > 0.0);
        assert!((unit.position - core).xz().length() >= CORE_RADIUS + MINION_RADIUS);
    }

    #[test]
    fn same_lane_minions_close_on_an_offset_wave_before_striking() {
        let map = test_arena();
        let mut waves = Waves::default();
        let mut events = Vec::new();
        waves.advance(2.0, map, &mut [], &mut events, &mut [], &[]);
        waves.units.retain(|unit| unit.lane == 1);
        let start = Vec3::new(0.0, MINION_RADIUS, 0.0);
        let offset = Vec3::new(0.0, MINION_RADIUS, 1.8);
        waves.units[0].position = start;
        waves.units[1].position = offset;
        for unit in &mut waves.units {
            unit.previous = unit.position;
        }

        waves.advance(1.0 / 60.0, map, &mut [], &mut events, &mut [], &[]);
        assert!(waves.units[0].position.z > start.z);
        assert!(waves.units[1].position.z < offset.z);
        assert!(events.is_empty(), "approaching is outside the strike reach");

        for _ in 0..40 {
            waves.advance(1.0 / 60.0, map, &mut [], &mut events, &mut [], &[]);
        }
        assert!(
            waves
                .units
                .iter()
                .all(|unit| unit.health < map.minion_health)
        );
    }

    #[test]
    fn gale_reach_deploys_spaced_rows_on_a_shared_cadence() {
        let map = Terrain::gale_reach();
        let mut game = MatchState::new(HeroId::Sable);
        let dt = 1.0 / 60.0;
        for (ticks, count) in [(144, 18), (60, 36), (630, 36), (24, 54)] {
            for _ in 0..ticks {
                game.tick(dt);
            }
            assert_eq!(game.minions().len(), count);
        }
        for lane in 0..map.lanes.len() {
            for team in [Team::Tide, Team::Gale] {
                let front: Vec<_> = game
                    .minions()
                    .iter()
                    .filter(|unit| unit.id < 18 && unit.team == team && unit.lane == lane)
                    .collect();
                assert_eq!(front.len(), 3);
                for (i, first) in front.iter().enumerate() {
                    for second in &front[i + 1..] {
                        assert!(first.position.distance(second.position) > 2.0 * MINION_RADIUS);
                    }
                }
            }
        }
    }

    #[test]
    fn opening_the_shortcut_preserves_mirrored_travel_to_the_first_wave_fights() {
        let map = Terrain::gale_reach();
        let engagement_ticks = |anchor| {
            let mut game = MatchState::new(HeroId::Sable);
            game.anchor = anchor;
            // Keep the hero bot out of the test so it cannot delay one of the waves.
            game.enemy.health = 0.0;
            game.enemy.respawn_at = Some(f32::INFINITY);
            let mut first_strikes = vec![[None; 2]; map.lanes.len()];
            for tick in 1..=MATCH_TICK_HZ * 200 {
                game.step([]);
                for event in &game.events {
                    let SimEvent::Damage(hit) = event else {
                        continue;
                    };
                    if let Combatant::Minion { team, id } = hit.source
                        && matches!(hit.target, Combatant::Minion { .. })
                        && let Some(unit) = game.minion(id)
                    {
                        let side = usize::from(team == Team::Gale);
                        first_strikes[unit.lane][side].get_or_insert(tick);
                    }
                }
                if first_strikes.iter().flatten().all(Option::is_some) {
                    break;
                }
            }
            assert_eq!(game.anchor.is_open(), anchor.is_open());
            first_strikes
                .into_iter()
                .zip(&map.lanes)
                .map(|([tide, gale], lane)| {
                    let tide = tide.unwrap_or_else(|| panic!("Tide did not reach {}", lane.name));
                    let gale = gale.unwrap_or_else(|| panic!("Gale did not reach {}", lane.name));
                    assert!(
                        tide.abs_diff(gale) <= 1,
                        "{} first strikes were at ticks {tide} and {gale}",
                        lane.name
                    );
                    [tide, gale]
                })
                .collect::<Vec<_>>()
        };

        let closed = engagement_ticks(AnchorState::Cooling { remaining: 220.0 });
        let open = engagement_ticks(AnchorState::Open { remaining: 220.0 });
        assert_eq!(open, closed);
    }

    #[test]
    fn marching_reinforcements_wait_for_space_instead_of_stacking() {
        let map = test_arena();
        let mut waves = Waves::default();
        let mut events = Vec::new();
        waves.advance(2.0, map, &mut [], &mut events, &mut [], &[]);
        waves.until_next = 0.0;
        waves.advance(0.01, map, &mut [], &mut events, &mut [], &[]);
        waves
            .units
            .retain(|unit| unit.team == Team::Tide && unit.lane == 1);
        let front = Vec3::new(-11.0, MINION_RADIUS, 0.0);
        let rear = front - Vec3::X * 0.95;
        waves.units[0].position = front;
        waves.units[1].position = rear;
        for unit in &mut waves.units {
            unit.previous = unit.position;
        }
        waves.advance(0.02, map, &mut [], &mut events, &mut [], &[]);
        assert!(waves.units[0].position.x > front.x);
        assert_eq!(waves.units[1].position, rear);
        waves.units[0].health = 0.0;
        waves.advance(0.02, map, &mut [], &mut events, &mut [], &[]);
        assert!(waves.units[1].position.x > rear.x);
    }

    #[test]
    fn walking_up_or_hitting_a_minion_does_not_draw_hero_aggro() {
        let map = test_arena();
        let mut state = MatchState::on_map(HeroId::Brann, map);
        let mut waves = Waves::default();
        let mut events = Vec::new();
        waves.advance(2.0, map, &mut [], &mut events, &mut [], &[]);
        waves
            .units
            .retain(|unit| unit.lane == 1 && unit.team == Team::Gale);
        let defender = &mut waves.units[0];
        defender.position = Vec3::new(1.0, MINION_RADIUS, 4.0);
        state.hero.position = Vec3::new(1.6, 1.0, 4.0);
        let source = state.hero.combatant();
        defender.receive_hit(source, 10.0, &mut events);
        for event in &events {
            if let SimEvent::Damage(damage) = *event {
                waves.defend_hero(map, damage, state.hero.position);
            }
        }
        waves.advance(0.02, map, &mut [&mut state.hero], &mut events, &mut [], &[]);
        assert_eq!(waves.units[0].focused_hero(), None);
        assert!(waves.units[0].attack.is_none());
    }

    #[test]
    fn minion_windups_do_not_deal_damage_until_release_and_trades_are_simultaneous() {
        let map = test_arena();
        let mut waves = Waves::default();
        let mut events = Vec::new();
        waves.advance(2.0, map, &mut [], &mut events, &mut [], &[]);
        waves.units.retain(|unit| unit.lane == 1);
        for (index, unit) in waves.units.iter_mut().enumerate() {
            unit.position = Vec3::new(index as f32 * 0.9, MINION_RADIUS, 4.0);
            unit.previous = unit.position;
        }
        waves.advance(0.02, map, &mut [], &mut events, &mut [], &[]);
        assert!(
            waves
                .units
                .iter()
                .all(|unit| unit.attack.is_some() && unit.health == 90.0)
        );
        assert!(events.is_empty());
        waves.advance(2.0 * ATTACK_WINDUP, map, &mut [], &mut events, &mut [], &[]);
        assert!(
            waves
                .units
                .iter()
                .all(|unit| unit.health == 52.5 && unit.attack_pose(ATTACK_WINDUP) > 0.98)
        );
        for unit in &waves.units {
            assert!(events.iter().any(|event| matches!(event,
                SimEvent::MinionStrike { id, landed: true, tick_fraction, .. }
                    if *id == unit.id && *tick_fraction == 0.5
            )));
        }
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, SimEvent::Damage(hit) if hit.tick_fraction == 0.5))
                .count(),
            2
        );
    }

    #[test]
    fn a_minion_can_finish_a_swing_without_landing_a_hit() {
        let map = test_arena();
        let mut waves = Waves::default();
        let mut events = Vec::new();
        waves.advance(2.0, map, &mut [], &mut events, &mut [], &[]);
        waves.units.retain(|unit| unit.lane == 1);
        for (index, unit) in waves.units.iter_mut().enumerate() {
            unit.position = Vec3::new(index as f32 * 0.9, MINION_RADIUS, 4.0);
            unit.previous = unit.position;
        }
        waves.advance(0.02, map, &mut [], &mut events, &mut [], &[]);
        assert!(waves.units.iter().all(|unit| unit.attack.is_some()));
        waves.units[1].position.x += 2.0;
        waves.units[1].previous = waves.units[1].position;
        waves.advance(ATTACK_WINDUP, map, &mut [], &mut events, &mut [], &[]);
        assert_eq!(events.len(), 2);
        for unit in &waves.units {
            assert_eq!(unit.health, map.minion_health);
            assert!(events.iter().any(|event| matches!(event,
                SimEvent::MinionStrike { id, landed: false, .. } if *id == unit.id
            )));
        }
    }

    #[test]
    fn defending_a_hero_overrides_minion_targets_until_the_aggressor_leaves() {
        let map = test_arena();
        let mut state = MatchState::on_map(HeroId::Brann, map);
        let mut waves = Waves::default();
        let mut events = Vec::new();
        waves.advance(2.0, map, &mut [], &mut events, &mut [], &[]);
        waves.units.retain(|unit| unit.lane == 1);
        for (index, unit) in waves.units.iter_mut().enumerate() {
            unit.position = Vec3::new(index as f32 * 0.9, MINION_RADIUS, 4.0);
            unit.previous = unit.position;
        }
        state.hero.position = Vec3::new(1.8, 1.0, 4.0);
        state.enemy.position = Vec3::new(1.8, 1.0, 4.8);
        waves.advance(
            0.02,
            map,
            &mut [&mut state.hero, &mut state.enemy],
            &mut events,
            &mut [],
            &[],
        );
        let g = waves
            .units
            .iter()
            .position(|unit| unit.team == Team::Gale)
            .unwrap();
        assert!(matches!(
            waves.units[g].attack,
            Some((WaveTarget::Minion(_), _))
        ));
        waves.defend_hero(
            map,
            Damage {
                source: state.hero.combatant(),
                target: state.enemy.combatant(),
                position: state.enemy.position,
                amount: 20.0,
                tick_fraction: 1.0,
            },
            state.hero.position,
        );
        waves.advance(
            0.02,
            map,
            &mut [&mut state.hero, &mut state.enemy],
            &mut events,
            &mut [],
            &[],
        );
        assert!(matches!(
            waves.units[g].attack,
            Some((WaveTarget::Hero(HeroInstanceId(0)), _))
        ));

        let mut ally = state.hero.clone();
        ally.instance = HeroInstanceId(2);
        state.hero.position = Vec3::new(-12.0, 1.0, 6.0);
        waves.advance(
            ATTACK_WINDUP,
            map,
            &mut [&mut ally, &mut state.hero, &mut state.enemy],
            &mut events,
            &mut [],
            &[],
        );
        assert_eq!(waves.units[g].focused_hero(), None);
        assert_eq!(state.hero.health, state.hero.definition.health);
        assert_eq!(ally.health, ally.definition.health);
        assert!(matches!(
            waves.units[g].attack,
            Some((WaveTarget::Minion(_), _))
        ));
    }

    #[test]
    fn defending_minions_hold_briefly_when_an_aggressor_breaks_sight() {
        let map = test_arena();
        let mut state = MatchState::on_map(HeroId::Brann, map);
        let mut waves = Waves::default();
        let mut events = Vec::new();
        waves.advance(2.0, map, &mut [], &mut events, &mut [], &[]);
        waves
            .units
            .retain(|unit| unit.team == Team::Gale && unit.lane == 1);
        let position = Vec3::new(2.5, MINION_RADIUS, 2.6);
        waves.units[0].position = position;
        state.enemy.position = position + Vec3::Y;
        let hit = Damage {
            source: state.hero.combatant(),
            target: state.enemy.combatant(),
            position: state.enemy.position,
            amount: 20.0,
            tick_fraction: 1.0,
        };
        waves.defend_hero(map, hit, Vec3::new(-12.0, 1.0, 2.6));
        assert_eq!(waves.units[0].focused_hero(), None);

        state.hero.position = Vec3::new(2.5, 1.0, -2.0);
        waves.defend_hero(map, hit, state.hero.position);
        assert_eq!(waves.units[0].focused_hero(), Some(Team::Tide));
        state.hero.position = Vec3::new(5.5, 1.0, 2.6);
        waves.advance(0.20, map, &mut [&mut state.hero], &mut events, &mut [], &[]);
        assert_eq!(waves.units[0].focused_hero(), Some(Team::Tide));
        assert_eq!(waves.units[0].position, position);
        waves.advance(0.25, map, &mut [&mut state.hero], &mut events, &mut [], &[]);
        assert_eq!(waves.units[0].focused_hero(), None);
    }

    #[test]
    fn defending_minions_do_not_aggro_across_an_open_gap() {
        let arena = include_str!("../testdata/combat_arena.ron").replace(
            "(start: (-21.0, 0.0, 0.0), end: (21.0, 0.0, 0.0), width: 20.0, thickness: 1.0)",
            "(start: (-21.0, 0.0, 0.0), end: (-1.0, 0.0, 0.0), width: 20.0, thickness: 1.0),
             (start: (1.0, 0.0, 0.0), end: (21.0, 0.0, 0.0), width: 20.0, thickness: 1.0)",
        );
        let map = &Terrain::from_ron(&arena).unwrap();
        let mut waves = Waves::default();
        waves.advance(2.0, map, &mut [], &mut Vec::new(), &mut [], &[]);
        let unit = waves
            .units
            .iter_mut()
            .find(|unit| unit.team == Team::Gale)
            .unwrap();
        let id = unit.id;
        unit.position = Vec3::new(-2.5, MINION_RADIUS, 0.0);
        let damage = Damage {
            source: Combatant::Hero {
                id: HeroInstanceId(0),
                team: Team::Tide,
                hero: HeroId::Sable,
            },
            target: Combatant::Hero {
                id: HeroInstanceId(1),
                team: Team::Gale,
                hero: HeroId::Sable,
            },
            position: Vec3::new(-2.0, 1.0, 0.5),
            amount: 20.0,
            tick_fraction: 1.0,
        };
        let across = Vec3::new(1.5, 1.0, 0.0);
        assert!(
            map.sphere_cast(unit.position.to_array(), across.to_array(), 0.03)
                .is_none()
        );
        waves.defend_hero(map, damage, across);
        let focus = |waves: &Waves| {
            waves
                .units
                .iter()
                .find(|unit| unit.id == id)
                .unwrap()
                .focused_hero()
        };
        assert_eq!(focus(&waves), None);
        waves.defend_hero(map, damage, Vec3::new(-3.0, 1.0, 0.0));
        assert_eq!(focus(&waves), Some(Team::Tide));
        waves.advance(0.02, map, &mut [], &mut Vec::new(), &mut [], &[]);
        assert_eq!(focus(&waves), None);
    }
}
