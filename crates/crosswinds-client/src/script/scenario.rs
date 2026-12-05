use bevy::prelude::*;
use crosswinds_sim::{
    AbilityId, CombatBody, Combatant, HeroInstanceId, HeroState, MATCH_TICK_SECONDS, MatchCommand,
    MatchOutcome, MatchState, Navigator, SimEvent, Terrain,
};

use crate::{Game, PlayerInput, shoulder::ShoulderLook};

use super::{ScriptInput, ScriptSeats};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Goal {
    Navigate(Vec2),
    Engage(Target),
    Death,
    Respawn,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Target {
    Bot,
    Minion,
    Tower,
}

pub(super) struct Objective {
    actor: HeroInstanceId,
    goal: Goal,
    started_at: f32,
    deadline: f32,
    previous_enemy: Vec3,
    navigation: Navigator,
    navigation_sample: Option<(Vec3, Vec3)>,
    next_navigation_check: f32,
    blocked_since: Option<f32>,
    pursuit: Option<Vec2>,
    next_pursuit_check: f32,
}

impl Objective {
    pub(super) fn new(goal: Goal, game: &MatchState, hero: &HeroState) -> Self {
        let timeout = match goal {
            Goal::Navigate(point) => 45.0 + point.distance(hero.position.xz()) / 3.0,
            _ => 80.0,
        };
        Self {
            actor: hero.instance,
            goal,
            started_at: game.time,
            deadline: game.time + timeout,
            previous_enemy: game.enemy.position,
            navigation: Navigator::default(),
            navigation_sample: None,
            next_navigation_check: game.time,
            blocked_since: None,
            pursuit: None,
            next_pursuit_check: game.time,
        }
    }
}

pub(super) fn drive_objective(
    mut script: ResMut<ScriptInput>,
    game: Res<Game>,
    mut input: ResMut<PlayerInput>,
    mut look: ResMut<ShoulderLook>,
    mut seats: ResMut<ScriptSeats>,
) {
    let game = &game.0;
    let face_route = script.wait_for_navigation;
    seats.background = None;
    if advance_objective(&mut script.objective, game, &mut input, &mut look, true).is_err()
        || advance_navigation(
            &mut script.navigation,
            game,
            &mut input,
            &mut look,
            &mut seats,
            face_route,
        )
        .is_err()
    {
        script.objective = None;
        script.navigation = None;
        script.commands.clear();
        input.movement = Vec3::ZERO;
    }
}

fn advance_navigation(
    navigation: &mut Option<Objective>,
    game: &MatchState,
    input: &mut PlayerInput,
    look: &mut ShoulderLook,
    seats: &mut ScriptSeats,
    face_route: bool,
) -> Result<(), ()> {
    if let Some(actor) = navigation.as_ref().map(|objective| objective.actor)
        && actor != seats.controlled(game).instance
        && let Some(hero) = game.hero_instance(actor)
    {
        let mut other_look = seats.look_for(game, hero, look);
        other_look.settle_script_turn(MATCH_TICK_SECONDS);
        let mut other_input = PlayerInput::default();
        advance_objective(
            navigation,
            game,
            &mut other_input,
            &mut other_look,
            face_route,
        )?;
        seats.store_background(actor, other_look, other_input);
        Ok(())
    } else {
        advance_objective(navigation, game, input, look, face_route)
    }
}

fn advance_objective(
    slot: &mut Option<Objective>,
    game: &MatchState,
    input: &mut PlayerInput,
    look: &mut ShoulderLook,
    face_route: bool,
) -> Result<(), ()> {
    let Some(objective) = slot else { return Ok(()) };
    let hero = game.hero_instance(objective.actor).ok_or(())?;
    match objective.advance(game, input, look, face_route) {
        Ok(false) => {}
        Ok(true) => {
            info!(
                "Game script completed {:?} at {:.1}s, position {:.1}, {:.1}, health {:.0}",
                objective.goal, game.time, hero.position.x, hero.position.z, hero.health
            );
            *slot = None;
            input.movement = Vec3::ZERO;
        }
        Err(reason) => {
            error!(
                "Game script failed {:?} at {:.1}s near {:.1}, {:.1}: {reason}",
                objective.goal, game.time, hero.position.x, hero.position.z
            );
            return Err(());
        }
    }
    Ok(())
}

impl Objective {
    fn advance(
        &mut self,
        game: &MatchState,
        input: &mut PlayerInput,
        look: &mut ShoulderLook,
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
        let map = Terrain::gale_reach();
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
                debug!("Game script replanned navigation toward {point:?}");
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
        input: &mut PlayerInput,
        look: &mut ShoulderLook,
    ) -> Result<bool, &'static str> {
        let hero = game
            .hero_instance(self.actor)
            .ok_or("the selected player left the match")?;
        if game.time > self.started_at
            && let Some(death) = game.events.iter().find_map(|event| {
                let SimEvent::Death(death) = event else {
                    return None;
                };
                let matches_goal = match (target, death.victim) {
                    (Target::Bot, Combatant::Hero { team, .. })
                    | (Target::Minion, Combatant::Minion { team, .. })
                    | (Target::Tower, Combatant::Tower { team, .. }) => team != hero.team,
                    _ => false,
                };
                (matches_goal && death.killer == hero.combatant()).then_some(death)
            })
        {
            info!("Game script defeated {:?}", death.victim);
            return Ok(true);
        }
        let position = hero.position;
        let terrain = Terrain::gale_reach();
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
        let enemy_velocity = (game.enemy.position - self.previous_enemy) / MATCH_TICK_SECONDS;
        self.previous_enemy = game.enemy.position;
        let target_position = match target {
            Target::Bot => game
                .enemy
                .is_alive()
                .then_some((game.enemy.position, enemy_velocity)),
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
            input.movement = Vec3::ZERO;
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
        let camera = look.aim_camera(position, game.shortcut_active());
        let direction = (aim - camera.translation).normalize_or_zero();
        steer(input, look, movement, direction);
        if clear
            && distance < hero.definition.attack_range * 0.97
            && !look.orbiting()
            && camera.forward().dot(direction) > 0.999
        {
            input.pending.push(MatchCommand::AimAt {
                point: aim.to_array(),
            });
            if hero
                .definition
                .abilities
                .iter()
                .any(|ability| ability.id == AbilityId::SablePiercingShot)
            {
                input.pending.push(MatchCommand::Cast {
                    ability: AbilityId::SablePiercingShot,
                });
            }
            input.pending.push(MatchCommand::BasicAttack);
        }
        Ok(false)
    }
}

fn steer(input: &mut PlayerInput, look: &mut ShoulderLook, movement: Vec3, facing: Vec3) {
    input.movement = movement.with_y(0.0);
    if facing.with_y(0.0).length_squared() > 0.0001 {
        look.face_script_direction(facing);
        input.facing = look.heading() * Vec3::NEG_Z;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::{Instruction, Script};
    use crosswinds_sim::HeroId;

    fn exercise(source: &str) -> MatchState {
        let mut game = MatchState::new(HeroId::Sable);
        let mut look = ShoulderLook::for_spawn(game.hero.facing.to_array());
        let script = Script::parse(source, false).unwrap();
        for instruction in script.0 {
            let goal = match instruction {
                Instruction::Navigate { point, .. } => Goal::Navigate(point),
                Instruction::Objective(goal) => goal,
                _ => continue,
            };
            let mut objective = Objective::new(goal, &game, &game.hero);
            loop {
                look.step_script_turn(MATCH_TICK_SECONDS);
                let mut input = PlayerInput::default();
                match objective.advance(&game, &mut input, &mut look, true) {
                    Ok(true) => {
                        println!(
                            "{goal:?} at {:.2}s, hero at {:?} with {} HP",
                            game.time, game.hero.position, game.hero.health
                        );
                        break;
                    }
                    Ok(false) => {}
                    Err(err) => panic!(
                        "{goal:?} at {:.2}s, hero at {:?} with {} HP, bot at {:?} with {} HP: {err}",
                        game.time,
                        game.hero.position,
                        game.hero.health,
                        game.enemy.position,
                        game.enemy.health
                    ),
                }
                game.step(
                    [
                        MatchCommand::Move {
                            direction: input.movement.to_array(),
                        },
                        MatchCommand::Face {
                            direction: input.facing.to_array(),
                        },
                    ]
                    .into_iter()
                    .chain(input.pending),
                );
            }
        }
        game
    }

    fn example(name: &str) -> MatchState {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../share/scripts/examples");
        exercise(&std::fs::read_to_string(format!("{folder}/{name}.script")).unwrap())
    }

    #[test]
    fn walks_stormway_and_high_road() {
        let game = example("walk");
        assert!(game.hero.position.z < -220.0);
    }

    #[test]
    fn kills_the_bot_without_dying() {
        let game = example("bot-combat");
        assert!(game.hero.is_alive());
        assert!(!game.enemy.is_alive());
    }

    #[test]
    fn kills_minions_and_the_outer_tower() {
        let game = example("kill-minions");
        assert!(game.hero.stats.minion_kills > 0);
        assert!(
            game.towers()
                .iter()
                .any(|tower| tower.team != game.hero.team && !tower.is_alive())
        );
    }

    #[test]
    fn navigation_recovers_after_a_sideways_displacement() {
        let mut game = MatchState::new(HeroId::Sable);
        let goal = Vec2::new(-161.256, -58.189);
        let mut objective = Objective::new(Goal::Navigate(goal), &game, &game.hero);
        let mut look = ShoulderLook::for_spawn(game.hero.facing.to_array());
        let mut replanned = false;
        for tick in 0..1100 {
            if tick == 25 {
                game.hero.position.z -= 4.0;
            }
            let mut input = PlayerInput::default();
            look.step_script_turn(MATCH_TICK_SECONDS);
            if objective
                .advance(&game, &mut input, &mut look, true)
                .unwrap()
            {
                assert!(replanned);
                assert!(game.hero.position.xz().distance(goal) <= 0.45);
                return;
            }
            replanned |= objective.blocked_since.is_some();
            game.step([MatchCommand::Move {
                direction: input.movement.to_array(),
            }]);
        }
        panic!("navigation did not arrive at {goal:?}");
    }

    #[test]
    fn extended_combat_reaches_death_and_returns_to_the_lane() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../share/scripts/examples");
        let mut source = std::fs::read_to_string(format!("{folder}/kill-minions.script")).unwrap();
        source.push_str("\nnavigate: x=109.422 y=32.326\nnavigate: x=157 y=56\nwait for: death\nwait for: respawn\nnavigate: x=-161.256 y=-58.189\n");
        let game = exercise(&source);
        assert!(game.hero.is_alive());
        assert!(
            game.hero
                .position
                .xz()
                .distance(Vec2::new(-161.256, -58.189))
                <= 0.45
        );
    }
}
