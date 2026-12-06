use crosswinds_protocol::{Aim, InputFrame, MatchId, ServerTick};
use std::collections::BTreeMap;

const MAX_LATE_TICKS: ServerTick = 12;
const MAX_LEAD_TICKS: ServerTick = 8;
const HOLD_TICKS: ServerTick = 9;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputRejection {
    WrongMatch,
    TickOutsideWindow,
    DuplicateOrOldSequence,
    TickOccupied,
    InvalidVector,
}

/// One queue per authenticated seat, reset for each new match.
#[derive(Default)]
pub struct SeatInput {
    queued: BTreeMap<ServerTick, InputFrame>,
    held: Option<(ServerTick, InputFrame)>,
    last_processed: Option<u32>,
    rate_scale: u64,
}

impl SeatInput {
    pub fn set_rate(&mut self, now: ServerTick, rate: f64) {
        let scale = rate.ceil().max(1.0) as u64;
        if scale != self.rate_scale.max(1) {
            self.queued
                .retain(|tick, _| *tick <= now.saturating_add(MAX_LEAD_TICKS * scale));
        }
        self.rate_scale = scale;
    }

    pub fn submit(
        &mut self,
        match_id: MatchId,
        now: ServerTick,
        frame: InputFrame,
    ) -> Result<(), InputRejection> {
        if frame.match_id != match_id {
            return Err(InputRejection::WrongMatch);
        }
        let scale = self.rate_scale.max(1);
        let late = MAX_LATE_TICKS * scale;
        if !(now.saturating_sub(late)..=now.saturating_add(MAX_LEAD_TICKS * scale))
            .contains(&frame.tick)
        {
            return Err(InputRejection::TickOutsideWindow);
        }
        if self
            .last_processed
            .is_some_and(|last| !newer(frame.sequence, last))
            || self
                .queued
                .values()
                .any(|other| other.sequence == frame.sequence)
        {
            return Err(InputRejection::DuplicateOrOldSequence);
        }
        if self.queued.contains_key(&frame.tick) {
            return Err(InputRejection::TickOccupied);
        }
        let movement_squared = frame.movement.into_iter().map(|v| v * v).sum::<f32>();
        let facing_squared = frame.facing.into_iter().map(|v| v * v).sum::<f32>();
        let aim_valid = match frame.aim {
            Aim::Direction(direction) => {
                let length_squared = direction.into_iter().map(|v| v * v).sum::<f32>();
                (0.9..=1.1).contains(&length_squared)
            }
            Aim::GroundPoint(point) => point.into_iter().all(f32::is_finite),
        };
        if !(0.0..=1.001).contains(&movement_squared)
            || !(0.9..=1.1).contains(&facing_squared)
            || !aim_valid
        {
            return Err(InputRejection::InvalidVector);
        }
        self.queued
            .retain(|tick, _| now.saturating_sub(*tick) <= late);
        self.queued.insert(frame.tick, frame);
        Ok(())
    }

    /// Select at most one frame to move the hero. Holding the last frame carries no cast or rank-up.
    pub fn for_tick(&mut self, now: ServerTick) -> Option<InputFrame> {
        let scale = self.rate_scale.max(1);
        while let Some((&tick, _)) = self.queued.first_key_value() {
            if tick > now {
                break;
            }
            let (_, frame) = self.queued.pop_first().expect("first frame was present");
            if now - tick > MAX_LATE_TICKS * scale
                || self
                    .last_processed
                    .is_some_and(|last| !newer(frame.sequence, last))
            {
                continue;
            }
            self.last_processed = Some(frame.sequence);
            self.held = Some((
                now,
                InputFrame {
                    action: None,
                    ..frame
                },
            ));
            return Some(frame);
        }
        self.held
            .filter(|(updated, _)| now.saturating_sub(*updated) < HOLD_TICKS * scale)
            .map(|(_, frame)| frame)
    }

    pub fn last_processed(&self) -> Option<u32> {
        self.last_processed
    }

    pub fn disconnect(&mut self) {
        self.queued.clear();
        self.held = None;
    }
}

fn newer(candidate: u32, previous: u32) -> bool {
    matches!(candidate.wrapping_sub(previous), 1..=0x7fff_ffff)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosswinds_protocol::{AbilitySlot, Action};

    const MATCH: MatchId = MatchId(7);

    fn frame(sequence: u32, tick: ServerTick) -> InputFrame {
        InputFrame {
            match_id: MATCH,
            sequence,
            tick,
            movement: [1.0, 0.0],
            facing: [1.0, 0.0],
            aim: Aim::Direction([0.0, 0.0, 1.0]),
            attack_held: true,
            action: Some(Action::Cast(AbilitySlot::First)),
        }
    }

    #[test]
    fn validates_vectors_tick_window_and_match_before_queueing() {
        let mut input = SeatInput::default();
        let now = 70;
        assert_eq!(
            input.submit(MatchId(1), now, frame(1, now)),
            Err(InputRejection::WrongMatch)
        );
        assert_eq!(
            input.submit(MATCH, now, frame(1, now - MAX_LATE_TICKS - 1)),
            Err(InputRejection::TickOutsideWindow)
        );
        assert_eq!(
            input.submit(MATCH, now, frame(1, now + MAX_LEAD_TICKS + 1)),
            Err(InputRejection::TickOutsideWindow)
        );
        for invalid in [
            InputFrame {
                movement: [1.0, 1.0],
                ..frame(1, now)
            },
            InputFrame {
                movement: [f32::NAN, 0.0],
                ..frame(1, now)
            },
            InputFrame {
                aim: Aim::Direction([0.0; 3]),
                ..frame(1, now)
            },
            InputFrame {
                aim: Aim::GroundPoint([f32::INFINITY, 0.0, 0.0]),
                ..frame(1, now)
            },
        ] {
            assert_eq!(
                input.submit(MATCH, now, invalid),
                Err(InputRejection::InvalidVector)
            );
        }
        assert_eq!(input.for_tick(now), None);
    }

    #[test]
    fn processes_each_action_once_and_stops_stale_or_disconnected_input() {
        let mut input = SeatInput::default();
        let now = 70;
        let first = frame(u32::MAX, now);
        let second = frame(0, now + 2);
        input.submit(MATCH, now, second).unwrap();
        input.submit(MATCH, now, first).unwrap();
        assert_eq!(
            input.submit(MATCH, now, first),
            Err(InputRejection::DuplicateOrOldSequence)
        );
        assert_eq!(
            input.submit(MATCH, now, frame(1, now)),
            Err(InputRejection::TickOccupied)
        );
        assert_eq!(input.for_tick(now), Some(first));
        assert_eq!(input.for_tick(now + 1).unwrap().action, None);
        assert_eq!(input.for_tick(now + 2), Some(second));
        assert_eq!(input.last_processed(), Some(0));
        assert_eq!(input.for_tick(now + 2 + HOLD_TICKS), None);
        assert_eq!(
            input.submit(MATCH, now + 3, first),
            Err(InputRejection::DuplicateOrOldSequence)
        );
        input.submit(MATCH, now + 3, frame(1, now + 3)).unwrap();
        input.disconnect();
        assert_eq!(input.for_tick(now + 3), None);
    }
}
