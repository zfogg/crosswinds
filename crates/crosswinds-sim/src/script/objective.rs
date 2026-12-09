use glam::{Quat, Vec2, Vec3, Vec3Swizzles};

use super::AimPose;
use crate::{
    AbilityId, CombatBody, Combatant, HeroInstanceId, HeroState, MATCH_TICK_SECONDS, MatchCommand,
    MatchOutcome, MatchState, Navigator, Player, SimEvent, Terrain,
};

pub trait ObjectiveView {
    fn face(&mut self, direction: Vec3);
    fn heading(&self) -> Quat;
    fn aim_pose(&self, map: &Terrain, position: Vec3, bridge: bool) -> AimPose;
    fn orbiting(&self) -> bool;
}

pub trait ObjectiveInput {
    fn movement(&mut self, movement: Vec3);
    fn facing(&mut self, facing: Vec3);
    fn command(&mut self, command: MatchCommand);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Goal {
    Navigate(Vec2),
    Engage(Target),
    Death,
    Respawn,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Bot,
    Minion,
    Tower,
}

pub struct Objective {
    pub actor: HeroInstanceId,
    pub goal: Goal,
    started_at: f32,
    deadline: f32,
    navigation: Navigator,
    navigation_sample: Option<(Vec3, Vec3)>,
    next_navigation_check: f32,
    blocked_since: Option<f32>,
    pursuit: Option<Vec2>,
    next_pursuit_check: f32,
}

impl Objective {
    pub fn defer(&mut self, seconds: f32) {
        self.started_at += seconds;
        self.deadline += seconds;
        self.next_navigation_check += seconds;
        self.next_pursuit_check += seconds;
        if let Some(blocked) = &mut self.blocked_since {
            *blocked += seconds;
        }
    }

    pub fn replanning(&self) -> bool {
        self.blocked_since.is_some()
    }

    pub fn activity(&self) -> Option<String> {
        match self.goal {
            Goal::Navigate(point) => {
                let state = if self.blocked_since.is_some() {
                    "Replanning"
                } else {
                    "Navigating"
                };
                Some(format!("{state} to x={:.1} y={:.1}", point.x, point.y))
            }
            _ => None,
        }
    }

    pub fn new(goal: Goal, game: &MatchState, hero: &HeroState) -> Self {
        let timeout = match goal {
            Goal::Navigate(point) => 45.0 + point.distance(hero.position.xz()) / 3.0,
            _ => 80.0,
        };
        Self {
            actor: hero.instance,
            goal,
            started_at: game.time,
            deadline: game.time + timeout,
            navigation: Navigator::default(),
            navigation_sample: None,
            next_navigation_check: game.time,
            blocked_since: None,
            pursuit: None,
            next_pursuit_check: game.time,
        }
    }
}

impl Objective {
    pub fn advance(
        &mut self,
        game: &MatchState,
        input: &mut impl ObjectiveInput,
        look: &mut impl ObjectiveView,
        face_route: bool,
    ) -> Result<bool, &'static str> {
        if game.outcome != MatchOutcome::InProgress {
            return Err("match ended before the objective completed");
        }
        if game.time > self.deadline {
            return Err("timed out");
        }
        let hero = game
            .hero_instance(self.actor)
            .ok_or("the selected player left the match")?;
        match self.goal {
            Goal::Death => Ok(!hero.is_alive()),
            Goal::Respawn => Ok(hero.is_alive()),
            _ if !hero.is_alive() => Err("player died before the objective completed"),
            Goal::Navigate(point) => {
                let offset = Vec3::new(point.x, 0.0, point.y) - hero.position.with_y(0.0);
                if offset.length_squared() <= 0.45_f32.powi(2) {
                    return Ok(true);
                }
                let heading = self.navigate(point, game)?;
                let facing = if face_route { heading } else { Vec3::ZERO };
                steer(input, look, heading, facing);
                Ok(false)
            }
            Goal::Engage(target) => self.engage(target, game, input, look),
        }
    }

