use glam::{Vec2, Vec3, Vec3Swizzles};
mod contested;
mod terrain_impulse;

pub(crate) const EXPRESS_DASH_DISTANCE: f32 = 13.5;
pub use contested::ContestedPushTransition;
use parry3d::{
    math::{Pose, Vector},
    query::{ShapeCastOptions, cast_shapes},
    shape::{Ball, Cuboid, Shape},
};
use serde::{Deserialize, Serialize};
pub(crate) use terrain_impulse::TerrainImpulse;
pub use terrain_impulse::{TerrainImpulseSource, TerrainImpulseTransition};

use super::collision::{GroundedBody, SweepHit};

use crate::{
    CombatBody, Combatant, HERO_CAPSULE_RADIUS, HeroId, HeroInstanceId, HeroState, MINION_RADIUS,
    MatchState, Terrain,
    terrain::{CoreSite, TerrainBox},
};

/// Living movement blockers share this footprint independently of their weapon hurtboxes.
pub trait HorizontalCollider {
    fn collision_footprint(&self) -> Option<CollisionFootprint>;
}

/// A body that can be displaced by another body walking into it.
pub trait BodyPushable: HorizontalCollider {
    /// Fraction of the mover's unused normal displacement transferred on contact.
    fn push_transfer(&self) -> f32;
}

/// Fixed geometry that blocks motion and never receives a push.
pub trait BodyUnpushable {}

impl BodyUnpushable for Terrain {}
impl BodyUnpushable for TerrainBox {}
impl BodyUnpushable for CoreSite {}

fn fixed_footprint(
    body: &(impl BodyUnpushable + HorizontalCollider),
) -> Option<CollisionFootprint> {
    body.collision_footprint()
}

#[derive(Clone, Copy, Debug)]
pub struct CollisionFootprint {
    pub position: Vec3,
    pub radius: f32,
    pub bottom: f32,
    pub top: f32,
    axis: Vec3,
    lobe_radius: f32,
    wall_half: Option<Vec2>,
    phaseable: bool,
}

/// A wall with the same box geometry as map cover and a resistance to shoving.
#[derive(Clone, Debug)]
pub struct PushableWall {
    id: u32,
    bounds: TerrainBox,
    transfer: f32,
    rail: Option<PushRail>,
    last_push: Option<f32>,
    last_push_attempt: [Option<f32>; 2],
    contest: Option<(f32, bool)>,
    surface: crate::PushSurface,
    kind: crate::PushableKind,
    screen: Option<crate::FoldingScreen>,
    gate_phase: GatePhase,
}

