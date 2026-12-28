use std::collections::HashMap;

use glam::{IVec2, Vec2, Vec3, Vec3Swizzles};

use crate::{
    BodyPushable, CcKind, CcMask, CcOutcome, CcTracker, CleanseFilter, CollisionFootprint,
    CombatBody, Combatant, CrowdControllable, Damage, Foe, Friend, HeroInstanceId, HeroState,
    HorizontalCollider, HorizontalFriendlyBoundary, HorizontalLine, Hurtbox, MovableContext,
    MovableInteraction, MovablePressure, PhysicalBody, PhysicalShape, SeatMap, SimEvent, Slowable,
    Team, Terrain, Tower, TowerLine,
    physics::{collision::GroundedBody, locomotion::WalkCollider},
};

const WAVE_INTERVAL: f32 = 32.0;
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
const MINION_DUEL_CADENCE: f32 = 1.0;
// Bellring warriors trade one pair at a time instead of attacking in rows.
const ARENA_DUEL_CADENCE: f32 = 0.70;
const MINION_DUEL_DAMAGE: f32 = 7.5;
const ATTACK_CADENCE: f32 = 0.80;
const HERO_ACQUIRE_RANGE: f32 = 2.25;
const AGGRO_RANGE: f32 = 7.5;
const DEFEND_RANGE: f32 = 9.0;
const AGGRO_LEASH: f32 = 6.0;
const AGGRO_SECONDS: f32 = 2.0;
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

pub mod geometry {
    //! Resting model dimensions shared by the renderer and projectile hit shapes.

    use glam::Vec3;

    use super::MinionKind;

    pub const SCALE: f32 = 1.5;
    pub const EYE_CENTER: Vec3 = Vec3::new(0.0, 0.04, -0.29);
    pub const EYE_EDGE: f32 = 0.17;
    pub const MAGE_ORB_CENTER: Vec3 = Vec3::new(0.0, 0.55, 0.0);
    pub const MAGE_ORB_RADIUS: f32 = 0.20;
    pub const SHIELD_RADIUS: f32 = 0.25;
    pub const SHIELD_DEPTH: f32 = 0.095;
    pub const SHIELD_SCALE: Vec3 = Vec3::new(0.34, 1.0, 1.08);
    pub const SHIELD_YAW: f32 = 0.49;

    pub fn hull_size(kind: MinionKind) -> Vec3 {
        match kind {
            MinionKind::Warrior => Vec3::new(0.585, 0.47, 0.63),
            MinionKind::Mage => Vec3::new(0.46, 0.59, 0.48),
            MinionKind::Archer => Vec3::new(0.44, 0.36, 0.70),
        }
    }

    pub fn shield_center(side: f32) -> Vec3 {
        Vec3::new(side * 0.20, 0.035, -0.11)
    }

    pub fn archer_fin_center(side: f32) -> Vec3 {
        Vec3::new(side * 0.16, 0.04, 0.15)
    }

