//! Hard Crowd Control (`CcKind`, `CcMask`, `CrowdControllable`), diminishing returns,
//! CC immunity, and cleanse contracts shared by heroes, minions, and neutral creeps.

use serde::{Deserialize, Serialize};

use crate::Slowable;

/// Rolling window in which repeated hard CC applications incur diminishing returns.
pub const DR_WINDOW_SECONDS: f32 = 10.0;
/// Minimum effective duration floor for hard CC after diminishing returns scaling.
pub const DR_MIN_DURATION_SECONDS: f32 = 0.35;
/// Duration multipliers for hard CC stacks `0 -> 1 -> 2+` within [`DR_WINDOW_SECONDS`].
pub const DR_MULTIPLIERS: [f32; 3] = [1.0, 0.65, 0.40];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum CcKind {
    Slow { multiplier: f32 },
    Root,
    Silence,
    Stun,
}

impl CcKind {
    pub const fn blocks_movement(self) -> bool {
        matches!(self, Self::Root | Self::Stun)
    }

    pub const fn blocks_casts(self) -> bool {
        matches!(self, Self::Silence | Self::Stun)
    }

    pub const fn blocks_attacks(self) -> bool {
        matches!(self, Self::Stun)
    }

    pub const fn interrupts_channels(self) -> bool {
        matches!(self, Self::Silence | Self::Stun)
    }

    pub const fn is_hard_cc(self) -> bool {
        matches!(self, Self::Root | Self::Silence | Self::Stun)
    }

