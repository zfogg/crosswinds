//! Pip's secondary skill: Express Route (courier dash + allied wind ribbon).

use glam::Vec3;
use parry3d::{
    math::{Pose, Vector},
    query::{ShapeCastOptions, cast_shapes},
    shape::{Ball, Capsule},
};
use serde::{Deserialize, Serialize};

use crate::{
    AbilityId, AbilityMeta, AbilityReach, CombatBody, HeroInstanceId, MatchState, SimEvent,
    SkillShape, StatusEffect, Team, WindRibbonTransition,
};

const MAX_RIBBON_LENGTH: f32 = crate::physics::locomotion::EXPRESS_DASH_DISTANCE + 0.1;
const LIFETIME: f32 = 2.0;
const WIDTH: f32 = 0.55;
const HASTE: f32 = 1.3;
const HASTE_SECONDS: f32 = 1.5;

pub const META: AbilityMeta = AbilityMeta {
    id: AbilityId::PipExpressRoute,
    telemetry_name: "pip_express_route",
    metric_name: "pip_express_route",
    metric_index: 13,
    uses_ground_target: false,
    reach: AbilityReach::fixed(SkillShape::Dash, "4.5 m"),
    tooltip: "Jet 4.5m forward, threading your screen or shoving scenery to leave a haste-lined courier path.",
    sound_cue: 12,
};

#[derive(Clone, Debug)]
pub struct WindRibbon {
    pub id: u32,
    pub owner: HeroInstanceId,
    pub team: Team,
    pub start: Vec3,
    pub end: Vec3,
    pub remaining: f32,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct WindRibbonFrame {
    pub id: u32,
    pub owner: u8,
    pub team: Team,
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub remaining: f32,
}

impl From<&WindRibbon> for WindRibbonFrame {
    fn from(ribbon: &WindRibbon) -> Self {
        Self {
            id: ribbon.id,
            owner: ribbon.owner.0,
            team: ribbon.team,
            start: ribbon.start.to_array(),
            end: ribbon.end.to_array(),
            remaining: ribbon.remaining,
        }
    }
}

impl WindRibbon {
    fn contact(&self, from: Vec3, to: Vec3) -> Option<f32> {
        let start = Vector::from_array(self.start.to_array());
        let end = Vector::from_array(self.end.to_array());
        let ribbon = Capsule::new(start, end, WIDTH);
        cast_shapes(
            &Pose::from_translation(Vector::from_array(from.to_array())),
            Vector::from_array((to - from).to_array()),
            &Ball::new(crate::HERO_CAPSULE_RADIUS),
            &Pose::IDENTITY,
            Vector::ZERO,
            &ribbon,
            ShapeCastOptions {
                max_time_of_impact: 1.0,
                ..Default::default()
            },
        )
        .expect("ball and capsule support shape casts")
        .map(|hit| hit.time_of_impact)
    }
}

impl MatchState {
    pub fn wind_ribbons(&self) -> &[WindRibbon] {
        &self.wind_ribbons
    }

    /// Replace presentation state atomically after validating every server frame.
    pub fn set_replica_wind_ribbons(&mut self, frames: &[WindRibbonFrame]) -> bool {
        if frames.len() > 256 {
            return false;
        }
        let mut ids = std::collections::HashSet::with_capacity(frames.len());
        let mut ribbons = Vec::with_capacity(frames.len());
        for frame in frames {
            let start = Vec3::from_array(frame.start);
            let end = Vec3::from_array(frame.end);
            let owner = HeroInstanceId(frame.owner);
            if !ids.insert(frame.id)
                || owner.team_role().is_none_or(|(team, _)| team != frame.team)
                || !start.is_finite()
                || !end.is_finite()
                || !(0.01..=MAX_RIBBON_LENGTH.powi(2)).contains(&start.distance_squared(end))
                || !frame.remaining.is_finite()
                || !(0.0..=LIFETIME).contains(&frame.remaining)
                || frame.remaining == 0.0
            {
                return false;
            }
            ribbons.push(WindRibbon {
                id: frame.id,
                owner,
                team: frame.team,
                start,
                end,
                remaining: frame.remaining,
            });
        }
        self.wind_ribbons = ribbons;
        true
    }

