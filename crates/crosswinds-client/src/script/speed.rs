use bevy::prelude::*;

use super::{ScriptInput, batch::LocalScripts, console::Interactive};
use crate::{menu::Screen, net::Online, screenshots::CapturePlan};

pub(super) use crosswinds_sim::script::Speed;

fn active_speed(script: &ScriptInput, screen: Screen, online: Option<&Online>) -> Option<Speed> {
    (script.active
        && script.suspended_at.is_none()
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
    batch: Option<Res<LocalScripts>>,
    console: Option<Res<Interactive>>,
    mut clock: ResMut<Time<Virtual>>,
) {
    let capture_pending = captures.is_some_and(|plan| plan.script_captures_pending());
    let speed = console
        .as_deref()
        .and_then(|console| console.requested_speed(*screen.get()))
        .or_else(|| {
            batch
                .as_deref()
                .filter(|batch| batch.active() && !batch.paused())
                .map(|batch| batch.speed)
        })
        .or_else(|| active_speed(&script, *screen.get(), online.as_deref()));
    let ratio = match speed {
        _ if capture_pending => 0.0,
        Some(_) if script.paused => 0.0,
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
    batch: Option<Res<LocalScripts>>,
    console: Option<Res<Interactive>>,
    mut fixed: ResMut<Time<Fixed>>,
) {
    if captures.is_some_and(|plan| plan.script_captures_pending()) {
        return;
    }
    let speed = console
        .as_deref()
        .and_then(|console| console.requested_speed(*screen.get()))
        .or_else(|| {
            batch
                .as_deref()
                .filter(|batch| batch.active() && !batch.paused())
                .map(|batch| batch.speed)
        })
        .or_else(|| active_speed(&script, *screen.get(), online.as_deref()));
    let ticks = match speed {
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
