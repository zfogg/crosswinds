//! Movable terrain definitions, physical contact queries, motion constraints, and push policies.

use glam::Vec3;
use parry3d::{
    math::{Pose, Vector},
    query::{ShapeCastOptions, cast_shapes},
    shape::{Ball, Cuboid, Cylinder},
};
use serde::{Deserialize, Serialize};

use crate::{
    AbilityId, Combatant, HeroInstanceId, HeroState, Minion, SimEvent, Team, TerrainBox, Tower,
    physics::{
        locomotion::{
            CollisionFootprint, HorizontalCollider, PushableWall, TerrainImpulseSource,
            box_footprint,
        },
        projectiles::{Bolt, BoltEffect},
    },
};

/// Ground beneath movable terrain determines its friction sound.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub enum PushSurface {
    #[default]
    Stone,
    Dirt,
    Wood,
}

/// Visual identity of a movable piece; its collision remains its authored bounds.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub enum PushableKind {
    #[default]
    Stone,
    Planter,
    CourierCart,
    CargoCrate,
    HollowLog,
    FoldingScreen,
}

/// Movable map geometry. A direction and distance constrain a one-way door.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct PushableSite {
    pub bounds: TerrainBox,
    pub transfer: f32,
    #[serde(default)]
    pub surface: PushSurface,
    #[serde(default)]
    pub kind: PushableKind,
    #[serde(default)]
    pub direction: Option<[f32; 3]>,
    #[serde(default)]
    pub distance: Option<f32>,
}

/// The physical shape used to query a moving body against another body or scenery.
#[derive(Clone, Copy, Debug)]
pub enum PhysicalShape {
    Grounded(CollisionFootprint),
    Sphere { center: Vec3, radius: f32 },
}

impl PhysicalShape {
    fn valid_grounded(body: CollisionFootprint) -> bool {
        body.position.is_finite()
            && body.radius.is_finite()
            && body.radius > 0.0
            && body.bottom.is_finite()
            && body.top.is_finite()
            && body.bottom < body.top
    }

    fn valid_sphere(center: Vec3, radius: f32) -> bool {
        center.is_finite() && radius.is_finite() && radius > 0.0
    }

    fn sphere_against_grounded(
        center: Vec3,
        radius: f32,
        displacement: Vec3,
        target: CollisionFootprint,
    ) -> Option<MovableContact> {
        if !Self::valid_sphere(center, radius) || !Self::valid_grounded(target) {
            return None;
        }
        let from = Pose::from_translation(Vector::from_array(center.to_array()));
        let delta = Vector::from_array(displacement.to_array());
        let ball = Ball::new(radius);
        let options = ShapeCastOptions {
            max_time_of_impact: 1.0,
            stop_at_penetration: false,
            ..Default::default()
        };
        if let Some(size) = target.wall_size() {
            let half = size * 0.5;
            let hit = cast_shapes(
                &from,
                delta,
                &ball,
                &Pose::from_translation(Vector::from_array(target.position.to_array())),
                Vector::ZERO,
                &Cuboid::new(Vector::from_array(half.to_array())),
                options,
            )
            .expect("sphere and cuboid support shape casts")?;
            let normal = Vec3::from_array(hit.normal2.to_array());
            return (normal.dot(displacement) < 0.0).then_some(MovableContact {
                fraction: hit.time_of_impact,
                normal,
            });
        }
        let height = target.top - target.bottom;
        let mid_y = target.position.y + (target.top + target.bottom) * 0.5;
        target
            .lobes()
            .filter_map(|(lobe, lobe_radius)| {
                let cyl_center = Vec3::new(lobe.x, mid_y, lobe.z);
                let hit = cast_shapes(
                    &from,
                    delta,
                    &ball,
                    &Pose::from_translation(Vector::from_array(cyl_center.to_array())),
                    Vector::ZERO,
                    &Cylinder::new(height * 0.5, lobe_radius),
                    options,
                )
                .expect("sphere and cylinder support shape casts")?;
                let normal = Vec3::from_array(hit.normal2.to_array());
                (normal.dot(displacement) < 0.0).then_some(MovableContact {
                    fraction: hit.time_of_impact,
                    normal,
                })
            })
            .min_by(|a, b| a.fraction.total_cmp(&b.fraction))
    }

