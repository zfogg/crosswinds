use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::{
    AbilityId, AttackWindup, CombatBody, MATCH_TICK_SECONDS, MatchOutcome, MatchState, SimEvent,
    Team,
};

const PLAYER_SPEED: f32 = 7.2;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
pub enum MatchCommand {
    Move { direction: [f32; 3] },
    Face { direction: [f32; 3] },
    Aim { direction: [f32; 3] },
    AimAt { point: [f32; 3] },
    BasicAttack,
    Cast { ability: AbilityId },
    RankUp { ability: AbilityId },
    Rematch,
}

impl MatchState {
    /// Applies movement for the current tick, then queues attacks and casts for the next tick.
    /// The tick and the input phase both leave events available for presentation or replication.
    /// A batch can move the hero once. A rematch starts a fresh round and ends the batch.
    pub fn step(&mut self, commands: impl IntoIterator<Item = MatchCommand>) {
        let player_start = self.hero.position;
        let mut deferred = Vec::new();
        let mut moved = false;
        for command in commands {
            match command {
                MatchCommand::Move { .. } if moved => {}
                MatchCommand::Move { .. } => moved = self.apply_command(command),
                MatchCommand::Rematch => {
                    deferred.push(command);
                    break;
                }
                _ => deferred.push(command),
            }
        }
        self.tick_from(MATCH_TICK_SECONDS, player_start);
        for command in deferred {
            self.apply_command(command);
        }
    }

    pub fn apply_command(&mut self, command: MatchCommand) -> bool {
        if command == MatchCommand::Rematch {
            *self = Self::on_map(self.hero.definition.id, self.map);
            return true;
        }
        self.apply_hero_command(self.hero.team, command, PLAYER_SPEED * MATCH_TICK_SECONDS)
    }

    pub fn attack(&mut self) -> bool {
        self.apply_command(MatchCommand::BasicAttack)
    }

    pub(super) fn apply_hero_command(
        &mut self,
        team: Team,
        command: MatchCommand,
        max_step: f32,
    ) -> bool {
        if self.outcome != MatchOutcome::InProgress {
            return false;
        }
        let is_player = self.hero.team == team;
        let (hero, aimed, pending) = if is_player {
            (
                &mut self.hero,
                &mut self.aim_direction,
                &mut self.pending_attack,
            )
        } else {
            (
                &mut self.enemy,
                &mut self.bot_aim_direction,
                &mut self.bot_attack,
            )
        };
        match command {
            MatchCommand::Move { direction } => {
                if !hero.is_alive() {
                    return false;
                }
                let offset = Vec3::from_array(direction);
                let limit = max_step * hero.speed_multiplier();
                let step = if is_player {
                    let Some(heading) = offset.with_y(0.0).try_normalize() else {
                        return false;
                    };
                    heading * limit
                } else {
                    // Respect the remaining distance to the bot's waypoint.
                    offset.clamp_length_max(limit)
                };
                hero.position =
                    self.map
                        .move_capsule(hero.position, step, true, self.anchor.is_open());
                true
            }
            MatchCommand::Face { direction } => {
                hero.face(Vec3::from_array(direction));
                true
            }
            MatchCommand::Aim { direction } => {
                let Some(direction) = Vec3::from_array(direction).try_normalize() else {
                    return false;
                };
                *aimed = direction;
                if is_player {
                    self.aim_position = None;
                }
                true
            }
            MatchCommand::AimAt { point } => {
                let position = Vec3::from_array(point);
                let Some(direction) = (position - hero.position).try_normalize() else {
                    return false;
                };
                *aimed = direction;
                if is_player {
                    self.aim_position = Some(position);
                }
                true
            }
            MatchCommand::BasicAttack => {
                if (is_player && self.ability_action.is_some())
                    || !AttackWindup::begin(hero, pending, *aimed)
                {
                    return false;
                }
                self.events.push(SimEvent::AttackStarted {
                    source: hero.combatant(),
                    position: hero.position,
                });
                true
            }
            MatchCommand::Cast { ability } if is_player => self.cast(ability),
            MatchCommand::RankUp { ability } if is_player => self.rank_up(ability),
            MatchCommand::Cast { .. } | MatchCommand::RankUp { .. } | MatchCommand::Rematch => {
                false
            }
        }
    }
}
