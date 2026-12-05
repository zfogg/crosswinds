use std::collections::VecDeque;

use crosswinds_protocol::{
    Action, Aim, GameplayEvent, InputFrame, MatchEvent, MatchId, PlayerId, RoomRoster, ServerTick,
    TEAM_SIZE, Team,
};
use crosswinds_sim::{HeroId, MatchCommand, MatchOutcome, MatchState, SimEvent};

use crate::{lobby::SEAT_COUNT, replication};

const EVENT_HISTORY: ServerTick = 12;

pub(crate) struct LiveRound {
    pub id: MatchId,
    pub sim: MatchState,
    pub bridge_effective_tick: ServerTick,
    pub events: VecDeque<MatchEvent>,
    pending_casts: [Option<u32>; SEAT_COUNT],
}

impl LiveRound {
    pub fn new(id: MatchId, roster: &RoomRoster) -> Self {
        let picks = |start: usize| {
            std::array::from_fn::<_, TEAM_SIZE, _>(|i| {
                HeroId::from(roster.seats[start + i].hero.expect("all seats are ready"))
            })
        };
        Self {
            id,
            sim: MatchState::campaign(picks(0), picks(TEAM_SIZE)),
            bridge_effective_tick: 0,
            events: VecDeque::new(),
            pending_casts: [None; SEAT_COUNT],
        }
    }

    pub fn step(
        &mut self,
        tick: ServerTick,
        inputs: [Option<InputFrame>; SEAT_COUNT],
    ) -> Option<Team> {
        let mut commands = Vec::with_capacity(SEAT_COUNT * 5);
        for (i, input) in inputs.iter().enumerate() {
            let Some(input) = input else { continue };
            let player = PlayerId(i as u8);
            let id = player.into();
            let hero = self.sim.hero_instance(id).expect("hero for every seat");
            let move_direction = [input.movement[0], 0.0, input.movement[1]];
            if input.movement != [0.0; 2] {
                commands.push((
                    id,
                    MatchCommand::Move {
                        direction: move_direction,
                    },
                ));
            }
            let aim = match input.aim {
                Aim::Direction(direction) => MatchCommand::Aim { direction },
                Aim::GroundPoint(point) => MatchCommand::AimAt { point },
            };
            let facing = [input.facing[0], 0.0, input.facing[1]];
            commands.extend([(id, aim), (id, MatchCommand::Face { direction: facing })]);
            if let Some(action) = input.action {
                let slot = match action {
                    Action::Cast(slot) | Action::RankUp(slot) => slot,
                };
                if let Some(ability) = hero
                    .definition
                    .abilities
                    .get(slot.index())
                    .map(|ability| ability.id)
                {
                    let command = match action {
                        Action::Cast(_) => MatchCommand::Cast { ability },
                        Action::RankUp(_) => MatchCommand::RankUp { ability },
                    };
                    commands.push((id, command));
                }
            }
            if input.attack_held {
                commands.push((id, MatchCommand::BasicAttack));
            }
        }
        let outcomes = self.sim.step_campaign(commands);
        self.events
            .retain(|event| tick - event.tick <= EVENT_HISTORY);
        let mut effects = Vec::new();
        for event in &self.sim.events {
            match *event {
                SimEvent::AnchorOpened | SimEvent::AnchorClosed => {
                    self.bridge_effective_tick = tick
                }
                SimEvent::CastEnded {
                    caster, released, ..
                } => {
                    if let Some(sequence) = self.pending_casts[usize::from(caster.0)].take() {
                        effects.push(GameplayEvent::CastEnded {
                            player: caster.into(),
                            sequence,
                            released,
                        });
                    }
                }
                _ => {}
            }
            if let Some(effect) = replication::event(*event) {
                effects.push(effect);
            }
        }
        for (id, command, accepted) in outcomes {
            let i = usize::from(id.0);
            if matches!(command, MatchCommand::Cast { .. })
                && let Some(InputFrame {
                    sequence,
                    action: Some(Action::Cast(slot)),
                    ..
                }) = inputs[i]
            {
                if accepted {
                    self.pending_casts[i] = Some(sequence);
                }
                effects.push(GameplayEvent::CastRequest {
                    player: id.into(),
                    sequence,
                    slot,
                    accepted,
                });
            }
        }
        self.events.extend(
            effects
                .into_iter()
                .enumerate()
                .map(|(i, effect)| MatchEvent {
                    tick,
                    ordinal: i as u16,
                    effect,
                }),
        );
        match self.sim.outcome {
            MatchOutcome::InProgress => None,
            MatchOutcome::TideVictory => Some(Team::Tide),
            MatchOutcome::GaleVictory => Some(Team::Gale),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lobby::Lobby;
    use crosswinds_protocol::{AbilitySlot, HeroPick};

    #[test]
    fn reports_denied_casts_and_does_not_attack_with_stale_aim() {
        let id = MatchId(1);
        let mut lobby = Lobby::new(60);
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Sable));
        }
        let mut round = LiveRound::new(id, lobby.roster());
        let input = InputFrame {
            match_id: id,
            sequence: 9,
            tick: 1,
            movement: [0.0; 2],
            facing: [1.0, 0.0],
            aim: Aim::Direction([1.0, 0.0, 0.0]),
            attack_held: false,
            action: Some(Action::Cast(AbilitySlot::First)),
        };
        let mut frames = [None; SEAT_COUNT];
        frames[0] = Some(InputFrame {
            action: Some(Action::Cast(AbilitySlot::Ultimate)),
            ..input
        });
        frames[1] = Some(InputFrame {
            aim: Aim::GroundPoint([f32::MAX, 0.0, 0.0]),
            attack_held: true,
            ..input
        });
        frames[2] = Some(input);
        round.step(1, frames);

        let results: Vec<_> = round
            .events
            .iter()
            .filter_map(|event| match event.effect {
                GameplayEvent::CastRequest {
                    player,
                    sequence,
                    slot,
                    accepted,
                } => Some((player, sequence, slot, accepted)),
                _ => None,
            })
            .collect();
        assert_eq!(
            results,
            [
                (PlayerId(0), 9, AbilitySlot::Ultimate, false),
                (PlayerId(1), 9, AbilitySlot::First, false),
                (PlayerId(2), 9, AbilitySlot::First, true),
            ]
        );
        assert!(
            !round
                .sim
                .events
                .iter()
                .any(|event| matches!(event, SimEvent::AttackStarted { .. }))
        );
    }
}