#[derive(Debug)]
pub(crate) struct ExpressDash {
    owner: HeroInstanceId,
    start: Vec3,
    origin: Vec3,
    target: Vec3,
    last_safe: Vec3,
    elapsed: f32,
    duration: f32,
    retreating: bool,
    forward: Vec3,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExpressDashTransition {
    Started,
    Completed,
    Blocked,
    Cancelled,
}

/// The immutable identity and shape of a wall created during a match.
/// Positions and gate states are carried alongside this metadata in snapshots.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DynamicPushableFrame {
    pub id: u32,
    pub bounds: TerrainBox,
    pub transfer: f32,
    pub surface: crate::PushSurface,
    pub kind: crate::PushableKind,
    pub screen: Option<crate::FoldingScreen>,
    pub rail: Option<([f32; 3], [f32; 3], f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum GatePhase {
    Sliding,
    Latched { remaining: f32 },
    Closing,
    Cooldown { remaining: f64 },
}

const GATE_LATCH_SECONDS: f32 = 90.0;
const GATE_COOLDOWN_SECONDS: f64 = 180.0;
const GATE_SPRING_SPEED: f32 = 0.25;
const GATE_RETURN_SPEED: f32 = 3.0;
const GATE_PUSH_GRACE: f32 = 0.25;

/// A one-way rail limits a wall to a fixed distance along its opening direction.
#[derive(Clone, Copy, Debug)]
struct PushRail {
    origin: Vec3,
    direction: Vec3,
    distance: f32,
}

impl PushableWall {
    pub(crate) fn record_push_attempt(&mut self, team: crate::Team, time: f32) {
        if self.screen.is_some() {
            let index = match team {
                crate::Team::Tide => 0,
                crate::Team::Gale => 1,
            };
            self.last_push_attempt[index] = Some(time);
        }
    }

    pub(crate) fn apply_push(&mut self, end: Vec3, time: f32, events: &mut Vec<crate::SimEvent>) {
        if self.last_push.is_none_or(|last| time - last > 0.3) {
            events.push(crate::SimEvent::TerrainPushStarted {
                one_way: self.rail.is_some(),
            });
        }
        self.last_push = Some(time);
        self.bounds.center = end.to_array();
        if let Some(rail) = self.rail
            && (end - rail.origin).dot(rail.direction) >= rail.distance - 0.001
            && matches!(self.gate_phase, GatePhase::Sliding)
        {
            self.bounds.center = (rail.origin + rail.direction * rail.distance).to_array();
            self.gate_phase = GatePhase::Latched {
                remaining: GATE_LATCH_SECONDS,
            };
        }
    }

    pub fn id(&self) -> u32 {
        self.id
    }
    pub fn bounds(&self) -> &TerrainBox {
        &self.bounds
    }

    pub fn opening_direction(&self) -> Option<[f32; 3]> {
        self.rail.map(|rail| rail.direction.to_array())
    }

    pub(crate) fn set_surface(&mut self, surface: crate::PushSurface) {
        self.surface = surface;
    }

    pub(crate) fn set_kind(&mut self, kind: crate::PushableKind) {
        self.kind = kind;
    }

    pub fn kind(&self) -> crate::PushableKind {
        self.kind
    }

    pub fn folding_screen(&self) -> Option<&crate::FoldingScreen> {
        self.screen.as_ref()
    }

    pub(crate) fn damage_screen(&mut self, damage: f32) -> bool {
        self.screen
            .as_mut()
            .is_some_and(|screen| screen.damage(damage))
    }

    pub fn is_latched(&self) -> bool {
        matches!(self.gate_phase, GatePhase::Latched { .. })
    }

    /// True only during the lockout following a fully opened gate's return.
    pub fn is_cooling_down(&self) -> bool {
        matches!(self.gate_phase, GatePhase::Cooldown { .. })
    }

    pub fn surface(&self) -> crate::PushSurface {
        self.surface
    }

    pub fn opening_rail(&self) -> Option<([f32; 3], [f32; 3], f32)> {
        self.rail.map(|rail| {
            (
                rail.origin.to_array(),
                rail.direction.to_array(),
                rail.distance,
            )
        })
    }

    pub(crate) fn sphere_cast(&self, from: Vec3, to: Vec3, radius: f32) -> Option<f32> {
        self.sphere_contact(from, to, radius)
            .map(|(fraction, _)| fraction)
    }

    pub(crate) fn sphere_contact(&self, from: Vec3, to: Vec3, radius: f32) -> Option<(f32, Vec3)> {
        use crate::{PhysicalBody, PhysicalShape};
        let hit = PhysicalShape::Sphere {
            center: from,
            radius,
        }
        .sweep_against(self.physical_shape()?, to - from)?;
        Some((hit.fraction, hit.normal))
    }

    pub fn motion_rule(&self) -> crate::MotionRule {
        match self.rail {
            Some(rail) => crate::MotionRule::OneWay(crate::OneWayRail {
                origin: rail.origin,
                direction: rail.direction,
                distance: rail.distance,
            }),
            None => crate::MotionRule::Free(crate::FreeHorizontal),
        }
    }
}

impl crate::Movable for PushableWall {
    fn movable_id(&self) -> u32 {
        self.id
    }

    fn push_transfer(&self) -> f32 {
        self.transfer
    }

    fn surface(&self) -> crate::PushSurface {
        self.surface
    }

    fn owner(&self) -> Option<(crate::Team, HeroInstanceId)> {
        self.screen
            .as_ref()
            .map(|screen| (screen.team, HeroInstanceId(screen.owner)))
    }

    fn allows_push(&self, pusher: Vec3, direction: Vec3) -> bool {
        use crate::MotionConstraint;
        matches!(self.gate_phase, GatePhase::Sliding)
            && self.screen.as_ref().is_none_or(|screen| screen.is_solid())
            && self.motion_rule().allows_push(
                Vec3::from_array(self.bounds.center),
                pusher,
                direction,
            )
    }

    fn constrain_move(&self, delta: Vec3) -> crate::ConstrainedMove {
        use crate::MotionConstraint;
        self.motion_rule()
            .constrain(Vec3::from_array(self.bounds.center), delta)
    }

    fn apply_displacement(&mut self, end: Vec3, time: f32, events: &mut Vec<crate::SimEvent>) {
        self.apply_push(end, time, events);
    }
}

impl crate::Damageable for PushableWall {
    fn can_be_damaged_by(&self, _: crate::Team) -> bool {
        // Folding screens can be destroyed by either team.
        self.screen.as_ref().is_some_and(|screen| screen.is_solid())
    }

    fn target_hurtbox(&self) -> crate::Hurtbox {
        let size = Vec3::from_array(self.bounds.size);
        crate::Hurtbox {
            position: Vec3::from_array(self.bounds.center),
            radius: size.x.max(size.z) * 0.5,
            team: self
                .screen
                .as_ref()
                .map_or(crate::Team::Tide, |screen| screen.team),
        }
    }

    fn visit_target_shapes(&self, visit: &mut dyn FnMut(crate::HitShape)) {
        visit(crate::HitShape::Box {
            center: Vec3::ZERO,
            rotation: glam::Quat::IDENTITY,
            size: Vec3::from_array(self.bounds.size),
        });
    }

    fn apply_damage(&mut self, _: crate::Team, amount: f32) -> f32 {
        let before = self.screen.as_ref().map_or(0.0, |screen| screen.health);
        if !self.damage_screen(amount) {
            return 0.0;
        }
        let after = self.screen.as_ref().map_or(0.0, |screen| screen.health);
        (before - after).max(0.0)
    }
}

impl BodyPushable for PushableWall {
    fn push_transfer(&self) -> f32 {
        self.transfer
    }
}

impl HorizontalCollider for PushableWall {
    fn collision_footprint(&self) -> Option<CollisionFootprint> {
        if self
            .screen
            .as_ref()
            .is_some_and(|screen| !screen.is_solid())
        {
            return None;
        }
        Some(self.full_footprint())
    }
}

impl PushableWall {
    fn full_footprint(&self) -> CollisionFootprint {
        box_footprint(&self.bounds)
    }
}

pub(crate) fn box_footprint(bounds: &TerrainBox) -> CollisionFootprint {
    let half = Vec3::from_array(bounds.size) * 0.5;
    CollisionFootprint {
        position: bounds.center.into(),
        radius: half.xz().length(),
        bottom: -half.y,
        top: half.y,
        axis: Vec3::ZERO,
        lobe_radius: 0.0,
        wall_half: Some(half.xz()),
        phaseable: false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PushTarget {
    Combatant(Combatant),
    Wall(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BodyInteraction {
    Block,
    PassThrough,
}

impl CollisionFootprint {
    pub const fn hero_radii(kit: HeroId) -> (f32, f32) {
        match kit {
            HeroId::Brann => (HERO_CAPSULE_RADIUS, 0.31),
            HeroId::Sable => (0.49, 0.23),
            HeroId::Ione => (0.50, 0.24),
            HeroId::Pip => (0.43, 0.20),
        }
    }

    pub const fn hero_lobe_radius(kit: HeroId) -> f32 {
        Self::hero_radii(kit).1
    }

    pub fn hero(kit: HeroId, position: Vec3, facing: Vec3) -> Self {
        let (radius, lobe_radius) = Self::hero_radii(kit);
        Self {
            position,
            radius,
            bottom: -1.0,
            top: if kit == HeroId::Pip { 0.75 } else { 1.22 },
            axis: facing.cross(Vec3::Y).normalize_or_zero() * (radius - lobe_radius),
            lobe_radius,
            wall_half: None,
            phaseable: true,
        }
    }

    pub fn minion(position: Vec3) -> Self {
        Self {
            position,
            radius: MINION_RADIUS,
            bottom: -MINION_RADIUS,
            top: 0.36,
            axis: Vec3::ZERO,
            lobe_radius: MINION_RADIUS,
            wall_half: None,
            phaseable: true,
        }
    }

    pub(crate) fn terrain_probe(position: Vec3) -> Self {
        Self {
            radius: HERO_CAPSULE_RADIUS,
            lobe_radius: HERO_CAPSULE_RADIUS,
            ..Self::minion(position)
        }
    }

    pub fn tower(position: Vec3) -> Self {
        Self {
            position,
            radius: 0.70,
            bottom: -crate::TOWER_RADIUS,
            top: 0.85,
            axis: Vec3::ZERO,
            lobe_radius: 0.70,
            wall_half: None,
            phaseable: false,
        }
    }

    pub(crate) fn phaseable(self) -> bool {
        self.phaseable
    }

    pub(crate) fn wall_size(self) -> Option<Vec3> {
        self.wall_half
            .map(|half| Vec3::new(half.x * 2.0, self.top - self.bottom, half.y * 2.0))
    }

    pub(crate) fn at(self, position: Vec3) -> Self {
        Self { position, ..self }
    }

    // Overlapping discs fit the torso and shoulders without the empty corners of a box.
    pub(crate) fn lobes(self) -> impl Iterator<Item = (Vec3, f32)> {
        let offsets: &[_] = if self.axis == Vec3::ZERO {
            &[0.0]
        } else {
            &[-1.0, -0.5, 0.0, 0.5, 1.0]
        };
        offsets
            .iter()
            .map(move |offset| (self.position + self.axis * *offset, self.lobe_radius))
    }

    pub fn overlaps(self, other: Self) -> bool {
        let relative = self.position - other.position;
        if relative.y <= other.bottom - self.top
            || relative.y >= other.top - self.bottom
            || relative.xz().length_squared() >= (self.radius + other.radius).powi(2)
        {
            return false;
        }
        match (self.wall_half, other.wall_half) {
            (Some(a), Some(b)) => relative.xz().abs().cmplt(a + b).all(),
            (Some(half), None) => self.box_overlaps(half, other),
            (None, Some(half)) => other.box_overlaps(half, self),
            (None, None) => self.lobes().any(|(a, ra)| {
                other
                    .lobes()
                    .any(|(b, rb)| a.xz().distance_squared(b.xz()) < (ra + rb).powi(2))
            }),
        }
    }

    fn box_overlaps(self, half: Vec2, other: Self) -> bool {
        other.lobes().any(|(center, radius)| {
            let outside = ((center - self.position).xz().abs() - half).max(Vec2::ZERO);
            outside.length_squared() < radius * radius
        })
    }

    /// Intersect the time intervals of horizontal contact and vertical overlap.
    pub(crate) fn sweep(self, step: Vec3, other: Self) -> Option<SweepHit> {
        let travel = step.xz();
        let relative = self.position - other.position;
        if (relative.xz().abs() - travel.abs()).max_element() > self.radius + other.radius {
            return None;
        }
        let bottom = other.bottom - self.top - relative.y;
        let top = other.top - self.bottom - relative.y;
        let (below, above) = if step.y > 0.0 {
            (bottom / step.y, top / step.y)
        } else if step.y < 0.0 {
            (top / step.y, bottom / step.y)
        } else if bottom < 0.0 && top > 0.0 {
            (f32::NEG_INFINITY, f32::INFINITY)
        } else {
            return None;
        };
        if below > 1.0 || above < 0.0 {
            return None;
        }
        if self.wall_half.is_some() || other.wall_half.is_some() {
            let start = below.max(0.0);
            let end = above.min(1.0);
            let hit = self
                .at(self.position + step * start)
                .sweep_box(travel * (end - start), other)?;
            return Some(SweepHit {
                fraction: start + hit.fraction * (end - start),
                ..hit
            });
        }
        self.lobes()
            .flat_map(|(a, ra)| {
                other.lobes().filter_map(move |(b, rb)| {
                    sweep_discs((a - b).xz(), travel, ra + rb, below, above)
                })
            })
            .min_by(|a, b| a.fraction.total_cmp(&b.fraction))
    }

    fn sweep_box(self, travel: Vec2, other: Self) -> Option<SweepHit> {
        let cuboid = |half: Vec2| Cuboid::new(Vector::new(half.x, 1.0, half.y));
        match (self.wall_half, other.wall_half) {
            (Some(a), Some(b)) => sweep_shapes(
                self.position - other.position,
                travel,
                &cuboid(a),
                &cuboid(b),
            ),
            (None, Some(half)) => self
                .lobes()
                .filter_map(|(center, radius)| {
                    sweep_shapes(
                        center - other.position,
                        travel,
                        &Ball::new(radius),
                        &cuboid(half),
                    )
                })
                .min_by(|a, b| a.fraction.total_cmp(&b.fraction)),
            (Some(_), None) => other.sweep_box(-travel, self).map(|hit| SweepHit {
                normal: -hit.normal,
                ..hit
            }),
            (None, None) => unreachable!("box sweep"),
        }
    }
}

fn sweep_shapes(
    from: Vec3,
    travel: Vec2,
    moving: &dyn Shape,
    fixed: &dyn Shape,
) -> Option<SweepHit> {
    let hit = cast_shapes(
        &Pose::from_translation(Vector::new(from.x, 0.0, from.z)),
        Vector::new(travel.x, 0.0, travel.y),
        moving,
        &Pose::IDENTITY,
        Vector::ZERO,
        fixed,
        ShapeCastOptions {
            max_time_of_impact: 1.0,
            stop_at_penetration: false,
            compute_impact_geometry_on_penetration: true,
            ..Default::default()
        },
    )
    .expect("wall boxes and body discs support shape casts")?;
    let normal = Vec3::from_array(hit.normal2.to_array())
        .with_y(0.0)
        .normalize_or_zero();
    (normal.xz().dot(travel) < 0.0).then_some(SweepHit {
        fraction: hit.time_of_impact,
        normal,
    })
}
fn sweep_discs(
    from: glam::Vec2,
    travel: glam::Vec2,
    radius: f32,
    below: f32,
    above: f32,
) -> Option<SweepHit> {
    let a = travel.length_squared();
    let b = from.dot(travel);
    let gap = from.length_squared() - radius * radius;
    if a == 0.0 || (b >= 0.0 && (gap >= 0.0 || below <= 0.0)) {
        return None;
    }
    let discriminant = b.mul_add(b, -a * gap);
    if discriminant <= 0.0 {
        return None;
    }
    let root = discriminant.sqrt();
    let enter = if gap > 0.0 { gap / (-b + root) } else { 0.0 };
    let leave = (-b + root) / a;
    let fraction = enter.max(below).max(0.0);
    if fraction >= leave.min(above) || fraction > 1.0 {
        return None;
    }
    let normal = if below > enter {
        -travel.normalize()
    } else {
        (from + travel * fraction)
            .try_normalize()
            .unwrap_or_else(|| -travel.normalize())
    };
    Some(SweepHit {
        fraction,
        normal: Vec3::new(normal.x, 0.0, normal.y),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MATCH_TICK_SECONDS, MatchCommand, Minion, Team, test_arena};

    fn near_contact(a: CollisionFootprint, b: CollisionFootprint) {
        let gap = a
            .lobes()
            .flat_map(|(ap, ar)| {
                b.lobes()
                    .map(move |(bp, br)| ap.xz().distance(bp.xz()) - ar - br)
            })
            .min_by(f32::total_cmp)
            .unwrap();
        assert!((0.0..0.002).contains(&gap), "gap was {gap} m");
    }

    #[test]
    fn heroes_stop_at_contact_and_can_slide_or_move_away() {
        let mut game = MatchState::on_map(HeroId::Sable, test_arena());
        game.hero.position = Vec3::new(-2.0, 1.0, 4.0);
        game.enemy.position = Vec3::new(0.0, 1.0, 4.0);
        game.hero.facing = Vec3::X;
        game.enemy.facing = Vec3::NEG_X;
        for _ in 0..30 {
            game.hero.position =
                game.hero_motion(&game.hero, Vec3::X * 0.12, true, BodyInteraction::Block);
        }
        near_contact(
            game.hero.collision_footprint().unwrap(),
            game.enemy.collision_footprint().unwrap(),
        );
        game.hero.position = game.hero_motion(
            &game.hero,
            Vec3::new(0.085, 0.0, 0.085),
            true,
            BodyInteraction::Block,
        );
        assert!(game.hero.position.z > 4.07);
        let x = game.hero.position.x;
        game.apply_command(MatchCommand::Move {
            direction: Vec3::NEG_X.to_array(),
        });
        assert!(game.hero.position.x < x - 0.1);
    }

    #[test]
    fn walking_contact_reduces_slide_distance_without_intersecting() {
        let map = test_arena();
        let mover = CollisionFootprint::minion(Vec3::new(-0.91, MINION_RADIUS, 4.0));
        let blocker = CollisionFootprint::minion(Vec3::new(0.0, MINION_RADIUS, 4.0));
        let step = Vec3::new(0.30, 0.0, 0.30);
        let frictionless = map.move_with_bodies(
            mover,
            step,
            true,
            false,
            GroundedBody::Minion,
            BodyInteraction::Block,
            std::iter::once(blocker),
        );
        let sliding = map.slide_walking_body(
            mover,
            step,
            false,
            GroundedBody::Minion,
            std::iter::once(blocker),
        );
        assert!(
            4.15 < sliding.z && sliding.z < frictionless.z,
            "{sliding:?} {frictionless:?}"
        );
        assert!(!mover.at(sliding).overlaps(blocker));
    }

    #[test]
    fn solid_dash_cannot_tunnel_and_phasing_requires_a_clear_landing() {
        let mut game = MatchState::on_map(HeroId::Sable, test_arena());
        game.hero.position = Vec3::new(-2.0, 1.0, 4.0);
        game.enemy.position = Vec3::new(0.0, 1.0, 4.0);
        let footprint = game.hero.collision_footprint().unwrap();
        let blocker = game.enemy.collision_footprint().unwrap();
        let move_by = |distance, interaction| {
            game.hero_motion(&game.hero, Vec3::X * distance, false, interaction)
        };
        near_contact(footprint.at(move_by(4.0, BodyInteraction::Block)), blocker);
        near_contact(
            footprint.at(move_by(2.0, BodyInteraction::PassThrough)),
            blocker,
        );
        assert_eq!(move_by(4.0, BodyInteraction::PassThrough).x, 2.0);
    }

    #[test]
    fn living_minions_towers_and_both_cores_block_movement() {
        let map = test_arena();
        let mut game = MatchState::on_map(HeroId::Sable, map);
        game.tick(2.0);
        game.hero.position = Vec3::new(-2.0, 1.0, 4.0);
        game.waves.units[0].position = Vec3::new(0.0, MINION_RADIUS, 4.0);
        let footprint = game.hero.collision_footprint().unwrap();
        let march = |game: &MatchState| {
            game.hero_motion(&game.hero, Vec3::X * 4.0, false, BodyInteraction::Block)
        };
        near_contact(
            footprint.at(march(&game)),
            game.waves.units[0].collision_footprint().unwrap(),
        );
        game.waves.units[0].health = 0.0;
        assert_eq!(march(&game).x, 2.0);
        let tower = game.towers[0].collision_footprint().unwrap();
        game.hero.position = tower.position + Vec3::X * 2.5 + Vec3::Y * (1.0 - tower.position.y);
        let stop = game.hero_motion(&game.hero, Vec3::NEG_X * 3.0, false, BodyInteraction::Block);
        near_contact(footprint.at(stop), tower);
        game.towers.clear();
        game.waves.units.clear();
        for team in [Team::Tide, Team::Gale] {
            let center = map.core_position(team);
            game.hero.position = center + Vec3::new(0.0, 1.0, 3.0);
            let stop = game.hero_motion(
                &game.hero,
                Vec3::NEG_Z * 6.0,
                false,
                BodyInteraction::PassThrough,
            );
            near_contact(
                footprint.at(stop),
                map.core_blockers()
                    .find(|core| core.position == center)
                    .unwrap(),
            );
        }
    }

    #[test]
    fn bodies_on_separate_decks_can_cross() {
        let lower = CollisionFootprint::hero(HeroId::Sable, Vec3::Y, Vec3::NEG_Z);
        let upper = lower.at(Vec3::new(-3.0, 4.0, 0.0));
        assert!(upper.sweep(Vec3::X * 6.0, lower).is_none());
        assert!(upper.sweep(Vec3::new(6.0, -6.0, 0.0), lower).is_some());
    }

    #[test]
    fn walking_pushes_heroes_and_minions_with_different_resistance() {
        let mut game = MatchState::on_map(HeroId::Sable, test_arena());
        game.tick(2.0);
        let move_forward = MatchCommand::Move {
            direction: Vec3::X.to_array(),
        };
        game.hero.facing = Vec3::X;
        game.enemy.facing = Vec3::NEG_X;
        game.enemy.position = Vec3::new(0.0, 1.0, 4.0);
        game.hero.position = Vec3::new(-0.461, 1.0, 4.0);
        assert!(game.apply_command(move_forward));
        assert!((0.035..0.040).contains(&game.enemy.position.x));
        near_contact(
            game.hero.collision_footprint().unwrap(),
            game.enemy.collision_footprint().unwrap(),
        );

        game.enemy.position.z = 6.0;
        game.hero.position.x = -0.681;
        game.waves.units[0].position = Vec3::new(0.0, MINION_RADIUS, 4.0);
        assert!(game.apply_command(move_forward));
        assert!((0.075..0.080).contains(&game.waves.units[0].position.x));
        near_contact(
            game.hero.collision_footprint().unwrap(),
            game.waves.units[0].collision_footprint().unwrap(),
        );
    }

    #[test]
    fn a_hero_can_push_a_movable_wall_but_cannot_shove_it_through_cover() {
        let mut game = MatchState::on_map(HeroId::Sable, test_arena());
        game.hero.position = Vec3::new(-6.0, 1.0, -2.6);
        game.hero.facing = Vec3::X;
        let wall = game
            .add_pushable_wall(
                TerrainBox {
                    center: [-5.4, 0.5, -2.6],
                    size: [0.25, 1.0, 1.0],
                },
                0.25,
            )
            .expect("space before existing cover");
        let move_forward = MatchCommand::Move {
            direction: Vec3::X.to_array(),
        };
        for _ in 0..60 {
            assert!(game.apply_command(move_forward));
        }
        let wall = &game.pushable_walls()[wall];
        assert!(
            (-4.66..=-4.625).contains(&wall.bounds().center[0]),
            "{:?}",
            wall.bounds()
        );
        assert!(
            !wall
                .collision_footprint()
                .unwrap()
                .overlaps(game.hero.collision_footprint().unwrap())
        );
        let fixed = &game.map.cover()[0];
        assert_eq!(fixed.center[0], -4.0);
        fn fixed_wall(_: &impl BodyUnpushable) {}
        fixed_wall(fixed);
    }

    #[test]
    fn one_way_wall_resists_reverse_pushes_and_stops_at_the_end_of_its_rail() {
        let mut game = MatchState::on_map(HeroId::Sable, test_arena());
        game.hero.position = Vec3::new(-6.0, 1.0, -2.6);
        game.hero.facing = Vec3::X;
        let wall = game
            .add_one_way_wall(
                TerrainBox {
                    center: [-5.4, 0.5, -2.6],
                    size: [0.25, 1.0, 1.0],
                },
                0.25,
                Vec3::X,
                0.4,
            )
            .unwrap();
        for _ in 0..120 {
            game.apply_command(MatchCommand::Move {
                direction: Vec3::X.to_array(),
            });
        }
        let open = game.pushable_walls()[wall].bounds.center[0];
        assert!((open + 5.0).abs() < 0.02, "wall stopped at {open}");
        game.hero.position = Vec3::new(-4.35, 1.0, -2.6);
        game.hero.facing = -Vec3::X;
        for _ in 0..30 {
            game.apply_command(MatchCommand::Move {
                direction: (-Vec3::X).to_array(),
            });
        }
        assert_eq!(game.pushable_walls()[wall].bounds.center[0], open);
    }

    #[test]
    fn movable_cover_blocks_projectiles_and_rejects_invalid_snapshots() {
        let mut game = MatchState::on_map(HeroId::Sable, test_arena());
        let index = game
            .add_pushable_wall(
                TerrainBox {
                    center: [-5.4, 0.5, -2.6],
                    size: [0.25, 1.0, 1.0],
                },
                0.25,
            )
            .unwrap();
        let wall = &game.pushable_walls()[index];
        assert!(
            wall.sphere_cast(Vec3::new(-7.0, 0.5, -2.6), Vec3::new(-4.0, 0.5, -2.6), 0.1)
                .is_some()
        );
        assert!(
            wall.sphere_cast(Vec3::new(-7.0, 3.0, -2.6), Vec3::new(-4.0, 3.0, -2.6), 0.1)
                .is_none()
        );
        let before = wall.bounds.center;
        assert!(!game.set_replica_pushable_walls(&[[f32::NAN, 0.0, 0.0]]));
        assert_eq!(game.pushable_walls()[index].bounds.center, before);
    }

    #[test]
    fn shipped_maps_install_their_movable_cover() {
        let campaign = MatchState::new(HeroId::Sable);
        assert_eq!(campaign.pushable_walls().len(), 1);
        assert!(campaign.pushable_walls()[0].rail.is_some());
        let arena = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        assert_eq!(arena.pushable_walls().len(), 4);
        assert!(arena.pushable_walls()[0].rail.is_none());
        assert_eq!(
            arena.pushable_walls()[1].kind(),
            crate::PushableKind::Planter
        );
        assert_eq!(
            arena.pushable_walls()[2].kind(),
            crate::PushableKind::CourierCart
        );
        assert_eq!(
            arena.pushable_walls()[3].kind(),
            crate::PushableKind::HollowLog
        );
        let map = Terrain::bellring_push_event();
        let event = MatchState::arena_on_map_with_seed(
            [HeroId::Sable; 5],
            [HeroId::Sable; 5],
            map,
            map.arena_site().unwrap().tickets,
            0,
        );
        assert!(event.terrain().is_push_event());
        assert_eq!(event.pushable_walls().len(), 7);
    }

    #[test]
    fn dynamic_wall_snapshots_create_replace_and_remove_geometry_atomically() {
        let mut authority = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        let index = authority
            .add_pushable_wall(
                TerrainBox {
                    center: [0.0, 1.0, 6.0],
                    size: [2.0, 2.0, 1.0],
                },
                0.25,
            )
            .expect("open arena placement");
        let id = authority.pushable_walls()[index].id();
        let frames: Vec<_> = authority.dynamic_pushables().collect();
        let positions: Vec<_> = authority
            .pushable_walls()
            .iter()
            .map(|wall| wall.bounds.center)
            .collect();
        let flags = vec![false; positions.len()];
        let mut replica = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        assert!(replica.set_replica_pushable_snapshot(&frames, &positions, &flags, &flags));
        assert_eq!(replica.pushable_walls()[index].id(), id);
        assert_eq!(replica.pushable_walls()[index].bounds.size, [2.0, 2.0, 1.0]);

        let mut invalid = frames.clone();
        invalid[0].bounds.size[0] = f32::NAN;
        assert!(!replica.set_replica_pushable_snapshot(&invalid, &positions, &flags, &flags));
        invalid[0] = frames[0].clone();
        invalid[0].bounds.center[0] = 1.0e30;
        assert!(!replica.set_replica_pushable_snapshot(&invalid, &positions, &flags, &flags));
        invalid[0] = frames[0].clone();
        invalid[0].rail = Some(([0.0; 3], [2.0, 0.0, 0.0], 5.0));
        assert!(!replica.set_replica_pushable_snapshot(&invalid, &positions, &flags, &flags));
        assert!(!replica.set_replica_pushable_snapshot(
            &frames,
            &positions[..index],
            &flags,
            &flags
        ));
        assert_eq!(replica.pushable_walls()[index].id(), id);
        let mut duplicate = frames.clone();
        duplicate.push(frames[0].clone());
        assert!(!replica.set_replica_dynamic_pushables(&duplicate));
        assert_eq!(replica.pushable_walls()[index].id(), id);

        assert!(replica.set_replica_pushable_snapshot(
            &[],
            &positions[..index],
            &flags[..index],
            &flags[..index]
        ));
        assert_eq!(replica.pushable_walls().len(), index);
        let replacement = replica
            .add_pushable_wall(
                TerrainBox {
                    center: [0.0, 1.0, 6.0],
                    size: [2.0, 2.0, 1.0],
                },
                0.25,
            )
            .unwrap();
        assert_ne!(replica.pushable_walls()[replacement].id(), id);
    }

    #[test]
    fn folding_screen_blocks_only_after_unfolding_and_expires_smoothly() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let id = game
            .deploy_folding_screen(game.hero.instance, Vec3::new(0.0, 0.0, 6.0))
            .unwrap();
        let screen = || {
            game.pushable_walls()
                .iter()
                .find(|wall| wall.id() == id)
                .unwrap()
        };
        assert!(screen().collision_footprint().is_none());
        game.advance_folding_screens(0.2);
        let wall = game
            .pushable_walls()
            .iter()
            .find(|wall| wall.id() == id)
            .unwrap();
        assert!((wall.folding_screen().unwrap().openness - 0.5).abs() < 0.001);
        assert!(wall.collision_footprint().is_none());
        game.advance_folding_screens(0.2);
        assert!(
            game.pushable_walls()
                .iter()
                .find(|wall| wall.id() == id)
                .unwrap()
                .collision_footprint()
                .is_some()
        );
        game.advance_folding_screens(7.2);
        let wall = game
            .pushable_walls()
            .iter()
            .find(|wall| wall.id() == id)
            .unwrap();
        assert_eq!(
            wall.folding_screen().unwrap().phase,
            crate::ScreenPhase::Folding
        );
        assert!((wall.folding_screen().unwrap().openness - 0.5).abs() < 0.001);
        assert!(wall.collision_footprint().is_none());
        game.advance_folding_screens(0.21);
        assert!(game.pushable_walls().iter().all(|wall| wall.id() != id));
    }

    #[test]
    fn unfolding_screen_never_solidifies_on_a_player() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let id = game
            .deploy_folding_screen(game.hero.instance, Vec3::new(0.0, 0.0, 6.0))
            .unwrap();
        game.enemy.position = Vec3::new(0.0, 1.0, 6.0);
        game.advance_folding_screens(0.4);
        let wall = game
            .pushable_walls()
            .iter()
            .find(|wall| wall.id() == id)
            .unwrap();
        assert_eq!(
            wall.folding_screen().unwrap().phase,
            crate::ScreenPhase::Folding
        );
        assert!(wall.collision_footprint().is_none());
        game.advance_folding_screens(0.4);
        assert!(game.pushable_walls().iter().all(|wall| wall.id() != id));
    }

    #[test]
    fn unfolding_screen_rechecks_route_clearance_before_becoming_solid() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let id = game
            .deploy_folding_screen(game.hero.instance, Vec3::new(0.0, 0.0, 6.0))
            .unwrap();
        game.add_pushable_wall(
            TerrainBox {
                center: [2.0, 0.5, 6.0],
                size: [1.0, 1.0, 1.0],
            },
            0.2,
        )
        .unwrap();
        game.advance_folding_screens(0.4);
        let wall = game
            .pushable_walls()
            .iter()
            .find(|wall| wall.id() == id)
            .unwrap();
        assert_eq!(
            wall.folding_screen().unwrap().phase,
            crate::ScreenPhase::Folding
        );
        assert!(wall.collision_footprint().is_none());
    }

    #[test]
    fn screen_placement_rejects_cover_and_occupied_space() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(-12.0, 1.0, 9.0);
        assert!(
            game.deploy_folding_screen(game.hero.instance, Vec3::new(-18.0, 0.0, 15.0))
                .is_none()
        );
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(0.0, 1.0, 6.0);
        assert!(!game.can_deploy_folding_screen(game.hero.instance, Vec3::new(0.0, 0.0, 6.0)));
        assert!(
            game.deploy_folding_screen(game.hero.instance, Vec3::new(0.0, 0.0, 6.0))
                .is_none()
        );
        game.enemy.position = Vec3::new(0.0, 1.0, 12.0);
        let before = game.pushable_walls().len();
        assert!(game.can_deploy_folding_screen(game.hero.instance, Vec3::new(0.0, 0.0, 6.0)));
        assert_eq!(game.pushable_walls().len(), before);
        assert!(
            game.deploy_folding_screen(game.hero.instance, Vec3::new(0.0, 0.0, 6.0))
                .is_some()
        );
    }

    #[test]
    fn screen_can_open_on_campaign_lane_without_blocking_its_edges() {
        let mut game = MatchState::campaign([HeroId::Sable; 5], [HeroId::Sable; 5]);
        game.hero.position = Vec3::new(-196.0, 1.0, -72.561);
        let id = game
            .deploy_folding_screen(game.hero.instance, Vec3::new(-190.0, 0.0, -72.561))
            .expect("open lane should allow a screen");
        game.advance_folding_screens(0.4);
        let wall = game
            .pushable_walls()
            .iter()
            .find(|wall| wall.id() == id)
            .unwrap();
        assert_eq!(
            wall.folding_screen().unwrap().phase,
            crate::ScreenPhase::Open
        );
        assert!(wall.collision_footprint().is_some());
    }

    #[test]
    fn screen_animation_and_health_are_replicated() {
        let mut authority = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        authority.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let id = authority
            .deploy_folding_screen(authority.hero.instance, Vec3::new(0.0, 0.0, 6.0))
            .unwrap();
        authority.advance_folding_screens(0.2);
        let frames: Vec<_> = authority.dynamic_pushables().collect();
        let positions: Vec<_> = authority
            .pushable_walls()
            .iter()
            .map(|wall| wall.bounds.center)
            .collect();
        let flags = vec![false; positions.len()];
        let mut replica = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        assert!(replica.set_replica_pushable_snapshot(&frames, &positions, &flags, &flags));
        let screen = replica
            .pushable_walls()
            .iter()
            .find(|wall| wall.id() == id)
            .unwrap()
            .folding_screen()
            .unwrap();
        assert_eq!(screen.phase, crate::ScreenPhase::Unfolding);
        assert!((screen.openness - 0.5).abs() < 0.001);
        assert_eq!(screen.health, 200.0);
        let mut invalid = frames;
        invalid[0].screen.as_mut().unwrap().health = f32::NAN;
        assert!(!replica.set_replica_pushable_snapshot(&invalid, &positions, &flags, &flags));
        assert_eq!(
            replica
                .pushable_walls()
                .iter()
                .find(|wall| wall.id() == id)
                .unwrap()
                .folding_screen()
                .unwrap()
                .health,
            200.0
        );
    }

    #[test]
    fn screen_recall_aim_requires_ownership_and_a_clear_ray() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let owner = game.hero.instance;
        let aim = Vec3::new(0.0, 1.0, 10.0);
        let id = game
            .deploy_folding_screen(owner, Vec3::new(0.0, 0.0, 6.0))
            .unwrap();
        assert_eq!(game.aimed_folding_screen(owner, aim), None);
        game.advance_folding_screens(0.4);
        assert_eq!(game.aimed_folding_screen(owner, aim), Some(id));
        assert_eq!(
            game.aimed_folding_screen(owner, Vec3::new(8.0, 1.0, 10.0)),
            None
        );
        assert_eq!(game.aimed_folding_screen(game.enemy.instance, aim), None);
        game.add_pushable_wall(
            TerrainBox {
                center: [0.0, 1.0, 3.0],
                size: [1.0, 2.0, 0.5],
            },
            0.2,
        )
        .unwrap();
        assert_eq!(game.aimed_folding_screen(owner, aim), None);
        assert_eq!(
            game.recall_folding_screen(owner),
            crate::ScreenRecall::Folded
        );
        assert_eq!(game.aimed_folding_screen(owner, aim), None);
    }

    #[test]
    fn allied_screen_marker_requires_a_living_ally_with_sight() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let owner = game.hero.instance;
        let team = game.hero.team;
        let id = game
            .deploy_folding_screen(owner, Vec3::new(0.0, 0.0, 6.0))
            .unwrap();
        assert!(
            game.can_scout_screen(
                team,
                game.pushable_walls()
                    .iter()
                    .find(|wall| wall.id() == id)
                    .unwrap()
            )
        );
        for seat in 0..crate::CAMPAIGN_TEAM_SIZE as u8 {
            game.hero_instance_mut(HeroInstanceId(seat))
                .unwrap()
                .position = Vec3::new(-40.0, 1.0, -40.0);
        }
        assert!(
            !game.can_scout_screen(
                team,
                game.pushable_walls()
                    .iter()
                    .find(|wall| wall.id() == id)
                    .unwrap()
            )
        );
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.hero.health = 0.0;
        assert!(
            !game.can_scout_screen(
                team,
                game.pushable_walls()
                    .iter()
                    .find(|wall| wall.id() == id)
                    .unwrap()
            )
        );
        game.hero.health = 1.0;
        assert!(
            game.can_scout_screen(
                team,
                game.pushable_walls()
                    .iter()
                    .find(|wall| wall.id() == id)
                    .unwrap()
            )
        );
    }

    #[test]
    fn dash_phases_only_the_owners_screen_and_requires_a_clear_landing() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let owner = game.hero.instance;
        game.deploy_folding_screen(owner, Vec3::new(0.0, 0.0, 6.0))
            .unwrap();
        game.advance_folding_screens(0.4);
        let through = game
            .plan_dash_through_owned_screen(owner, Vec3::Z * 9.0)
            .unwrap();
        assert!(through.z > 7.0, "owner should pass through: {through:?}");
        let landing = game
            .plan_dash_through_owned_screen(owner, Vec3::Z * 6.0)
            .unwrap();
        assert!(landing.z < 6.0, "owner may not land in screen: {landing:?}");
        game.enemy.position = Vec3::new(0.0, 1.0, 9.0);
        let enemy = game
            .plan_dash_through_owned_screen(game.enemy.instance, -Vec3::Z * 9.0)
            .unwrap();
        assert!(enemy.z > 6.0, "enemy must be blocked: {enemy:?}");
        game.enemy.position = Vec3::new(12.0, 1.0, 12.0);
        game.add_pushable_wall(
            TerrainBox {
                center: [0.0, 1.0, 8.0],
                size: [2.0, 2.0, 0.5],
            },
            0.2,
        )
        .unwrap();
        let stopped = game
            .plan_dash_through_owned_screen(owner, Vec3::Z * 10.0)
            .unwrap();
        assert!(
            stopped.z < 8.0,
            "other scenery must still block: {stopped:?}"
        );
    }

