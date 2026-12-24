//! Shared physical contact and policies for interacting with movable scenery.

use glam::Vec3;

use super::{
    locomotion::{
        CollisionFootprint, HorizontalCollider, PushableWall, TerrainImpulseSource, box_footprint,
    },
    projectiles::{Bolt, BoltEffect},
};
use crate::{Combatant, HeroState, Minion, Team, TerrainBox, Tower};

/// The physical shape used to query a moving body against movable scenery.
#[derive(Clone, Copy, Debug)]
pub enum PhysicalShape {
    Grounded(CollisionFootprint),
    Sphere { center: Vec3, radius: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovableContact {
    pub fraction: f32,
    /// Surface normal directed from the movable towards the approaching body.
    pub normal: Vec3,
}

/// Physical objects expose their actual collision shape, independent of combat.
/// The default query gives airborne projectiles and grounded bodies the same
/// contact contract; inactive or folding movables do not produce contacts.
pub trait PhysicalBody {
    fn physical_shape(&self) -> Option<PhysicalShape>;

    fn contact_movable(&self, wall: &PushableWall, displacement: Vec3) -> Option<MovableContact> {
        if !displacement.is_finite() {
            return None;
        }
        match self.physical_shape()? {
            PhysicalShape::Grounded(body) => {
                if !body.position.is_finite()
                    || !body.radius.is_finite()
                    || body.radius <= 0.0
                    || !body.bottom.is_finite()
                    || !body.top.is_finite()
                    || body.bottom >= body.top
                {
                    return None;
                }
                let hit = body.sweep(displacement, wall.collision_footprint()?)?;
                Some(MovableContact {
                    fraction: hit.fraction,
                    normal: hit.normal,
                })
            }
            PhysicalShape::Sphere { center, radius } => {
                if !center.is_finite() || !radius.is_finite() || radius <= 0.0 {
                    return None;
                }
                let (fraction, normal) =
                    wall.sphere_contact(center, center + displacement, radius)?;
                Some(MovableContact { fraction, normal })
            }
        }
    }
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
    Tower,
    PushableWall,
    crate::modes::arena::Barge,
    crate::terrain::CoreSite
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

/// Mode and match state that may change an entity's movable interaction.
#[derive(Clone, Copy, Debug, Default)]
pub struct MovableContext {
    pub allied_delivery_zone: bool,
    pub minions_can_push: bool,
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
    fn movable_response(&self, wall: &PushableWall, context: MovableContext) -> MovableResponse;

    /// Ongoing pressure is optional: projectiles and fixed scenery need not supply it.
    fn movable_pressure(&self) -> Option<MovablePressure> {
        None
    }
}

impl MovableInteraction for HeroState {
    fn movable_pressure(&self) -> Option<MovablePressure> {
        self.movable_pressure
    }

    fn movable_response(&self, wall: &PushableWall, context: MovableContext) -> MovableResponse {
        let owner = wall
            .folding_screen()
            .is_some_and(|screen| screen.owner == self.instance.0);
        let multiplier = if owner { 1.5 } else { 1.0 }
            * if context.allied_delivery_zone {
                1.5
            } else {
                1.0
            };
        MovableResponse::Continuous { multiplier }
    }
}

impl MovableInteraction for Minion {
    fn movable_pressure(&self) -> Option<MovablePressure> {
        self.movable_pressure
    }

    fn movable_response(&self, _: &PushableWall, context: MovableContext) -> MovableResponse {
        if context.minions_can_push {
            MovableResponse::Continuous { multiplier: 1.0 }
        } else {
            MovableResponse::Block
        }
    }
}

impl MovableInteraction for Bolt {
    fn movable_response(&self, wall: &PushableWall, _: MovableContext) -> MovableResponse {
        if !matches!(self.effect, BoltEffect::Parcel(_)) {
            return MovableResponse::Block;
        }
        let own_screen = wall.folding_screen().is_some_and(
            |screen| matches!(self.source, Combatant::Hero { id, .. } if id.0 == screen.owner),
        );
        MovableResponse::Impulse {
            distance: if own_screen { 1.4 } else { 0.9 },
            source: TerrainImpulseSource::ParcelPost,
        }
    }
}

macro_rules! blocks_movable {
    ($($body:ty),+ $(,)?) => {$ (
        impl MovableInteraction for $body {
            fn movable_response(&self, _: &PushableWall, _: MovableContext) -> MovableResponse {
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
    crate::terrain::CoreSite
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HeroId, MatchState, MinionKind, Team, presentation::MinionView};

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
    fn physical_bodies_share_contact_queries_and_choose_their_own_response() {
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
                .contact_movable(wall, Vec3::Z * 8.0)
                .expect("body reaches wall");
            assert!((0.0..=1.0).contains(&hit.fraction));
            assert!(hit.normal.dot(Vec3::Z) < 0.0);
            assert!(body.contact_movable(wall, Vec3::splat(f32::NAN)).is_none());
        }
        assert_eq!(
            minion.movable_response(wall, MovableContext::default()),
            MovableResponse::Block
        );
        assert_eq!(
            minion.movable_response(
                wall,
                MovableContext {
                    minions_can_push: true,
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
                source: TerrainImpulseSource::ParcelPost
            }
        );
        assert!(wall.physical_shape().is_some());
        assert!(wall.bounds().physical_shape().is_some());
    }

    #[test]
    fn owner_and_delivery_zone_push_bonuses_combine() {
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
                    allied_delivery_zone: true,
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
            fn movable_response(&self, _: &PushableWall, _: MovableContext) -> MovableResponse {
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
        let hit = pebble.contact_movable(wall, Vec3::Z * 8.0).unwrap();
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
