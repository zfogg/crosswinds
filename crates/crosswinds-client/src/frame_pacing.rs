use std::time::{Duration, Instant};

use bevy::{
    ecs::system::NonSendMarker, prelude::*, time::TimeSystems, window::PrimaryWindow,
    winit::WINIT_WINDOWS,
};

use crate::settings::ClientSettings;

pub(crate) struct FramePacing;

impl Plugin for FramePacing {
    fn build(&self, app: &mut App) {
        app.init_resource::<NativeRefresh>()
            .add_systems(First, pace.before(TimeSystems));
    }
}

const DEFAULT_MILLIHERTZ: u64 = 60_000;
const BACKGROUND_MILLIHERTZ: u64 = 30_000;
const MONITOR_POLL: Duration = Duration::from_millis(500);

#[derive(Default, Resource)]
pub(crate) struct NativeRefresh(Option<u32>);

impl NativeRefresh {
    pub(crate) fn default_limit(&self) -> u32 {
        (profile_limit(self.0, cfg!(debug_assertions)) as f64 / 1000.0).round() as u32
    }
}

fn profile_limit(native: Option<u32>, development: bool) -> u64 {
    if development {
        DEFAULT_MILLIHERTZ
    } else {
        native
            .filter(|&rate| rate > 0)
            .map_or(DEFAULT_MILLIHERTZ, u64::from)
    }
}

fn frame_interval(
    max_fps: Option<u32>,
    native: Option<u32>,
    development: bool,
    focused: bool,
) -> Option<Duration> {
    let mut limit = max_fps.map_or_else(
        || profile_limit(native, development),
        |fps| u64::from(fps) * 1000,
    );
    if !focused {
        limit = if limit == 0 {
            BACKGROUND_MILLIHERTZ
        } else {
            limit.min(BACKGROUND_MILLIHERTZ)
        };
    }
    (limit > 0).then(|| Duration::from_secs_f64(1000.0 / limit as f64))
}

fn pace(
    _main_thread: NonSendMarker,
    settings: Res<ClientSettings>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    mut native: ResMut<NativeRefresh>,
    mut sampled: Local<Option<Instant>>,
    mut previous: Local<Option<Instant>>,
) {
    let window = windows.single().ok();
    if sampled.is_none_or(|last| last.elapsed() >= MONITOR_POLL) {
        let current = window.and_then(|(entity, _)| {
            WINIT_WINDOWS.with_borrow(|windows| {
                windows
                    .get_window(entity)?
                    .current_monitor()?
                    .refresh_rate_millihertz()
            })
        });
        if native.0 != current {
            native.0 = current;
            if let Some(rate) = current {
                debug!(
                    "Current monitor refresh is {:.3} Hz",
                    f64::from(rate) / 1000.0
                );
            }
        }
        *sampled = Some(Instant::now());
    }
    let focused = window.is_some_and(|(_, window)| window.focused);
    if let Some(interval) = frame_interval(
        settings.values().max_fps,
        native.0,
        cfg!(debug_assertions),
        focused,
    ) && let Some(last) = *previous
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
    fn development_defaults_to_sixty_and_release_follows_the_current_monitor() {
        assert_eq!(profile_limit(Some(144_000), true), 60_000);
        assert_eq!(profile_limit(Some(144_000), false), 144_000);
        assert_eq!(profile_limit(Some(0), false), 60_000);
        assert_eq!(profile_limit(None, false), 60_000);
        assert_eq!(
            frame_interval(None, Some(143_856), false, true),
            Some(Duration::from_secs_f64(1000.0 / 143_856.0))
        );
        assert_eq!(
            frame_interval(None, Some(165_000), false, true),
            Some(Duration::from_secs_f64(1.0 / 165.0))
        );
    }

    #[test]
    fn explicit_foreground_limit_and_background_cap_override_the_default() {
        assert_eq!(frame_interval(Some(0), Some(144_000), false, true), None);
        assert_eq!(
            frame_interval(Some(0), Some(144_000), false, false),
            frame_interval(Some(30), None, true, true)
        );
        assert_eq!(
            frame_interval(None, Some(144_000), false, false),
            frame_interval(Some(30), None, true, true)
        );
        assert_eq!(
            frame_interval(Some(24), Some(144_000), false, false),
            frame_interval(Some(24), None, true, true)
        );
        assert_eq!(
            frame_interval(Some(73), Some(144_000), false, true),
            Some(Duration::from_secs_f64(1.0 / 73.0))
        );
    }
}