    pub const ARCHER_FIN_SIZE: Vec3 = Vec3::new(0.14, 0.10, 0.43);
    pub const ARCHER_FIN_YAW: f32 = 0.32;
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

fn target_roll(slot: u32, strike: u32, seed: u64) -> u32 {
    let mut value = seed
        ^ (u64::from(slot).wrapping_mul(0x9e37_79b9_7f4a_7c15))
        ^ (u64::from(strike).wrapping_mul(0xbf58_476d_1ce4_e5b9));
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((value ^ (value >> 31)) % 100) as u32
}

#[derive(Debug)]
pub struct Minion {
    pub(crate) id: u32,
    pub(crate) slow_remaining: f32,
    pub(crate) slow_multiplier: f32,
    pub(crate) cc: CcTracker,
    pub(crate) movable_pressure: Option<MovablePressure>,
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
    attack_cadence: f32,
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
        let elapsed = (self.attack_cadence - self.attack_cooldown - seconds_before_tick).max(0.0);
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
            slow_multiplier: if frame.slowed { 0.45 } else { 1.0 },
            cc: CcTracker::default(),
            movable_pressure: None,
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
            attack_cadence: ATTACK_CADENCE,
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
        Slowable::is_slowed(self)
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
    Hero(HeroInstanceId),
    Minion(u32),
    Wall(usize),
}

struct WaveWalk<'a, 'hero> {
    before: &'a mut [Minion],
    after: &'a mut [Minion],
    heroes: &'a mut SeatMap<&'hero mut HeroState>,
    towers: &'a [Tower],
    walls: &'a mut [crate::PushableWall],
    minions_can_push: bool,
    time: f32,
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
        events: &mut Vec<SimEvent>,
    ) {
        let start = unit.position;
        let Some(PhysicalShape::Grounded(mover)) = unit.physical_shape() else {
            return;
        };
        let speed = MINION_SPEED * Slowable::slow_multiplier(unit);
        let pursuing_hero = unit.focus.is_some();
        let team = unit.team;
        // The displaced body must also sweep against neighbors beyond the mover's reach.
        let blocker_reach = dt * MINION_SPEED * 2.0 + 3.0;
        let motion = {
            let colliders = self
                .before
                .iter()
                .chain(self.after.iter())
                .filter(|other| {
                    other.position.xz().distance_squared(start.xz()) <= blocker_reach.powi(2)
                })
                .filter_map(|other| {
                    if pursuing_hero && other.team == team {
                        other.collision_footprint().map(WalkCollider::fixed)
                    } else {
                        WalkCollider::pushable(
                            WaveContact::Minion(other.id),
                            GroundedBody::Minion,
                            other,
                        )
                    }
                })
                .chain(self.heroes.iter().filter_map(|(id, other)| {
                    WalkCollider::pushable(WaveContact::Hero(id), GroundedBody::Hero, &**other)
                }))
                .chain(
                    self.towers
                        .iter()
                        .filter_map(Tower::collision_footprint)
                        .map(WalkCollider::fixed),
                )
                .chain(self.walls.iter().enumerate().filter_map(|(index, wall)| {
                    let response = unit.movable_response(
                        wall,
                        MovableContext {
                            allow_continuous_push: self.minions_can_push,
                            ..Default::default()
                        },
                    );
                    WalkCollider::movable(WaveContact::Wall(index), wall, response)
                }));
            let step = |point: Vec3| {
                map.walk_with_push(
                    mover,
                    (point - start).clamp_length_max(speed * dt),
                    GroundedBody::Minion,
                    self.bridge_open,
                    colliders.clone(),
                )
            };
            let direct = step(destination);
            let minimum_step = (dt * speed * 0.25).powi(2);
            if pursuing_hero && sidestep && direct.displaced.is_none() {
                let forward = (destination - start).with_y(0.0).normalize_or_zero();
                let progress = |position: Vec3| (position - start).dot(forward);
                if progress(direct.position) >= speed * dt * 0.75 {
                    direct
                } else {
                    let side = Vec3::Y.cross(forward) * if unit.column < 0.0 { -1.0 } else { 1.0 };
                    // Compare both shoulders so a blocked preferred side cannot cause a
                    // chase to stall. Preserve some momentum when the routes are similar.
                    let score = |position: Vec3| {
                        let travel = position - start;
                        progress(position) + 0.25 * travel.dot(unit.facing)
                    };
                    [forward + side, forward - side, side, -side]
                        .into_iter()
                        .map(|direction| step(start + direction))
                        .filter(|motion| motion.position.distance_squared(start) >= minimum_step)
                        .max_by(|a, b| score(a.position).total_cmp(&score(b.position)))
                        .unwrap_or(direct)
                }
            } else if sidestep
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
            }
        };
        unit.movable_pressure = None;
        if let Some(WaveContact::Wall(index)) = motion.attempted {
            let wall = &mut self.walls[index];
            wall.record_push_attempt(unit.team, self.time);
            if self.minions_can_push
                && let Some(direction) = (destination - start).with_y(0.0).try_normalize()
            {
                unit.movable_pressure = Some(MovablePressure {
                    wall_id: wall.id(),
                    team: Some(unit.team),
                    direction,
                    strength: 1.0,
                    time: self.time,
                });
            }
        }
        if let Some((target, position)) = motion.displaced {
            match target {
                WaveContact::Hero(id) => {
                    if let Some(hero) = self.heroes.get_mut(id) {
                        hero.position = position;
                    }
                }
                WaveContact::Minion(id) => {
                    self.before
                        .iter_mut()
                        .chain(self.after.iter_mut())
                        .find(|other| other.id == id)
                        .expect("pushed minion")
                        .position = position;
                }
                WaveContact::Wall(index) => {
                    self.walls[index].apply_push(position, self.time, events)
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
        Hurtbox::from_team(self.position, MINION_RADIUS, self.team)
    }

    fn visit_hit_shapes(&self, visit: &mut dyn FnMut(crate::HitShape)) {
        crate::physics::hit_geometry::visit_minion_hit_shapes(self.kind, visit);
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
    pub minions_can_push_movables: bool,
    elapsed: f32,
    until_next: f32,
    spawned_in_wave: u8,
    attacks: Vec<WaveAttack>,
    pending_spawns: Vec<(usize, Team, u32, WaveSlot)>,
    next_wave: u32,
    mage_majority: bool,
    next_id: u32,
    target_seed: u64,
    #[allow(dead_code)]
    rng: crate::SimRng,
}

impl Default for Waves {
    fn default() -> Self {
        Self::with_seed(crate::RandomSeed::from_u64(0))
    }
}

impl Waves {
    pub(crate) fn with_seed(seed: crate::RandomSeed) -> Self {
        Self {
            units: Vec::new(),
            minions_can_push_movables: false,
            elapsed: 0.0,
            until_next: 2.0,
            spawned_in_wave: 0,
            attacks: Vec::new(),
            pending_spawns: Vec::new(),
            next_wave: 0,
            mage_majority: true,
            next_id: 0,
            target_seed: seed.derive("target", 0).as_u64(),
            rng: seed.rng(),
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
    pub fn retaliate(&mut self, map: &Terrain, damage: Damage, attacker_position: Vec3) {
        let Combatant::Hero {
            id, team: attacker, ..
        } = damage.source
        else {
            return;
        };
        let Combatant::Hero { team: defender, .. } = damage.target else {
            return;
        };
        if attacker == defender || damage.amount <= 0.0 {
            return;
        }
        let enemy_minions = || {
            self.units
                .iter()
                .filter(|unit| unit.is_friend_of(defender) && unit.is_alive())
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
        for unit in &mut self.units {
            if unit.is_friend_of(defender)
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
                unit.is_friend_of(team)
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
                unit.is_friend_of(member.team)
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
        let team = hero.team_opt()?;
        let friendly = self.near_friendly_minion(map, lane, team, hero.position)?;
        self.wave_boundary(map, friendly, team)?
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
        let mut walls = walls.to_vec();
        let mut seat_heroes = SeatMap::default();
        for hero in heroes.iter_mut() {
            let id = hero.instance;
            seat_heroes.insert(id, &mut **hero);
        }
        self.advance(dt, map, &mut seat_heroes, events, towers, &mut walls, false)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn advance(
        &mut self,
        dt: f32,
        map: &Terrain,
        heroes: &mut SeatMap<&mut HeroState>,
        events: &mut Vec<SimEvent>,
        towers: &mut [Tower],
        walls: &mut [crate::PushableWall],
        bridge_open: bool,
    ) -> WaveDamage {
        self.elapsed += dt;
        queue_due_row(self, map, dt);
        spawn_pending_minions(self, map, heroes, towers, walls);

        let grid = build_wave_grid(&self.units);
        // Collect hits first so minions on both teams can release strikes on the same tick.
        self.attacks.clear();
        let mut reachable = Vec::new();
        for i in 0..self.units.len() {
            let unit = &self.units[i];
            if !unit.is_alive() {
                continue;
            }
            let field = WaveField {
                waves: self,
                map,
                grid: &grid,
                heroes,
                towers,
            };
            let plan = plan_minion(&field, unit, dt, &mut reachable);
            let (before, tail) = self.units.split_at_mut(i);
            let (unit, after) = tail.split_first_mut().expect("active minion");
            let mut movement = WaveWalk {
                before,
                after,
                heroes,
                towers,
                walls,
                minions_can_push: self.minions_can_push_movables,
                time: self.elapsed,
                bridge_open,
            };
            advance_minion(
                unit,
                plan,
                &mut movement,
                map,
                dt,
                events,
                &mut self.attacks,
            );
        }
        apply_wave_attacks(&mut self.units, &mut self.attacks, heroes, towers, events)
    }
}

type WaveGrid = HashMap<IVec2, Vec<usize>>;
type WaveAttack = (Combatant, WaveTarget, f32, f32);

struct WaveField<'a, 'hero> {
    waves: &'a Waves,
    map: &'a Terrain,
    grid: &'a WaveGrid,
    heroes: &'a SeatMap<&'hero mut HeroState>,
    towers: &'a [Tower],
}

#[derive(Clone, Copy)]
struct HeroPursuit {
    focus: HeroFocus,
    destination: Option<Vec3>,
}

struct MinionPlan {
    core: Vec3,
    waypoint: Option<Vec3>,
    guard_position: Option<Vec3>,
    focus: Option<HeroPursuit>,
    target: Option<WaveTarget>,
    in_range: Option<(WaveTarget, Vec3)>,
    wave_chase: Option<Vec3>,
    attack: Option<(WaveTarget, f32)>,
    aim: Option<(Hurtbox, bool)>,
    closest_threat: Option<Vec3>,
    queued: bool,
}

fn queue_due_row(waves: &mut Waves, map: &Terrain, dt: f32) {
    waves.until_next -= dt;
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
    if waves.until_next <= 0.0 {
        let end = waves.spawned_in_wave.saturating_add(row_width).min(count);
        for index in waves.spawned_in_wave..end {
            let slot = if arena.is_some() {
                WaveSlot {
                    kind: MinionKind::Warrior,
                    column: 0.0,
                }
            } else {
                WaveSlot::new(index, waves.mage_majority)
            };
            for lane in 0..map.lanes.len() {
                for team in [Team::Tide, Team::Gale] {
                    waves
                        .pending_spawns
                        .push((lane, team, waves.next_wave, slot));
                }
            }
        }
        waves.spawned_in_wave = end;
        if end == count {
            waves.until_next += interval - spacing * f32::from(rows - 1);
            waves.spawned_in_wave = 0;
            waves.next_wave += 1;
            waves.mage_majority = !waves.mage_majority;
        } else {
            waves.until_next += spacing;
        }
    }
}

fn spawn_pending_minions(
    waves: &mut Waves,
    map: &Terrain,
    heroes: &SeatMap<&mut HeroState>,
    towers: &[Tower],
    walls: &[crate::PushableWall],
) {
    let count = map.minions_per_wave.get();
    let arena = map.arena_site();
    waves.pending_spawns.retain(|&(lane, team, wave, slot)| {
        let origin = map.wave_endpoint(team) + Vec3::Y * MINION_RADIUS;
        let blockers = heroes
            .values()
            .filter_map(|hero| hero.collision_footprint())
            .chain(waves.units.iter().filter_map(Minion::collision_footprint))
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
        waves.units.push(Minion {
            id: waves.next_id,
            slow_remaining: 0.0,
            slow_multiplier: 1.0,
            cc: CcTracker::default(),
            movable_pressure: None,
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
            attack_cadence: ATTACK_CADENCE,
            attack: None,
            replica_pose: None,
            focus: None,
            nearby_hero: None,
            rally: None,
        });
        waves.next_id += 1;
        false
    });
}

fn wave_cell(position: Vec3) -> IVec2 {
    (position.xz() / WAVE_ENGAGEMENT_RANGE).floor().as_ivec2()
}

fn build_wave_grid(units: &[Minion]) -> WaveGrid {
    let mut grid: HashMap<_, Vec<usize>> = HashMap::new();
    for (index, unit) in units.iter().enumerate() {
        if unit.is_alive() {
            grid.entry(wave_cell(unit.position))
                .or_default()
                .push(index);
        }
    }
    grid
}

fn nearby_minions<'a>(
    field: &'a WaveField<'_, '_>,
    position: Vec3,
) -> impl Iterator<Item = &'a Minion> {
    let origin = wave_cell(position);
    (-1..=1)
        .flat_map(move |z| (-1..=1).map(move |x| origin + IVec2::new(x, z)))
        .filter_map(|cell| field.grid.get(&cell))
        .flatten()
        .map(|&index| &field.waves.units[index])
}

fn can_strike(map: &Terrain, unit: &Minion, body: Hurtbox) -> bool {
    let reach = unit.kind.reach() - MINION_RADIUS + body.radius;
    body.is_foe_of(unit.team)
        && unit.position.distance_squared(body.position) <= reach * reach
        && map
            .sphere_cast(unit.position.to_array(), body.position.to_array(), 0.03)
            .is_none()
}

fn target_body(field: &WaveField<'_, '_>, target: WaveTarget) -> Option<Hurtbox> {
    match target {
        WaveTarget::Minion(id) => {
            let index = field
                .waves
                .units
                .binary_search_by_key(&id, |unit| unit.id)
                .ok()?;
            let other = &field.waves.units[index];
            other.is_alive().then(|| Hurtbox {
                position: other.previous,
                ..other.hurtbox()
            })
        }
        WaveTarget::Hero(id) | WaveTarget::NearbyHero(id) => field
            .heroes
            .get(id)
            .filter(|hero| hero.is_alive())
            .map(|hero| hero.hurtbox()),
        WaveTarget::Tower(index) => field
            .towers
            .get(index)
            .filter(|tower| tower.is_alive())
            .map(Tower::hurtbox),
        WaveTarget::Core(team) => Some(Hurtbox::from_team(
            field.map.core_position(team) + Vec3::Y * MINION_RADIUS,
            CORE_RADIUS,
            team,
        )),
    }
}

fn track_hero_focus<'a>(
    field: &'a WaveField<'_, '_>,
    unit: &Minion,
    dt: f32,
) -> (Option<HeroPursuit>, Option<&'a Minion>) {
    let sheltered_by = unit
        .focus
        .map(|focus| focus.hero)
        .or(unit.nearby_hero)
        .or(match unit.attack {
            Some((WaveTarget::NearbyHero(id), _)) => Some(id),
            _ => None,
        })
        .and_then(|id| target_body(field, WaveTarget::Hero(id)))
        .and_then(|hero| field.waves.friendly_cover(field.map, unit.lane, hero));
    let focus = unit.focus.and_then(|mut focus| {
        let body = target_body(field, WaveTarget::Hero(focus.hero))?;
        let within_leash = unit.position.distance_squared(body.position)
            <= AGGRO_RANGE * AGGRO_RANGE
            && unit.rally.is_none_or(|rally| {
                rally.distance_squared(unit.position) < AGGRO_LEASH * AGGRO_LEASH
            });
        if !within_leash {
            return None;
        }
        let reachable = unit.can_chase(field.map, body.position, 1.0);
        focus.unseen_for = if reachable {
            0.0
        } else {
            focus.unseen_for + dt
        };
        focus.expires_in -= dt;
        (focus.expires_in > 0.0 && focus.unseen_for < LOST_SIGHT_GRACE).then_some(HeroPursuit {
            focus,
            destination: reachable.then_some(body.position),
        })
    });
    (focus, sheltered_by)
}

fn march_waypoint(map: &Terrain, unit: &Minion, core: Vec3) -> Option<Vec3> {
    unit.march_destination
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
        })
}

fn nearest_core_guard<'a>(
    map: &Terrain,
    towers: &'a [Tower],
    unit: &Minion,
    waypoint: Option<Vec3>,
) -> Option<(usize, &'a Tower)> {
    (map.arena_site().is_none() && waypoint.is_none())
        .then(|| {
            towers
                .iter()
                .enumerate()
                .filter(|(_, tower)| {
                    tower.is_foe_of(unit.team)
                        && tower.line == TowerLine::CoreGuard
                        && tower.is_alive()
                })
                .min_by(|(_, a), (_, b)| {
                    unit.position
                        .distance_squared(a.position)
                        .total_cmp(&unit.position.distance_squared(b.position))
                })
        })
        .flatten()
}

fn opposing_wave_target(
    field: &WaveField<'_, '_>,
    unit: &Minion,
    seek_enemy: bool,
    reachable: &mut Vec<(f32, u32)>,
) -> (Option<WaveTarget>, Option<Vec3>) {
    let ranged = unit.kind != MinionKind::Warrior;
    reachable.clear();
    let mut closest_chase = None;
    let mut closest_threat = None;
    if seek_enemy {
        for other in nearby_minions(field, unit.position).filter(|other| other.is_foe_of(unit.team))
        {
            let gap = unit.position.distance_squared(other.previous);
            let body = Hurtbox {
                position: other.previous,
                ..other.hurtbox()
            };
            if can_strike(field.map, unit, body) {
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
                && unit.can_chase(field.map, body.position, MINION_RADIUS)
            {
                closest_chase = Some((gap, other.id));
            }
        }
    }
    reachable.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    // Spawn IDs alternate teams. Give mirrored slots the same target roll so
    // random focus fire alone does not cause a lane to snowball.
    let roll = target_roll(unit.id / 2, unit.strike_count, field.waves.target_seed);
    let rank = target_rank(roll, reachable.len());
    let opposing_minion = reachable
        .get(rank)
        .copied()
        .or(closest_chase)
        .map(|(_, id)| WaveTarget::Minion(id));
    (
        opposing_minion,
        closest_threat.map(|(_, position)| position),
    )
}

fn nearby_hero_target(field: &WaveField<'_, '_>, unit: &Minion) -> Option<WaveTarget> {
    // A hero can tank an idle wave. Passing an engaged wave does
    // not interrupt it unless the hero damages one of its allies.
    let locked = unit.nearby_hero.map(WaveTarget::NearbyHero);
    if locked
        .and_then(|target| target_body(field, target))
        .is_some_and(|body| {
            can_strike(field.map, unit, body)
                && unit.can_chase(field.map, body.position, 1.0)
                && field
                    .waves
                    .friendly_cover(field.map, unit.lane, body)
                    .is_none()
        })
    {
        return locked;
    }
    field
        .heroes
        .values()
        .filter(|hero| hero.is_alive())
        .filter(|hero| unit.position.distance_squared(hero.position) <= HERO_ACQUIRE_RANGE.powi(2))
        .filter(|hero| can_strike(field.map, unit, hero.hurtbox()))
        .filter(|hero| unit.can_chase(field.map, hero.position, 1.0))
        .filter(|hero| {
            field
                .waves
                .near_friendly_minion(field.map, unit.lane, hero.team, hero.position)
                .is_none()
        })
        .min_by(|a, b| {
            unit.position
                .distance_squared(a.position)
                .total_cmp(&unit.position.distance_squared(b.position))
                .then_with(|| a.instance.0.cmp(&b.instance.0))
        })
        .map(|hero| WaveTarget::NearbyHero(hero.instance))
}

fn choose_wave_target(
    field: &WaveField<'_, '_>,
    unit: &Minion,
    opposing_minion: Option<WaveTarget>,
    sheltered_by: Option<&Minion>,
    waypoint: Option<Vec3>,
    nearest_guard: Option<(usize, &Tower)>,
) -> Option<WaveTarget> {
    opposing_minion
        .or_else(|| {
            sheltered_by
                .filter(|other| unit.can_chase(field.map, other.position, MINION_RADIUS))
                .map(|other| WaveTarget::Minion(other.id))
        })
        .or_else(|| {
            field
                .towers
                .iter()
                .position(|tower| {
                    !tower.spawn_guard
                        && tower.is_alive()
                        && can_strike(field.map, unit, tower.hurtbox())
                })
                .map(WaveTarget::Tower)
        })
        .or_else(|| {
            let target = WaveTarget::Core(unit.team.opponent());
            (waypoint.is_none()
                && nearest_guard.is_none()
                && target_body(field, target).is_some_and(|body| can_strike(field.map, unit, body)))
            .then_some(target)
        })
        .or_else(|| nearby_hero_target(field, unit))
        .or_else(|| nearest_guard.map(|(index, _)| WaveTarget::Tower(index)))
        .or_else(|| {
            (field.map.arena_site().is_none() && waypoint.is_none())
                .then_some(WaveTarget::Core(unit.team.opponent()))
        })
}

fn plan_minion(
    field: &WaveField<'_, '_>,
    unit: &Minion,
    dt: f32,
    reachable: &mut Vec<(f32, u32)>,
) -> MinionPlan {
    let (focus, sheltered_by) = track_hero_focus(field, unit, dt);
    let core = field.map.core_position(unit.team.opponent());
    let waypoint = march_waypoint(field.map, unit, core);
    let nearest_guard = nearest_core_guard(field.map, field.towers, unit, waypoint);
    let (opposing_minion, closest_threat) =
        opposing_wave_target(field, unit, focus.is_none(), reachable);
    let target = match focus {
        Some(pursuit) => Some(WaveTarget::Hero(pursuit.focus.hero)),
        None => choose_wave_target(
            field,
            unit,
            opposing_minion,
            sheltered_by,
            waypoint,
            nearest_guard,
        ),
    };
    let in_range = target.and_then(|kind| {
        if focus.is_some_and(|pursuit| pursuit.destination.is_none()) {
            return None;
        }
        target_body(field, kind)
            .filter(|body| can_strike(field.map, unit, *body))
            .map(|body| (kind, body.position))
    });
    let wave_chase = target
        .filter(|target| in_range.is_none() && matches!(target, WaveTarget::Minion(_)))
        .and_then(|target| target_body(field, target))
        .map(|body| body.position);
    let attack = unit.attack.filter(|(kind, _)| match (kind, focus) {
        (WaveTarget::Hero(locked), Some(pursuit)) => *locked == pursuit.focus.hero,
        (WaveTarget::Hero(_), None) | (_, Some(_)) => false,
        (WaveTarget::NearbyHero(_), None) => sheltered_by.is_none(),
        (_, None) => true,
    });
    let aim = attack.and_then(|(kind, _)| {
        target_body(field, kind).map(|body| {
            let reachable = focus.is_none_or(|pursuit| pursuit.destination.is_some());
            (body, reachable && can_strike(field.map, unit, body))
        })
    });
    let queued = attack.is_none()
        && in_range.is_none()
        && focus.is_none()
        && unit.rally.is_none()
        && wave_chase
            .filter(|_| field.map.arena_site().is_some())
            .or(waypoint)
            .is_some_and(|point| {
                let forward = (point - unit.position).with_y(0.0);
                nearby_minions(field, unit.position).any(|other| {
                    let gap = other.previous - unit.position;
                    other.is_friend_of(unit.team)
                        && other.lane == unit.lane
                        && gap.length_squared() < MARCH_SPACING.powi(2)
                        && gap.dot(forward.normalize_or_zero()) > gap.length() * 0.8
                })
            });
    MinionPlan {
        core,
        waypoint,
        guard_position: nearest_guard.map(|(_, guard)| guard.position),
        focus,
        target,
        in_range,
        wave_chase,
        attack,
        aim,
        closest_threat,
        queued,
    }
}

fn advance_minion(
    unit: &mut Minion,
    plan: MinionPlan,
    movement: &mut WaveWalk<'_, '_>,
    map: &Terrain,
    dt: f32,
    events: &mut Vec<SimEvent>,
    attacks: &mut Vec<WaveAttack>,
) {
    let MinionPlan {
        core,
        waypoint,
        guard_position,
        focus,
        target,
        in_range,
        wave_chase,
        attack,
        aim,
        closest_threat,
        queued,
    } = plan;
    let ranged = unit.kind != MinionKind::Warrior;
    unit.march_destination = waypoint.map(|point| (unit.waypoint, point));
    unit.focus = focus.map(|pursuit| pursuit.focus);
    unit.nearby_hero = match target {
        Some(WaveTarget::NearbyHero(id)) => Some(id),
        _ => None,
    };
    unit.slow_remaining = (unit.slow_remaining - dt).max(0.0);
    if unit.slow_remaining <= 0.0 {
        unit.slow_multiplier = 1.0;
    }
    unit.cc.tick(dt);
    unit.attack_cooldown = (unit.attack_cooldown - dt).max(0.0);
    let cc = unit.cc_mask();
    if cc.blocks_attacks() {
        unit.attack = None;
        return;
    }
    if unit.attack.is_some() && attack.is_none() {
        unit.attack = None;
        unit.attack_cooldown = 0.0;
    }
    if let Some(attack) = attack {
        advance_strike(unit, attack, aim, dt, events, attacks);
        return;
    }
    let recovering_from_hero_shot = in_range.and_then(|(target, position)| {
        (ranged
            && unit.attack_cooldown > 0.0
            && matches!(target, WaveTarget::Hero(_) | WaveTarget::NearbyHero(_))
            && position.distance_squared(unit.position) < RANGED_RETREAT_DISTANCE.powi(2))
        .then_some(position)
    });
    if !cc.blocks_movement()
        && let Some(threat) = closest_threat.or(recovering_from_hero_shot)
    {
        let away = (unit.position - threat).with_y(0.0).normalize_or_zero();
        let start = unit.position;
        movement.steer(
            unit,
            map,
            threat.with_y(start.y) + away * RANGED_STANDOFF,
            dt,
            false,
            events,
        );
        if unit.position.distance_squared(start) > 0.001_f32.powi(2) {
            unit.turn(threat - unit.position);
            return;
        }
    }
    if let Some((kind, aim)) = in_range {
        unit.turn(aim - unit.position);
        if unit.attack_cooldown <= 0.0 {
            unit.strike_count = unit.strike_count.wrapping_add(1);
            unit.attack = Some((kind, ATTACK_WINDUP));
            unit.attack_cadence = if matches!(kind, WaveTarget::Minion(_)) {
                if map.arena_site().is_some() {
                    ARENA_DUEL_CADENCE
                } else {
                    MINION_DUEL_CADENCE
                }
            } else {
                ATTACK_CADENCE
            };
            unit.attack_cooldown = unit.attack_cadence;
        }
        return;
    }
    if cc.blocks_movement() {
        return;
    }
    if let Some(pursuit) = focus {
        if let Some(position) = pursuit.destination {
            movement.steer(unit, map, position, dt, true, events);
        }
    } else if let Some(position) = wave_chase {
        // A single-file wave must not push its front fighter through the enemy.
        if !queued || map.arena_site().is_none() {
            movement.steer(unit, map, position, dt, true, events);
        }
    } else if let Some(rally) = unit.rally {
        if unit.position.distance_squared(rally) <= 0.08 * 0.08 {
            unit.rally = None;
        } else {
            movement.steer(unit, map, rally, dt, false, events);
        }
    } else if let Some(waypoint) = waypoint {
        if unit.position.distance_squared(waypoint) <= 0.06 * 0.06 {
            unit.waypoint += 1;
        } else if !queued {
            movement.steer(unit, map, waypoint, dt, true, events);
        }
    } else if let Some(guard) = guard_position {
        movement.steer(unit, map, guard, dt, false, events);
    } else {
        movement.steer(unit, map, core + Vec3::Y * MINION_RADIUS, dt, false, events);
    }
}

fn advance_strike(
    unit: &mut Minion,
    (kind, remaining): (WaveTarget, f32),
    aim: Option<(Hurtbox, bool)>,
    dt: f32,
    events: &mut Vec<SimEvent>,
    attacks: &mut Vec<WaveAttack>,
) {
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
            attacks.push((
                unit.combatant(),
                kind,
                tick_fraction,
                unit.kind.damage_multiplier(),
            ));
        }
    }
}

fn apply_wave_attacks(
    units: &mut [Minion],
    attacks: &mut Vec<WaveAttack>,
    heroes: &mut SeatMap<&mut HeroState>,
    towers: &mut [Tower],
    events: &mut Vec<SimEvent>,
) -> WaveDamage {
    let mut damage = WaveDamage::default();
    attacks.sort_by(|a, b| a.2.total_cmp(&b.2));
    for (source, target, tick_fraction, multiplier) in attacks.drain(..) {
        let banner_mult = if let Combatant::Minion { team, id } = source
            && let Ok(src_idx) = units.binary_search_by_key(&id, |unit| unit.id)
        {
            crate::bodies::neutral::tempest_banner_minion_multiplier(
                team,
                units[src_idx].position,
                heroes.values().map(|h| &**h),
            )
        } else {
            1.0
        };
        let multiplier = multiplier * banner_mult;
        match target {
            WaveTarget::Minion(id) => {
                if let Ok(index) = units.binary_search_by_key(&id, |unit| unit.id) {
                    units[index].receive_hit_at(
                        source,
                        MINION_DUEL_DAMAGE * multiplier,
                        tick_fraction,
                        events,
                    );
                }
            }
            WaveTarget::Hero(id) | WaveTarget::NearbyHero(id) => {
                if let Some(target) = heroes.get_mut(id) {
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

impl BodyPushable for Minion {
    fn push_transfer(&self) -> f32 {
        0.65
    }
}

impl Slowable for Minion {
    fn apply_slow(&mut self, multiplier: f32, duration: f32) -> bool {
        if !self.is_alive()
            || !duration.is_finite()
            || duration <= 0.0
            || !multiplier.is_finite()
            || multiplier >= 1.0
            || self.cc.is_cc_immune()
        {
            return false;
        }
        let multiplier = multiplier.clamp(0.05, 1.0);
        if self.slow_remaining > 0.0
            && self.slow_multiplier <= multiplier
            && self.slow_remaining >= duration - 0.1
        {
            return false;
        }
        if self.slow_remaining <= 0.0 || multiplier < self.slow_multiplier {
            self.slow_multiplier = multiplier;
        }
        self.slow_remaining = self.slow_remaining.max(duration);
        true
    }

    fn is_slowed(&self) -> bool {
        self.slow_remaining > 0.0 && self.slow_multiplier < 1.0
    }

    fn slow_multiplier(&self) -> f32 {
        if self.is_slowed() {
            self.slow_multiplier
        } else {
            1.0
        }
    }
}

impl CrowdControllable for Minion {
    fn cc_mask(&self) -> CcMask {
        self.cc.mask(self.is_slowed())
    }

    fn apply_cc(&mut self, kind: CcKind, base_duration: f32) -> CcOutcome {
        if !self.is_alive() || !base_duration.is_finite() || base_duration <= 0.0 {
            return CcOutcome::IgnoredWeaker;
        }
        if self.cc.is_cc_immune() {
            return CcOutcome::BlockedByImmunity;
        }
        match kind {
            CcKind::Slow { multiplier } => {
                if self.apply_slow(multiplier, base_duration) {
                    CcOutcome::Applied {
                        effective_duration: base_duration,
                        dr_stacks: 0,
                    }
                } else {
                    CcOutcome::IgnoredWeaker
                }
            }
            CcKind::Root | CcKind::Silence | CcKind::Stun => {
                let outcome = self.cc.apply_hard_cc(kind, base_duration);
                if matches!(outcome, CcOutcome::Applied { .. }) && kind.blocks_attacks() {
                    self.attack = None;
                }
                outcome
            }
        }
    }

    fn grant_cc_immunity(&mut self, duration: f32) {
        self.cc.grant_cc_immunity(duration);
    }

    fn cleanse(&mut self, filter: CleanseFilter) -> usize {
        let mut removed = 0;
        if matches!(filter, CleanseFilter::SlowsOnly | CleanseFilter::AllCc) && self.is_slowed() {
            self.slow_remaining = 0.0;
            self.slow_multiplier = 1.0;
            removed += 1;
        }
        if matches!(filter, CleanseFilter::HardCcOnly | CleanseFilter::AllCc) {
            removed += self.cc.cleanse_hard_cc();
        }
        removed
    }
}

impl HorizontalCollider for Minion {
    fn collision_footprint(&self) -> Option<CollisionFootprint> {
        self.is_alive()
            .then(|| CollisionFootprint::minion(self.position))
    }
}

#[cfg(test)]
mod tests;