    #[test]
    fn express_dash_moves_over_ticks_and_leaves_a_wind_ribbon() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let owner = game.hero.instance;
        game.deploy_folding_screen(owner, Vec3::new(3.0, 0.0, 0.0))
            .unwrap();
        game.advance_folding_screens(0.4);
        assert!(game.start_express_dash(owner, Vec3::X));
        assert!(
            (game.express_dashes[0]
                .start
                .distance(game.express_dashes[0].target)
                - 13.5)
                .abs()
                < 0.01
        );
        assert!(!game.start_express_dash(owner, Vec3::X));
        let start = game.hero.position;
        assert!(game.apply_hero_command(
            owner,
            crate::MatchCommand::Move {
                direction: [0.0, 0.0, 1.0]
            },
            1.0,
            false
        ));
        assert_eq!(game.hero.position, start);
        game.advance_express_dashes(0.05);
        let first = game.hero.position;
        assert!(first.x > 0.0 && first.x < 4.5);
        assert!(game.wind_ribbons().is_empty());
        for _ in 0..20 {
            game.advance_express_dashes(0.05);
            if !game.is_express_dashing(owner) {
                break;
            }
        }
        assert!(!game.is_express_dashing(owner));
        assert!(game.hero.position.x > 13.0);
        assert!(!game.inside_owned_screen(owner, game.hero.position));
        assert_eq!(game.wind_ribbons().len(), 1);
        assert!(game.events.iter().any(|event| matches!(
            event,
            crate::SimEvent::ExpressDash(ExpressDashTransition::Completed)
        )));
    }

    #[test]
    fn express_dash_stops_when_new_scenery_blocks_its_route() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let owner = game.hero.instance;
        assert!(game.start_express_dash(owner, Vec3::Z));
        game.advance_express_dashes(0.05);
        game.add_pushable_wall(
            TerrainBox {
                center: [0.0, 1.0, 3.0],
                size: [2.0, 2.0, 0.5],
            },
            0.2,
        )
        .unwrap();
        for _ in 0..20 {
            game.advance_express_dashes(0.05);
            if !game.is_express_dashing(owner) {
                break;
            }
        }
        assert!(!game.is_express_dashing(owner));
        assert!(game.hero.position.z < 3.0);
        assert!(game.events.iter().any(|event| matches!(
            event,
            crate::SimEvent::ExpressDash(ExpressDashTransition::Blocked)
        )));
    }

    #[test]
    fn express_dash_retreats_safely_if_blocked_inside_its_screen() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let owner = game.hero.instance;
        game.deploy_folding_screen(owner, Vec3::new(0.0, 0.0, 3.0))
            .unwrap();
        game.advance_folding_screens(0.4);
        assert!(game.start_express_dash(owner, Vec3::Z));
        for _ in 0..8 {
            game.advance_express_dashes(0.05);
            if game.inside_owned_screen(owner, game.hero.position) {
                break;
            }
        }
        assert!(game.inside_owned_screen(owner, game.hero.position));
        game.add_pushable_wall(
            TerrainBox {
                center: [0.0, 1.0, 4.2],
                size: [2.0, 2.0, 0.5],
            },
            0.2,
        )
        .unwrap();
        for _ in 0..12 {
            game.advance_express_dashes(0.05);
            if !game.is_express_dashing(owner) {
                break;
            }
        }
        assert!(!game.is_express_dashing(owner));
        assert!(!game.inside_owned_screen(owner, game.hero.position));
        assert!(game.hero.position.z < 3.0);
        assert!(game.events.iter().any(|event| matches!(
            event,
            crate::SimEvent::ExpressDash(ExpressDashTransition::Blocked)
        )));
    }

    #[test]
    fn death_cancels_an_express_dash_without_a_ribbon() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let owner = game.hero.instance;
        assert!(game.start_express_dash(owner, Vec3::Z));
        game.hero.health = 0.0;
        game.advance_express_dashes(0.05);
        assert!(!game.is_express_dashing(owner));
        assert!(game.wind_ribbons().is_empty());
        assert!(game.events.iter().any(|event| matches!(
            event,
            crate::SimEvent::ExpressDash(ExpressDashTransition::Cancelled)
        )));
    }

    #[test]
    fn both_teams_projectiles_damage_an_open_screen() {
        for opposing in [false, true] {
            let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
            game.hero.position = Vec3::new(0.0, 1.0, 0.0);
            let screen_id = game
                .deploy_folding_screen(game.hero.instance, Vec3::new(0.0, 0.0, 6.0))
                .unwrap();
            game.advance_folding_screens(0.4);
            let (shooter, direction) = if opposing {
                let id = HeroInstanceId(6);
                game.hero_instance_mut(id).unwrap().position = Vec3::new(0.0, 1.0, 9.0);
                (id, -Vec3::Z)
            } else {
                (game.hero.instance, Vec3::Z)
            };
            assert!(game.apply_hero_command(
                shooter,
                crate::MatchCommand::Aim {
                    direction: direction.to_array()
                },
                1.0,
                false
            ));
            assert!(game.apply_hero_command(shooter, crate::MatchCommand::BasicAttack, 1.0, false));
            game.advance_basic_attack(shooter, 0.3);
            game.advance_bolts(0.3);
            let screen = game
                .pushable_walls()
                .iter()
                .find(|wall| wall.id() == screen_id)
                .unwrap()
                .folding_screen()
                .unwrap();
            assert!(screen.health < 200.0, "opposing={opposing}");
        }
    }

    #[test]
    fn melee_attacks_damage_an_open_screen() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Brann, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let screen_id = game
            .deploy_folding_screen(game.hero.instance, Vec3::new(0.0, 0.0, 6.0))
            .unwrap();
        game.advance_folding_screens(0.4);
        game.hero.position = Vec3::new(0.0, 1.0, 3.5);
        assert!(game.apply_command(crate::MatchCommand::Aim {
            direction: Vec3::Z.to_array()
        }));
        assert!(game.attack());
        game.advance_basic_attack(game.hero.instance, 0.3);
        let screen = game
            .pushable_walls()
            .iter()
            .find(|wall| wall.id() == screen_id)
            .unwrap()
            .folding_screen()
            .unwrap();
        assert!(screen.health < 200.0);
    }

    #[test]
    fn repeated_projectile_hits_destroy_and_fold_the_screen_once() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let id = game
            .deploy_folding_screen(game.hero.instance, Vec3::new(0.0, 0.0, 6.0))
            .unwrap();
        game.advance_folding_screens(0.4);
        assert!(game.apply_command(crate::MatchCommand::Aim {
            direction: Vec3::Z.to_array()
        }));
        for _ in 0..5 {
            game.hero.attack_cooldown = 0.0;
            assert!(game.attack());
            game.advance_basic_attack(game.hero.instance, 0.3);
            game.advance_bolts(0.3);
        }
        let wall = game
            .pushable_walls()
            .iter()
            .find(|wall| wall.id() == id)
            .unwrap();
        assert_eq!(wall.folding_screen().unwrap().health, 0.0);
        assert_eq!(
            wall.folding_screen().unwrap().phase,
            crate::ScreenPhase::Folding
        );
        assert!(wall.collision_footprint().is_none());
        assert_eq!(
            game.events
                .iter()
                .filter(|event| matches!(
                    event,
                    crate::SimEvent::FoldingScreen(crate::ScreenTransition::Destroyed)
                ))
                .count(),
            1
        );
    }

    #[test]
    fn delivery_zone_boosts_allied_pushes_but_not_enemy_pushes() {
        fn pushed_distance(zone_team: Option<crate::Team>) -> f32 {
            let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
            game.hero.position = Vec3::new(0.0, 1.0, 0.0);
            let hero = game.hero.instance;
            let index = game
                .add_pushable_wall(
                    TerrainBox {
                        center: [0.0, 1.0, 1.0],
                        size: [2.0, 2.0, 0.28],
                    },
                    0.32,
                )
                .unwrap();
            if let Some(team) = zone_team {
                let owner = if team == game.hero.team {
                    hero
                } else {
                    game.enemy.instance
                };
                assert!(game.plant_delivery_zone(owner, game.hero.position));
            }
            game.hero.position = Vec3::new(0.0, 1.0, 0.5);
            game.hero.facing = Vec3::Z;
            let start = game.pushable_walls[index].bounds.center[2];
            game.walk_hero(hero, Vec3::Z * 0.4);
            game.pushable_walls[index].bounds.center[2] - start
        }
        let base = pushed_distance(None);
        let allied = pushed_distance(Some(crate::Team::Tide));
        let enemy = pushed_distance(Some(crate::Team::Gale));
        assert!(base > 0.0);
        assert!(allied > base * 1.4, "allied {allied}, base {base}");
        assert!((enemy - base).abs() < 0.0001);
    }

    #[test]
    fn screen_owner_pushes_faster_without_changing_other_cover() {
        fn pushed_distance(owner_pushes: bool, ordinary_cover: bool) -> f32 {
            let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
            game.hero.position = Vec3::new(0.0, 1.0, 0.0);
            let owner = game.hero.instance;
            let id = game
                .deploy_folding_screen(owner, Vec3::new(0.0, 0.0, 6.0))
                .unwrap();
            game.advance_folding_screens(0.4);
            let index = game
                .pushable_walls
                .iter()
                .position(|wall| wall.id == id)
                .unwrap();
            if ordinary_cover {
                game.pushable_walls[index].screen = None;
            } else if !owner_pushes {
                game.pushable_walls[index].screen.as_mut().unwrap().owner = game.enemy.instance.0;
            }
            game.hero.position = Vec3::new(0.0, 1.0, 5.5);
            game.hero.facing = Vec3::Z;
            let start = game.pushable_walls[index].bounds.center[2];
            game.walk_hero(owner, Vec3::Z * 0.4);
            game.pushable_walls[index].bounds.center[2] - start
        }

        let owner = pushed_distance(true, false);
        let other = pushed_distance(false, false);
        assert!(other > 0.0, "the other hero should move the screen");
        assert!(owner > other * 1.4, "owner {owner}, other {other}");
        assert!((pushed_distance(true, true) - other).abs() < 0.0001);
    }

    #[test]
    fn opposing_push_prevents_recall_until_the_contest_ends() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let owner = game.hero.instance;
        let id = game
            .deploy_folding_screen(owner, Vec3::new(0.0, 0.0, 6.0))
            .unwrap();
        game.advance_folding_screens(0.4);
        game.enemy.position = Vec3::new(0.0, 1.0, 6.5);
        game.enemy.facing = -Vec3::Z;
        game.walk_hero(game.enemy.instance, -Vec3::Z * 0.2);
        game.hero.position = Vec3::new(0.0, 1.0, 5.5);
        game.hero.facing = Vec3::Z;
        game.walk_hero(owner, Vec3::Z * 0.2);
        assert_eq!(
            game.recall_folding_screen(owner),
            crate::ScreenRecall::Contested
        );
        assert!(
            game.pushable_walls()
                .iter()
                .find(|wall| wall.id() == id)
                .unwrap()
                .folding_screen()
                .unwrap()
                .is_solid()
        );
        game.time += 0.31;
        assert_eq!(
            game.recall_folding_screen(owner),
            crate::ScreenRecall::Folded
        );
        assert_eq!(
            game.pushable_walls()
                .iter()
                .find(|wall| wall.id() == id)
                .unwrap()
                .folding_screen()
                .unwrap()
                .phase,
            crate::ScreenPhase::Folding
        );
        assert_eq!(
            game.recall_folding_screen(owner),
            crate::ScreenRecall::Missing
        );
    }

    #[test]
    fn pinned_screen_still_counts_an_opponents_push_as_contested() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let owner = game.hero.instance;
        let id = game
            .deploy_folding_screen(owner, Vec3::new(0.0, 0.0, 6.0))
            .unwrap();
        game.advance_folding_screens(0.4);
        game.add_pushable_wall(
            TerrainBox {
                center: [0.0, 1.0, 5.30],
                size: [1.0, 2.0, 1.0],
            },
            0.2,
        )
        .unwrap();
        game.enemy.position = Vec3::new(0.0, 1.0, 6.5);
        game.enemy.facing = -Vec3::Z;
        for _ in 0..20 {
            game.walk_hero(game.enemy.instance, -Vec3::Z * 0.1);
        }
        let before = game
            .pushable_walls()
            .iter()
            .find(|wall| wall.id() == id)
            .unwrap()
            .bounds
            .center;
        game.time += 1.0;
        game.walk_hero(game.enemy.instance, -Vec3::Z * 0.1);
        let after = game
            .pushable_walls()
            .iter()
            .find(|wall| wall.id() == id)
            .unwrap()
            .bounds
            .center;
        assert!(
            (before[2] - after[2]).abs() < 0.001,
            "screen should be pinned"
        );
        assert_eq!(
            game.recall_folding_screen(owner),
            crate::ScreenRecall::Contested
        );
    }

    #[test]
    fn arena_scenery_can_be_pushed_by_either_team() {
        for index in 1..4 {
            for enemy in [false, true] {
                let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
                let start = Vec3::from_array(game.pushable_walls()[index].bounds.center);
                let hero = if enemy {
                    &mut game.enemy
                } else {
                    &mut game.hero
                };
                hero.position = Vec3::new(start.x - 2.1, 1.0, start.z);
                hero.facing = Vec3::X;
                let id = hero.instance;
                for _ in 0..240 {
                    game.walk_hero(id, Vec3::X * 0.02);
                }
                assert!(
                    game.pushable_walls()[index].bounds.center[0] > start.x + 0.1,
                    "scenery {index} did not move for enemy={enemy}"
                );
            }
        }
    }

    #[test]
    fn arena_cover_can_be_pushed_from_either_side() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        let start = game.pushable_walls()[0].bounds.center;
        game.hero.position = Vec3::new(-2.5, 1.0, -19.0);
        game.hero.facing = Vec3::X;
        for _ in 0..80 {
            game.apply_command(MatchCommand::Move {
                direction: Vec3::X.to_array(),
            });
        }
        let right = game.pushable_walls()[0].bounds.center[0];
        assert!(right > start[0] + 0.2, "block did not move right: {right}");
        game.hero.position = Vec3::new(right + 2.5, 1.0, -19.0);
        game.hero.facing = -Vec3::X;
        for _ in 0..80 {
            game.apply_command(MatchCommand::Move {
                direction: (-Vec3::X).to_array(),
            });
        }
        assert!(game.pushable_walls()[0].bounds.center[0] < right - 0.2);
    }

    #[test]
    fn jungle_gate_moves_toward_the_lane_under_sustained_pressure() {
        let mut game = MatchState::new(HeroId::Sable);
        assert_eq!(
            game.pushable_walls()[0].surface(),
            crate::PushSurface::Stone
        );
        game.hero.position = Vec3::new(-162.0, -1.0, 19.0);
        game.hero.facing = Vec3::X;
        for _ in 0..60 {
            game.apply_command(MatchCommand::Move {
                direction: Vec3::X.to_array(),
            });
        }
        assert!(
            game.hero.position.x < -160.0,
            "closed gate let a lane-side player through"
        );
        assert_eq!(game.pushable_walls()[0].bounds.center[0], -160.0);
        game.hero.position = Vec3::new(-158.5, -1.0, 19.0);
        game.hero.facing = -Vec3::X;
        for _ in 0..1200 {
            game.apply_command(MatchCommand::Move {
                direction: (-Vec3::X).to_array(),
            });
        }
        let center = game.pushable_walls()[0].bounds.center[0];
        assert!(center < -165.0, "gate only reached x={center}");
        game.hero.position = Vec3::new(-162.0, -1.0, 19.0);
        game.hero.facing = Vec3::X;
        for _ in 0..60 {
            game.apply_command(MatchCommand::Move {
                direction: Vec3::X.to_array(),
            });
        }
        assert!(
            game.hero.position.x > -160.0,
            "opened gate still blocks its original crossing"
        );
        // The gate finishes in the wider lane, leaving room to go around its end.
        game.hero.position = Vec3::new(-165.0, -1.0, 19.0);
        game.hero.facing = Vec3::Z;
        for _ in 0..140 {
            game.apply_command(MatchCommand::Move {
                direction: Vec3::Z.to_array(),
            });
        }
        assert!(
            game.hero.position.z > 25.8,
            "could not reach the end of the opened gate: {:?}",
            game.hero.position
        );
        game.hero.facing = -Vec3::X;
        for _ in 0..100 {
            game.apply_command(MatchCommand::Move {
                direction: (-Vec3::X).to_array(),
            });
        }
        assert!(
            game.hero.position.x < -169.0,
            "could not pass the opened gate: {:?}",
            game.hero.position
        );
        assert_eq!(
            game.events
                .iter()
                .filter(|event| matches!(
                    event,
                    crate::SimEvent::TerrainPushStarted { one_way: true }
                ))
                .count(),
            1
        );
    }

    #[test]
    fn jungle_gate_shoulders_cannot_be_bypassed_when_closed() {
        for z in [15.4, 15.9, 22.1, 23.25] {
            let mut game = MatchState::new(HeroId::Sable);
            game.hero.position = Vec3::new(-158.0, -1.0, z);
            game.hero.facing = -Vec3::X;
            for _ in 0..180 {
                game.apply_command(MatchCommand::Move {
                    direction: (-Vec3::X).to_array(),
                });
            }
            assert!(
                game.hero.position.x > -160.0,
                "bypassed the closed gate at z={z}"
            );
            assert_eq!(game.pushable_walls()[0].bounds.center[0], -160.0);
        }
    }

    #[test]
    fn partially_pushed_gate_springs_shut_and_nudges_the_player() {
        let mut game = MatchState::new(HeroId::Sable);
        game.hero.position = Vec3::new(-158.5, -1.0, 19.0);
        game.hero.facing = -Vec3::X;
        for _ in 0..300 {
            game.apply_command(MatchCommand::Move {
                direction: (-Vec3::X).to_array(),
            });
            game.tick(MATCH_TICK_SECONDS);
        }
        let pushed = game.pushable_walls()[0].bounds.center[0];
        let player = game.hero.position.x;
        assert!(pushed < -160.5 && !game.pushable_walls()[0].is_latched());
        for _ in 0..180 {
            game.tick(MATCH_TICK_SECONDS);
        }
        assert!(game.pushable_walls()[0].bounds.center[0] > pushed + 0.1);
        assert!(
            game.hero.position.x > player + 0.1,
            "closing gate should gently move the nearby player"
        );
        game.hero.position = Vec3::new(-150.0, -1.0, 19.0);
        game.advance_gates(20.0);
        assert!(!game.pushable_walls()[0].is_cooling_down());
        game.hero.position = Vec3::new(-158.5, -1.0, 19.0);
        for _ in 0..120 {
            game.apply_command(MatchCommand::Move {
                direction: (-Vec3::X).to_array(),
            });
        }
        assert!(
            game.pushable_walls()[0].bounds.center[0] < -160.1,
            "partial return must remain immediately pushable"
        );
    }

    #[test]
    fn fully_open_gate_latches_for_ninety_seconds_then_closes_quickly() {
        let mut game = MatchState::new(HeroId::Sable);
        game.hero.position = Vec3::new(-158.5, -1.0, 19.0);
        game.hero.facing = -Vec3::X;
        for _ in 0..2400 {
            game.apply_command(MatchCommand::Move {
                direction: (-Vec3::X).to_array(),
            });
            game.tick(MATCH_TICK_SECONDS);
            if game.pushable_walls()[0].is_latched() {
                break;
            }
        }
        let opened = game.pushable_walls()[0].bounds.center[0];
        assert!(
            game.pushable_walls()[0].is_latched(),
            "gate stopped short at {opened}"
        );
        assert!((opened + 168.0).abs() < 0.01);
        game.hero.position = Vec3::new(-155.0, -1.0, 19.0);
        game.advance_gates(89.9);
        assert!(game.pushable_walls()[0].is_latched());
        assert_eq!(game.pushable_walls()[0].bounds.center[0], opened);
        game.advance_gates(0.11);
        assert!(!game.pushable_walls()[0].is_latched());
        game.advance_gates(1.0);
        assert!(game.pushable_walls()[0].bounds.center[0] > opened + 2.5);
        game.advance_gates(3.0);
        assert!((game.pushable_walls()[0].bounds.center[0] + 160.0).abs() < 0.01);
        assert!(game.pushable_walls()[0].is_cooling_down());
        game.hero.position = Vec3::new(-158.5, -1.0, 19.0);
        for _ in 0..120 {
            game.apply_command(MatchCommand::Move {
                direction: (-Vec3::X).to_array(),
            });
        }
        assert!(
            (game.pushable_walls()[0].bounds.center[0] + 160.0).abs() < 0.01,
            "cooldown must block pushing"
        );
        game.advance_gates(179.9);
        assert!(game.pushable_walls()[0].is_cooling_down());
        game.advance_gates(0.11);
        assert!(!game.pushable_walls()[0].is_cooling_down());
        for _ in 0..120 {
            game.apply_command(MatchCommand::Move {
                direction: (-Vec3::X).to_array(),
            });
        }
        assert!(
            game.pushable_walls()[0].bounds.center[0] < -160.1,
            "gate should reopen after cooldown"
        );
    }

    #[test]
    fn cooldown_starts_only_after_a_blocked_return_finishes() {
        let mut game = MatchState::new(HeroId::Sable);
        game.pushable_walls[0].bounds.center[0] = -164.0;
        game.pushable_walls[0].gate_phase = GatePhase::Closing;
        game.hero.position = Vec3::new(-162.8, -1.0, 19.0);
        game.enemy.position = Vec3::new(-161.5, -1.0, 19.0);
        game.advance_gates(2.0);
        assert!(game.pushable_walls()[0].bounds.center[0] < -160.1);
        assert!(!game.pushable_walls()[0].is_cooling_down());
        game.hero.position = Vec3::new(-150.0, -1.0, 19.0);
        game.enemy.position = Vec3::new(-150.0, -1.0, 21.0);
        game.advance_gates(3.0);
        assert!((game.pushable_walls()[0].bounds.center[0] + 160.0).abs() < 0.01);
        assert!(game.pushable_walls()[0].is_cooling_down());
    }

    #[test]
    fn returning_gate_finishes_when_a_player_touches_its_closed_endpoint() {
        let mut game = MatchState::new(HeroId::Sable);
        game.pushable_walls[0].bounds.center[0] = -160.00122;
        game.pushable_walls[0].gate_phase = GatePhase::Closing;
        game.hero.position = Vec3::new(-159.0694, -1.0, 18.999615);
        game.hero.facing = Vec3::X;
        for _ in 0..60 {
            game.advance_gates(MATCH_TICK_SECONDS);
            if game.pushable_walls()[0].is_cooling_down() {
                break;
            }
        }
        assert!(game.pushable_walls()[0].is_cooling_down());
        assert_eq!(game.pushable_walls()[0].bounds.center[0], -160.0);
        assert!(
            !game.pushable_walls()[0]
                .collision_footprint()
                .unwrap()
                .overlaps(game.hero.collision_footprint().unwrap())
        );
    }

    #[test]
    fn advance_gates_ignores_invalid_dt_and_does_not_shove_past_origin() {
        let mut game = MatchState::new(HeroId::Sable);
        let origin = game.pushable_walls()[0].bounds.center;
        game.pushable_walls[0].gate_phase = GatePhase::Latched { remaining: 10.0 };
        game.advance_gates(f32::NAN);
        game.advance_gates(-5.0);
        assert!(game.pushable_walls()[0].is_latched());
        assert_eq!(game.pushable_walls()[0].bounds.center, origin);

        // Final 1 cm closing step with a hero standing flush on the closed side.
        game.pushable_walls[0].gate_phase = GatePhase::Closing;
        game.pushable_walls[0].bounds.center[0] = origin[0] - 0.01;
        game.hero.position = Vec3::new(-159.0694, -1.0, 19.0);
        game.hero.facing = Vec3::X;
        let hero_before = game.hero.position;
        game.advance_gates(MATCH_TICK_SECONDS);
        assert_eq!(game.pushable_walls()[0].bounds.center[0], origin[0]);
        assert!(game.pushable_walls()[0].is_cooling_down());
        assert_eq!(game.hero.position, hero_before);
    }

    #[test]
    fn cooldown_lasts_exactly_three_minutes_of_fixed_ticks() {
        let mut game = MatchState::new(HeroId::Sable);
        game.pushable_walls[0].gate_phase = GatePhase::Cooldown {
            remaining: GATE_COOLDOWN_SECONDS,
        };
        for _ in 0..(crate::MATCH_TICK_HZ * 180 - 1) {
            game.advance_gates(MATCH_TICK_SECONDS);
        }
        assert!(game.pushable_walls()[0].is_cooling_down());
        game.advance_gates(MATCH_TICK_SECONDS);
        assert!(!game.pushable_walls()[0].is_cooling_down());
    }

    #[test]
    fn invalid_replica_gate_flags_leave_the_current_state_unchanged() {
        let mut game = MatchState::new(HeroId::Sable);
        assert!(game.set_replica_gate_states(&[false], &[true]));
        assert!(!game.set_replica_gate_states(&[true], &[true]));
        assert!(!game.set_replica_gate_states(&[false], &[]));
        assert!(game.pushable_walls()[0].is_cooling_down());
    }

    #[test]
    fn jungle_ramp_can_be_walked_toward_the_gate() {
        let mut game = MatchState::new(HeroId::Sable);
        game.hero.position = Vec3::new(-136.5, 1.0, -3.2);
        let target = Vec3::new(-154.5, -1.0, 17.6);
        for _ in 0..600 {
            let direction = (target - game.hero.position)
                .with_y(0.0)
                .normalize_or_zero();
            game.hero.facing = direction;
            game.apply_command(MatchCommand::Move {
                direction: direction.to_array(),
            });
            if (game.hero.position - target).with_y(0.0).length() < 0.3 {
                return;
            }
        }
        panic!("ramp stopped at {:?}", game.hero.position);
    }

    #[test]
    fn wave_spawns_and_respawns_clear_occupied_footprints() {
        let map = test_arena();
        let mut game = MatchState::on_map(HeroId::Sable, map);
        game.hero.health = 0.0;
        game.hero.respawn_at = Some(0.0);
        game.enemy.position = game.hero.spawn;
        game.tick(MATCH_TICK_SECONDS);
        let hero = game.hero.collision_footprint().unwrap();
        assert!(!hero.overlaps(game.enemy.collision_footprint().unwrap()));
        for _ in 0..180 {
            game.tick(MATCH_TICK_SECONDS);
            let bodies: Vec<_> = game
                .waves
                .units
                .iter()
                .filter_map(Minion::collision_footprint)
                .collect();
            for (index, a) in bodies.iter().enumerate() {
                assert!(
                    map.core_blockers()
                        .chain(bodies[index + 1..].iter().copied())
                        .all(|b| !a.overlaps(b))
                );
            }
        }
        assert!(game.waves.units.len() >= map.lanes.len() * 2);
    }
}