    /// Leave a route that the first other allied hero to cross can use.
    pub fn leave_wind_ribbon(&mut self, owner: HeroInstanceId, start: Vec3, end: Vec3) -> bool {
        let Some(hero) = self.hero_instance(owner) else {
            return false;
        };
        if !hero.is_alive()
            || !start.is_finite()
            || !end.is_finite()
            || start.distance_squared(end) < 0.01
            || start.distance_squared(end) > MAX_RIBBON_LENGTH.powi(2)
        {
            return false;
        }
        let team = hero.team;
        let Some(next) = self.next_effect_id.checked_add(1) else {
            return false;
        };
        let id = self.next_effect_id;
        self.next_effect_id = next;
        self.wind_ribbons.push(WindRibbon {
            id,
            owner,
            team,
            start,
            end,
            remaining: LIFETIME,
        });
        self.events
            .push(SimEvent::WindRibbon(WindRibbonTransition::Created));
        true
    }

    pub(crate) fn advance_wind_ribbons(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let mut activations = Vec::new();
        for ribbon in &self.wind_ribbons {
            if let Some((at, id)) = self
                .heroes()
                .filter(|hero| {
                    hero.is_alive() && hero.team == ribbon.team && hero.instance != ribbon.owner
                })
                .filter_map(|hero| {
                    // Respawn relocation is not a traversal of everything between
                    // the death site and spawn. Ordinary dashes remain well below this.
                    if hero.position.distance_squared(hero.previous_position) > 20.0_f32.powi(2) {
                        return None;
                    }
                    ribbon
                        .contact(hero.previous_position, hero.position)
                        .filter(|at| *at * dt <= ribbon.remaining)
                        .map(|at| (at, hero.instance))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)))
            {
                activations.push((ribbon.id, id, at));
            }
        }
        for (_, id, at) in &activations {
            let remaining = HASTE_SECONDS - dt * (1.0 - at);
            if let Some(hero) = self.hero_instance_mut(*id)
                && remaining > 0.0
            {
                hero.statuses.push(StatusEffect::Haste {
                    multiplier: HASTE,
                    remaining,
                });
            }
            self.events
                .push(SimEvent::WindRibbon(WindRibbonTransition::Activated));
        }
        let mut expired = 0;
        self.wind_ribbons.retain_mut(|ribbon| {
            ribbon.remaining -= dt;
            let activated = activations.iter().any(|(id, _, _)| *id == ribbon.id);
            if ribbon.remaining <= 0.0 && !activated {
                expired += 1;
            }
            ribbon.remaining > 0.0 && !activated
        });
        self.events.extend(std::iter::repeat_n(
            SimEvent::WindRibbon(WindRibbonTransition::Expired),
            expired,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HeroId, Player, TeamRole};

    #[test]
    fn first_allied_crossing_consumes_ribbon_and_boosts_only_that_hero() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        let owner = game.hero.instance;
        for role in TeamRole::ALL {
            let ally = game.hero_instance_mut(role.hero(Team::Tide)).unwrap();
            ally.position = Vec3::new(-40.0, 1.0, -40.0);
            ally.previous_position = ally.position;
        }
        game.hero.position = Vec3::new(2.0, 1.0, 0.0);
        game.hero.previous_position = game.hero.position;
        let first = TeamRole::Jungler.hero(Team::Tide);
        let second = TeamRole::Mid.hero(Team::Tide);
        let first_hero = game.hero_instance_mut(first).unwrap();
        first_hero.previous_position = Vec3::new(2.0, 1.0, -2.0);
        first_hero.position = Vec3::new(2.0, 1.0, 2.0);
        let second_hero = game.hero_instance_mut(second).unwrap();
        second_hero.previous_position = Vec3::new(4.0, 1.0, -4.0);
        second_hero.position = Vec3::new(4.0, 1.0, 1.0);
        game.enemy.previous_position = Vec3::new(3.0, 1.0, -2.0);
        game.enemy.position = Vec3::new(3.0, 1.0, 2.0);
        assert!(game.leave_wind_ribbon(owner, Vec3::new(0.0, 1.0, 0.0), Vec3::new(6.0, 1.0, 0.0)));
        game.advance_wind_ribbons(0.1);
        assert!(game.wind_ribbons().is_empty());
        assert!((game.hero_instance(first).unwrap().speed_multiplier() - 1.3).abs() < 0.001);
        assert_eq!(game.hero_instance(second).unwrap().speed_multiplier(), 1.0);
        assert_eq!(game.hero.speed_multiplier(), 1.0);
        assert_eq!(game.enemy.speed_multiplier(), 1.0);
        assert!(
            game.events.iter().any(|event| matches!(
                event,
                SimEvent::WindRibbon(WindRibbonTransition::Activated)
            ))
        );
    }