    /// Symmetric swept contact between any two physical shapes.
    pub fn sweep_against(self, other: Self, displacement: Vec3) -> Option<MovableContact> {
        if !displacement.is_finite() {
            return None;
        }
        match (self, other) {
            (Self::Grounded(body), Self::Grounded(target)) => {
                if !Self::valid_grounded(body) || !Self::valid_grounded(target) {
                    return None;
                }
                let hit = body.sweep(displacement, target)?;
                Some(MovableContact {
                    fraction: hit.fraction,
                    normal: hit.normal,
                })
            }
            (Self::Sphere { center, radius }, Self::Grounded(target)) => {
                Self::sphere_against_grounded(center, radius, displacement, target)
            }
            (Self::Grounded(body), Self::Sphere { center, radius }) => {
                let hit = Self::sphere_against_grounded(center, radius, -displacement, body)?;
                Some(MovableContact {
                    fraction: hit.fraction,
                    normal: -hit.normal,
                })
            }
            (
                Self::Sphere {
                    center: c1,
                    radius: r1,
                },
                Self::Sphere {
                    center: c2,
                    radius: r2,
                },
            ) => {
                if !Self::valid_sphere(c1, r1) || !Self::valid_sphere(c2, r2) {
                    return None;
                }
                let hit = cast_shapes(
                    &Pose::from_translation(Vector::from_array(c1.to_array())),
                    Vector::from_array(displacement.to_array()),
                    &Ball::new(r1),
                    &Pose::from_translation(Vector::from_array(c2.to_array())),
                    Vector::ZERO,
                    &Ball::new(r2),
                    ShapeCastOptions {
                        max_time_of_impact: 1.0,
                        stop_at_penetration: false,
                        ..Default::default()
                    },
                )
                .expect("spheres support shape casts")?;
                let normal = Vec3::from_array(hit.normal2.to_array());
                (normal.dot(displacement) < 0.0).then_some(MovableContact {
                    fraction: hit.time_of_impact,
                    normal,
                })
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovableContact {
    pub fraction: f32,
    /// Surface normal directed from the target towards the approaching body.
    pub normal: Vec3,
}

/// Physical objects expose their actual collision shape, independent of combat.
/// The default query gives airborne projectiles, grounded bodies, and terrain
/// the same symmetric contact contract; inactive or folding bodies return `None`.
pub trait PhysicalBody {
    fn physical_shape(&self) -> Option<PhysicalShape>;

    fn contact(&self, other: &dyn PhysicalBody, displacement: Vec3) -> Option<MovableContact> {
        self.physical_shape()?
            .sweep_against(other.physical_shape()?, displacement)
    }
}

/// Result of projecting a proposed displacement through a `MotionConstraint`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConstrainedMove {
    pub delta: Vec3,
    /// Whether the movement solver may slide tangentially along obstacles.
    pub allow_slide: bool,
}

/// Rules limiting how a movable body or terrain piece may be displaced.
pub trait MotionConstraint {
    fn allows_push(&self, position: Vec3, pusher: Vec3, direction: Vec3) -> bool;
    fn constrain(&self, position: Vec3, delta: Vec3) -> ConstrainedMove;
}

/// Unconstrained horizontal movement with tangential sliding enabled.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FreeHorizontal;

impl MotionConstraint for FreeHorizontal {
    fn allows_push(&self, _: Vec3, _: Vec3, _: Vec3) -> bool {
        true
    }

    fn constrain(&self, _: Vec3, delta: Vec3) -> ConstrainedMove {
        ConstrainedMove {
            delta: delta.with_y(0.0),
            allow_slide: true,
        }
    }
}

/// A one-way rail limits movement to a fixed segment along its opening direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OneWayRail {
    pub origin: Vec3,
    pub direction: Vec3,
    pub distance: f32,
}

impl MotionConstraint for OneWayRail {
    fn allows_push(&self, position: Vec3, pusher: Vec3, direction: Vec3) -> bool {
        let from_wall = (pusher - position).dot(self.direction);
        direction.dot(self.direction) > 0.0 && from_wall < 0.0
    }

    fn constrain(&self, position: Vec3, delta: Vec3) -> ConstrainedMove {
        let travelled = (position - self.origin).dot(self.direction);
        let remaining = (self.distance - travelled).max(0.0);
        let along = delta.dot(self.direction).clamp(0.0, remaining);
        ConstrainedMove {
            delta: self.direction * along,
            allow_slide: false,
        }
    }
}

/// Enum-dispatch motion constraint for deterministic, `Clone`-friendly storage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MotionRule {
    Free(FreeHorizontal),
    OneWay(OneWayRail),
}

impl MotionConstraint for MotionRule {
    fn allows_push(&self, position: Vec3, pusher: Vec3, direction: Vec3) -> bool {
        match self {
            Self::Free(rule) => rule.allows_push(position, pusher, direction),
            Self::OneWay(rule) => rule.allows_push(position, pusher, direction),
        }
    }