impl HorizontalCollider for CoreSite {
    fn collision_footprint(&self) -> Option<CollisionFootprint> {
        Some(CollisionFootprint {
            position: self.position.into(),
            radius: crate::CORE_RADIUS,
            bottom: 0.0,
            top: 2.45,
            axis: Vec3::ZERO,
            lobe_radius: crate::CORE_RADIUS,
            wall_half: None,
            phaseable: false,
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct WalkCollider<K> {
    footprint: CollisionFootprint,
    pushable: Option<(K, GroundedBody, f32)>,
    motion: crate::MotionRule,
}

impl<K: Copy> WalkCollider<K> {
    pub(crate) fn fixed(footprint: CollisionFootprint) -> Self {
        Self {
            footprint,
            pushable: None,
            motion: crate::MotionRule::Free(crate::FreeHorizontal),
        }
    }

    pub(crate) fn pushable(key: K, body: GroundedBody, target: &impl BodyPushable) -> Option<Self> {
        Some(Self {
            footprint: target.collision_footprint()?,
            pushable: Some((key, body, target.push_transfer())),
            motion: crate::MotionRule::Free(crate::FreeHorizontal),
        })
    }

    fn wall(key: K, wall: &PushableWall) -> Option<Self> {
        let mut collider = Self::pushable(key, GroundedBody::Wall, wall)?;
        collider.motion = wall.motion_rule();
        if !matches!(wall.gate_phase, GatePhase::Sliding) {
            collider.pushable = None;
        }
        Some(collider)
    }

    pub(crate) fn movable(
        key: K,
        wall: &PushableWall,
        response: crate::MovableResponse,
    ) -> Option<Self> {
        let mut collider = Self::wall(key, wall)?;
        match response {
            crate::MovableResponse::Continuous { multiplier }
                if multiplier.is_finite() && multiplier > 0.0 =>
            {
                if let Some((_, _, transfer)) = &mut collider.pushable {
                    *transfer *= multiplier;
                }
            }
            _ => collider.pushable = None,
        }
        Some(collider)
    }
}

pub(crate) struct WalkMotion<K> {
    pub position: Vec3,
    pub displaced: Option<(K, Vec3)>,
    pub attempted: Option<K>,
}

impl Terrain {
    pub(crate) fn walk_with_push<K: Copy + Eq>(
        &self,
        mover: CollisionFootprint,
        step: Vec3,
        body: GroundedBody,
        bridge_open: bool,
        colliders: impl Iterator<Item = WalkCollider<K>> + Clone,
    ) -> WalkMotion<K> {
        self.walk_with_push_slide(mover, step, body, bridge_open, true, colliders)
    }

    pub(crate) fn walk_with_push_slide<K: Copy + Eq>(
        &self,
        mover: CollisionFootprint,
        step: Vec3,
        body: GroundedBody,
        bridge_open: bool,
        slide: bool,
        colliders: impl Iterator<Item = WalkCollider<K>> + Clone,
    ) -> WalkMotion<K> {
        let footprints = || colliders.clone().map(|other| other.footprint);
        let distance = step.with_y(0.0).length();
        let contact = self.move_with_bodies(
            mover,
            step,
            false,
            bridge_open,
            body,
            BodyInteraction::Block,
            footprints(),
        );
        let stopped = (contact - mover.position).with_y(0.0).length();
        let clear = |body: CollisionFootprint,
                     blockers: &mut dyn Iterator<Item = CollisionFootprint>| {
            !blockers
                .chain(self.core_blockers())
                .any(|other| body.overlaps(other))
        };
        if stopped + 0.0001 >= distance {
            let position = if clear(mover.at(contact), &mut footprints()) {
                contact
            } else {
                mover.position
            };
            return WalkMotion {
                position,
                displaced: None,
                attempted: None,
            };
        }
        let candidate = colliders
            .clone()
            .filter_map(|other| {
                use crate::MotionConstraint;
                let (key, body, transfer) = other.pushable?;
                let hit = mover.sweep(step, other.footprint)?;
                if !other
                    .motion
                    .allows_push(other.footprint.position, mover.position, step)
                {
                    return None;
                }
                // Static cover and any nearer contact take precedence over a push.
                (hit.fraction * distance <= stopped + 0.001).then_some((
                    hit,
                    other.footprint,
                    key,
                    body,
                    transfer,
                    other.motion,
                ))
            })
            .min_by(|(a, ..), (b, ..)| a.fraction.total_cmp(&b.fraction));
        let attempted = candidate
            .as_ref()
            .and_then(|(hit, _, key, ..)| (step.dot(hit.normal) < -0.00001).then_some(*key));
        let pushed = candidate.and_then(|(hit, footprint, key, body, transfer, motion)| {
            use crate::MotionConstraint;
            let normal = hit.normal.with_y(0.0).normalize_or_zero();
            let remaining = step * (1.0 - hit.fraction);
            let raw_push = normal * remaining.dot(normal).min(0.0) * transfer;
            let push = motion.constrain(footprint.position, raw_push).delta;
            let blockers = || {
                colliders
                    .clone()
                    .filter_map(move |other| {
                        other
                            .pushable
                            .is_none_or(|(other, ..)| key != other)
                            .then_some(other.footprint)
                    })
                    .chain(std::iter::once(mover))
            };
            let end = self.move_with_bodies(
                footprint,
                push,
                false,
                bridge_open,
                body,
                BodyInteraction::Block,
                blockers(),
            );
            (end != footprint.position && clear(footprint.at(end), &mut blockers()))
                .then_some((key, end))
        });
        let footprints = || {
            colliders
                .clone()
                .map(|other| match (other.pushable, pushed) {
                    (Some((key, ..)), Some((moved, end))) if key == moved => {
                        other.footprint.at(end)
                    }
                    _ => other.footprint,
                })
        };
        let end = if slide {
            self.slide_walking_body(mover, step, bridge_open, body, footprints())
        } else {
            self.move_with_bodies(
                mover,
                step,
                false,
                bridge_open,
                body,
                BodyInteraction::Block,
                footprints(),
            )
        };
        let position = if clear(mover.at(end), &mut footprints()) {
            end
        } else {
            mover.position
        };
        WalkMotion {
            position,
            displaced: pushed,
            attempted,
        }
    }

    pub(crate) fn core_blockers(&self) -> impl Iterator<Item = CollisionFootprint> + Clone + '_ {
        self.cores
            .iter()
            .filter(move |_| self.arena_site().is_none())
            .filter_map(fixed_footprint)
    }

    pub fn predict_hero_movement_with_bodies(
        &self,
        hero: CollisionFootprint,
        direction: Vec3,
        seconds: f32,
        speed_multiplier: f32,
        bridge_open: bool,
        blockers: impl Iterator<Item = CollisionFootprint> + Clone,
    ) -> Vec3 {
        let Some(heading) = direction.with_y(0.0).try_normalize() else {
            return hero.position;
        };
        self.slide_walking_body(
            hero,
            heading * crate::commands::PLAYER_SPEED * seconds * speed_multiplier,
            bridge_open,
            GroundedBody::Hero,
            blockers,
        )
    }

    pub(crate) fn clear_spawn(
        &self,
        footprint: CollisionFootprint,
        body: GroundedBody,
        blockers: impl Iterator<Item = CollisionFootprint> + Clone,
    ) -> Option<Vec3> {
        let free = |position| {
            !blockers
                .clone()
                .chain(self.core_blockers())
                .any(|other| footprint.at(position).overlaps(other))
        };
        if free(footprint.position) {
            return Some(footprint.position);
        }
        for ring in [1.0, 2.0, 3.0, 4.0] {
            for spoke in 0..8 {
                let angle = std::f32::consts::TAU * spoke as f32 / 8.0;
                let offset = Vec3::new(angle.cos(), 0.0, angle.sin()) * ring;
                let point = self.move_grounded(footprint.position, offset, false, false, body);
                if point.xz().distance_squared(footprint.position.xz()) >= (ring - 0.03).powi(2)
                    && free(point)
                {
                    return Some(point);
                }
            }
        }
        None
    }
}

impl MatchState {
    /// Installs a floor-standing wall for this match. The transfer controls how much it
    /// moves per shove. Returns its index if there is room for it.
    pub fn add_pushable_wall(&mut self, bounds: TerrainBox, transfer: f32) -> Option<usize> {
        let size = Vec3::from_array(bounds.size);
        if !transfer.is_finite()
            || !(0.0..=1.0).contains(&transfer)
            || transfer == 0.0
            || !size.is_finite()
            || size.min_element() <= 0.0
        {
            return None;
        }
        let mut wall = PushableWall {
            id: self.next_pushable_id,
            bounds,
            transfer,
            rail: None,
            last_push: None,
            last_push_attempt: [None; 2],
            contest: None,
            surface: crate::PushSurface::Stone,
            kind: crate::PushableKind::Stone,
            screen: None,
            gate_phase: GatePhase::Sliding,
        };
        let footprint = wall.collision_footprint()?;
        let floor = self.map.wall_floor(footprint)?;
        wall.bounds.center[1] = floor - footprint.bottom;
        let footprint = wall.collision_footprint()?;
        if self.map.wall_overlaps_cover(footprint)
            || self
                .blockers()
                .map(|(_, other)| other)
                .chain(self.map.core_blockers())
                .any(|other| footprint.overlaps(other))
        {
            return None;
        }
        let index = self.pushable_walls.len();
        self.next_pushable_id = self.next_pushable_id.checked_add(1)?;
        self.pushable_walls.push(wall);
        Some(index)
    }

    /// Installs a wall that can only be pushed from behind along a finite rail.
    pub fn add_one_way_wall(
        &mut self,
        bounds: TerrainBox,
        transfer: f32,
        direction: Vec3,
        distance: f32,
    ) -> Option<usize> {
        let direction = direction.with_y(0.0).try_normalize()?;
        if !distance.is_finite() || distance <= 0.0 {
            return None;
        }
        let index = self.add_pushable_wall(bounds, transfer)?;
        let wall = &mut self.pushable_walls[index];
        wall.rail = Some(PushRail {
            origin: wall.bounds.center.into(),
            direction,
            distance,
        });
        Some(index)
    }

    /// Check placement without changing the match, for cast previews and release validation.
    pub fn can_deploy_folding_screen(&self, owner: HeroInstanceId, aim: Vec3) -> bool {
        self.folding_screen_placement(owner, aim).is_some()
    }

    fn folding_screen_placement(
        &self,
        owner: HeroInstanceId,
        aim: Vec3,
    ) -> Option<(crate::Team, TerrainBox)> {
        let hero = self.hero_instance(owner)?;
        if !hero.is_alive()
            || !aim.is_finite()
            || hero.position.distance_squared(aim) > 12.0_f32.powi(2)
        {
            return None;
        }
        let team = hero.team;
        let direction = (aim - hero.position)
            .with_y(0.0)
            .try_normalize()
            .unwrap_or(hero.facing);
        let ground = self.map.ground_point(aim, self.shortcut_active())?;
        let size = if direction.x.abs() > direction.z.abs() {
            [0.28, 2.2, 2.4]
        } else {
            [2.4, 2.2, 0.28]
        };
        let mut bounds = TerrainBox {
            center: (ground + Vec3::Y * 1.1).to_array(),
            size,
        };
        if !self.screen_clearance_available(&bounds, None) {
            return None;
        }
        let footprint = box_footprint(&bounds);
        let floor = self.map.wall_floor(footprint)?;
        bounds.center[1] = floor - footprint.bottom;
        let footprint = box_footprint(&bounds);
        if self.next_pushable_id == u32::MAX
            || self.map.wall_overlaps_cover(footprint)
            || self
                .blockers()
                .map(|(_, body)| body)
                .chain(self.map.core_blockers())
                .any(|body| footprint.overlaps(body))
        {
            return None;
        }
        Some((team, bounds))
    }

    /// Deploy a screen only where there is enough clear ground to walk around it.
    /// The caller is responsible for the cast wind-up and resource cost.
    pub fn deploy_folding_screen(&mut self, owner: HeroInstanceId, aim: Vec3) -> Option<u32> {
        let (team, bounds) = self.folding_screen_placement(owner, aim)?;
        let index = self.add_pushable_wall(bounds, 0.32)?;
        let mut replaced = false;
        for wall in &mut self.pushable_walls[..index] {
            if let Some(screen) = &mut wall.screen
                && screen.owner == owner.0
            {
                screen.fold();
                replaced = true;
            }
        }
        let wall = &mut self.pushable_walls[index];
        wall.kind = crate::PushableKind::FoldingScreen;
        wall.screen = Some(crate::FoldingScreen::new(owner, team));
        let id = wall.id;
        if replaced {
            self.events.push(crate::SimEvent::FoldingScreen(
                crate::ScreenTransition::Replaced,
            ));
        }
        self.events.push(crate::SimEvent::FoldingScreen(
            crate::ScreenTransition::Deployed,
        ));
        Some(id)
    }

    /// Find the owner's open screen under an unobstructed aim ray.
    /// This does not recall it: a cast can track the ray throughout its wind-up.
    pub fn aimed_folding_screen(&self, owner: HeroInstanceId, aim: Vec3) -> Option<u32> {
        let hero = self.hero_instance(owner)?;
        if !hero.is_alive() || !aim.is_finite() || aim.distance_squared(hero.position) < 0.0001 {
            return None;
        }
        let origin = hero.position;
        let (screen, contact) = self
            .pushable_walls
            .iter()
            .filter_map(|wall| {
                let screen = wall.folding_screen()?;
                (screen.owner == owner.0 && screen.is_solid()).then(|| {
                    wall.sphere_cast(origin, aim, 0.02)
                        .map(|contact| (wall, contact))
                })?
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        let blocked_by_terrain = self
            .map
            .sphere_cast_in_match(
                origin.to_array(),
                aim.to_array(),
                0.02,
                self.shortcut_active(),
            )
            .is_some_and(|fraction| fraction < contact);
        let blocked_by_cover = self
            .pushable_walls
            .iter()
            .filter(|wall| wall.id != screen.id)
            .filter_map(|wall| wall.sphere_cast(origin, aim, 0.02))
            .any(|fraction| fraction < contact);
        (!blocked_by_terrain && !blocked_by_cover).then_some(screen.id)
    }

    /// Fold the owner's screen unless an opponent has been pushing it recently.
    pub fn recall_folding_screen(&mut self, owner: HeroInstanceId) -> crate::ScreenRecall {
        let now = self.time;
        let Some(wall) = self.pushable_walls.iter_mut().find(|wall| {
            wall.screen.as_ref().is_some_and(|screen| {
                screen.owner == owner.0 && screen.phase != crate::ScreenPhase::Folding
            })
        }) else {
            return crate::ScreenRecall::Missing;
        };
        let screen = wall.screen.as_mut().expect("matching screen");
        let opponent = match screen.team.opponent() {
            crate::Team::Tide => 0,
            crate::Team::Gale => 1,
        };
        if wall.last_push_attempt[opponent].is_some_and(|time| (now - time) <= 0.3) {
            self.events.push(crate::SimEvent::FoldingScreen(
                crate::ScreenTransition::RecallContested,
            ));
            return crate::ScreenRecall::Contested;
        }
        screen.fold();
        self.events.push(crate::SimEvent::FoldingScreen(
            crate::ScreenTransition::Recalled,
        ));
        crate::ScreenRecall::Folded
    }

    fn screen_clearance_available(&self, bounds: &TerrainBox, exclude: Option<usize>) -> bool {
        // Keep a hero-width ring of clear, supported ground around the screen. On
        // Campaign the whole ring must fit on one convex deck, so the screen
        // cannot seal an exit against a neighboring wall or an unsupported edge.
        let mut clearance = bounds.clone();
        clearance.size[0] += 3.0;
        clearance.size[2] += 3.0;
        let footprint = box_footprint(&clearance);
        let supported = if self.map.arena_site().is_some() {
            self.map
                .on_arena_floor(footprint.position, footprint.radius)
        } else {
            let center = Vec3::from_array(clearance.center);
            let half = Vec3::from_array(clearance.size) * 0.5;
            let floor = center.y - half.y;
            let corners = [
                center + Vec3::new(-half.x, 0.0, -half.z),
                center + Vec3::new(-half.x, 0.0, half.z),
                center + Vec3::new(half.x, 0.0, -half.z),
                center + Vec3::new(half.x, 0.0, half.z),
            ];
            let bridge = self.map.anchor_site().is_some() && self.anchor.is_open();
            self.map
                .decks()
                .iter()
                .chain(bridge.then(|| self.map.shortcut()))
                .any(|deck| {
                    corners.iter().all(|&corner| {
                        deck.height_at(corner)
                            .is_some_and(|height| (height - floor).abs() <= 0.4)
                    })
                })
        };
        !(!supported
            || self.map.wall_floor(footprint).is_none()
            || self.map.wall_overlaps_cover(footprint)
            || self
                .map
                .cover()
                .iter()
                .any(|cover| footprint.overlaps(box_footprint(cover)))
            || self.pushable_walls.iter().enumerate().any(|(index, wall)| {
                Some(index) != exclude && footprint.overlaps(wall.full_footprint())
            })
            || self
                .towers
                .iter()
                .filter_map(fixed_footprint)
                .chain(self.map.core_blockers())
                .any(|other| footprint.overlaps(other)))
    }

    /// Advance screen animations on simulation ticks and refuse to solidify on a body.
    pub(crate) fn advance_folding_screens(&mut self, dt: f32) {
        let mut remove = Vec::new();
        for index in 0..self.pushable_walls.len() {
            let wall = &self.pushable_walls[index];
            let Some(screen) = &wall.screen else { continue };
            let center = Vec3::from_array(wall.bounds.center);
            let empowered = screen.phase != crate::ScreenPhase::Folding
                && self
                    .delivery_zones()
                    .iter()
                    .any(|zone| zone.owner.0 == screen.owner && zone.contains(center));
            let mut desired = wall.bounds.clone();
            let axis = if desired.size[0] > desired.size[2] {
                0
            } else {
                2
            };
            desired.size[axis] = if empowered { 3.0 } else { 2.4 };
            let needs_resize = desired.size[axis] != wall.bounds.size[axis];
            let footprint = box_footprint(&desired);
            let clear = !needs_resize
                || !empowered
                || (self.screen_clearance_available(&desired, Some(index))
                    && !self
                        .blockers()
                        .filter(|(target, _)| *target != PushTarget::Wall(index))
                        .map(|(_, body)| body)
                        .chain(self.map.core_blockers())
                        .any(|body| footprint.overlaps(body)));
            if screen.empowered != empowered {
                self.events
                    .push(crate::SimEvent::FoldingScreen(if empowered {
                        crate::ScreenTransition::Empowered
                    } else {
                        crate::ScreenTransition::EmpowermentEnded
                    }));
            }
            let wall = &mut self.pushable_walls[index];
            wall.screen
                .as_mut()
                .expect("screen")
                .set_empowered(empowered);
            if needs_resize && clear {
                wall.bounds = desired;
            }
            let wall = &self.pushable_walls[index];
            let screen = wall.screen.as_ref().expect("screen");
            let opening = screen.will_open(dt);
            let footprint = wall.full_footprint();
            let can_open = !opening
                || (self.screen_clearance_available(&wall.bounds, Some(index))
                    && !self
                        .blockers()
                        .filter(|(target, _)| *target != PushTarget::Wall(index))
                        .map(|(_, body)| body)
                        .chain(self.map.core_blockers())
                        .any(|body| footprint.overlaps(body)));
            let before = screen.phase;
            let finished = self.pushable_walls[index]
                .screen
                .as_mut()
                .expect("screen")
                .advance(dt, can_open);
            let after = self.pushable_walls[index]
                .screen
                .as_ref()
                .expect("screen")
                .phase;
            if opening {
                self.events
                    .push(crate::SimEvent::FoldingScreen(if can_open {
                        crate::ScreenTransition::Opened
                    } else {
                        crate::ScreenTransition::Blocked
                    }));
            }
            if (before == crate::ScreenPhase::Open || (opening && can_open))
                && after == crate::ScreenPhase::Folding
            {
                self.events.push(crate::SimEvent::FoldingScreen(
                    crate::ScreenTransition::Expired,
                ));
            }
            if finished {
                remove.push(index);
            }
        }
        for index in remove.into_iter().rev() {
            if self.pushable_walls[index].contest.is_some() {
                self.events.push(crate::SimEvent::ContestedPush(
                    ContestedPushTransition::Cancelled,
                ));
            }
            self.pushable_walls.remove(index);
        }
    }

    pub fn pushable_walls(&self) -> &[PushableWall] {
        &self.pushable_walls
    }

    /// Describes walls created after the authored map was loaded.
    pub fn dynamic_pushables(&self) -> impl Iterator<Item = DynamicPushableFrame> + '_ {
        self.pushable_walls
            .iter()
            .skip(self.map.pushables.len())
            .map(|wall| DynamicPushableFrame {
                id: wall.id,
                bounds: wall.bounds.clone(),
                transfer: wall.transfer,
                surface: wall.surface,
                kind: wall.kind,
                screen: wall.screen.clone(),
                rail: wall.opening_rail(),
            })
    }

    /// Reconciles authoritative dynamic geometry before applying its positions.
    /// Rejects the entire update if any shape or identity is invalid.
    pub fn set_replica_dynamic_pushables(&mut self, frames: &[DynamicPushableFrame]) -> bool {
        let base = self.map.pushables.len();
        if self.pushable_walls.len() < base || frames.len() > 1024 {
            return false;
        }
        let mut ids = std::collections::HashSet::new();
        if frames.iter().any(|frame| {
            frame.id == u32::MAX
                || !ids.insert(frame.id)
                || self.pushable_walls[..base]
                    .iter()
                    .any(|wall| wall.id == frame.id)
                || frame
                    .bounds
                    .center
                    .iter()
                    .any(|value| !value.is_finite() || value.abs() > 4096.0)
                || frame
                    .bounds
                    .size
                    .iter()
                    .any(|value| !value.is_finite() || *value <= 0.0 || *value > 1024.0)
                || !frame.transfer.is_finite()
                || !(0.0..=1.0).contains(&frame.transfer)
                || frame.transfer == 0.0
                || (frame.kind == crate::PushableKind::FoldingScreen) != frame.screen.is_some()
                || frame
                    .screen
                    .as_ref()
                    .is_some_and(|screen| !screen.valid() || frame.rail.is_some())
                || frame.rail.is_some_and(|(origin, direction, distance)| {
                    origin
                        .iter()
                        .any(|value| !value.is_finite() || value.abs() > 4096.0)
                        || direction.iter().any(|value| !value.is_finite())
                        || !distance.is_finite()
                        || distance <= 0.0
                        || distance > 4096.0
                        || (Vec3::from_array(direction).length_squared() - 1.0).abs() > 0.001
                        || direction[1].abs() > 0.001
                })
        }) {
            return false;
        }
        let mut dynamic = Vec::with_capacity(frames.len());
        for frame in frames {
            let previous = self.pushable_walls[base..]
                .iter()
                .find(|wall| wall.id == frame.id);
            dynamic.push(PushableWall {
                id: frame.id,
                bounds: frame.bounds.clone(),
                transfer: frame.transfer,
                rail: frame.rail.map(|(origin, direction, distance)| PushRail {
                    origin: origin.into(),
                    direction: direction.into(),
                    distance,
                }),
                last_push: previous.and_then(|wall| wall.last_push),
                last_push_attempt: previous.map_or([None; 2], |wall| wall.last_push_attempt),
                contest: previous.and_then(|wall| wall.contest),
                surface: frame.surface,
                kind: frame.kind,
                screen: frame.screen.clone(),
                gate_phase: previous.map_or(GatePhase::Sliding, |wall| wall.gate_phase),
            });
        }
        self.pushable_walls.truncate(base);
        self.pushable_walls.extend(dynamic);
        if let Some(maximum) = frames.iter().map(|frame| frame.id).max() {
            self.next_pushable_id = self.next_pushable_id.max(maximum + 1);
        }
        true
    }

    /// Apply a complete authoritative wall snapshot without partially changing the world.
    pub fn set_replica_pushable_snapshot(
        &mut self,
        frames: &[DynamicPushableFrame],
        positions: &[[f32; 3]],
        latches: &[bool],
        cooldowns: &[bool],
    ) -> bool {
        let expected = self.map.pushables.len().saturating_add(frames.len());
        if positions.len() != expected
            || latches.len() != expected
            || cooldowns.len() != expected
            || positions
                .iter()
                .flatten()
                .any(|value| !value.is_finite() || value.abs() > 4096.0)
            || latches.iter().zip(cooldowns).any(|(&a, &b)| a && b)
            || !self.set_replica_dynamic_pushables(frames)
        {
            return false;
        }
        // All conditions checked above, before the geometry was changed.
        self.set_replica_pushable_walls(positions)
            && self.set_replica_gate_states(latches, cooldowns)
    }

    /// Applies the authoritative positions from a server snapshot.
    pub fn set_replica_pushable_walls(&mut self, positions: &[[f32; 3]]) -> bool {
        if positions.len() != self.pushable_walls.len()
            || positions.iter().flatten().any(|value| !value.is_finite())
        {
            return false;
        }
        for (wall, position) in self.pushable_walls.iter_mut().zip(positions) {
            wall.bounds.center = *position;
        }
        true
    }

    /// Apply authoritative latch and cooldown states from the same snapshot as positions.
    pub fn set_replica_gate_states(&mut self, latches: &[bool], cooldowns: &[bool]) -> bool {
        if latches.len() != self.pushable_walls.len()
            || cooldowns.len() != latches.len()
            || latches
                .iter()
                .zip(cooldowns)
                .any(|(&latched, &cooldown)| latched && cooldown)
        {
            return false;
        }
        for ((wall, &latched), &cooldown) in
            self.pushable_walls.iter_mut().zip(latches).zip(cooldowns)
        {
            wall.gate_phase = if wall.rail.is_some() && latched {
                GatePhase::Latched {
                    remaining: GATE_LATCH_SECONDS,
                }
            } else if wall.rail.is_some() && cooldown {
                GatePhase::Cooldown {
                    remaining: GATE_COOLDOWN_SECONDS,
                }
            } else {
                GatePhase::Sliding
            };
        }
        true
    }

    fn blockers(&self) -> impl Iterator<Item = (PushTarget, CollisionFootprint)> + Clone + '_ {
        self.heroes()
            .map(|hero| hero as &dyn CombatBody)
            .chain(self.waves.units.iter().map(|unit| unit as &dyn CombatBody))
            .filter_map(|actor| {
                Some((
                    PushTarget::Combatant(actor.combatant()),
                    actor.collision_footprint()?,
                ))
            })
            .chain(self.towers.iter().filter_map(|tower| {
                Some((
                    PushTarget::Combatant(tower.combatant()),
                    fixed_footprint(tower)?,
                ))
            }))
            .chain(
                self.pushable_walls
                    .iter()
                    .enumerate()
                    .filter_map(|(index, wall)| {
                        Some((PushTarget::Wall(index), wall.collision_footprint()?))
                    }),
            )
    }

    pub(crate) fn blockers_except(
        &self,
        actor: Combatant,
    ) -> impl Iterator<Item = CollisionFootprint> + Clone + '_ {
        self.blockers().filter_map(move |(target, footprint)| {
            (target != PushTarget::Combatant(actor)).then_some(footprint)
        })
    }

    pub(crate) fn hero_motion(
        &self,
        hero: &HeroState,
        step: Vec3,
        slide: bool,
        interaction: BodyInteraction,
    ) -> Vec3 {
        self.map.move_with_bodies(
            CollisionFootprint::hero(hero.definition.id, hero.position, hero.facing),
            step,
            slide,
            self.anchor.is_open(),
            GroundedBody::Hero,
            interaction,
            self.blockers_except(hero.combatant()),
        )
    }

    /// Find a safe final destination for a dash through the caster's screen.
    /// This plans the whole dash; the caller must animate and recheck it across
    /// ticks. Other obstacles block it and the landing cannot overlap a screen.
    pub fn plan_dash_through_owned_screen(&self, id: HeroInstanceId, step: Vec3) -> Option<Vec3> {
        let hero = self.hero_instance(id)?;
        if !hero.is_alive() || !step.is_finite() {
            return None;
        }
        let mover = CollisionFootprint::hero(hero.definition.id, hero.position, hero.facing);
        let owned = |index: usize| {
            self.pushable_walls[index]
                .folding_screen()
                .is_some_and(|screen| screen.owner == id.0 && screen.is_solid())
        };
        let blockers = self
            .blockers()
            .filter_map(|(target, footprint)| match target {
                PushTarget::Combatant(actor) if actor == hero.combatant() => None,
                PushTarget::Wall(index) if owned(index) => None,
                _ => Some(footprint),
            });
        let end = self.map.move_with_bodies(
            mover,
            step,
            false,
            self.anchor.is_open(),
            GroundedBody::Hero,
            BodyInteraction::Block,
            blockers,
        );
        if self.pushable_walls.iter().enumerate().any(|(index, wall)| {
            owned(index)
                && wall
                    .collision_footprint()
                    .is_some_and(|screen| mover.at(end).overlaps(screen))
        }) {
            Some(self.hero_motion(hero, step, false, BodyInteraction::Block))
        } else {
            Some(end)
        }
    }

    pub fn is_express_dashing(&self, owner: HeroInstanceId) -> bool {
        self.express_dashes.iter().any(|dash| dash.owner == owner)
            || self
                .hero_instance(owner)
                .is_some_and(|hero| hero.replica_express_dashing)
    }

    fn express_dash_plan(
        &self,
        owner: HeroInstanceId,
        direction: Vec3,
    ) -> Option<(Vec3, Vec3, Vec3)> {
        let direction = direction.with_y(0.0).try_normalize()?;
        if self.is_express_dashing(owner) {
            return None;
        }
        let hero = self.hero_instance(owner)?;
        let start = hero.position;
        let planned =
            self.plan_dash_through_owned_screen(owner, direction * EXPRESS_DASH_DISTANCE)?;
        let desired = start + direction * EXPRESS_DASH_DISTANCE;
        let target = if self.inside_owned_screen(owner, desired) {
            planned
        } else {
            desired
        };
        (start.distance_squared(target) >= 0.0001).then_some((start, target, direction))
    }

    pub fn can_start_express_dash(&self, owner: HeroInstanceId, direction: Vec3) -> bool {
        self.express_dash_plan(owner, direction).is_some()
    }

    /// Begin a tick-driven dash. Each step checks current blockers, and a
    /// blocked dash never ends inside a screen.
    pub fn start_express_dash(&mut self, owner: HeroInstanceId, direction: Vec3) -> bool {
        let Some((start, target, direction)) = self.express_dash_plan(owner, direction) else {
            return false;
        };
        self.express_dashes.push(ExpressDash {
            owner,
            start,
            origin: start,
            target,
            last_safe: start,
            elapsed: 0.0,
            duration: 0.65,
            retreating: false,
            forward: direction,
        });
        self.events
            .push(crate::SimEvent::ExpressDash(ExpressDashTransition::Started));
        true
    }

    fn express_dash_step(&self, owner: HeroInstanceId, step: Vec3) -> Option<Vec3> {
        let hero = self.hero_instance(owner)?;
        let mover = CollisionFootprint::hero(hero.definition.id, hero.position, hero.facing);
        let blockers = self
            .blockers()
            .filter_map(|(target, footprint)| match target {
                PushTarget::Combatant(actor) if actor == hero.combatant() => None,
                PushTarget::Wall(index)
                    if self.pushable_walls[index]
                        .folding_screen()
                        .is_some_and(|screen| screen.owner == owner.0) =>
                {
                    None
                }
                _ => Some(footprint),
            });
        Some(self.map.move_with_bodies(
            mover,
            step,
            false,
            self.anchor.is_open(),
            GroundedBody::Hero,
            BodyInteraction::Block,
            blockers,
        ))
    }

    fn inside_owned_screen(&self, owner: HeroInstanceId, position: Vec3) -> bool {
        let Some(hero) = self.hero_instance(owner) else {
            return false;
        };
        let mover = CollisionFootprint::hero(hero.definition.id, position, hero.facing);
        self.pushable_walls.iter().any(|wall| {
            wall.folding_screen()
                .is_some_and(|screen| screen.owner == owner.0)
                && wall
                    .collision_footprint()
                    .is_some_and(|screen| mover.overlaps(screen))
        })
    }

    pub(crate) fn advance_express_dashes(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        for mut dash in std::mem::take(&mut self.express_dashes) {
            let Some(hero) = self
                .hero_instance(dash.owner)
                .filter(|hero| hero.is_alive())
            else {
                self.events.push(crate::SimEvent::ExpressDash(
                    ExpressDashTransition::Cancelled,
                ));
                continue;
            };
            let before = hero.position;
            dash.elapsed = (dash.elapsed + dt).min(dash.duration);
            let t = dash.elapsed / dash.duration;
            let eased = t * t * (3.0 - 2.0 * t);
            let desired = dash.origin.lerp(dash.target, eased);
            let Some(end) = self.express_dash_step(dash.owner, desired - before) else {
                continue;
            };
            self.hero_instance_mut(dash.owner)
                .expect("active dasher")
                .position = end;
            let inside = self.inside_owned_screen(dash.owner, end);
            if !inside {
                dash.last_safe = end;
            }
            let blocked = end.xz().distance_squared(desired.xz()) > 0.0004;
            if inside && (blocked || dash.elapsed >= dash.duration) && !dash.retreating {
                dash.origin = end;
                dash.target = dash.last_safe;
                dash.elapsed = 0.0;
                dash.duration = 0.15;
                dash.retreating = true;
                self.express_dashes.push(dash);
            } else if dash.retreating && inside {
                // Keep trying to leave if another body temporarily blocks the exit.
                self.express_dashes.push(dash);
            } else if blocked || dash.elapsed >= dash.duration {
                if !dash.retreating {
                    self.queue_dash_shove(dash.owner, dash.forward);
                }
                self.leave_wind_ribbon(dash.owner, dash.start, end);
                self.events.push(crate::SimEvent::AbilityDash {
                    ability: crate::AbilityId::PipExpressRoute,
                    distance: dash.start.distance(end),
                });
                self.events.push(crate::SimEvent::ExpressDash(
                    if blocked || dash.retreating {
                        ExpressDashTransition::Blocked
                    } else {
                        ExpressDashTransition::Completed
                    },
                ));
            } else {
                self.express_dashes.push(dash);
            }
        }
    }

    /// Advance gate springs once per authoritative simulation tick. A closing gate
    /// pushes bodies where possible and stops when a body cannot move safely.
    pub(crate) fn advance_gates(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        for index in 0..self.pushable_walls.len() {
            let wall = &self.pushable_walls[index];
            let Some(rail) = wall.rail else { continue };
            let position = Vec3::from_array(wall.bounds.center);
            let travelled = (position - rail.origin)
                .dot(rail.direction)
                .clamp(0.0, rail.distance);
            let mut motion_dt = dt;
            let phase = match wall.gate_phase {
                GatePhase::Cooldown { remaining } if remaining > f64::from(dt) => {
                    self.pushable_walls[index].gate_phase = GatePhase::Cooldown {
                        remaining: remaining - f64::from(dt),
                    };
                    continue;
                }
                GatePhase::Cooldown { .. } => {
                    self.pushable_walls[index].gate_phase = GatePhase::Sliding;
                    continue;
                }
                GatePhase::Latched { remaining } if remaining > dt => {
                    self.pushable_walls[index].gate_phase = GatePhase::Latched {
                        remaining: remaining - dt,
                    };
                    continue;
                }
                GatePhase::Latched { remaining } => {
                    motion_dt = (dt - remaining).max(0.0);
                    GatePhase::Closing
                }
                phase => phase,
            };
            self.pushable_walls[index].gate_phase = phase;
            let wall = &self.pushable_walls[index];
            let recently_pushed = wall
                .last_push
                .is_some_and(|last| self.time - last <= GATE_PUSH_GRACE);
            let speed = match phase {
                GatePhase::Closing => GATE_RETURN_SPEED,
                GatePhase::Sliding if !recently_pushed => GATE_SPRING_SPEED,
                _ => continue,
            };
            if travelled <= 0.0001 {
                self.pushable_walls[index].gate_phase = if phase == GatePhase::Closing {
                    GatePhase::Cooldown {
                        remaining: GATE_COOLDOWN_SECONDS,
                    }
                } else {
                    GatePhase::Sliding
                };
                continue;
            }
            let footprint = self.pushable_walls[index]
                .collision_footprint()
                .expect("wall footprint");
            let colliders = self
                .heroes()
                .filter_map(|hero| {
                    WalkCollider::pushable(
                        PushTarget::Combatant(hero.combatant()),
                        GroundedBody::Hero,
                        hero,
                    )
                })
                .chain(self.waves.units.iter().filter_map(|unit| {
                    WalkCollider::pushable(
                        PushTarget::Combatant(unit.combatant()),
                        GroundedBody::Minion,
                        unit,
                    )
                }))
                .chain(
                    self.towers
                        .iter()
                        .filter_map(fixed_footprint)
                        .map(WalkCollider::fixed),
                )
                .chain(
                    self.pushable_walls
                        .iter()
                        .enumerate()
                        .filter_map(|(other, wall)| {
                            (other != index)
                                .then(|| WalkCollider::wall(PushTarget::Wall(other), wall))
                                .flatten()
                        }),
                );
            // When the final step reaches rail.origin, snap directly if the closed
            // pose is overlap-free so we never probe past rail.origin and shove
            // flush bodies standing on the closed side.
            if travelled < 0.02
                && travelled <= speed * motion_dt
                && !colliders
                    .clone()
                    .map(|other| other.footprint)
                    .chain(self.map.core_blockers())
                    .any(|other| footprint.at(rail.origin).overlaps(other))
            {
                drop(colliders);
                self.pushable_walls[index].bounds.center = rail.origin.to_array();
                self.pushable_walls[index].gate_phase = if phase == GatePhase::Closing {
                    GatePhase::Cooldown {
                        remaining: GATE_COOLDOWN_SECONDS,
                    }
                } else {
                    GatePhase::Sliding
                };
                continue;
            }
            let probe_distance = (speed * motion_dt).min(travelled);
            let step = -rail.direction * probe_distance;
            let motion = self.map.walk_with_push_slide(
                footprint,
                step,
                GroundedBody::Wall,
                self.anchor.is_open(),
                false,
                colliders,
            );
            if let Some((target, position)) = motion.displaced {
                self.set_pushed_position(target, position);
            }
            let travelled = (motion.position - rail.origin)
                .dot(rail.direction)
                .clamp(0.0, rail.distance);
            let end = rail.origin + rail.direction * travelled;
            self.pushable_walls[index].bounds.center = end.to_array();
            if travelled <= 0.0001 {
                self.pushable_walls[index].bounds.center = rail.origin.to_array();
                self.pushable_walls[index].gate_phase = if phase == GatePhase::Closing {
                    GatePhase::Cooldown {
                        remaining: GATE_COOLDOWN_SECONDS,
                    }
                } else {
                    GatePhase::Sliding
                };
            }
        }
    }

    pub(crate) fn walk_hero(&mut self, id: HeroInstanceId, step: Vec3) {
        self.walk_hero_inner(id, step, true);
    }

    fn walk_hero_inner(&mut self, id: HeroInstanceId, step: Vec3, allow_contest: bool) {
        use crate::{
            MovableContext, MovableInteraction, MovablePressure, PhysicalBody, PhysicalShape,
        };
        let hero = self.hero_instance(id).expect("active seat");
        let team = hero.team;
        let initiator = PushTarget::Combatant(hero.combatant());
        let in_delivery_zone = self
            .delivery_zones()
            .iter()
            .any(|zone| zone.team == team && zone.contains(hero.position));
        let Some(PhysicalShape::Grounded(mover)) = hero.physical_shape() else {
            return;
        };
        let colliders = self
            .heroes()
            .filter(|other| other.instance != id)
            .filter_map(|other| {
                WalkCollider::pushable(
                    PushTarget::Combatant(other.combatant()),
                    GroundedBody::Hero,
                    other,
                )
            })
            .chain(self.waves.units.iter().filter_map(|unit| {
                WalkCollider::pushable(
                    PushTarget::Combatant(unit.combatant()),
                    GroundedBody::Minion,
                    unit,
                )
            }))
            .chain(
                self.towers
                    .iter()
                    .filter_map(fixed_footprint)
                    .map(WalkCollider::fixed),
            )
            .chain(
                self.pushable_walls
                    .iter()
                    .enumerate()
                    .filter_map(|(index, wall)| {
                        let response = hero.movable_response(
                            wall,
                            MovableContext {
                                push_multiplier: if in_delivery_zone { 1.5 } else { 1.0 },
                                ..Default::default()
                            },
                        );
                        WalkCollider::movable(PushTarget::Wall(index), wall, response)
                    }),
            );
        let motion = self.map.walk_with_push(
            mover,
            step,
            GroundedBody::Hero,
            self.anchor.is_open(),
            colliders,
        );
        let attempted = match motion.attempted {
            Some(PushTarget::Wall(index)) => Some(index),
            _ => None,
        };
        let pressure = attempted.and_then(|index| {
            let wall = &self.pushable_walls[index];
            let direction = step.with_y(0.0).try_normalize()?;
            let crate::MovableResponse::Continuous { multiplier } = hero.movable_response(
                wall,
                MovableContext {
                    push_multiplier: if in_delivery_zone { 1.5 } else { 1.0 },
                    ..Default::default()
                },
            ) else {
                return None;
            };
            Some(MovablePressure {
                wall_id: wall.id(),
                team: Some(team),
                direction,
                strength: multiplier,
                time: self.time,
            })
        });
        if let Some(index) = attempted {
            self.pushable_walls[index].record_push_attempt(team, self.time);
        }
        // The ordinary solver can report a microscopic wall displacement from
        // floating-point contact noise. It has not actually moved the cover;
        // let the contested solver handle that case too.
        let was_blocked = motion.displaced.is_none_or(|(target, position)| {
            if let PushTarget::Wall(index) = target {
                let start = Vec3::from_array(self.pushable_walls[index].bounds().center);
                (position - start).with_y(0.0).length_squared() <= 1.0e-10
            } else {
                false
            }
        });
        if let Some((target, position)) = motion.displaced
            && !(was_blocked && matches!(target, PushTarget::Wall(_)))
        {
            self.set_pushed_position(target, position);
        }
        let hero = self.hero_instance_mut(id).expect("active seat");
        hero.position = motion.position;
        hero.movable_pressure = pressure;
        if allow_contest
            && in_delivery_zone
            && was_blocked
            && let Some(index) = attempted
        {
            let remaining = (step.with_y(0.0).length()
                - (motion.position - mover.position).with_y(0.0).length())
            .max(0.0);
            if remaining > 0.00001 && self.resolve_contested_push(initiator, index, remaining) {
                self.walk_hero_inner(id, step.with_y(0.0).normalize_or_zero() * remaining, false);
            }
        }
    }

    pub(crate) fn turn_hero(&mut self, id: HeroInstanceId, direction: Vec3) {
        let hero = self.hero_instance(id).expect("active seat");
        let Some(direction) = direction.with_y(0.0).try_normalize() else {
            return;
        };
        if !hero.is_alive() || direction.distance_squared(hero.facing) < 0.000001 {
            return;
        }
        let footprint = CollisionFootprint::hero(hero.definition.id, hero.position, direction);
        if !self
            .blockers_except(hero.combatant())
            .chain(self.map.core_blockers())
            .any(|other| footprint.overlaps(other))
            && !self.map.queries().hero_overlaps_cover(footprint)
        {
            self.hero_instance_mut(id)
                .expect("active seat")
                .face(direction);
        }
    }

    fn set_pushed_position(&mut self, actor: PushTarget, end: Vec3) {
        match actor {
            PushTarget::Combatant(Combatant::Hero { id, .. }) => {
                self.hero_instance_mut(id).expect("pushed hero").position = end
            }
            PushTarget::Combatant(Combatant::Minion { id, .. }) => {
                self.waves
                    .units
                    .iter_mut()
                    .find(|unit| unit.id() == id)
                    .expect("pushed minion")
                    .position = end;
            }
            PushTarget::Combatant(Combatant::Tower { .. } | Combatant::Barge { .. }) => {
                unreachable!("non-pushable body")
            }
            PushTarget::Wall(index) => {
                crate::Movable::apply_displacement(
                    &mut self.pushable_walls[index],
                    end,
                    self.time,
                    &mut self.events,
                );
            }
        }
    }

    pub(crate) fn respawn_hero(&mut self, id: HeroInstanceId) -> bool {
        let hero = self.hero_instance(id).expect("active seat");
        if hero.is_alive() {
            return false;
        }
        let spawn = self.map.clear_spawn(
            CollisionFootprint::hero(
                hero.definition.id,
                hero.spawn,
                if id == self.hero.instance {
                    hero.facing
                } else {
                    self.map.spawn_heading(hero.team)
                },
            ),
            GroundedBody::Hero,
            self.blockers_except(hero.combatant()),
        );
        let now = self.time;
        let deadline = self
            .map
            .arena_site()
            .map_or(now + crate::HERO_RESPAWN_SECONDS, |site| {
                site.respawn_at(now)
            });
        self.hero_instance_mut(id)
            .expect("active seat")
            .update_respawn(now, spawn, deadline)
    }
}
