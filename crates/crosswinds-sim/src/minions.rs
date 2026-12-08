use std::collections::HashMap;

use glam::{IVec2, Vec2, Vec3, Vec3Swizzles};

use crate::{
    CollisionFootprint, CombatBody, Combatant, Damage, HeroInstanceId, HeroState,
    HorizontalCollider, HorizontalFoeBoundary, HorizontalFriendlyBoundary, HorizontalLine, Hurtbox,
    SimEvent, Team, Terrain, Tower, TowerLine, collision::GroundedBody, locomotion::WalkCollider,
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
const HERO_ACQUIRE_RANGE: f32 = 2.25;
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
    #[serde(alias = "Melee")]
    Warrior,
    Mage,
    Archer,
}

impl MinionKind {
    fn reach(self) -> f32 {
        match self {
            Self::Warrior => 1.2,
            Self::Mage | Self::Archer => 4.8,
        }
    }

    fn damage_multiplier(self) -> f32 {
        match self {
            Self::Warrior => 1.25,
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
            0..=2 => MinionKind::Warrior,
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
    wave: u32,
    waypoint: usize,
    march_destination: Option<(usize, Vec3)>,
    attack_cooldown: f32,
    attack: Option<(WaveTarget, f32)>,
    replica_pose: Option<f32>,
    focus: Option<HeroFocus>,
    nearby_hero: Option<HeroInstanceId>,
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
            wave: 0,
            waypoint: 0,
            march_destination: None,
            attack_cooldown: 0.0,
            attack: None,
            replica_pose: Some(frame.pose),
            focus: None,
            nearby_hero: None,
            rally: None,
        }
    }

    pub fn focused_hero(&self) -> Option<Team> {
        self.focus.map(|focus| focus.team)
    }

