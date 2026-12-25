use std::{collections::VecDeque, num::NonZeroU16};

use crosswinds_protocol::{
    Action, Aim, GameplayEvent, InputFrame, MatchEvent, MatchId, PlayerId, RoomMap, RoomMode,
    RoomRoster, ServerTick, TEAM_SIZE, Team,
};
use crosswinds_sim::{
    HeroId, MatchCommand, MatchOutcome, MatchState, Player, SimEvent, Terrain,
    script::{ScriptBatch, ScriptExit, Speed},
};

use gotel::opentelemetry::Context;

use crate::{
    lobby::SEAT_COUNT,
    play_telemetry::{self, ScriptRun},
    replication,
};

const EVENT_HISTORY: ServerTick = 12;

pub(crate) struct RecordedEvent {
    pub event: MatchEvent,
    /// Per-team visibility captured on the tick the event occurred (`[Tide, Gale]`).
    pub visible_to_team: [bool; 2],
}

impl RecordedEvent {
    pub(crate) fn visible(event: MatchEvent) -> Self {
        Self {
            event,
            visible_to_team: [true, true],
        }
    }
}

fn impact_visible_to(
    sim: &MatchState,
    team: crosswinds_sim::Team,
    hit: &crosswinds_sim::ProjectileImpact,
) -> bool {
    if let crosswinds_sim::Combatant::Hero { id, .. } = hit.source
        && sim
            .hero_instance(id)
            .is_some_and(|hero| sim.hero_hidden_in_bush(team, hero))
    {
        return false;
    }
    match hit.target {
        Some(crosswinds_sim::ImpactMarkTarget::Body(crosswinds_sim::Combatant::Hero {
            id,
            ..
        })) => sim
            .hero_instance(id)
            .is_none_or(|hero| !sim.hero_hidden_in_bush(team, hero)),
        Some(crosswinds_sim::ImpactMarkTarget::Movable(id)) => sim
            .pushable_walls()
            .iter()
            .find(|wall| wall.id() == id)
            .is_none_or(|wall| sim.can_scout_screen(team, wall)),
        Some(crosswinds_sim::ImpactMarkTarget::Banner(_)) => {
            sim.can_scout_point_for_team(team, hit.center)
        }
        _ => true,
    }
}

pub(crate) struct LiveRound {
    pub id: MatchId,
    pub sim: MatchState,
    pub bridge_story: Option<crate::bridge_story::BridgeStory>,
    pub bridge_effective_tick: ServerTick,
    pub events: VecDeque<RecordedEvent>,
    script: Option<(PlayerId, ScriptBatch)>,
    script_run: Option<ScriptRun>,
    pub trace_parent: Context,
    pub script_rate: f64,
    pub script_feedback: Vec<(PlayerId, String, ScriptExit)>,
    pub script_status: Vec<(PlayerId, Option<bool>)>,
    pub script_commands: Vec<(PlayerId, String)>,
    paused_rate: f64,
    pending_casts: [Option<u32>; SEAT_COUNT],
    metrics: Option<Box<crate::round_metrics::RoundMetrics>>,
}

impl LiveRound {
    pub fn new(id: MatchId, roster: &RoomRoster, arena_tickets: Option<NonZeroU16>) -> Self {
        let picks = |start: usize| {
            std::array::from_fn::<_, TEAM_SIZE, _>(|i| {
                HeroId::from(roster.seats[start + i].hero.expect("all seats are ready"))
            })
        };
        let [tide, gale] = [picks(0), picks(TEAM_SIZE)];
        let sim = match roster.rules.mode {
            RoomMode::Campaign | RoomMode::Coop => MatchState::campaign(tide, gale),
            RoomMode::Arena => {
                let map = if roster.rules.map == RoomMap::BellringPushEvent {
                    Terrain::bellring_push_event()
                } else {
                    Terrain::the_bellring()
                };
                let mut tuning = map
                    .arena_site()
                    .expect("the Bellring defines Arena rules")
                    .tickets;
                if let Some(tickets) = arena_tickets {
                    tuning.starting_tickets = tickets;
                }
                MatchState::arena_on_map(tide, gale, map, tuning)
            }
        };
        Self {
            id,
            sim,
            bridge_story: (roster.rules.mode == RoomMode::Campaign).then(Default::default),
            bridge_effective_tick: 0,
            events: VecDeque::new(),
            pending_casts: [None; SEAT_COUNT],
            metrics: crate::round_metrics::RoundMetrics::new(roster.rules.mode).map(Box::new),
            script: None,
            script_run: None,
            trace_parent: Context::new(),
            script_rate: 1.0,
            script_feedback: Vec::new(),
            script_status: Vec::new(),
            script_commands: Vec::new(),
            paused_rate: 1.0,
        }
    }

