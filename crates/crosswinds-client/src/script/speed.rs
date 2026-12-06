use bevy::prelude::*;

use super::ScriptInput;
use crate::{menu::Screen, net::Online, screenshots::CapturePlan};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Speed {
    Timed(f64),
    Uncapped,
}

impl Default for Speed {
    fn default() -> Self {
        Self::Timed(1.0)
    }
}

impl Speed {
    pub(super) fn parse(value: &str) -> Result<Self, String> {
        let value = value.trim();
        if value.eq_ignore_ascii_case("uncapped") {
            return Ok(Self::Uncapped);
        }
        let ratio = value
            .strip_suffix('x')
            .unwrap_or(value)
            .parse::<f64>()
            .ok()
            .filter(|ratio| *ratio == 0.0 || (0.1..=32.0).contains(ratio))
            .ok_or("speed needs a multiplier from 0.1 to 32, or uncapped (0)")?;
        Ok(if ratio == 0.0 {
            Self::Uncapped
        } else {
            Self::Timed(ratio)
        })
    }
}

fn active_speed(script: &ScriptInput, screen: Screen, online: Option<&Online>) -> Option<Speed> {
    (script.active
        && !script.stop_requested
        && script.failure.is_none()
        && screen == Screen::Playing
        && !online.is_some_and(|online| online.round.is_some()))
    .then_some(script.speed)
}

pub(super) fn configure(
    script: Res<ScriptInput>,
    screen: Res<State<Screen>>,
    online: Option<Res<Online>>,
    captures: Option<Res<CapturePlan>>,
    mut clock: ResMut<Time<Virtual>>,
) {
    let capture_pending = captures.is_some_and(|plan| plan.script_captures_pending());
    let ratio = match active_speed(&script, *screen.get(), online.as_deref()) {
        Some(_) if script.paused || capture_pending => 0.0,
        Some(Speed::Uncapped) => 0.0,
        Some(Speed::Timed(ratio)) => ratio,
        None => 1.0,
    };
    clock.set_relative_speed_f64(ratio);
}

pub(super) fn supply_batch(
    script: Res<ScriptInput>,
    screen: Res<State<Screen>>,
    online: Option<Res<Online>>,
    captures: Option<Res<CapturePlan>>,
    mut fixed: ResMut<Time<Fixed>>,
) {
    if captures.is_some_and(|plan| plan.script_captures_pending()) {
        return;
    }
    let ticks = match active_speed(&script, *screen.get(), online.as_deref()) {
        Some(_) if script.paused => u32::from(script.step_tick),
        // Yield to the window and renderer between uncapped batches.
        Some(Speed::Uncapped) => 256,
        _ => 0,
    };
    let batch = fixed.timestep() * ticks;
    fixed.accumulate_overstep(batch);
}

pub(super) fn finish_batch_at_results(
    script: Res<ScriptInput>,
    next: Res<NextState<Screen>>,
    mut fixed: ResMut<Time<Fixed>>,
) {
    if script.active && matches!(*next, NextState::Pending(Screen::Results)) {
        discard_batch(&mut fixed);
    }
}

pub(super) fn discard_batch(fixed: &mut Time<Fixed>) {
    fixed.discard_overstep(fixed.overstep());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_accepts_fractional_rates_and_uncapped_spellings() {
        assert_eq!(Speed::parse("1"), Ok(Speed::Timed(1.0)));
        assert_eq!(Speed::parse("0.5x"), Ok(Speed::Timed(0.5)));
        assert_eq!(Speed::parse("8x"), Ok(Speed::Timed(8.0)));
        assert_eq!(Speed::parse("uncapped"), Ok(Speed::Uncapped));
        assert_eq!(Speed::parse("0"), Ok(Speed::Uncapped));
        for value in ["-1", "NaN", "inf", "10000", ""] {
            assert!(Speed::parse(value).is_err(), "{value}");
        }
        for source in ["speed: 2", "new game: bot-match|quit: game|speed: 2"] {
            assert!(
                super::super::Script::parse(source, true).is_err(),
                "{source}"
            );
        }
    }
}
