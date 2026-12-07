use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::{
    AbilityId, AttackWindup, CAMPAIGN_TEAM_SIZE, CombatBody, HeroInstanceId, MATCH_TICK_SECONDS,
    MatchOutcome, MatchState, SimEvent,
};

pub(super) const PLAYER_SPEED: f32 = 7.2;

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
        self.recent_actions.clear();
        self.remember_positions();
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
        self.tick_simulation(MATCH_TICK_SECONDS);
        for command in deferred {
            self.apply_command(command);
        }
    }

    /// Advance the authoritative round, once per server tick. The host associates commands with seats.
    pub fn step_campaign(
        &mut self,
        commands: impl IntoIterator<Item = (HeroInstanceId, MatchCommand)>,
    ) -> Vec<(HeroInstanceId, MatchCommand, bool)> {
        self.recent_actions.clear();
        self.remember_positions();
        let mut moved = [false; CAMPAIGN_TEAM_SIZE * 2];
        let mut deferred = Vec::new();
        for (id, command) in commands {
            if let Some(moved) = moved.get_mut(usize::from(id.0)) {
                match command {
                    MatchCommand::Move { .. } if !*moved => {
                        *moved = self.apply_hero_command(
                            id,
                            command,
                            PLAYER_SPEED * MATCH_TICK_SECONDS,
                            false,
                        );
                    }
                    MatchCommand::Move { .. } | MatchCommand::Rematch => {}
                    _ => deferred.push((id, command)),
                }
            }
        }
        self.tick_simulation(MATCH_TICK_SECONDS);
        let mut aim_valid = [true; CAMPAIGN_TEAM_SIZE * 2];
        deferred
            .into_iter()
            .map(|(id, command)| {
                let valid = &mut aim_valid[usize::from(id.0)];
                let needs_aim = matches!(
                    command,
                    MatchCommand::BasicAttack | MatchCommand::Cast { .. }
                );
                let accepted = (!needs_aim || *valid)
                    && self.apply_hero_command(
                        id,
                        command,
                        PLAYER_SPEED * MATCH_TICK_SECONDS,
                        false,
                    );
                if matches!(
                    command,
                    MatchCommand::Aim { .. } | MatchCommand::AimAt { .. }
                ) {
                    *valid = accepted;
                }
                (id, command, accepted)
            })
            .collect()
    }

    pub fn apply_command(&mut self, command: MatchCommand) -> bool {
        if command == MatchCommand::Rematch {
            *self = if self.arena.is_some() && self.map.arena_site().is_some() {
                let mut game = Self::arena_practice(self.hero.definition.id);
                if self.barge.is_none() {
                    game.disable_arena_barge();
                }
                game
            } else {
                Self::on_map(self.hero.definition.id, self.map)
            };
            return true;
        }
        self.apply_hero_command(
            self.hero.instance,
            command,
            PLAYER_SPEED * MATCH_TICK_SECONDS,
            false,
        )
    }

    pub fn attack(&mut self) -> bool {
        self.apply_command(MatchCommand::BasicAttack)
    }

    pub(super) fn apply_hero_command(
        &mut self,
        id: HeroInstanceId,
        command: MatchCommand,
        max_step: f32,
        bot: bool,
    ) -> bool {
        let applied = self.apply_hero_command_inner(id, command, max_step, bot);
        if applied {
            self.recent_actions.push((id, command));
        }
        applied
    }

    pub fn recent_actions(&self) -> &[(HeroInstanceId, MatchCommand)] {
        &self.recent_actions
    }

    fn apply_hero_command_inner(
        &mut self,
        id: HeroInstanceId,
        command: MatchCommand,
        max_step: f32,
        bot: bool,
    ) -> bool {
        if self.outcome != MatchOutcome::InProgress {
            return false;
        }
        let map = self.map;
        let bridge_open = self.anchor.is_open();
        let Some(hero) = self.hero_instance_mut(id) else {
            return false;
        };
        match command {
            MatchCommand::Move { direction } => {
                if !hero.is_alive() {
                    return false;
                }
                let offset = Vec3::from_array(direction);
                if !offset.is_finite() || offset.with_y(0.0) == Vec3::ZERO {
                    return false;
                }
                let limit = max_step * hero.speed_multiplier();
                if !bot {
                    hero.position = map.predict_hero_movement(
                        hero.position,
                        offset,
                        max_step / PLAYER_SPEED,
                        hero.speed_multiplier(),
                        bridge_open,
                    );
                } else {
                    // Respect the remaining distance to the bot's waypoint.
                    hero.position = map.move_capsule(
                        hero.position,
                        offset.clamp_length_max(limit),
                        true,
                        bridge_open,
                    );
                }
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
                hero.aim_direction = direction;
                hero.aim_position = None;
                true
            }
            MatchCommand::AimAt { point } => {
                let position = Vec3::from_array(point);
                let Some(direction) = (position - hero.position).try_normalize() else {
                    return false;
                };
                hero.aim_direction = direction;
                hero.aim_position = Some(position);
                true
            }
            MatchCommand::BasicAttack => {
                if !AttackWindup::begin(hero) {
                    return false;
                }
                let event = SimEvent::AttackStarted {
                    source: hero.combatant(),
                    position: hero.position,
                };
                self.events.push(event);
                true
            }
            MatchCommand::Cast { ability } => self.cast_for(id, ability),
            MatchCommand::RankUp { ability } => self.rank_up_for(id, ability),
            MatchCommand::Rematch => false,
        }
    }
}