    pub fn start_script(
        &mut self,
        player: PlayerId,
        sources: &[(i8, String)],
        viewport: [u16; 2],
    ) -> Result<(), String> {
        let run = ScriptRun::new("server", &self.trace_parent);
        if !cfg!(debug_assertions) {
            run.stop("rejected", "debug_build_required");
            return Err("Online scripts require a debug server".into());
        }
        if self.script.is_some() {
            run.stop("rejected", "already_running");
            return Err("This match already has a running script batch".into());
        }
        let batch = match ScriptBatch::compile(&self.sim, player.into(), sources, viewport, true) {
            Ok(batch) => batch,
            Err(error) => {
                run.fail("script.compile");
                return Err(error);
            }
        };
        run.started();
        self.script_run = Some(run);
        self.script = Some((player, batch));
        self.script_status.push((player, Some(false)));
        Ok(())
    }

    pub fn pause_script(&mut self, player: PlayerId, pause: bool) -> Result<(), &'static str> {
        let Some((owner, batch)) = self.script.as_mut().filter(|(owner, _)| *owner == player)
        else {
            return Err("There is no active script owned by your seat.");
        };
        if batch.paused() != pause {
            batch.set_paused(pause, self.sim.time);
            if pause {
                self.paused_rate = self.script_rate;
                self.script_rate = 1.0;
            } else {
                self.script_rate = self.paused_rate;
            }
        }
        self.script_status.push((*owner, Some(pause)));
        Ok(())
    }

    pub fn script_owner(&self) -> Option<PlayerId> {
        self.script.as_ref().map(|(player, _)| *player)
    }

    pub fn scripted_seats(&self) -> u16 {
        self.script
            .as_ref()
            .filter(|(_, scripts)| !scripts.paused())
            .map_or(0, |(_, scripts)| {
                (0..SEAT_COUNT).fold(0, |mask, index| {
                    mask | (u16::from(scripts.controls(PlayerId(index as u8).into())) << index)
                })
            })
    }

    pub fn end_script(&mut self, message: String, apply_exit: bool, reason: &'static str) {
        if let Some(run) = self.script_run.take() {
            run.stop("cancelled", reason);
        }
        if let Some((owner, batch)) = self.script.take() {
            let exit = if apply_exit {
                batch.requested_exit()
            } else {
                ScriptExit::None
            };
            self.script_feedback.push((owner, message, exit));
            self.script_status.push((owner, None));
        }
        self.script_rate = 1.0;
    }

    pub fn step(
        &mut self,
        tick: ServerTick,
        inputs: [Option<InputFrame>; SEAT_COUNT],
    ) -> Option<Team> {
        let mut commands = Vec::with_capacity(SEAT_COUNT * 5);
        let mut scripted = self.scripted_seats();
        let script_owner = self.script_owner();
        let previous_rate = self.script_rate;
        if let Some((submitter, mut scripts)) = self.script.take() {
            let step = scripts.step(&self.sim);
            for (actor, _) in &step.commands {
                scripted |= 1 << actor.0;
                self.sim.take_control_from_bot(*actor);
            }
            if let Some(Speed::Timed(rate)) = step.speed {
                self.script_rate = rate;
            }
            commands.extend(step.commands);
            if !step.errors.is_empty()
                && let Some(run) = &mut self.script_run
            {
                run.report_failure("script.execution");
            }
            self.script_commands.extend(
                step.dispatched
                    .into_iter()
                    .map(|command| (submitter, command)),
            );
            for error in step.errors {
                self.script_feedback
                    .push((submitter, error, ScriptExit::None));
            }
            if step.finished {
                if let Some(run) = self.script_run.take() {
                    run.complete();
                }
                self.script_rate = 1.0;
                self.script_status.push((submitter, None));
                self.script_feedback
                    .push((submitter, "Server script finished".into(), step.exit));
            } else {
                self.script = Some((submitter, scripts));
            }
        }
        for (i, input) in inputs.iter().enumerate() {
            let player = PlayerId(i as u8);
            let scripted_seat = scripted & (1 << i) != 0;
            if scripted_seat && script_owner != Some(player) {
                continue;
            }
            let Some(input) = input else { continue };
            if scripted_seat && input.action.is_none() && !input.attack_held {
                continue;
            }
            let id = player.into();
            let hero = self.sim.hero_instance(id).expect("hero for every seat");
            let move_direction = [input.movement[0], 0.0, input.movement[1]];
            if !scripted_seat && input.movement != [0.0; 2] {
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
                    .definition()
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
        if let Some(story) = &mut self.bridge_story {
            story.capture(tick, &self.sim);
        }
        if let Some(metrics) = &mut self.metrics {
            metrics.observe(&self.sim.events, self.sim.outcome);
            if self.sim.outcome != MatchOutcome::InProgress {
                self.metrics.take();
            }
        }
        self.events.retain(|recorded| {
            tick - recorded.event.tick
                <= EVENT_HISTORY * previous_rate.max(self.script_rate).ceil() as u64
        });
        let mut effects: Vec<(GameplayEvent, [bool; 2])> = Vec::new();
        for event in &self.sim.events {
            play_telemetry::match_event(event, self.sim.time, || self.trace_parent.clone());
            match *event {
                SimEvent::AnchorOpened | SimEvent::AnchorClosed => {
                    self.bridge_effective_tick = tick
                }
                SimEvent::CastStarted { caster, ability } => {
                    if let Some(hero) = self.sim.hero_instance(caster)
                        && let Some(slot) = crosswinds_protocol::sim::ability_slot(hero, ability)
                    {
                        effects.push((
                            GameplayEvent::AbilityStarted {
                                player: caster.into(),
                                slot,
                            },
                            [true, true],
                        ));
                    }
                }
                SimEvent::CastEnded {
                    caster,
                    ability,
                    released,
                } => {
                    if released
                        && let Some(hero) = self.sim.hero_instance(caster)
                        && let Some(slot) = crosswinds_protocol::sim::ability_slot(hero, ability)
                    {
                        effects.push((
                            GameplayEvent::AbilityReleased {
                                player: caster.into(),
                                slot,
                            },
                            [true, true],
                        ));
                    }
                    if let Some(sequence) = self.pending_casts[usize::from(caster.0)].take() {
                        effects.push((
                            GameplayEvent::CastEnded {
                                player: caster.into(),
                                sequence,
                                released,
                            },
                            [true, true],
                        ));
                    }
                }
                _ => {}
            }
            if let Some(effect) = replication::event(*event) {
                let visible_to_team = match event {
                    SimEvent::ProjectileImpact(hit) => [
                        impact_visible_to(&self.sim, crosswinds_sim::Team::Tide, hit),
                        impact_visible_to(&self.sim, crosswinds_sim::Team::Gale, hit),
                    ],
                    _ => [true, true],
                };
                effects.push((effect, visible_to_team));
            }
        }
        for (id, command, accepted) in outcomes {
            let i = usize::from(id.0);
            if scripted & (1 << i) == 0
                && matches!(command, MatchCommand::Cast { .. })
                && let Some(InputFrame {
                    sequence,
                    action: Some(Action::Cast(slot)),
                    ..
                }) = inputs[i]
            {
                if accepted {
                    self.pending_casts[i] = Some(sequence);
                }
                effects.push((
                    GameplayEvent::CastRequest {
                        player: id.into(),
                        sequence,
                        slot,
                        accepted,
                    },
                    [true, true],
                ));
            }
        }
        self.events.extend(effects.into_iter().enumerate().map(
            |(i, (effect, visible_to_team))| RecordedEvent {
                event: MatchEvent {
                    tick,
                    ordinal: i as u16,
                    effect,
                },
                visible_to_team,
            },
        ));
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
    fn live_input_changes_ability_and_basic_attack_aim_during_windup() {
        for basic in [false, true] {
            let id = MatchId(1);
            let mut lobby = Lobby::new(60);
            for i in 0..SEAT_COUNT {
                let player = PlayerId(i as u8);
                assert!(lobby.connect(player));
                assert!(lobby.pick(player, HeroPick::Sable));
            }
            let mut round = LiveRound::new(id, lobby.roster(), None);
            let mut frame = InputFrame {
                match_id: id,
                sequence: 1,
                tick: 1,
                movement: [0.0; 2],
                facing: [1.0, 0.0],
                aim: Aim::Direction([1.0, 0.0, 0.0]),
                attack_held: basic,
                action: (!basic).then_some(Action::Cast(AbilitySlot::First)),
            };
            let mut inputs = [None; SEAT_COUNT];
            inputs[0] = Some(frame);
            round.step(1, inputs);
            assert!(round.sim.projectile_frames().next().is_none());

            frame.attack_held = false;
            frame.action = None;
            frame.facing = [0.0, 1.0];
            frame.aim = Aim::Direction([0.0, 0.0, 1.0]);
            for tick in 2..=60 {
                frame.tick = tick;
                frame.sequence += 1;
                inputs[0] = Some(frame);
                round.step(tick, inputs);
                if let Some(shot) = round.sim.projectile_frames().next() {
                    assert_eq!(shot.direction, [0.0, 0.0, 1.0]);
                    break;
                }
            }
            assert!(
                round.sim.projectile_frames().next().is_some(),
                "no shot released"
            );
        }
    }

    #[test]
    fn reports_denied_casts_and_does_not_attack_with_stale_aim() {
        let id = MatchId(1);
        let mut lobby = Lobby::new(60);
        for i in 0..SEAT_COUNT {
            let player = PlayerId(i as u8);
            assert!(lobby.connect(player));
            assert!(lobby.pick(player, HeroPick::Sable));
        }
        let mut round = LiveRound::new(id, lobby.roster(), None);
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
            .filter_map(|recorded| match recorded.event.effect {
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
        for tick in 2..=30 {
            round.step(tick, [None; SEAT_COUNT]);
            if round.events.iter().any(|recorded| {
                matches!(
                    recorded.event.effect,
                    GameplayEvent::AbilityReleased {
                        player: PlayerId(2),
                        slot: AbilitySlot::First
                    }
                )
            }) {
                return;
            }
        }
        panic!("accepted cast did not publish its release event");
    }
}