    pub fn is_slowed(&self) -> bool {
        self.slow_remaining > 0.0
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

#[derive(Clone, Copy, Eq, PartialEq)]
enum WaveContact {
    Hero(usize),
    Minion(u32),
}

struct WaveWalk<'a, 'hero> {
    before: &'a mut [Minion],
    after: &'a mut [Minion],
    heroes: &'a mut [&'hero mut HeroState],
    towers: &'a [Tower],
    walls: &'a [crate::PushableWall],
    bridge_open: bool,
}

impl WaveWalk<'_, '_> {
    fn steer(
        &mut self,
        unit: &mut Minion,
        map: &Terrain,
        destination: Vec3,
        dt: f32,
        sidestep: bool,
    ) {
        let start = unit.position;
        let speed = MINION_SPEED * if unit.is_slowed() { 0.45 } else { 1.0 };
        // The displaced body must also sweep against neighbors beyond the mover's reach.
        let blocker_reach = dt * MINION_SPEED * 2.0 + 3.0;
        let colliders = self
            .before
            .iter()
            .chain(self.after.iter())
            .filter(|other| {
                other.position.xz().distance_squared(start.xz()) <= blocker_reach.powi(2)
            })
            .filter_map(|other| {
                WalkCollider::pushable(WaveContact::Minion(other.id), GroundedBody::Minion, other)
            })
            .chain(self.heroes.iter().enumerate().filter_map(|(index, other)| {
                WalkCollider::pushable(WaveContact::Hero(index), GroundedBody::Hero, &**other)
            }))
            .chain(
                self.towers
                    .iter()
                    .filter_map(Tower::collision_footprint)
                    .map(WalkCollider::fixed),
            )
            .chain(
                self.walls
                    .iter()
                    .filter_map(HorizontalCollider::collision_footprint)
                    .map(WalkCollider::fixed),
            );
        let step = |point: Vec3| {
            map.walk_with_push(
                CollisionFootprint::minion(start),
                (point - start).clamp_length_max(speed * dt),
                GroundedBody::Minion,
                self.bridge_open,
                colliders.clone(),
            )
        };
        let direct = step(destination);
        let minimum_step = (dt * speed * 0.25).powi(2);
        let motion = if sidestep
            && direct.displaced.is_none()
            && direct.position.distance_squared(start) < minimum_step
        {
            let forward = (destination - start).with_y(0.0).normalize_or_zero();
            let side = Vec3::Y.cross(forward) * if unit.column < 0.0 { -1.0 } else { 1.0 };
            [side, -side]
                .into_iter()
                .map(|direction| step(start + direction))
                .find(|motion| motion.position.distance_squared(start) >= minimum_step)
                .unwrap_or(direct)
        } else {
            direct
        };
        if let Some((target, position)) = motion.displaced {
            match target {
                WaveContact::Hero(index) => self.heroes[index].position = position,
                WaveContact::Minion(id) => {
                    self.before
                        .iter_mut()
                        .chain(self.after.iter_mut())
                        .find(|other| other.id == id)
                        .expect("pushed minion")
                        .position = position;
                }
            }
        }
        unit.position = motion.position;
        unit.turn(unit.position - start);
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

    fn visit_hit_shapes(&self, visit: &mut dyn FnMut(crate::HitShape)) {
        crate::hit_geometry::visit_minion_hit_shapes(self.kind, visit);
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
    NearbyHero(HeroInstanceId),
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
    pending_spawns: Vec<(usize, Team, u32, WaveSlot)>,
    next_wave: u32,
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
            next_wave: 0,
            mage_majority: true,
            next_id: 0,
        }
    }
}

// Measure progress along the closest segment of the route from the attacking team's base.
// Use elevation to distinguish stacked paths, and use the segment's horizontal heading for the line.
fn lane_progress(route: &[Vec3], position: Vec3) -> Option<(f32, Vec2)> {
    let mut walked = 0.0;
    let mut closest = None;
    for segment in route.windows(2) {
        let start = segment[0];
        let delta = segment[1] - start;
        let length = delta.length();
        if let Some(forward) = delta.xz().try_normalize() {
            let fraction = ((position - start).dot(delta) / length.powi(2)).clamp(0.0, 1.0);
            let distance = position.distance_squared(start + delta * fraction);
            if closest.is_none_or(|(best, _, _)| distance < best) {
                closest = Some((distance, walked + fraction * length, forward));
            }
        }
        walked += length;
    }
    closest.map(|(_, progress, forward)| (progress, forward))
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
        let enemy_minions = || {
            self.units
                .iter()
                .filter(|unit| unit.team == defender && unit.is_alive())
        };
        let closest = |position: Vec3, range: f32| {
            enemy_minions()
                .filter(|unit| unit.position.distance_squared(position) <= range.powi(2))
                .min_by(|a, b| {
                    a.position
                        .distance_squared(position)
                        .total_cmp(&b.position.distance_squared(position))
                        .then_with(|| a.id.cmp(&b.id))
                })
        };
        let Some(near_attacker) = closest(attacker_position, AGGRO_RANGE) else {
            return;
        };
        let Some(near_defender) = closest(damage.position, DEFEND_RANGE) else {
            return;
        };
        let lane = near_attacker.lane;
        let wave = near_attacker.wave;
        if (near_defender.lane, near_defender.wave) != (lane, wave) {
            return;
        }
        let Some(friendly) = self.near_friendly_minion(map, lane, attacker, attacker_position)
        else {
            return;
        };
        if self
            .wave_boundary(map, friendly, attacker)
            .is_some_and(|line| line.is_on_friendly_side(attacker_position.xz()))
            || !self
                .wave_boundary(map, near_attacker, attacker)
                .is_some_and(|line| line.is_on_foe_side(attacker_position.xz()))
        {
            return;
        }

        for unit in &mut self.units {
            if unit.team == defender
                && (unit.lane, unit.wave) == (lane, wave)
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

    fn near_friendly_minion(
        &self,
        map: &Terrain,
        lane: usize,
        team: Team,
        position: Vec3,
    ) -> Option<&Minion> {
        self.units
            .iter()
            .filter(|unit| {
                unit.team == team
                    && unit.lane == lane
                    && unit.is_alive()
                    && unit.position.distance_squared(position) <= AGGRO_RANGE.powi(2)
                    && unit.can_chase(map, position, 1.0)
            })
            .min_by(|a, b| {
                a.position
                    .distance_squared(position)
                    .total_cmp(&b.position.distance_squared(position))
                    .then_with(|| a.id.cmp(&b.id))
            })
    }

    fn wave_boundary(&self, map: &Terrain, member: &Minion, from: Team) -> Option<HorizontalLine> {
        let route: Vec<_> = map.lane_route(member.lane, from).collect();
        // Friendly fronts have advanced the farthest; foe fronts are closest to this base.
        let order = if member.team == from { -1.0 } else { 1.0 };
        let (_, _, front, forward) = self
            .units
            .iter()
            .filter(|unit| {
                unit.team == member.team
                    && unit.lane == member.lane
                    && unit.wave == member.wave
                    && unit.is_alive()
            })
            .filter_map(|unit| {
                let (progress, forward) = lane_progress(&route, unit.position)?;
                Some((progress * order, unit.id, unit.position, forward))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)))?;
        HorizontalLine::new(front.xz(), forward)
    }

    fn friendly_cover(&self, map: &Terrain, lane: usize, hero: Hurtbox) -> Option<&Minion> {
        let friendly = self.near_friendly_minion(map, lane, hero.team, hero.position)?;
        self.wave_boundary(map, friendly, hero.team)?
            .is_on_friendly_side(hero.position.xz())
            .then_some(friendly)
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
        self.advance(dt, map, heroes, events, towers, walls, false)
    }

    pub fn advance(
        &mut self,
        dt: f32,
        map: &Terrain,
        heroes: &mut [&mut HeroState],
        events: &mut Vec<SimEvent>,
        towers: &mut [Tower],
        walls: &[crate::PushableWall],
        bridge_open: bool,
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
                        kind: MinionKind::Warrior,
                        column: 0.0,
                    }
                } else {
                    WaveSlot::new(index, self.mage_majority)
                };
                for lane in 0..map.lanes.len() {
                    for team in [Team::Tide, Team::Gale] {
                        self.pending_spawns.push((lane, team, self.next_wave, slot));
                    }
                }
            }
            self.spawned_in_wave = end;
            if end == count {
                self.until_next += interval - spacing * f32::from(rows - 1);
                self.spawned_in_wave = 0;
                self.next_wave += 1;
                self.mage_majority = !self.mage_majority;
            } else {
                self.until_next += spacing;
            }
        }
        self.pending_spawns.retain(|&(lane, team, wave, slot)| {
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
                wave,
                waypoint: 1,
                march_destination: None,
                attack_cooldown: 0.0,
                attack: None,
                replica_pose: None,
                focus: None,
                nearby_hero: None,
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
                    WaveTarget::Hero(id) | WaveTarget::NearbyHero(id) => heroes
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
            let sheltered_by = unit
                .focus
                .map(|focus| focus.hero)
                .or(unit.nearby_hero)
                .or_else(|| match unit.attack {
                    Some((WaveTarget::NearbyHero(id), _)) => Some(id),
                    _ => None,
                })
                .and_then(|id| body_at(WaveTarget::Hero(id)))
                .and_then(|hero| self.friendly_cover(map, unit.lane, hero));
            let focus = unit
                .focus
                .filter(|_| sheltered_by.is_none())
                .and_then(|mut focus| {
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
                    focus.expires_in -= dt;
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
            let ranged = unit.kind != MinionKind::Warrior;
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
                        sheltered_by
                            .filter(|other| unit.can_chase(map, other.position, MINION_RADIUS))
                            .map(|other| WaveTarget::Minion(other.id))
                    })
                    .or_else(|| {
                        towers
                            .iter()
                            .position(|tower| {
                                !tower.spawn_guard && tower.is_alive() && in_reach(tower.hurtbox())
                            })
                            .map(WaveTarget::Tower)
                    })
                    .or_else(|| {
                        let target = WaveTarget::Core(unit.team.opponent());
                        (waypoint.is_none()
                            && nearest_guard.is_none()
                            && body_at(target).is_some_and(in_reach))
                        .then_some(target)
                    })
                    .or_else(|| {
                        // A hero can tank an idle wave. Passing an engaged wave does
                        // not interrupt it unless the hero damages one of its allies.
                        let locked = unit.nearby_hero.map(WaveTarget::NearbyHero);
                        if locked.and_then(body_at).is_some_and(|body| {
                            in_reach(body)
                                && unit.can_chase(map, body.position, 1.0)
                                && self.friendly_cover(map, unit.lane, body).is_none()
                        }) {
                            return locked;
                        }
                        heroes
                            .iter()
                            .filter(|hero| hero.is_alive())
                            .filter(|hero| {
                                unit.position.distance_squared(hero.position)
                                    <= HERO_ACQUIRE_RANGE.powi(2)
                            })
                            .filter(|hero| in_reach(hero.hurtbox()))
                            .filter(|hero| unit.can_chase(map, hero.position, 1.0))
                            .filter(|hero| {
                                self.near_friendly_minion(map, unit.lane, hero.team, hero.position)
                                    .is_none()
                            })
                            .min_by(|a, b| {
                                unit.position
                                    .distance_squared(a.position)
                                    .total_cmp(&unit.position.distance_squared(b.position))
                                    .then_with(|| a.instance.0.cmp(&b.instance.0))
                            })
                            .map(|hero| WaveTarget::NearbyHero(hero.instance))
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
                (WaveTarget::NearbyHero(_), None) => sheltered_by.is_none(),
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

            let (before, tail) = self.units.split_at_mut(i);
            let (unit, after) = tail.split_first_mut().expect("active minion");
            let mut movement = WaveWalk {
                before,
                after,
                heroes,
                towers,
                walls,
                bridge_open,
            };
            unit.march_destination = waypoint.map(|point| (unit.waypoint, point));
            unit.focus = focus.map(|(focus, _)| focus);
            unit.nearby_hero = match target {
                Some(WaveTarget::NearbyHero(id)) => Some(id),
                _ => None,
            };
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
            let recovering_from_hero_shot = in_range.and_then(|(target, position)| {
                (ranged
                    && unit.attack_cooldown > 0.0
                    && matches!(target, WaveTarget::Hero(_) | WaveTarget::NearbyHero(_))
                    && position.distance_squared(unit.position) < RANGED_RETREAT_DISTANCE.powi(2))
                .then_some(position)
            });
            if let Some(threat) = closest_threat
                .map(|(_, position)| position)
                .or(recovering_from_hero_shot)
            {
                let away = (unit.position - threat).with_y(0.0).normalize_or_zero();
                let start = unit.position;
                movement.steer(
                    unit,
                    map,
                    threat.with_y(start.y) + away * RANGED_STANDOFF,
                    dt,
                    false,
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
                    movement.steer(unit, map, position, dt, true);
                }
            } else if let Some(position) = wave_chase {
                movement.steer(unit, map, position, dt, true);
            } else if let Some(rally) = unit.rally {
                if unit.position.distance_squared(rally) <= 0.08 * 0.08 {
                    unit.rally = None;
                } else {
                    movement.steer(unit, map, rally, dt, false);
                }
            } else if let Some(waypoint) = waypoint {
                if unit.position.distance_squared(waypoint) <= 0.06 * 0.06 {
                    unit.waypoint += 1;
                } else if !queued {
                    movement.steer(unit, map, waypoint, dt, true);
                }
            } else if let Some((_, guard)) = nearest_guard {
                movement.steer(unit, map, guard.position, dt, false);
            } else {
                movement.steer(unit, map, core + Vec3::Y * MINION_RADIUS, dt, false);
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
                WaveTarget::Hero(id) | WaveTarget::NearbyHero(id) => {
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
mod tests;