    fn constrain(&self, position: Vec3, delta: Vec3) -> ConstrainedMove {
        match self {
            Self::Free(rule) => rule.constrain(position, delta),
            Self::OneWay(rule) => rule.constrain(position, delta),
        }
    }
}

/// Target-side contract for any body or scenery piece that can be displaced.
pub trait Movable: PhysicalBody {
    fn movable_id(&self) -> u32;
    fn push_transfer(&self) -> f32;
    fn surface(&self) -> PushSurface;

    fn owner(&self) -> Option<(Team, HeroInstanceId)> {
        None
    }

    fn allows_push(&self, pusher: Vec3, direction: Vec3) -> bool;
    fn constrain_move(&self, delta: Vec3) -> ConstrainedMove;
    fn apply_displacement(&mut self, end: Vec3, time: f32, events: &mut Vec<SimEvent>);
}

macro_rules! grounded_body {
    ($($body:ty),+ $(,)?) => {$ (
        impl PhysicalBody for $body {
            fn physical_shape(&self) -> Option<PhysicalShape> {
                self.collision_footprint().map(PhysicalShape::Grounded)
            }
        }
    )+};
}

grounded_body!(
    HeroState,
    Minion,
    crate::NeutralUnit,
    Tower,
    PushableWall,
    crate::modes::arena::Barge,
    super::CoreSite
);

impl PhysicalBody for TerrainBox {
    fn physical_shape(&self) -> Option<PhysicalShape> {
        Some(PhysicalShape::Grounded(box_footprint(self)))
    }
}

impl PhysicalBody for CollisionFootprint {
    fn physical_shape(&self) -> Option<PhysicalShape> {
        Some(PhysicalShape::Grounded(*self))
    }
}

impl PhysicalBody for Bolt {
    fn physical_shape(&self) -> Option<PhysicalShape> {
        Some(PhysicalShape::Sphere {
            center: self.position,
            radius: self.radius(),
        })
    }
}

/// Generic match/buff parameters that scale an actor's movable interaction.
#[derive(Clone, Copy, Debug)]
pub struct MovableContext {
    pub push_multiplier: f32,
    pub allow_continuous_push: bool,
}

impl Default for MovableContext {
    fn default() -> Self {
        Self {
            push_multiplier: 1.0,
            allow_continuous_push: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MovableResponse {
    Block,
    Continuous {
        multiplier: f32,
    },
    Impulse {
        distance: f32,
        source: TerrainImpulseSource,
    },
}

/// A recent, directed attempt to move a particular piece of scenery.
/// Unowned physical bodies may leave `team` as `None`.
#[derive(Clone, Copy, Debug)]
pub struct MovablePressure {
    pub wall_id: u32,
    pub team: Option<Team>,
    pub direction: Vec3,
    pub strength: f32,
    pub time: f32,
}

/// Resolve simultaneous directed pressure without depending on entity type or iteration order.
/// Callers supply only bodies that are still in contact with the movable.
pub fn contested_push_ratio(
    pressures: impl IntoIterator<Item = MovablePressure>,
    wall_id: u32,
    team: Team,
    direction: Vec3,
    now: f32,
) -> f32 {
    let Some(direction) = direction.with_y(0.0).try_normalize() else {
        return 0.0;
    };
    let mut friendly = 0.0;
    let mut opposing = 0.0;
    for pressure in pressures {
        if pressure.wall_id != wall_id
            || !pressure.time.is_finite()
            || !now.is_finite()
            || !(0.0..=crate::MATCH_TICK_SECONDS * 2.0).contains(&(now - pressure.time))
            || !pressure.strength.is_finite()
            || pressure.strength <= 0.0
        {
            continue;
        }
        let Some(heading) = pressure.direction.with_y(0.0).try_normalize() else {
            continue;
        };
        let aligned = heading.dot(direction);
        if pressure.team == Some(team) && aligned > 0.5 {
            friendly += pressure.strength * aligned;
        } else if pressure.team == Some(team.opponent()) && aligned < -0.5 {
            opposing += pressure.strength * -aligned;
        }
    }
    if opposing <= 0.0 || friendly <= opposing {
        0.0
    } else {
        ((friendly - opposing) / friendly).clamp(0.0, 1.0)
    }
}

/// Per-entity policy; movement and impulses still use the common collision solver.
pub trait MovableInteraction: PhysicalBody {
    fn movable_response(&self, target: &dyn Movable, context: MovableContext) -> MovableResponse;

    /// Ongoing pressure is optional: projectiles and fixed scenery need not supply it.
    fn movable_pressure(&self) -> Option<MovablePressure> {
        None
    }
}

impl MovableInteraction for HeroState {
    fn movable_pressure(&self) -> Option<MovablePressure> {
        self.movable_pressure
    }

    fn movable_response(&self, target: &dyn Movable, context: MovableContext) -> MovableResponse {
        let owner = target
            .owner()
            .is_some_and(|(_, owner)| owner == self.instance);
        let multiplier = (if owner { 1.5 } else { 1.0 }) * context.push_multiplier.max(0.0);
        MovableResponse::Continuous { multiplier }
    }
}

impl MovableInteraction for Minion {
    fn movable_pressure(&self) -> Option<MovablePressure> {
        self.movable_pressure
    }

    fn movable_response(&self, _: &dyn Movable, context: MovableContext) -> MovableResponse {
        if context.allow_continuous_push {
            MovableResponse::Continuous {
                multiplier: context.push_multiplier.max(0.0),
            }
        } else {
            MovableResponse::Block
        }
    }
}

impl MovableInteraction for Bolt {
    fn movable_response(&self, target: &dyn Movable, _: MovableContext) -> MovableResponse {
        if !matches!(self.effect, BoltEffect::Parcel(_)) {
            return MovableResponse::Block;
        }
        let own_deployable = target.owner().is_some_and(
            |(_, owner)| matches!(self.source, Combatant::Hero { id, .. } if id == owner),
        );
        MovableResponse::Impulse {
            distance: if own_deployable { 1.4 } else { 0.9 },
            source: TerrainImpulseSource::Ability(AbilityId::PipParcelPost),
        }
    }
}

macro_rules! blocks_movable {
    ($($body:ty),+ $(,)?) => {$ (
        impl MovableInteraction for $body {
            fn movable_response(&self, _: &dyn Movable, _: MovableContext) -> MovableResponse {
                MovableResponse::Block
            }
        }
    )+};
}

blocks_movable!(
    Tower,
    PushableWall,
    TerrainBox,
    crate::modes::arena::Barge,
    super::CoreSite
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HeroId, MatchState, MinionKind, Team, Terrain, presentation::MinionView};

    #[test]
    fn pushable_surface_defaults_to_stone_and_accepts_wood_and_dirt() {
        for (field, expected) in [
            ("", PushSurface::Stone),
            (", surface: Dirt", PushSurface::Dirt),
            (", surface: Wood", PushSurface::Wood),
        ] {
            let input = format!(
                "(bounds: (center: (0.0, 0.0, 0.0), size: (1.0, 1.0, 1.0)), transfer: 0.2{field})"
            );
            let site: PushableSite = ron::from_str(&input).unwrap();
            assert_eq!(site.surface, expected);
        }
    }

    #[test]
    fn jungle_gate_closes_the_shortcut_without_blocking_the_lane() {
        use std::collections::{HashSet, VecDeque};

        fn can_walk(map: &Terrain, start: (i32, i32), goal: (i32, i32)) -> bool {
            let mut seen = HashSet::from([start]);
            let mut queue = VecDeque::from([start]);
            while let Some((x, z)) = queue.pop_front() {
                if (x, z) == goal {
                    return true;
                }
                let from = Vec3::new(x as f32, -1.0, z as f32);
                for (dx, dz) in [
                    (1, 0),
                    (-1, 0),
                    (0, 1),
                    (0, -1),
                    (1, 1),
                    (1, -1),
                    (-1, 1),
                    (-1, -1),
                ] {
                    let next = (x + dx, z + dz);
                    if !(-180..=-145).contains(&next.0)
                        || !(2..=36).contains(&next.1)
                        || seen.contains(&next)
                    {
                        continue;
                    }
                    let target = Vec3::new(next.0 as f32, -1.0, next.1 as f32);
                    if map
                        .move_capsule(from, target - from, false, false)
                        .distance_squared(target)
                        < 0.0001
                    {
                        seen.insert(next);
                        queue.push_back(next);
                    }
                }
            }
            false
        }

        let with_gate = |open: bool| {
            let mut map =
                Terrain::from_ron(include_str!("../../../../assets/maps/gale_reach.ron")).unwrap();
            let mut gate = map.pushables[0].bounds.clone();
            if open {
                gate.center[0] -= 8.0;
            }
            map.cover.push(gate);
            map
        };
        let closed = with_gate(false);
        assert!(
            !can_walk(&closed, (-156, 19), (-164, 19)),
            "walked around the closed gate"
        );
        assert!(
            !can_walk(&closed, (-164, 19), (-156, 19)),
            "walked around the closed gate from the lane"
        );
        assert!(
            can_walk(&closed, (-180, 15), (-180, 30)),
            "the gate blocks the main lane"
        );
        let open = with_gate(true);
        assert!(
            can_walk(&open, (-156, 19), (-164, 19)),
            "the opened shortcut is impassable"
        );
    }

    #[test]
    fn contested_force_sums_allies_and_opponents_independent_of_order() {
        let pressure = |team, direction, strength| MovablePressure {
            wall_id: 9,
            team: Some(team),
            direction,
            strength,
            time: 1.0,
        };
        let a = pressure(Team::Tide, Vec3::Z, 1.5);
        let b = pressure(Team::Tide, Vec3::Z, 1.5);
        let enemy = pressure(Team::Gale, Vec3::NEG_Z, 1.0);
        let ratio = contested_push_ratio([a, b, enemy], 9, Team::Tide, Vec3::Z, 1.0);
        assert!((ratio - 2.0 / 3.0).abs() < 0.0001);
        assert_eq!(
            ratio,
            contested_push_ratio([enemy, b, a], 9, Team::Tide, Vec3::Z, 1.0)
        );
        assert_eq!(
            contested_push_ratio([a, enemy, enemy], 9, Team::Tide, Vec3::Z, 1.0),
            0.0
        );
        assert_eq!(
            contested_push_ratio([a, enemy], 9, Team::Tide, Vec3::Z, 1.1),
            0.0,
            "stale pressure must expire"
        );
    }

    #[test]
    fn physical_bodies_share_symmetric_contact_queries_and_choose_their_own_response() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let index = game
            .add_pushable_wall(
                TerrainBox {
                    center: [0.0, 1.0, 4.0],
                    size: [2.0, 2.0, 0.4],
                },
                0.3,
            )
            .unwrap();
        let wall = &game.pushable_walls()[index];
        let minion = Minion::replica(MinionView {
            kind: MinionKind::Warrior,
            id: 1,
            team: Team::Tide,
            position: Vec3::new(0.0, 0.45, 0.0),
            previous: Vec3::new(0.0, 0.45, 0.0),
            facing: Vec3::Z,
            health: 100.0,
            pose: 0.0,
            slowed: false,
        });
        let mut bolt = Bolt::basic(&game.hero, Vec3::Z);
        let bodies: [&dyn PhysicalBody; 3] = [&game.hero, &minion, &bolt];
        for body in bodies {
            let hit = body
                .contact(wall, Vec3::Z * 8.0)
                .expect("body reaches wall");
            assert!((0.0..=1.0).contains(&hit.fraction));
            assert!(hit.normal.dot(Vec3::Z) < 0.0);
            assert!(body.contact(wall, Vec3::splat(f32::NAN)).is_none());
        }
        // Symmetric grounded-vs-sphere and sphere-vs-sphere contact.
        let reverse = wall
            .contact(&bolt, Vec3::NEG_Z * 8.0)
            .expect("wall moving into bolt contacts symmetrically");
        assert!(reverse.normal.dot(Vec3::Z) > 0.0);
        let mut other_bolt = Bolt::basic(&game.hero, Vec3::NEG_Z);
        other_bolt.position = bolt.position + Vec3::Z * 4.0;
        let sphere_hit = bolt
            .contact(&other_bolt, Vec3::Z * 6.0)
            .expect("bolt contacts another sphere");
        assert!((0.0..=1.0).contains(&sphere_hit.fraction));
        assert!(sphere_hit.normal.dot(Vec3::Z) < 0.0);

        assert_eq!(
            minion.movable_response(wall, MovableContext::default()),
            MovableResponse::Block
        );
        assert_eq!(
            minion.movable_response(
                wall,
                MovableContext {
                    allow_continuous_push: true,
                    ..Default::default()
                }
            ),
            MovableResponse::Continuous { multiplier: 1.0 }
        );
        assert_eq!(
            bolt.movable_response(wall, MovableContext::default()),
            MovableResponse::Block
        );
        bolt.effect = BoltEffect::Parcel(1.0);
        assert_eq!(
            bolt.movable_response(wall, MovableContext::default()),
            MovableResponse::Impulse {
                distance: 0.9,
                source: TerrainImpulseSource::Ability(AbilityId::PipParcelPost)
            }
        );
        assert!(wall.physical_shape().is_some());
        assert!(wall.bounds().physical_shape().is_some());

        // Regression: separating contact at t = 0 does not block movement away from cover.
        let flush_sphere = PhysicalShape::Sphere {
            center: Vec3::new(0.0, 1.0, 3.8 - 0.1),
            radius: 0.15,
        };
        assert!(
            flush_sphere
                .sweep_against(wall.physical_shape().unwrap(), Vec3::NEG_Z * 2.0)
                .is_none(),
            "moving away from flush cover must not report a separating contact"
        );
        // Regression: multi-lobe hero sweep uses lobe_radius rather than full hero radius.
        let pip = CollisionFootprint::hero(HeroId::Pip, Vec3::new(0.0, 1.0, 0.0), Vec3::Z);
        let probe = PhysicalShape::Sphere {
            center: Vec3::new(-2.0, 1.0, 0.35),
            radius: 0.05,
        };
        assert!(
            probe
                .sweep_against(PhysicalShape::Grounded(pip), Vec3::X * 4.0)
                .is_none(),
            "sphere passing outside Pip's 0.20m lobe depth must miss"
        );
    }

    #[test]
    fn motion_constraints_project_and_disable_sliding_on_rails() {
        let free = MotionRule::Free(FreeHorizontal);
        let moved = free.constrain(Vec3::ZERO, Vec3::new(1.0, 2.0, -0.5));
        assert!(moved.allow_slide);
        assert_eq!(moved.delta, Vec3::new(1.0, 0.0, -0.5));

        let rail = MotionRule::OneWay(OneWayRail {
            origin: Vec3::ZERO,
            direction: Vec3::X,
            distance: 3.0,
        });
        assert!(rail.allows_push(Vec3::ZERO, Vec3::NEG_X, Vec3::X));
        assert!(!rail.allows_push(Vec3::ZERO, Vec3::X, Vec3::X));
        assert!(!rail.allows_push(Vec3::ZERO, Vec3::NEG_X, Vec3::NEG_X));
        let constrained = rail.constrain(Vec3::new(2.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 5.0));
        assert!(!constrained.allow_slide);
        assert_eq!(constrained.delta, Vec3::new(1.0, 0.0, 0.0));
    }

    #[test]
    fn owner_and_context_push_bonuses_combine() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let id = game
            .deploy_folding_screen(game.hero.instance, Vec3::new(0.0, 0.0, 6.0))
            .unwrap();
        game.advance_folding_screens(0.4);
        let wall = game
            .pushable_walls()
            .iter()
            .find(|wall| wall.id() == id)
            .unwrap();
        assert_eq!(
            game.hero.movable_response(
                wall,
                MovableContext {
                    push_multiplier: 1.5,
                    ..Default::default()
                }
            ),
            MovableResponse::Continuous { multiplier: 2.25 }
        );
    }

