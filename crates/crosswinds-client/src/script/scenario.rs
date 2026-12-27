use bevy::prelude::*;
use crosswinds_sim::{
    CombatBody, MATCH_TICK_SECONDS, MatchCommand, MatchState,
    script::{AimPose, ObjectiveInput, ObjectiveView},
};

use crate::{Game, PlayerInput, shoulder::ShoulderLook};

use super::{ScriptInput, ScriptSeats};
pub(super) use crosswinds_sim::script::{Goal, Objective, Target};

impl ObjectiveInput for PlayerInput {
    fn movement(&mut self, movement: Vec3) {
        self.movement = movement;
    }
    fn facing(&mut self, facing: Vec3) {
        self.facing = facing;
    }
    fn command(&mut self, command: MatchCommand) {
        self.pending.push(command);
    }
}

impl ObjectiveView for ShoulderLook {
    fn face(&mut self, direction: Vec3) {
        self.face_script_direction(direction);
    }
    fn heading(&self) -> Quat {
        self.heading()
    }
    fn aim_pose(&self, map: &crosswinds_sim::Terrain, position: Vec3, bridge: bool) -> AimPose {
        let camera = self.aim_camera(map, position, bridge);
        AimPose {
            translation: camera.translation,
            rotation: camera.rotation,
        }
    }
    fn orbiting(&self) -> bool {
        self.orbiting()
    }
}

pub(super) fn drive_objective(
    mut file: ResMut<ScriptInput>,
    mut console: Option<ResMut<super::console::Interactive>>,
    game: Res<Game>,
    mut input: ResMut<PlayerInput>,
    mut look: ResMut<ShoulderLook>,
    mut seats: ResMut<ScriptSeats>,
) {
    seats.background = None;
    if let Some(console) = &mut console {
        drive(
            &mut console.runner,
            &game.0,
            &mut input,
            &mut look,
            &mut seats,
        );
    }
    drive(&mut file, &game.0, &mut input, &mut look, &mut seats);
}

fn drive(
    script: &mut ScriptInput,
    game: &MatchState,
    input: &mut PlayerInput,
    look: &mut ShoulderLook,
    seats: &mut ScriptSeats,
) {
    if script.suspended_at.is_some() {
        return;
    }
    // Death completes an explicit death wait and interrupts concurrent walking.
    if let Some(wait) = script.objective.as_ref()
        && matches!(wait.goal, Goal::Death)
        && game
            .hero_instance(wait.actor)
            .is_some_and(|hero| !hero.is_alive())
        && script
            .navigation
            .as_ref()
            .is_some_and(|route| route.actor == wait.actor)
    {
        script.navigation = None;
        input.movement = Vec3::ZERO;
    }
    let face_route = script.wait_for_navigation;
    let result = advance_objective(&mut script.objective, game, input, look, true).and_then(|()| {
        advance_navigation(&mut script.navigation, game, input, look, seats, face_route)
    });
    if let Err(reason) = result {
        script.objective = None;
        script.navigation = None;
        script.fail(game.time, reason);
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
) -> Result<(), String> {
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
) -> Result<(), String> {
    let Some(objective) = slot else { return Ok(()) };
    let hero = game
        .hero_instance(objective.actor)
        .ok_or_else(|| format!("player {:?} is no longer in the match", objective.actor))?;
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
            return Err(format!(
                "{:?} near x={:.1} y={:.1}: {reason}",
                objective.goal, hero.position.x, hero.position.z
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::{Script, headless};
    use crosswinds_sim::{CombatBody, HeroId};

    fn exercise(source: &str) -> MatchState {
        headless::run(
            Script::parse(source, false).unwrap(),
            crate::RandomSeedConfig::default(),
        )
        .unwrap()
    }

    fn example(name: &str) -> MatchState {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../share/scripts/examples");
        exercise(&std::fs::read_to_string(format!("{folder}/{name}.crosswinds-script")).unwrap())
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
            replanned |= objective.replanning();
            game.step([MatchCommand::Move {
                direction: input.movement.to_array(),
            }]);
        }
        panic!("navigation did not arrive at {goal:?}");
    }

    #[test]
    fn extended_combat_reaches_death_and_returns_to_the_lane() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../share/scripts/examples");
        let mut source =
            std::fs::read_to_string(format!("{folder}/kill-minions.crosswinds-script")).unwrap();
        source.push_str("\nnavigate: x=109.422 y=32.326\nnavigate: x=157 y=56 async\nwait for: death\nwait: player=self: alive timeout=80\nnavigate: x=-161.256 y=-58.189\n");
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