    fn navigate(&mut self, point: Vec2, game: &MatchState) -> Result<Vec3, &'static str> {
        let map = game.terrain();
        let position = game
            .hero_instance(self.actor)
            .ok_or("the selected player left the match")?
            .position;
        let bridge = game.shortcut_active();
        let mut heading = self
            .navigation
            .walking_heading(map, position, point, bridge);
        if game.time >= self.next_navigation_check {
            self.next_navigation_check = game.time + 0.6;
            let mut waypoint = position + heading;
            let blocked = heading.with_y(0.0).length_squared() < 0.0001
                || self
                    .navigation_sample
                    .is_some_and(|(old_position, old_waypoint)| {
                        if old_waypoint.distance_squared(waypoint) > 0.5_f32.powi(2) {
                            return false;
                        }
                        let travel = (position - old_position).with_y(0.0);
                        let intended = (waypoint - old_position).with_y(0.0).normalize_or_zero();
                        travel.dot(intended) < 0.25 || travel.cross(intended).length() > 1.25
                    });
            if blocked && self.navigation_sample.is_some() {
                let since = *self.blocked_since.get_or_insert(game.time);
                if game.time - since > 8.0 {
                    return Err("no progress after replanning the route");
                }
                self.navigation.replan_walking(map, position, bridge);
                heading = self
                    .navigation
                    .walking_heading(map, position, point, bridge);
                waypoint = position + heading;
            } else if !blocked {
                self.blocked_since = None;
            }
            self.navigation_sample = Some((position, waypoint));
        }
        Ok(heading)
    }

    fn engage(
        &mut self,
        target: Target,
        game: &MatchState,
        input: &mut impl ObjectiveInput,
        look: &mut impl ObjectiveView,
    ) -> Result<bool, &'static str> {
        let hero = game
            .hero_instance(self.actor)
            .ok_or("the selected player left the match")?;
        if game.time > self.started_at
            && game.events.iter().any(|event| {
                let SimEvent::Death(death) = event else {
                    return false;
                };
                let matches = match (target, death.victim) {
                    (Target::Bot, Combatant::Hero { team, .. })
                    | (Target::Minion, Combatant::Minion { team, .. })
                    | (Target::Tower, Combatant::Tower { team, .. }) => team != hero.team,
                    _ => false,
                };
                matches && death.killer == hero.combatant()
            })
        {
            return Ok(true);
        }
        let position = hero.position;
        let terrain = game.terrain();
        let visible = |point: Vec3| {
            terrain
                .sphere_cast_in_match(
                    position.to_array(),
                    point.to_array(),
                    0.12,
                    game.shortcut_active(),
                )
                .is_none()
        };
        let nearest = |a: Vec3, b: Vec3| {
            position
                .distance_squared(a)
                .total_cmp(&position.distance_squared(b))
        };
        let target_position = match target {
            Target::Bot => game
                .heroes()
                .filter(|enemy| enemy.team != hero.team && enemy.is_alive())
                .min_by(|a, b| nearest(a.position, b.position))
                .map(|enemy| {
                    let velocity =
                        (enemy.position - enemy.previous_position()) / MATCH_TICK_SECONDS;
                    (enemy.position, velocity)
                }),
            Target::Minion => game
                .minions()
                .iter()
                .filter(|unit| {
                    unit.team != hero.team
                        && unit.is_alive()
                        && (unit.position.y - position.y).abs() < 2.0
                })
                .min_by(|a, b| {
                    let in_sight = |point: Vec3| {
                        position.distance_squared(point) < 25.0_f32.powi(2) && visible(point)
                    };
                    in_sight(b.position)
                        .cmp(&in_sight(a.position))
                        .then_with(|| nearest(a.position, b.position))
                })
                .map(|unit| {
                    (
                        unit.position,
                        (unit.position - unit.previous_position()) / MATCH_TICK_SECONDS,
                    )
                }),
            Target::Tower => game
                .towers()
                .iter()
                .filter(|tower| {
                    tower.team != hero.team
                        && tower.is_alive()
                        && (tower.position.y - position.y).abs() < 2.0
                })
                .min_by(|a, b| nearest(a.position, b.position))
                .map(|tower| (tower.position, Vec3::ZERO)),
        };
        let Some((target_position, velocity)) = target_position else {
            input.movement(Vec3::ZERO);
            return Ok(false);
        };
        let offset = target_position - position;
        // Lead moving targets through the attack windup and projectile flight.
        let distance = offset.length();
        let lead = hero.definition.attack_windup + distance / 30.0;
        let aim = target_position + velocity.clamp_length_max(15.0) * lead;
        let clear = visible(target_position);
        let attack_range =
            hero.definition.attack_range * if target == Target::Bot { 0.55 } else { 0.84 };
        let movement = if distance > attack_range || !clear {
            if game.time >= self.next_pursuit_check {
                self.next_pursuit_check = game.time + 0.6;
                let destination = target_position.xz();
                if self
                    .pursuit
                    .is_none_or(|previous| previous.distance_squared(destination) > 2.0_f32.powi(2))
                {
                    self.pursuit = Some(destination);
                }
            }
            self.navigate(self.pursuit.unwrap_or(target_position.xz()), game)?
        } else {
            self.blocked_since = None;
            Vec3::ZERO
        };
        let camera = look.aim_pose(game.terrain(), position, game.shortcut_active());
        let direction = (aim - camera.translation).normalize_or_zero();
        steer(input, look, movement, direction);
        if clear
            && distance < hero.definition.attack_range * 0.97
            && !look.orbiting()
            && camera.forward().dot(direction) > 0.999
        {
            input.command(MatchCommand::AimAt {
                point: aim.to_array(),
            });
            if hero
                .definition
                .abilities
                .iter()
                .any(|ability| ability.id == AbilityId::SablePiercingShot)
            {
                input.command(MatchCommand::Cast {
                    ability: AbilityId::SablePiercingShot,
                });
            }
            input.command(MatchCommand::BasicAttack);
        }
        Ok(false)
    }
}

fn steer(
    input: &mut impl ObjectiveInput,
    look: &mut impl ObjectiveView,
    movement: Vec3,
    facing: Vec3,
) {
    input.movement(movement.with_y(0.0));
    if facing.with_y(0.0).length_squared() > 0.0001 {
        look.face(facing);
        input.facing(look.heading() * Vec3::NEG_Z);
    }
}
