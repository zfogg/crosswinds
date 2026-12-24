//! Tick-driven state for Pip's deployable folding screen.

use serde::{Deserialize, Serialize};

use crate::{CAMPAIGN_TEAM_SIZE, HeroInstanceId, Team};

const FOLD_SECONDS: f32 = 0.4;
const HOLD_SECONDS: f32 = 7.0;
const HEALTH: f32 = 200.0;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum ScreenPhase {
    Unfolding,
    Open,
    Folding,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScreenRecall {
    Folded,
    Contested,
    Missing,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScreenTransition {
    Deployed,
    Opened,
    Blocked,
    Recalled,
    Replaced,
    RecallContested,
    Expired,
    Destroyed,
}

/// Authoritative state shared by the simulation and screen presentation.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct FoldingScreen {
    pub owner: u8,
    pub team: Team,
    pub phase: ScreenPhase,
    pub openness: f32,
    pub remaining: f32,
    pub health: f32,
}

impl FoldingScreen {
    pub(crate) fn new(owner: HeroInstanceId, team: Team) -> Self {
        Self {
            owner: owner.0,
            team,
            phase: ScreenPhase::Unfolding,
            openness: 0.0,
            remaining: HOLD_SECONDS,
            health: HEALTH,
        }
    }

    pub fn is_solid(&self) -> bool {
        self.phase == ScreenPhase::Open
    }

    pub(crate) fn will_open(&self, dt: f32) -> bool {
        self.phase == ScreenPhase::Unfolding && dt >= (1.0 - self.openness) * FOLD_SECONDS
    }

    pub(crate) fn valid(&self) -> bool {
        usize::from(self.owner) < CAMPAIGN_TEAM_SIZE * 2
            && self.openness.is_finite()
            && (0.0..=1.0).contains(&self.openness)
            && self.remaining.is_finite()
            && (0.0..=HOLD_SECONDS).contains(&self.remaining)
            && self.health.is_finite()
            && (0.0..=HEALTH).contains(&self.health)
            && match self.phase {
                ScreenPhase::Unfolding => self.openness < 1.0 && self.health > 0.0,
                ScreenPhase::Open => {
                    self.openness == 1.0 && self.health > 0.0 && self.remaining > 0.0
                }
                ScreenPhase::Folding => true,
            }
    }

    pub(crate) fn fold(&mut self) {
        self.phase = ScreenPhase::Folding;
    }

    pub(crate) fn damage(&mut self, amount: f32) -> bool {
        if !self.is_solid() || !amount.is_finite() || amount <= 0.0 {
            return false;
        }
        self.health = (self.health - amount).max(0.0);
        if self.health == 0.0 {
            self.fold();
        }
        true
    }

    /// Returns true when the screen has finished folding and can be removed.
    pub(crate) fn advance(&mut self, mut dt: f32, can_open: bool) -> bool {
        if !dt.is_finite() || dt <= 0.0 {
            return false;
        }
        loop {
            match self.phase {
                ScreenPhase::Unfolding => {
                    let needed = (1.0 - self.openness) * FOLD_SECONDS;
                    let elapsed = dt.min(needed);
                    self.openness = (self.openness + elapsed / FOLD_SECONDS).min(1.0);
                    dt -= elapsed;
                    if self.openness < 1.0 {
                        return false;
                    }
                    self.phase = if can_open {
                        ScreenPhase::Open
                    } else {
                        ScreenPhase::Folding
                    };
                }
                ScreenPhase::Open => {
                    let elapsed = dt.min(self.remaining);
                    self.remaining -= elapsed;
                    dt -= elapsed;
                    if self.remaining > 0.0 {
                        return false;
                    }
                    self.fold();
                }
                ScreenPhase::Folding => {
                    let elapsed = dt.min(self.openness * FOLD_SECONDS);
                    self.openness = (self.openness - elapsed / FOLD_SECONDS).max(0.0);
                    return self.openness <= 0.0;
                }
            }
            if dt <= 0.0 {
                return false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_unfolds_holds_then_folds_across_tick_boundaries() {
        let mut screen = FoldingScreen::new(HeroInstanceId(0), Team::Tide);
        assert!(!screen.advance(0.2, true));
        assert!((screen.openness - 0.5).abs() < 0.0001);
        assert!(!screen.is_solid());
        assert!(!screen.advance(0.2, true));
        assert!(screen.is_solid());
        assert!(!screen.advance(7.2, true));
        assert_eq!(screen.phase, ScreenPhase::Folding);
        assert!((screen.openness - 0.5).abs() < 0.0001);
        assert!(screen.advance(0.21, true));
    }

    #[test]
    fn blocked_screen_folds_without_becoming_solid() {
        let mut screen = FoldingScreen::new(HeroInstanceId(2), Team::Gale);
        assert!(!screen.advance(0.4, false));
        assert_eq!(screen.phase, ScreenPhase::Folding);
        assert!(!screen.is_solid());
        assert!(screen.advance(0.4, false));
    }

    #[test]
    fn lethal_damage_starts_a_nonsolid_fold() {
        let mut screen = FoldingScreen::new(HeroInstanceId(0), Team::Tide);
        assert!(!screen.damage(100.0));
        screen.advance(0.4, true);
        assert!(!screen.damage(f32::NAN));
        assert!(screen.damage(100.0));
        assert_eq!(screen.health, 100.0);
        assert!(screen.damage(100.0));
        assert_eq!(screen.phase, ScreenPhase::Folding);
        assert!(!screen.is_solid());
        assert!(screen.advance(0.4, true));
    }
}
