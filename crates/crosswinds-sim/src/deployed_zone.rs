//! Shared destructible deployed zone primitive for hero zone abilities.

use std::ops::{Deref, DerefMut};

use glam::Vec3;

use crate::{Damageable, HeroInstanceId, HitShape, Hurtbox, SimEvent, Team};

/// Per-zone geometry and lifecycle hooks for a [`DeployedZone`].
pub trait ZoneBehavior: Send + Sync {
    fn prop_center_offset(&self) -> Vec3 {
        Vec3::Y * 0.75
    }

    fn prop_radius(&self) -> f32;
    fn prop_height(&self) -> f32;
    fn destroyed_event(&self) -> SimEvent;
}

/// A ground-planted, damageable zone with a shared health/lifetime/hurtbox contract.
#[derive(Debug, Clone)]
pub struct DeployedZone<B: ZoneBehavior> {
    pub owner: HeroInstanceId,
    pub team: Team,
    pub center: Vec3,
    pub radius: f32,
    pub health: f32,
    pub max_health: f32,
    pub remaining: f32,
    pub behavior: B,
}

impl<B: ZoneBehavior> Deref for DeployedZone<B> {
    type Target = B;

    fn deref(&self) -> &Self::Target {
        &self.behavior
    }
}

impl<B: ZoneBehavior> DerefMut for DeployedZone<B> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.behavior
    }
}

impl<B: ZoneBehavior> DeployedZone<B> {
    pub fn new(
        owner: HeroInstanceId,
        team: Team,
        center: Vec3,
        radius: f32,
        max_health: f32,
        duration: f32,
        behavior: B,
    ) -> Self {
        Self {
            owner,
            team,
            center,
            radius,
            health: max_health,
            max_health,
            remaining: duration,
            behavior,
        }
    }

    pub fn is_active(&self) -> bool {
        self.health > 0.0 && self.remaining > 0.0
    }

    pub fn contains(&self, point: Vec3) -> bool {
        self.is_active()
            && point.is_finite()
            && (point.y - self.center.y).abs() <= 3.0
            && (point - self.center).with_y(0.0).length_squared() <= self.radius * self.radius
    }

    pub fn prop_center(&self) -> Vec3 {
        self.center + self.behavior.prop_center_offset()
    }

    pub(crate) fn damage(&mut self, attacker: Team, amount: f32) -> bool {
        if attacker == self.team || !self.is_active() || !amount.is_finite() || amount <= 0.0 {
            return false;
        }
        self.health = (self.health - amount).max(0.0);
        true
    }
}

impl<B: ZoneBehavior> Damageable for DeployedZone<B> {
    fn can_be_damaged_by(&self, attacker: Team) -> bool {
        self.is_active() && attacker != self.team
    }

    fn target_hurtbox(&self) -> Hurtbox {
        Hurtbox {
            position: self.prop_center(),
            radius: self.behavior.prop_radius(),
            team: self.team,
        }
    }

    fn visit_target_shapes(&self, visit: &mut dyn FnMut(HitShape)) {
        visit(HitShape::Cylinder {
            center: Vec3::ZERO,
            radius: self.behavior.prop_radius(),
            height: self.behavior.prop_height(),
        });
    }

    fn apply_damage(&mut self, attacker: Team, amount: f32) -> f32 {
        let before = self.health;
        if !self.damage(attacker, amount) {
            return 0.0;
        }
        (before - self.health).max(0.0)
    }
}
