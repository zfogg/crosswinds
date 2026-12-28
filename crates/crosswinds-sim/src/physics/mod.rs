//! Collision queries, movement, and combat hit detection.

pub(crate) mod collision;
pub(crate) mod combat_body;
pub(crate) mod decks;
pub(crate) mod hit_geometry;
pub(crate) mod horizontal_boundary;
pub(crate) mod locomotion;
mod movable;
pub(crate) mod projectiles;

pub use combat_body::{
    AttackOutcome, AttackResolution, CombatBody, Combatant, Damage, DamageKind, Damageable, Death,
    Hurtbox,
};
pub use decks::Deck;
pub use hit_geometry::{
    HeroSilhouette, HitShape, MINION_MODEL_LIFT, hit_shape_rotation, visit_hit_shapes,
};
pub use horizontal_boundary::{HorizontalFoeBoundary, HorizontalFriendlyBoundary, HorizontalLine};
pub use locomotion::{
    BodyPushable, BodyUnpushable, CollisionFootprint, DynamicPushableFrame, HorizontalCollider,
    PushableWall,
};
pub use movable::{
    ConstrainedMove, FreeHorizontal, MotionConstraint, MotionRule, Movable, MovableContact,
    MovableContext, MovableInteraction, MovablePressure, MovableResponse, OneWayRail, PhysicalBody,
    PhysicalShape, contested_push_ratio,
};
pub use projectiles::{
    BOLT_RADIUS as PROJECTILE_RADIUS, ProjectileFrame, ProjectileImpact, ProjectileKind,
};

use glam::Vec3;
use parry3d::{
    math::{Pose, Vector},
    query::{ShapeCastHit, ShapeCastOptions, cast_shapes},
    shape::Shape,
};

pub(crate) fn cast_fraction(
    from: Vec3,
    delta: Vec3,
    shape: &dyn Shape,
    target: Vec3,
    target_shape: &dyn Shape,
) -> Option<f32> {
    cast(from, delta, shape, target, target_shape).map(|hit| hit.time_of_impact)
}

pub(crate) fn cast(
    from: Vec3,
    delta: Vec3,
    shape: &dyn Shape,
    target: Vec3,
    target_shape: &dyn Shape,
) -> Option<ShapeCastHit> {
    cast_shapes(
        &Pose::from_translation(Vector::from_array(from.to_array())),
        Vector::from_array(delta.to_array()),
        shape,
        &Pose::from_translation(Vector::from_array(target.to_array())),
        Vector::ZERO,
        target_shape,
        ShapeCastOptions {
            max_time_of_impact: 1.0,
            ..Default::default()
        },
    )
    .expect("Gale Reach uses supported convex shapes")
}
