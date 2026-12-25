//! Short, collision-checked impulses shared by Pip's scenery interactions.

use super::*;

#[derive(Debug)]
pub(crate) struct TerrainImpulse {
    wall_id: u32,
    direction: Vec3,
    elapsed: f32,
    team: Option<crate::Team>,
    source: TerrainImpulseSource,
    distance: f32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TerrainImpulseTransition {
    Started,
    Completed,
    Blocked,
    Cancelled,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TerrainImpulseSource {
    Ability(crate::AbilityId),
    BodyInteraction,
    Environment,
}

const DURATION: f32 = 0.32;
const DISTANCE: f32 = 0.9;

impl MatchState {
    /// Apply an impulse policy after the caller has selected the first valid contact.
    /// The normal points from the movable towards the interacting body.
    pub fn request_movable_response(
        &mut self,
        wall_id: u32,
        normal: Vec3,
        team: Option<crate::Team>,
        response: crate::MovableResponse,
    ) -> bool {
        let crate::MovableResponse::Impulse { distance, source } = response else {
            return false;
        };
        self.request_movable_impulse(wall_id, -normal, team, source, distance)
    }

    /// Queue an impulse only when the contacted movable is the first blocker.
    pub(super) fn queue_dash_shove(&mut self, owner: HeroInstanceId, direction: Vec3) -> bool {
        use crate::PhysicalBody;
        let Some(hero) = self.hero_instance(owner).filter(|hero| hero.is_alive()) else {
            return false;
        };
        let Some(direction) = direction.with_y(0.0).try_normalize() else {
            return false;
        };
        let team = hero.team;
        let probe = direction * 0.30;
        let reachable = self
            .hero_motion(hero, probe, false, BodyInteraction::Block)
            .distance(hero.position);
        let candidate = self
            .pushable_walls
            .iter()
            .filter_map(|wall| {
                if !matches!(wall.gate_phase, GatePhase::Sliding)
                    || wall
                        .folding_screen()
                        .is_some_and(|screen| screen.owner == owner.0)
                {
                    return None;
                }
                let footprint = wall.collision_footprint()?;
                let hit = hero.contact(wall, probe)?;
                if hit.fraction * probe.length() > reachable + 0.002
                    || probe.dot(hit.normal) >= -0.00001
                {
                    return None;
                }
                let mut push = -hit.normal.with_y(0.0).normalize_or_zero();
                if let Some(rail) = wall.rail {
                    let from_wall = (hero.position - footprint.position).dot(rail.direction);
                    if direction.dot(rail.direction) <= 0.0 || from_wall >= 0.0 {
                        return None;
                    }
                    push = rail.direction;
                }
                Some((hit.fraction, wall.id, push))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, wall_id, direction)) = candidate else {
            return false;
        };
        self.request_movable_response(
            wall_id,
            -direction,
            Some(team),
            crate::MovableResponse::Impulse {
                source: TerrainImpulseSource::Ability(crate::AbilityId::PipExpressRoute),
                distance: DISTANCE,
            },
        )
    }

    /// Request a short shove for an eligible target chosen by the caller. Contact
    /// and targeting must be established first; gate rules, rails, and collision
    /// constraints are enforced here and during every subsequent simulation tick.
    /// `team` can be absent for unowned objects or environmental effects.
    pub fn request_movable_impulse(
        &mut self,
        wall_id: u32,
        direction: Vec3,
        team: Option<crate::Team>,
        source: TerrainImpulseSource,
        distance: f32,
    ) -> bool {
        let Some(wall) = self.pushable_walls.iter().find(|wall| wall.id == wall_id) else {
            return self.reject_movable_impulse(source);
        };
        let Some(mut direction) = direction.with_y(0.0).try_normalize() else {
            return self.reject_movable_impulse(source);
        };
        if !distance.is_finite()
            || !(0.01..=3.0).contains(&distance)
            || !matches!(wall.gate_phase, GatePhase::Sliding)
            || wall.collision_footprint().is_none()
        {
            return self.reject_movable_impulse(source);
        }
        if let Some(rail) = wall.rail {
            if direction.dot(rail.direction) <= 0.0 {
                return self.reject_movable_impulse(source);
            }
            direction = rail.direction;
        }
        self.terrain_impulses.push(TerrainImpulse {
            wall_id,
            direction,
            elapsed: 0.0,
            team,
            source,
            distance,
        });
        self.events.push(crate::SimEvent::TerrainImpulse(
            TerrainImpulseTransition::Started,
            source,
        ));
        true
    }

    fn reject_movable_impulse(&mut self, source: TerrainImpulseSource) -> bool {
        self.events.push(crate::SimEvent::TerrainImpulse(
            TerrainImpulseTransition::Blocked,
            source,
        ));
        false
    }

    pub(crate) fn advance_terrain_impulses(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        for mut shove in std::mem::take(&mut self.terrain_impulses) {
            let Some(index) = self
                .pushable_walls
                .iter()
                .position(|wall| wall.id == shove.wall_id)
            else {
                self.events.push(crate::SimEvent::TerrainImpulse(
                    TerrainImpulseTransition::Cancelled,
                    shove.source,
                ));
                continue;
            };
            if let Some(team) = shove.team {
                self.pushable_walls[index].record_push_attempt(team, self.time);
            }
            let wall = &self.pushable_walls[index];
            if !matches!(wall.gate_phase, GatePhase::Sliding) {
                self.events.push(crate::SimEvent::TerrainImpulse(
                    TerrainImpulseTransition::Cancelled,
                    shove.source,
                ));
                continue;
            }
            let Some(footprint) = wall.collision_footprint() else {
                self.events.push(crate::SimEvent::TerrainImpulse(
                    TerrainImpulseTransition::Cancelled,
                    shove.source,
                ));
                continue;
            };
            let old = (shove.elapsed / DURATION).clamp(0.0, 1.0);
            shove.elapsed = (shove.elapsed + dt).min(DURATION);
            let next = shove.elapsed / DURATION;
            let ease = |t: f32| t * t * (3.0 - 2.0 * t);
            let mut amount = shove.distance * (ease(next) - ease(old));
            if let Some(rail) = wall.rail {
                let travelled = (footprint.position - rail.origin).dot(rail.direction);
                amount = amount.min((rail.distance - travelled).max(0.0));
            }
            let blockers = self
                .blockers()
                .filter_map(|(target, other)| (target != PushTarget::Wall(index)).then_some(other));
            let end = self.map.move_with_bodies(
                footprint,
                shove.direction * amount,
                false,
                self.anchor.is_open(),
                GroundedBody::Wall,
                BodyInteraction::Block,
                blockers.clone(),
            );
            let end = if blockers
                .chain(self.map.core_blockers())
                .any(|other| footprint.at(end).overlaps(other))
            {
                footprint.position
            } else {
                end
            };
            let moved = end.distance(footprint.position);
            if moved > 0.00001 {
                self.set_pushed_position(PushTarget::Wall(index), end);
            }
            if matches!(
                self.pushable_walls[index].gate_phase,
                GatePhase::Latched { .. }
            ) {
                self.events.push(crate::SimEvent::TerrainImpulse(
                    TerrainImpulseTransition::Completed,
                    shove.source,
                ));
            } else if shove.elapsed < DURATION && moved + 0.002 >= amount {
                self.terrain_impulses.push(shove);
            } else {
                self.events.push(crate::SimEvent::TerrainImpulse(
                    if moved + 0.002 < amount {
                        TerrainImpulseTransition::Blocked
                    } else {
                        TerrainImpulseTransition::Completed
                    },
                    shove.source,
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wall(z: f32) -> TerrainBox {
        TerrainBox {
            center: [0.0, 1.0, z],
            size: [2.0, 2.0, 0.5],
        }
    }

    #[test]
    fn terrain_impulses_contacted_scenery_gradually() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let owner = game.hero.instance;
        let index = game.add_pushable_wall(wall(3.0), 0.2).unwrap();
        assert!(game.start_express_dash(owner, Vec3::Z));
        for _ in 0..12 {
            game.advance_express_dashes(0.05);
            if !game.is_express_dashing(owner) {
                break;
            }
        }
        assert!(game.hero.position.z < 3.0);
        assert_eq!(game.pushable_walls[index].bounds.center[2], 3.0);
        game.advance_terrain_impulses(0.05);
        let first = game.pushable_walls[index].bounds.center[2];
        assert!(first > 3.0 && first < 3.3);
        for _ in 0..10 {
            game.advance_terrain_impulses(0.05);
        }
        let end = game.pushable_walls[index].bounds.center[2];
        assert!(end > first && end <= 3.91);
        assert!(game.events.iter().any(|event| matches!(
            event,
            crate::SimEvent::TerrainImpulse(TerrainImpulseTransition::Completed, _)
        )));
        assert!(
            game.events
                .iter()
                .any(|event| matches!(event, crate::SimEvent::TerrainPushStarted { .. }))
        );
    }

    #[test]
    fn dash_shove_cannot_push_a_wall_through_another_wall() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let owner = game.hero.instance;
        let moving = game.add_pushable_wall(wall(3.0), 0.2).unwrap();
        let fixed = game.add_pushable_wall(wall(3.9), 0.2).unwrap();
        assert!(game.start_express_dash(owner, Vec3::Z));
        for _ in 0..12 {
            game.advance_express_dashes(0.05);
            if !game.is_express_dashing(owner) {
                break;
            }
        }
        for _ in 0..10 {
            game.advance_terrain_impulses(0.05);
        }
        let left = game.pushable_walls[moving].collision_footprint().unwrap();
        let right = game.pushable_walls[fixed].collision_footprint().unwrap();
        assert!(left.position.z > 3.0);
        assert!(!left.overlaps(right));
        assert_eq!(right.position.z, 3.9);
        assert!(game.events.iter().any(|event| matches!(
            event,
            crate::SimEvent::TerrainImpulse(TerrainImpulseTransition::Blocked, _)
        )));
    }

    #[test]
    fn dash_shove_stops_before_a_living_player() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(0.0, 1.0, 4.3);
        let owner = game.hero.instance;
        let wall = game.add_pushable_wall(wall(3.0), 0.2).unwrap();
        assert!(game.start_express_dash(owner, Vec3::Z));
        for _ in 0..12 {
            game.advance_express_dashes(0.05);
            if !game.is_express_dashing(owner) {
                break;
            }
        }
        for _ in 0..10 {
            game.advance_terrain_impulses(0.05);
        }
        assert!(
            !game.pushable_walls[wall]
                .collision_footprint()
                .unwrap()
                .overlaps(game.enemy.collision_footprint().unwrap())
        );
        assert!(game.pushable_walls[wall].bounds.center[2] < 3.8);
    }

    #[test]
    fn dash_shove_moves_an_opponents_screen_but_not_a_locked_gate() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(0.0, 1.0, 6.0);
        let screen = game
            .deploy_folding_screen(game.enemy.instance, Vec3::new(0.0, 0.0, 3.0))
            .unwrap();
        game.advance_folding_screens(0.4);
        game.enemy.position = Vec3::new(10.0, 1.0, 10.0);
        let owner = game.hero.instance;
        assert!(game.start_express_dash(owner, Vec3::Z));
        for _ in 0..12 {
            game.advance_express_dashes(0.05);
            if !game.is_express_dashing(owner) {
                break;
            }
        }
        game.advance_terrain_impulses(0.05);
        assert_eq!(
            game.recall_folding_screen(game.enemy.instance),
            crate::ScreenRecall::Contested
        );
        for _ in 0..10 {
            game.advance_terrain_impulses(0.05);
        }
        assert!(
            game.pushable_walls
                .iter()
                .find(|wall| wall.id() == screen)
                .unwrap()
                .bounds
                .center[2]
                > 3.0
        );

        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let gate = game.add_pushable_wall(wall(3.0), 0.2).unwrap();
        game.pushable_walls[gate].gate_phase = GatePhase::Cooldown { remaining: 30.0 };
        assert!(game.start_express_dash(game.hero.instance, Vec3::Z));
        for _ in 0..12 {
            game.advance_express_dashes(0.05);
            if !game.is_express_dashing(game.hero.instance) {
                break;
            }
        }
        for _ in 0..10 {
            game.advance_terrain_impulses(0.05);
        }
        assert_eq!(game.pushable_walls[gate].bounds.center[2], 3.0);
    }

    #[test]
    fn dash_shove_respects_a_gate_rail_and_can_latch_it_open() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let gate = game.add_one_way_wall(wall(3.0), 0.2, Vec3::Z, 0.3).unwrap();
        let owner = game.hero.instance;
        assert!(game.start_express_dash(owner, Vec3::Z));
        for _ in 0..12 {
            game.advance_express_dashes(0.05);
            if !game.is_express_dashing(owner) {
                break;
            }
        }
        for _ in 0..10 {
            game.advance_terrain_impulses(0.05);
        }
        assert!(game.pushable_walls[gate].is_latched());
        assert!((game.pushable_walls[gate].bounds.center[2] - 3.3).abs() < 0.001);
        assert!(game.events.iter().any(|event| matches!(
            event,
            crate::SimEvent::TerrainImpulse(TerrainImpulseTransition::Completed, _)
        )));
        assert!(!game.events.iter().any(|event| matches!(
            event,
            crate::SimEvent::TerrainImpulse(TerrainImpulseTransition::Cancelled, _)
        )));

        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 6.0);
        let gate = game.add_one_way_wall(wall(3.0), 0.2, Vec3::Z, 0.3).unwrap();
        let owner = game.hero.instance;
        assert!(game.start_express_dash(owner, -Vec3::Z));
        for _ in 0..12 {
            game.advance_express_dashes(0.05);
            if !game.is_express_dashing(owner) {
                break;
            }
        }
        for _ in 0..10 {
            game.advance_terrain_impulses(0.05);
        }
        assert_eq!(game.pushable_walls[gate].bounds.center[2], 3.0);
    }

    #[test]
    fn shove_is_cancelled_if_the_target_folds_before_it_moves() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        game.enemy.position = Vec3::new(0.0, 1.0, 6.0);
        let enemy = game.enemy.instance;
        game.deploy_folding_screen(enemy, Vec3::new(0.0, 0.0, 3.0))
            .unwrap();
        game.advance_folding_screens(0.4);
        game.enemy.position = Vec3::new(10.0, 1.0, 10.0);
        let owner = game.hero.instance;
        assert!(game.start_express_dash(owner, Vec3::Z));
        for _ in 0..12 {
            game.advance_express_dashes(0.05);
            if !game.is_express_dashing(owner) {
                break;
            }
        }
        assert_eq!(
            game.recall_folding_screen(enemy),
            crate::ScreenRecall::Folded
        );
        game.advance_terrain_impulses(0.05);
        assert!(game.events.iter().any(|event| matches!(
            event,
            crate::SimEvent::TerrainImpulse(TerrainImpulseTransition::Cancelled, _)
        )));
    }

    #[test]
    fn shared_impulse_preserves_source_and_cannot_reverse_a_gate() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Sable, 0);
        game.hero.position = Vec3::new(0.0, 1.0, 0.0);
        let index = game.add_one_way_wall(wall(3.0), 0.2, Vec3::Z, 2.0).unwrap();
        let id = game.pushable_walls[index].id();
        assert!(!game.request_movable_impulse(
            id,
            -Vec3::Z,
            Some(crate::Team::Tide),
            TerrainImpulseSource::Ability(crate::AbilityId::PipParcelPost),
            1.2
        ));
        assert!(game.request_movable_impulse(
            id,
            Vec3::Z,
            Some(crate::Team::Tide),
            TerrainImpulseSource::Ability(crate::AbilityId::PipParcelPost),
            1.2
        ));
        for _ in 0..10 {
            game.advance_terrain_impulses(0.05);
        }
        assert!(game.pushable_walls[index].bounds.center[2] > 4.0);
        assert!(game.events.iter().any(|event| matches!(
            event,
            crate::SimEvent::TerrainImpulse(
                TerrainImpulseTransition::Completed,
                TerrainImpulseSource::Ability(crate::AbilityId::PipParcelPost)
            )
        )));
    }
}
