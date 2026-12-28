use serde::Deserialize;

use crate::{Foe, Friend, Player, SimEvent, Team, Terrain, physics::decks::DeckSpec};

#[derive(Clone, Debug, Deserialize)]
pub struct AnchorSite {
    pub position: [f32; 3],
    pub radius: f32,
    pub capture_seconds: f32,
    pub open_seconds: f32,
    pub cooldown_seconds: f32,
    pub(crate) shortcut: DeckSpec,
    /// Optional mirrored second Storm Bridge forced open during Tempest Leviathan's override.
    #[serde(default)]
    pub(crate) secondary_shortcut: Option<DeckSpec>,
}

impl AnchorSite {
    pub fn has_secondary_shortcut(&self) -> bool {
        self.secondary_shortcut.is_some()
    }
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

    pub(crate) fn update<'a, P: Player + 'a>(
        &mut self,
        dt: f32,
        map: &Terrain,
        heroes: impl IntoIterator<Item = &'a P>,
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
                let mut occupants = heroes
                    .into_iter()
                    .filter(|hero| hero.is_alive() && map.anchor_contains(hero.position()));
                let Some(team) = occupants.next().map(Friend::team) else {
                    return *self = Self::Ready;
                };
                if occupants.any(|hero| hero.is_foe_of(team)) {
                    return *self = Self::Ready;
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HeroId, HeroInstanceId, HeroState};
    use glam::Vec3;

    #[test]
    fn any_living_hero_can_capture_and_an_opponent_contests() {
        let map = crate::test_arena();
        let mut tide = HeroState::at_spawn(HeroInstanceId(0), HeroId::Sable, Team::Tide, map);
        let mut ally = HeroState::at_spawn(HeroInstanceId(1), HeroId::Sable, Team::Tide, map);
        let mut gale = HeroState::at_spawn(HeroInstanceId(2), HeroId::Sable, Team::Gale, map);
        let position = Vec3::from_array(map.anchor().position) + Vec3::Y;
        ally.position = position;
        gale.position = position;
        let mut anchor = AnchorState::Ready;
        let mut events = Vec::new();
        anchor.update(
            map.anchor().capture_seconds,
            map,
            [&tide, &ally, &gale],
            &mut events,
        );
        assert_eq!(anchor, AnchorState::Ready);
        assert!(events.is_empty());
        gale.health = 0.0;
        tide.health = 0.0;
        anchor.update(
            map.anchor().capture_seconds,
            map,
            [&tide, &ally, &gale],
            &mut events,
        );
        assert_eq!(anchor, AnchorState::Scheduled { team: Team::Tide });
        assert_eq!(events, [SimEvent::AnchorCaptured(Team::Tide)]);
    }
}
