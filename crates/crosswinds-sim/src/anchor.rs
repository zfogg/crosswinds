use glam::Vec3;
use serde::Deserialize;

use crate::{SimEvent, Team, Terrain, decks::DeckSpec};

#[derive(Debug, Deserialize)]
pub struct AnchorSite {
    pub position: [f32; 3],
    pub radius: f32,
    pub capture_seconds: f32,
    pub open_seconds: f32,
    pub cooldown_seconds: f32,
    pub(crate) shortcut: DeckSpec,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub enum AnchorState {
    #[default]
    Ready,
    Capturing {
        team: Team,
        remaining: f32,
    },
    Scheduled {
        team: Team,
    },
    Open {
        remaining: f32,
    },
    Cooling {
        remaining: f32,
    },
}

impl AnchorState {
    pub fn is_open(self) -> bool {
        matches!(self, Self::Open { .. })
    }

    pub fn seconds_remaining(self) -> f32 {
        match self {
            Self::Capturing { remaining, .. }
            | Self::Open { remaining }
            | Self::Cooling { remaining } => remaining,
            Self::Ready | Self::Scheduled { .. } => 0.0,
        }
    }

    pub(crate) fn update(
        &mut self,
        dt: f32,
        map: &Terrain,
        tide: Option<Vec3>,
        gale: Option<Vec3>,
        events: &mut Vec<SimEvent>,
    ) {
        let site = map.anchor();
        *self = match *self {
            Self::Scheduled { .. } => {
                events.push(SimEvent::AnchorOpened);
                Self::Open {
                    remaining: site.open_seconds,
                }
            }
            Self::Open { remaining } if remaining <= dt => {
                events.push(SimEvent::AnchorClosed);
                Self::Cooling {
                    remaining: site.cooldown_seconds,
                }
            }
            Self::Open { remaining } => Self::Open {
                remaining: remaining - dt,
            },
            Self::Cooling { remaining } if remaining <= dt => Self::Ready,
            Self::Cooling { remaining } => Self::Cooling {
                remaining: remaining - dt,
            },
            Self::Ready | Self::Capturing { .. } => {
                let in_zone = |point| map.anchor_contains(point);
                let team = match (tide.is_some_and(in_zone), gale.is_some_and(in_zone)) {
                    (true, false) => Team::Tide,
                    (false, true) => Team::Gale,
                    _ => return *self = Self::Ready,
                };
                let remaining = match *self {
                    Self::Capturing {
                        team: active,
                        remaining,
                    } if active == team => remaining,
                    _ => site.capture_seconds,
                } - dt;
                if remaining <= 0.0 {
                    events.push(SimEvent::AnchorCaptured(team));
                    Self::Scheduled { team }
                } else {
                    Self::Capturing { team, remaining }
                }
            }
        };
    }
}
