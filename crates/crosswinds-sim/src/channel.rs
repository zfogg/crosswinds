//! Interruptible channel lifecycle (`ChannelAction`, `ChannelKind`, `InterruptPolicy`)
//! built on top of [`WindupClock`].

use serde::{Deserialize, Serialize};

use crate::{CcKind, commands::WindupClock};

/// Configures which events cancel an active [`ChannelAction`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InterruptPolicy {
    pub cancel_on_move: bool,
    pub cancel_on_damage: bool,
    pub cancel_on_attack_or_cast: bool,
    pub cancel_on_hard_cc: bool,
}

impl InterruptPolicy {
    /// Standard Base Recall policy: interrupted by movement, damage, attacks/casts, or hard CC.
    pub const fn recall() -> Self {
        Self {
            cancel_on_move: true,
            cancel_on_damage: true,
            cancel_on_attack_or_cast: true,
            cancel_on_hard_cc: true,
        }
    }

    /// Standard channeled ability policy: allows moving or tanking hits unless hard-CC'd.
    pub const fn hard_cc_only() -> Self {
        Self {
            cancel_on_move: false,
            cancel_on_damage: false,
            cancel_on_attack_or_cast: false,
            cancel_on_hard_cc: true,
        }
    }
}

/// Identifies the gameplay purpose of a channel.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ChannelKind {
    Recall,
    // Extensible for Hero #6+ channeled abilities or objective interactions.
}

/// Reason a channel was checked for interruption.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChannelInterrupt {
    Moved,
    Damaged,
    AttackOrCast,
    HardCc(CcKind),
    Death,
    Manual,
}

/// Shared interruptible channel contract built on [`WindupClock`].
pub trait ChannelAction {
    fn kind(&self) -> ChannelKind;
    fn clock(&self) -> &WindupClock;
    fn clock_mut(&mut self) -> &mut WindupClock;
    fn interrupt_policy(&self) -> InterruptPolicy;

    fn duration(&self) -> f32 {
        self.clock().duration
    }

    fn remaining(&self) -> f32 {
        self.clock().remaining.max(0.0)
    }

    fn progress(&self) -> f32 {
        (1.0 - self.clock().remaining / self.clock().duration.max(f32::EPSILON)).clamp(0.0, 1.0)
    }

    fn is_complete(&self) -> bool {
        self.clock().remaining <= 0.0
    }

    /// Advance the channel timer by `dt` seconds. Returns `true` when complete.
    fn advance(&mut self, dt: f32) -> bool {
        self.clock_mut().remaining -= dt;
        self.is_complete()
    }

    /// Returns whether `trigger` interrupts this channel under its [`InterruptPolicy`].
    fn should_interrupt(&self, trigger: ChannelInterrupt) -> bool {
        let policy = self.interrupt_policy();
        match trigger {
            ChannelInterrupt::Moved => policy.cancel_on_move,
            ChannelInterrupt::Damaged => policy.cancel_on_damage,
            ChannelInterrupt::AttackOrCast => policy.cancel_on_attack_or_cast,
            ChannelInterrupt::HardCc(kind) => {
                policy.cancel_on_hard_cc && kind.interrupts_channels()
            }
            ChannelInterrupt::Death | ChannelInterrupt::Manual => true,
        }
    }
}

/// Concrete active channel instance stored on a [`crate::HeroState`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActiveChannel {
    pub kind: ChannelKind,
    pub clock: WindupClock,
    pub policy: InterruptPolicy,
}

impl ActiveChannel {
    pub fn new(kind: ChannelKind, duration: f32, policy: InterruptPolicy) -> Self {
        Self {
            kind,
            clock: WindupClock::new(duration),
            policy,
        }
    }

    pub fn recall(duration: f32) -> Self {
        Self::new(ChannelKind::Recall, duration, InterruptPolicy::recall())
    }
}

impl ChannelAction for ActiveChannel {
    fn kind(&self) -> ChannelKind {
        self.kind
    }

    fn clock(&self) -> &WindupClock {
        &self.clock
    }

    fn clock_mut(&mut self) -> &mut WindupClock {
        &mut self.clock
    }

    fn interrupt_policy(&self) -> InterruptPolicy {
        self.policy
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_progresses_to_completion_when_uninterrupted() {
        let mut channel = ActiveChannel::recall(4.0);
        assert_eq!(channel.kind(), ChannelKind::Recall);
        assert_eq!(channel.progress(), 0.0);
        assert!(!channel.advance(1.0));
        assert!((channel.progress() - 0.25).abs() < 0.001);
        assert!(!channel.advance(2.5));
        assert!(channel.advance(0.5));
        assert!(channel.is_complete());
        assert_eq!(channel.progress(), 1.0);
    }

    #[test]
    fn interrupt_policy_gates_movement_damage_attack_and_cc_triggers() {
        let recall = ActiveChannel::recall(4.0);
        assert!(recall.should_interrupt(ChannelInterrupt::Moved));
        assert!(recall.should_interrupt(ChannelInterrupt::Damaged));
        assert!(recall.should_interrupt(ChannelInterrupt::AttackOrCast));
        assert!(recall.should_interrupt(ChannelInterrupt::HardCc(CcKind::Stun)));
        assert!(recall.should_interrupt(ChannelInterrupt::HardCc(CcKind::Silence)));
        assert!(!recall.should_interrupt(ChannelInterrupt::HardCc(CcKind::Root)));
        assert!(
            !recall.should_interrupt(ChannelInterrupt::HardCc(CcKind::Slow { multiplier: 0.5 }))
        );
        assert!(recall.should_interrupt(ChannelInterrupt::Death));

        let resilient =
            ActiveChannel::new(ChannelKind::Recall, 3.0, InterruptPolicy::hard_cc_only());
        assert!(!resilient.should_interrupt(ChannelInterrupt::Moved));
        assert!(!resilient.should_interrupt(ChannelInterrupt::Damaged));
        assert!(!resilient.should_interrupt(ChannelInterrupt::AttackOrCast));
        assert!(resilient.should_interrupt(ChannelInterrupt::HardCc(CcKind::Stun)));
        assert!(resilient.should_interrupt(ChannelInterrupt::Death));
    }
}
