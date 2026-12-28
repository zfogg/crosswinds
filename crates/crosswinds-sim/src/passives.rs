//! Shared passive traits, stack counter, and match-level passive decay tick.

use serde::{Deserialize, Serialize};

use crate::MatchState;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub enum PassiveTriggerKind {
    BrannBallastReady,
    BrannAnchorSlam,
    SableTwinRigArmed,
    SableTwinRigFired,
    SableTailwind,
    IoneArcFlash,
}

/// Shared contract for passives that accumulate bounded stacks with an expiration timer.
pub trait StackingPassive {
    fn max_stacks(&self) -> u8;
    fn stacks(&self) -> u8;
    fn set_stacks(&mut self, stacks: u8);
    fn expires_at(&self) -> f32;
    fn set_expires_at(&mut self, time: f32);

    fn add_stack(&mut self, amount: u8, now: f32, duration: f32) -> u8 {
        if self.expires_at() > 0.0 && now >= self.expires_at() {
            self.set_stacks(0);
        }
        let next = self.stacks().saturating_add(amount).min(self.max_stacks());
        self.set_stacks(next);
        self.set_expires_at(now + duration);
        next
    }

    fn consume_if_ready(&mut self, now: f32) -> bool {
        if self.expires_at() > 0.0 && now >= self.expires_at() {
            self.set_stacks(0);
            self.set_expires_at(0.0);
            return false;
        }
        if self.stacks() >= self.max_stacks() {
            self.set_stacks(0);
            self.set_expires_at(0.0);
            true
        } else {
            false
        }
    }

    fn tick_decay(&mut self, now: f32) {
        if self.stacks() > 0 && self.expires_at() > 0.0 && now >= self.expires_at() {
            self.set_stacks(0);
            self.set_expires_at(0.0);
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StackCounter<const MAX: u8> {
    pub count: u8,
    pub expires_at: f32,
}

impl<const MAX: u8> StackingPassive for StackCounter<MAX> {
    fn max_stacks(&self) -> u8 {
        MAX
    }
    fn stacks(&self) -> u8 {
        self.count
    }
    fn set_stacks(&mut self, stacks: u8) {
        self.count = stacks;
    }
    fn expires_at(&self) -> f32 {
        self.expires_at
    }
    fn set_expires_at(&mut self, time: f32) {
        self.expires_at = time;
    }
}

impl MatchState {
    pub(crate) fn tick_passives(&mut self) {
        let now = self.time;
        for hero in self.heroes_mut() {
            hero.passive.tick_decay(now);
        }
    }
}