    #[test]
    fn unused_ribbon_expires_and_does_not_reach_another_deck() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        let owner = game.hero.instance;
        for role in TeamRole::ALL {
            let ally = game.hero_instance_mut(role.hero(Team::Tide)).unwrap();
            ally.position = Vec3::new(2.0, 10.0, 0.0);
            ally.previous_position = ally.position;
        }
        assert!(game.leave_wind_ribbon(owner, Vec3::new(0.0, 1.0, 0.0), Vec3::new(6.0, 1.0, 0.0)));
        game.advance_wind_ribbons(1.0);
        assert_eq!(game.wind_ribbons().len(), 1);
        game.advance_wind_ribbons(1.0);
        assert!(game.wind_ribbons().is_empty());
        assert!(
            game.events
                .iter()
                .any(|event| matches!(event, SimEvent::WindRibbon(WindRibbonTransition::Expired)))
        );
    }

    #[test]
    fn replica_validation_rejects_invalid_or_duplicate_frames_atomically() {
        let mut authority = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        assert!(authority.leave_wind_ribbon(
            authority.hero.instance,
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(6.0, 1.0, 0.0)
        ));
        let frame = WindRibbonFrame::from(&authority.wind_ribbons()[0]);
        let mut replica = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        assert!(replica.set_replica_wind_ribbons(std::slice::from_ref(&frame)));
        let mut invalid = frame.clone();
        invalid.end[0] = f32::NAN;
        assert!(!replica.set_replica_wind_ribbons(&[invalid]));
        assert!(!replica.set_replica_wind_ribbons(&[frame.clone(), frame.clone()]));
        let mut wrong_team = frame.clone();
        wrong_team.team = wrong_team.team.opponent();
        assert!(!replica.set_replica_wind_ribbons(&[wrong_team]));
        assert_eq!(WindRibbonFrame::from(&replica.wind_ribbons()[0]), frame);
        assert!(replica.set_replica_wind_ribbons(&[]));
        assert!(replica.wind_ribbons().is_empty());
    }

    #[test]
    fn a_crossing_after_expiry_within_the_same_tick_does_not_activate() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        let owner = game.hero.instance;
        for role in TeamRole::ALL {
            let ally = game.hero_instance_mut(role.hero(Team::Tide)).unwrap();
            ally.position = Vec3::new(-40.0, 1.0, -40.0);
            ally.previous_position = ally.position;
        }
        let id = TeamRole::Jungler.hero(Team::Tide);
        let ally = game.hero_instance_mut(id).unwrap();
        ally.previous_position = Vec3::new(3.0, 1.0, -4.0);
        ally.position = Vec3::new(3.0, 1.0, 1.0);
        assert!(game.leave_wind_ribbon(owner, Vec3::new(0.0, 1.0, 0.0), Vec3::new(6.0, 1.0, 0.0)));
        game.wind_ribbons[0].remaining = 0.1;
        game.advance_wind_ribbons(0.5);
        assert!(game.wind_ribbons().is_empty());
        assert_eq!(game.hero_instance(id).unwrap().speed_multiplier(), 1.0);
        assert!(
            game.events
                .iter()
                .any(|event| matches!(event, SimEvent::WindRibbon(WindRibbonTransition::Expired)))
        );
    }
}