    /// Bounded telemetry label suitable for OTLP attributes (`cc.kind`).
    pub const fn telemetry_name(self) -> &'static str {
        match self {
            Self::Slow { .. } => "slow",
            Self::Root => "root",
            Self::Silence => "silence",
            Self::Stun => "stun",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct CcMask {
    pub slowed: bool,
    pub rooted: bool,
    pub silenced: bool,
    pub stunned: bool,
    pub cc_immune: bool,
}

impl CcMask {
    pub const fn blocks_movement(self) -> bool {
        self.rooted || self.stunned
    }

    pub const fn blocks_casts(self) -> bool {
        self.silenced || self.stunned
    }

    pub const fn blocks_attacks(self) -> bool {
        self.stunned
    }

    pub const fn interrupts_channels(self) -> bool {
        self.silenced || self.stunned
    }

    pub const fn has_hard_cc(self) -> bool {
        self.rooted || self.silenced || self.stunned
    }

    pub const fn has_any_cc(self) -> bool {
        self.slowed || self.has_hard_cc()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum CleanseFilter {
    SlowsOnly,
    HardCcOnly,
    AllCc,
}

impl CleanseFilter {
    /// Bounded telemetry label suitable for OTLP attributes (`cc.filter`).
    pub const fn telemetry_name(self) -> &'static str {
        match self {
            Self::SlowsOnly => "slows_only",
            Self::HardCcOnly => "hard_cc_only",
            Self::AllCc => "all_cc",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CcOutcome {
    /// CC took effect. `dr_stacks` is the diminishing-returns tier applied (`0` = 1.0x, `1` = 0.65x, `2` = 0.40x).
    Applied {
        effective_duration: f32,
        dr_stacks: u8,
    },
    BlockedByImmunity,
    IgnoredWeaker,
}

/// Shared crowd-control contract for heroes, minions, and neutral creeps (#36).
pub trait CrowdControllable: Slowable {
    fn cc_mask(&self) -> CcMask;
    fn apply_cc(&mut self, kind: CcKind, base_duration: f32) -> CcOutcome;
    fn grant_cc_immunity(&mut self, duration: f32);
    fn cleanse(&mut self, filter: CleanseFilter) -> usize;
}

/// Reusable, zero-allocation hard-CC, immunity, and diminishing-returns state
/// embedded in heroes, minions, and neutral creeps.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CcTracker {
    root_remaining: f32,
    silence_remaining: f32,
    stun_remaining: f32,
    cc_immunity_remaining: f32,
    dr_stacks: u8,
    dr_window_remaining: f32,
}

impl CcTracker {
    pub fn mask(&self, slowed: bool) -> CcMask {
        CcMask {
            slowed,
            rooted: self.root_remaining > 0.0,
            silenced: self.silence_remaining > 0.0,
            stunned: self.stun_remaining > 0.0,
            cc_immune: self.cc_immunity_remaining > 0.0,
        }
    }

    pub fn is_cc_immune(&self) -> bool {
        self.cc_immunity_remaining > 0.0
    }

    pub fn dr_stacks(&self) -> u8 {
        self.dr_stacks
    }

    pub fn root_remaining(&self) -> f32 {
        self.root_remaining
    }

    pub fn silence_remaining(&self) -> f32 {
        self.silence_remaining
    }

    pub fn stun_remaining(&self) -> f32 {
        self.stun_remaining
    }

    pub fn cc_immunity_remaining(&self) -> f32 {
        self.cc_immunity_remaining
    }

    pub fn grant_cc_immunity(&mut self, duration: f32) {
        if duration.is_finite() && duration > 0.0 {
            self.cc_immunity_remaining = self.cc_immunity_remaining.max(duration);
        }
    }

    /// Apply a hard CC (`Root`, `Silence`, or `Stun`) with rolling diminishing returns.
    pub fn apply_hard_cc(&mut self, kind: CcKind, base_duration: f32) -> CcOutcome {
        debug_assert!(kind.is_hard_cc(), "apply_hard_cc requires hard CC kind");
        if !base_duration.is_finite() || base_duration <= 0.0 {
            return CcOutcome::IgnoredWeaker;
        }
        if self.is_cc_immune() {
            return CcOutcome::BlockedByImmunity;
        }
        let prior_stacks = self.dr_stacks.min(2);
        let multiplier = DR_MULTIPLIERS[usize::from(prior_stacks)];
        let floor = DR_MIN_DURATION_SECONDS.min(base_duration);
        let effective_duration = (base_duration * multiplier).max(floor);

        let slot = match kind {
            CcKind::Root => &mut self.root_remaining,
            CcKind::Silence => &mut self.silence_remaining,
            CcKind::Stun => &mut self.stun_remaining,
            CcKind::Slow { .. } => return CcOutcome::IgnoredWeaker,
        };
        if *slot >= effective_duration {
            return CcOutcome::IgnoredWeaker;
        }
        *slot = effective_duration;
        self.dr_stacks = prior_stacks.saturating_add(1).min(2);
        self.dr_window_remaining = DR_WINDOW_SECONDS;
        CcOutcome::Applied {
            effective_duration,
            dr_stacks: prior_stacks,
        }
    }

    /// Clear active hard CC effects and return the number of active effects removed.
    pub fn cleanse_hard_cc(&mut self) -> usize {
        let mut removed = 0;
        if self.root_remaining > 0.0 {
            self.root_remaining = 0.0;
            removed += 1;
        }
        if self.silence_remaining > 0.0 {
            self.silence_remaining = 0.0;
            removed += 1;
        }
        if self.stun_remaining > 0.0 {
            self.stun_remaining = 0.0;
            removed += 1;
        }
        removed
    }

    /// Advance all timers by `dt` seconds and reset diminishing-returns stacks once
    /// the rolling window expires.
    pub fn tick(&mut self, dt: f32) {
        self.root_remaining = (self.root_remaining - dt).max(0.0);
        self.silence_remaining = (self.silence_remaining - dt).max(0.0);
        self.stun_remaining = (self.stun_remaining - dt).max(0.0);
        self.cc_immunity_remaining = (self.cc_immunity_remaining - dt).max(0.0);
        if self.dr_window_remaining > 0.0 {
            self.dr_window_remaining = (self.dr_window_remaining - dt).max(0.0);
            if self.dr_window_remaining <= 0.0 {
                self.dr_stacks = 0;
            }
        }
    }

    /// Clear all CC, immunity, and DR state (e.g., on death or respawn).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Mirror replicated mask booleans on a client replica.
    pub(crate) fn apply_replica_mask(&mut self, mask: CcMask) {
        self.root_remaining = if mask.rooted { 1.0 } else { 0.0 };
        self.silence_remaining = if mask.silenced { 1.0 } else { 0.0 };
        self.stun_remaining = if mask.stunned { 1.0 } else { 0.0 };
        self.cc_immunity_remaining = if mask.cc_immune { 1.0 } else { 0.0 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cc_kind_capability_matrix_matches_spec() {
        let slow = CcKind::Slow { multiplier: 0.5 };
        assert!(!slow.blocks_movement());
        assert!(!slow.blocks_casts());
        assert!(!slow.blocks_attacks());
        assert!(!slow.interrupts_channels());
        assert!(!slow.is_hard_cc());

        assert!(CcKind::Root.blocks_movement());
        assert!(!CcKind::Root.blocks_casts());
        assert!(!CcKind::Root.blocks_attacks());
        assert!(!CcKind::Root.interrupts_channels());
        assert!(CcKind::Root.is_hard_cc());

        assert!(!CcKind::Silence.blocks_movement());
        assert!(CcKind::Silence.blocks_casts());
        assert!(!CcKind::Silence.blocks_attacks());
        assert!(CcKind::Silence.interrupts_channels());
        assert!(CcKind::Silence.is_hard_cc());

        assert!(CcKind::Stun.blocks_movement());
        assert!(CcKind::Stun.blocks_casts());
        assert!(CcKind::Stun.blocks_attacks());
        assert!(CcKind::Stun.interrupts_channels());
        assert!(CcKind::Stun.is_hard_cc());
    }

    #[test]
    fn diminishing_returns_scales_and_floors_then_resets_after_window() {
        let mut tracker = CcTracker::default();

        // 1st hard CC: 1.0x
        let first = tracker.apply_hard_cc(CcKind::Stun, 1.0);
        assert_eq!(
            first,
            CcOutcome::Applied {
                effective_duration: 1.0,
                dr_stacks: 0
            }
        );
        assert!(tracker.mask(false).stunned);

        // Expire stun within the 10s DR window.
        tracker.tick(1.5);
        assert!(!tracker.mask(false).stunned);

        // 2nd hard CC: 0.65x
        let second = tracker.apply_hard_cc(CcKind::Root, 1.0);
        assert_eq!(
            second,
            CcOutcome::Applied {
                effective_duration: 0.65,
                dr_stacks: 1
            }
        );

        // Expire root within window.
        tracker.tick(1.0);

        // 3rd hard CC: 0.40x, floored at 0.35s for a 0.6s base stun (0.6 * 0.4 = 0.24 -> 0.35).
        let third = tracker.apply_hard_cc(CcKind::Stun, 0.6);
        assert_eq!(
            third,
            CcOutcome::Applied {
                effective_duration: DR_MIN_DURATION_SECONDS,
                dr_stacks: 2
            }
        );

        // Wait out the full 10s rolling window -> DR resets back to 1.0x!
        tracker.tick(DR_WINDOW_SECONDS + 0.01);
        assert_eq!(tracker.dr_stacks(), 0);
        let reset = tracker.apply_hard_cc(CcKind::Silence, 1.0);
        assert_eq!(
            reset,
            CcOutcome::Applied {
                effective_duration: 1.0,
                dr_stacks: 0
            }
        );
    }

    #[test]
    fn weaker_same_kind_cc_is_ignored_without_advancing_dr() {
        let mut tracker = CcTracker::default();
        assert_eq!(
            tracker.apply_hard_cc(CcKind::Stun, 2.0),
            CcOutcome::Applied {
                effective_duration: 2.0,
                dr_stacks: 0
            }
        );
        assert_eq!(tracker.dr_stacks(), 1);
        // Shorter stun while 2.0s stun is active should be ignored and NOT push DR to 2.
        assert_eq!(
            tracker.apply_hard_cc(CcKind::Stun, 1.0),
            CcOutcome::IgnoredWeaker
        );
        assert_eq!(tracker.dr_stacks(), 1);
    }

    #[test]
    fn cc_immunity_blocks_hard_cc_until_it_expires() {
        let mut tracker = CcTracker::default();
        tracker.grant_cc_immunity(1.5);
        assert!(tracker.mask(false).cc_immune);
        assert_eq!(
            tracker.apply_hard_cc(CcKind::Stun, 1.0),
            CcOutcome::BlockedByImmunity
        );
        assert!(!tracker.mask(false).stunned);
        assert_eq!(tracker.dr_stacks(), 0);

        tracker.tick(1.5);
        assert!(!tracker.mask(false).cc_immune);
        assert!(matches!(
            tracker.apply_hard_cc(CcKind::Stun, 1.0),
            CcOutcome::Applied { .. }
        ));
    }
}
