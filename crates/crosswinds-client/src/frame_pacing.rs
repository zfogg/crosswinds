use std::time::{Duration, Instant};

use bevy::{prelude::*, time::TimeSystems, window::PrimaryWindow};

use crate::settings::ClientSettings;

pub(crate) struct FramePacing;

impl Plugin for FramePacing {
    fn build(&self, app: &mut App) {
        app.add_systems(First, pace.before(TimeSystems));
    }
}

fn frame_interval(max_fps: u32, focused: bool) -> Option<Duration> {
    let limit = match (max_fps, focused) {
        (0, true) => return None,
        (0, false) => 30,
        (limit, false) => limit.min(30),
        (limit, true) => limit,
    };
    Some(Duration::from_secs_f64(1.0 / f64::from(limit)))
}

fn pace(
    settings: Res<ClientSettings>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut previous: Local<Option<Instant>>,
) {
    let focused = window.single().is_ok_and(|window| window.focused);
    if let Some(interval) = frame_interval(settings.values().max_fps, focused)
        && let Some(last) = *previous
        && let Some(wait) = interval.checked_sub(last.elapsed())
    {
        std::thread::sleep(wait);
    }
    *previous = Some(Instant::now());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arbitrary_foreground_rate_and_background_cap() {
        assert_eq!(frame_interval(0, true), None);
        assert_eq!(frame_interval(0, false), frame_interval(30, true));
        assert_eq!(frame_interval(144, false), frame_interval(30, true));
        assert_eq!(frame_interval(24, false), frame_interval(24, true));
        assert_eq!(
            frame_interval(73, true),
            Some(Duration::from_secs_f64(1.0 / 73.0))
        );
    }
}
