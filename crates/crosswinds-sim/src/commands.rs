use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::{
    AbilityId, CAMPAIGN_TEAM_SIZE, ChannelInterrupt, CombatBody, CrowdControllable, HeroInstanceId,
    ItemId, MATCH_TICK_SECONDS, MatchOutcome, MatchState, Player, RelicId, SimEvent,
    bodies::player::AttackWindup,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindupClock {
    pub duration: f32,
    pub remaining: f32,
}

impl WindupClock {
    pub fn new(duration: f32) -> Self {
        Self {
            duration,
            remaining: duration,
        }
    }
}

/// A pending action tracks its owner's latest validated aim until it releases.
pub(crate) trait ActionWindup {
    fn update_aim(&mut self, direction: Vec3, point: Option<Vec3>);
    fn clock(&self) -> &WindupClock;
    fn clock_mut(&mut self) -> &mut WindupClock;

    fn duration(&self) -> f32 {
        self.clock().duration
    }
    fn remaining(&self, elapsed: f32) -> f32 {
        self.clock().remaining - elapsed
    }

    fn advance(&mut self, dt: f32) -> bool {
        self.clock_mut().remaining -= dt;
        self.released(0.0)
    }

    fn progress(&self, now: f32) -> f32 {
        (1.0 - self.remaining(now) / self.duration().max(f32::EPSILON)).clamp(0.0, 1.0)
    }

    fn released(&self, now: f32) -> bool {
        self.remaining(now) <= 0.0
    }
}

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
    Recall,
    BuyItem { item: ItemId },
    SellItem { slot: u8 },
    SelectRelic { relic: RelicId },
    UseRelic,
    Rematch,
}

