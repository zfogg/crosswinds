//! Storm Anchor capture state and Storm Bridge shortcut deck queries.

use glam::Vec3;
use serde::Deserialize;

use crate::{Deck, Foe, Friend, Player, SimEvent, Team, physics::decks::DeckSpec};

use super::{HERO_CAPSULE_RADIUS, MAX_STEP_DOWN, Terrain};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgeContact {
    Deck,
    Landing(usize),
}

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

pub(super) fn read_anchor<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<AnchorSite>, D::Error> {
    AnchorSite::deserialize(d).map(Some)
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

impl Terrain {
    pub fn shortcut(&self) -> &Deck {
        self.shortcut
            .get_or_init(|| Deck::from_spec(&self.anchor().shortcut))
    }

    pub fn secondary_shortcut(&self) -> Option<&Deck> {
        self.secondary_shortcut
            .get_or_init(|| {
                self.anchor
                    .as_ref()
                    .and_then(|anchor| anchor.secondary_shortcut.as_ref())
                    .map(Deck::from_spec)
            })
            .as_ref()
    }

    pub fn anchor(&self) -> &AnchorSite {
        self.anchor
            .as_ref()
            .expect("Campaign terrain has a storm anchor")
    }

    pub(crate) fn anchor_site(&self) -> Option<&AnchorSite> {
        self.anchor.as_ref()
    }

    pub(crate) fn anchor_contains(&self, point: Vec3) -> bool {
        self.queries().anchor_contains(point)
    }

    pub fn shortcut_endpoints(&self) -> [Vec3; 2] {
        let shortcut = &self.anchor().shortcut;
        [
            Vec3::from_array(shortcut.start),
            Vec3::from_array(shortcut.end),
        ]
    }

    pub fn secondary_shortcut_endpoints(&self) -> Option<[Vec3; 2]> {
        let shortcut = self.anchor.as_ref()?.secondary_shortcut.as_ref()?;
        Some([
            Vec3::from_array(shortcut.start),
            Vec3::from_array(shortcut.end),
        ])
    }

    pub fn on_bridge(&self, position: Vec3) -> bool {
        self.bridge_contact(position) == Some(BridgeContact::Deck)
    }

    pub fn on_secondary_bridge(&self, position: Vec3) -> bool {
        self.secondary_bridge_contact(position) == Some(BridgeContact::Deck)
    }

    pub fn on_any_bridge(&self, position: Vec3) -> bool {
        self.on_bridge(position) || self.on_secondary_bridge(position)
    }

    /// Identify the surface beneath a hero where the shortcut overlaps solid terrain.
    pub fn bridge_contact(&self, position: Vec3) -> Option<BridgeContact> {
        self.anchor.as_ref()?;
        self.deck_bridge_contact(self.shortcut(), position)
    }

    /// Identify the surface beneath a hero on the mirrored secondary Storm Bridge.
    pub fn secondary_bridge_contact(&self, position: Vec3) -> Option<BridgeContact> {
        let deck = self.secondary_shortcut()?;
        self.deck_bridge_contact(deck, position)
    }

    fn deck_bridge_contact(&self, deck: &Deck, position: Vec3) -> Option<BridgeContact> {
        let feet = position.y - 1.0;
        let height = deck
            .height_at(position)
            .filter(|height| (feet - height).abs() < MAX_STEP_DOWN)?;
        // Keep the bridge under a capsule until its entire footprint has a landing.
        if self
            .support_at(position, feet, HERO_CAPSULE_RADIUS, None, None, false)
            .is_none()
        {
            return Some(BridgeContact::Deck);
        }
        let along = (deck.rotation.conjugate() * (position.with_y(height) - deck.center)).z;
        Some(BridgeContact::Landing(usize::from(along > 0.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HeroId, HeroInstanceId, HeroState};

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

    #[test]
    fn the_shortcut_and_anchor_are_filtered_by_query_purpose() {
        let map = Terrain::gale_reach();
        let anchor = Vec3::from_array(map.anchor().position);
        assert!(map.anchor_contains(anchor + Vec3::Y));
        assert!(!map.anchor_contains(anchor + Vec3::Y * 2.1));
        assert!(!map.anchor_contains(anchor + Vec3::X * (map.anchor().radius + 0.1)));
        let top = (anchor + Vec3::Y * 1.75).to_array();
        let feet = (anchor + Vec3::Y * 0.3).to_array();
        assert!(map.sphere_cast_in_match(top, feet, 0.1, true).is_none());

        let [a, b] = map.shortcut_endpoints();
        let span = a.lerp(b, 0.5);
        let start = (span + Vec3::Y).to_array();
        let end = (span - Vec3::Y).to_array();
        assert!(map.sphere_cast_in_match(start, end, 0.1, false).is_none());
        let bridge_hit = map.sphere_cast_in_match(start, end, 0.1, true).unwrap();
        assert!((bridge_hit - 0.45).abs() < 0.005);
    }
}