    #[test]
    fn a_new_unowned_projectile_can_request_the_shared_impulse() {
        struct Pebble {
            position: Vec3,
        }
        impl PhysicalBody for Pebble {
            fn physical_shape(&self) -> Option<PhysicalShape> {
                Some(PhysicalShape::Sphere {
                    center: self.position,
                    radius: 0.1,
                })
            }
        }
        impl MovableInteraction for Pebble {
            fn movable_response(&self, _: &dyn Movable, _: MovableContext) -> MovableResponse {
                MovableResponse::Impulse {
                    distance: 0.8,
                    source: TerrainImpulseSource::BodyInteraction,
                }
            }
        }
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        let index = game
            .add_pushable_wall(
                TerrainBox {
                    center: [0.0, 1.0, 4.0],
                    size: [2.0, 2.0, 0.4],
                },
                0.3,
            )
            .unwrap();
        let pebble = Pebble {
            position: Vec3::new(0.0, 1.0, 0.0),
        };
        let wall = &game.pushable_walls()[index];
        let hit = pebble.contact(wall, Vec3::Z * 8.0).unwrap();
        let response = pebble.movable_response(wall, MovableContext::default());
        assert!(matches!(
            response,
            MovableResponse::Impulse {
                source: TerrainImpulseSource::BodyInteraction,
                ..
            }
        ));
        let id = wall.id();
        let before = wall.bounds().center[2];
        assert!(game.request_movable_response(id, hit.normal, None, response));
        game.advance_terrain_impulses(0.32);
        assert!(game.pushable_walls()[index].bounds().center[2] > before);
        assert!(game.events.iter().any(|event| matches!(
            event,
            crate::SimEvent::TerrainImpulse(
                crate::TerrainImpulseTransition::Completed,
                TerrainImpulseSource::BodyInteraction
            )
        )));
    }
}