impl MatchState {
    /// Applies movement and aim for the current tick, then queues attacks and casts for the next tick.
    /// The tick and the input phase both leave events available for presentation or replication.
    /// A batch can move the hero once. A rematch starts a fresh round and ends the batch.
    pub fn step(&mut self, commands: impl IntoIterator<Item = MatchCommand>) {
        self.events.clear();
        self.recent_actions.clear();
        self.remember_positions();
        self.clear_movement_intents();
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
                MatchCommand::Aim { .. } | MatchCommand::AimAt { .. } => {
                    self.apply_command(command);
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
        self.events.clear();
        self.recent_actions.clear();
        self.remember_positions();
        self.clear_movement_intents();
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
                    MatchCommand::Aim { .. } | MatchCommand::AimAt { .. } => {
                        let accepted = self.apply_hero_command(
                            id,
                            command,
                            PLAYER_SPEED * MATCH_TICK_SECONDS,
                            false,
                        );
                        deferred.push((id, command, Some(accepted)));
                    }
                    _ => deferred.push((id, command, None)),
                }
            }
        }
        self.tick_simulation(MATCH_TICK_SECONDS);
        let mut aim_valid = [true; CAMPAIGN_TEAM_SIZE * 2];
        deferred
            .into_iter()
            .map(|(id, command, applied)| {
                let valid = &mut aim_valid[usize::from(id.0)];
                let needs_aim = matches!(
                    command,
                    MatchCommand::BasicAttack | MatchCommand::Cast { .. }
                );
                let accepted = if let Some(accepted) = applied {
                    accepted
                } else {
                    (!needs_aim || *valid)
                        && self.apply_hero_command(
                            id,
                            command,
                            PLAYER_SPEED * MATCH_TICK_SECONDS,
                            false,
                        )
                };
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

    fn clear_movement_intents(&mut self) {
        for hero in self.heroes_mut() {
            hero.movement_intent = Vec3::ZERO;
        }
    }

    pub fn rematch_with_seed(&mut self, seed: crate::RandomSeed) {
        *self = if self.arena.is_some() && self.map.arena_site().is_some() {
            Self::arena_practice_with_seed(self.hero.definition.id, seed.as_u64())
        } else {
            Self::on_match_terrain(self.hero.definition.id, self.map.clone(), seed)
        };
    }

    pub fn apply_command(&mut self, command: MatchCommand) -> bool {
        if command == MatchCommand::Rematch {
            self.rematch_with_seed(crate::RandomSeed::default_for_match());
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
        if let MatchCommand::Move { direction } = command
            && self.is_express_dashing(id)
        {
            return self
                .hero_instance(id)
                .is_some_and(|hero| hero.is_alive() && !hero.cc_mask().blocks_movement())
                && Vec3::from_array(direction)
                    .with_y(0.0)
                    .try_normalize()
                    .is_some();
        }
        let Some(hero) = self.hero_instance(id) else {
            return false;
        };
        let in_stasis = hero.in_stasis();
        let cc = hero.cc_mask();
        match command {
            MatchCommand::Move { .. } if in_stasis || cc.blocks_movement() => return false,
            MatchCommand::BasicAttack if in_stasis || cc.blocks_attacks() => return false,
            MatchCommand::Recall if in_stasis || cc.blocks_casts() => return false,
            _ => {}
        }
        if let MatchCommand::Move { direction } = command {
            let offset = Vec3::from_array(direction);
            if !offset.is_finite() {
                return false;
            }
            let offset = offset.with_y(0.0);
            let Some(heading) = offset.try_normalize() else {
                return false;
            };
            if !hero.is_alive() || hero.cover_ride.is_some() {
                return false;
            }
            let limit = max_step * hero.speed_multiplier();
            // Respect the remaining distance to the bot's waypoint.
            let step = if bot {
                offset.clamp_length_max(limit)
            } else {
                heading * limit
            };
            let interrupted = self
                .hero_instance_mut(id)
                .expect("active seat")
                .interrupt_channel(ChannelInterrupt::Moved);
            if let Some(kind) = interrupted {
                self.events.push(SimEvent::ChannelInterrupted {
                    hero: id,
                    kind,
                    reason: ChannelInterrupt::Moved,
                });
            }
            self.hero_instance_mut(id)
                .expect("active seat")
                .movement_intent = heading;
            self.walk_hero(id, step);
            return true;
        }
        if let MatchCommand::Face { direction } = command {
            self.turn_hero(id, Vec3::from_array(direction));
            return true;
        }
        let hero = self.hero_instance_mut(id).expect("active seat");
        match command {
            MatchCommand::Move { .. } => unreachable!(),
            MatchCommand::Face { .. } => unreachable!(),
            MatchCommand::Aim { direction } => {
                let Some(direction) = Vec3::from_array(direction).try_normalize() else {
                    return false;
                };
                hero.aim_direction = direction;
                hero.aim_position = None;
                if let Some(attack) = &mut hero.pending_attack {
                    attack.update_aim(direction, None);
                }
                if let Some(cast) = &mut hero.ability_action {
                    cast.update_aim(direction, None);
                }
                true
            }
            MatchCommand::AimAt { point } => {
                let position = Vec3::from_array(point);
                let Some(direction) = (position - hero.position).try_normalize() else {
                    return false;
                };
                hero.aim_direction = direction;
                hero.aim_position = Some(position);
                if let Some(attack) = &mut hero.pending_attack {
                    attack.update_aim(direction, Some(position));
                }
                if let Some(cast) = &mut hero.ability_action {
                    cast.update_aim(direction, Some(position));
                }
                true
            }
            MatchCommand::BasicAttack => {
                if !AttackWindup::begin(hero) {
                    return false;
                }
                if let Some(kind) = hero.interrupt_channel(ChannelInterrupt::AttackOrCast) {
                    self.events.push(SimEvent::ChannelInterrupted {
                        hero: id,
                        kind,
                        reason: ChannelInterrupt::AttackOrCast,
                    });
                }
                let hero = self.hero_instance_mut(id).expect("active seat");
                hero.inventory.clear_undo_window();
                hero.mark_in_combat();
                hero.attack_serial = hero.attack_serial.wrapping_add(1);
                let event = SimEvent::AttackStarted {
                    source: hero.combatant(),
                    position: hero.position,
                };
                self.events.push(event);
                true
            }
            MatchCommand::Cast { ability } => self.cast_for(id, ability),
            MatchCommand::RankUp { ability } => self.rank_up_for(id, ability),
            MatchCommand::Recall => self.start_recall_for(id),
            MatchCommand::BuyItem { item } => self.buy_item_for(id, item),
            MatchCommand::SellItem { slot } => self.sell_item_for(id, slot),
            MatchCommand::SelectRelic { relic } => self.select_relic_for(id, relic),
            MatchCommand::UseRelic => self.use_relic_for(id),
            MatchCommand::Rematch => false,
        }
    }
}

#[cfg(test)]
mod attack_sequence_tests {
    use crate::{HeroId, MatchState};

    #[test]
    fn only_accepted_basic_attacks_advance_the_alternating_sequence() {
        let mut game = MatchState::arena_practice_with_seed(HeroId::Pip, 0);
        assert!(game.attack());
        assert_eq!(game.hero.attack_serial, 1);
        assert!(!game.attack());
        assert_eq!(game.hero.attack_serial, 1);
        game.hero.pending_attack = None;
        game.hero.attack_cooldown = 0.0;
        assert!(game.attack());
        assert_eq!(game.hero.attack_serial, 2);
    }
}
