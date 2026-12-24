use std::time::{Duration, Instant};

use bevy::{
    ecs::system::NonSendMarker, prelude::*, time::TimeSystems, window::PrimaryWindow,
    winit::WINIT_WINDOWS,
};
use gotel::opentelemetry::{KeyValue, metrics::Histogram};

use crate::{
    loading::{MatchFrames, match_frame_ready},
    menu::Screen,
    settings::ClientSettings,
};

pub(crate) struct FramePacing;

impl Plugin for FramePacing {
    fn build(&self, app: &mut App) {
        app.init_resource::<NativeRefresh>()
            .insert_resource(FrameRateMetric(gotel::process::meter("crosswinds").map(
                |meter| {
                    meter
                        .f64_histogram("client.fps.target_ratio")
                        .with_boundaries(vec![0.25, 0.5, 0.75, 0.90, 1.0])
                        .build()
                },
            )))
            .add_systems(First, pace.before(TimeSystems));
    }
}

const DEFAULT_MILLIHERTZ: u64 = 60_000;
const BACKGROUND_MILLIHERTZ: u64 = 30_000;
const LOADING_MILLIHERTZ: u64 = 15_000;
const MONITOR_POLL: Duration = Duration::from_millis(500);
const FPS_WINDOW: Duration = Duration::from_secs(1);
const FPS_REPORT_INTERVAL: Duration = Duration::from_secs(10);
const FPS_RECOVERY: Duration = Duration::from_secs(3);
const FPS_THRESHOLD_RATIO: f64 = 0.90;
const FPS_RECOVERY_RATIO: f64 = 0.95;

#[derive(Resource)]
struct FrameRateMetric(Option<Histogram<f64>>);

struct FrameRateSample {
    fps: f64,
    ratio: f64,
    elapsed: Duration,
    report: bool,
}

#[derive(Default)]
struct FrameRateWatch {
    target: Option<Duration>,
    window: Option<Instant>,
    frames: u32,
    last_report: Option<Instant>,
    healthy: Duration,
}

impl FrameRateWatch {
    fn observe(&mut self, now: Instant, target: Option<Duration>) -> Option<FrameRateSample> {
        if self.target != target {
            *self = Self {
                target,
                window: target.map(|_| now),
                last_report: self.last_report,
                ..default()
            };
            return None;
        }
        let target = target?;
        let elapsed = now.duration_since(self.window?);
        self.frames += 1;
        if elapsed < FPS_WINDOW {
            return None;
        }
        let fps = f64::from(self.frames) / elapsed.as_secs_f64();
        self.frames = 0;
        self.window = Some(now);
        let ratio = fps * target.as_secs_f64();
        if ratio >= FPS_RECOVERY_RATIO {
            self.healthy += elapsed;
            if self.healthy >= FPS_RECOVERY {
                self.last_report = None;
            }
        } else {
            self.healthy = Duration::ZERO;
        }
        let report = ratio < FPS_THRESHOLD_RATIO
            && self
                .last_report
                .is_none_or(|last| now.duration_since(last) >= FPS_REPORT_INTERVAL);
        if report {
            self.last_report = Some(now);
        }
        Some(FrameRateSample {
            fps,
            ratio,
            elapsed,
            report,
        })
    }
}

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
    loading: bool,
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
    if loading {
        limit = if limit == 0 {
            LOADING_MILLIHERTZ
        } else {
            limit.min(LOADING_MILLIHERTZ)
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
    (screen, match_frames, metric): (
        Res<State<Screen>>,
        Option<Res<MatchFrames>>,
        Res<FrameRateMetric>,
    ),
    mut watch: Local<FrameRateWatch>,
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
    let interval = frame_interval(
        settings.values().max_fps,
        native.0,
        cfg!(debug_assertions),
        focused,
        matches!(screen.get(), Screen::Loading | Screen::OnlineLoading),
    );
    if let Some(interval) = interval
        && let Some(last) = *previous
        && let Some(wait) = interval.checked_sub(last.elapsed())
    {
        std::thread::sleep(wait);
    }
    let now = Instant::now();
    *previous = Some(now);

    // VSync may impose a lower ceiling than the frame limiter.
    let target = if *screen.get() == Screen::Playing
        && window.is_some_and(|(_, window)| window.visible)
        && match_frame_ready(match_frames)
        && gotel::process::application().is_some()
    {
        interval.map(|interval| {
            if settings.values().vsync
                && let Some(rate) = native.0.filter(|rate| *rate > 0)
            {
                return interval.max(Duration::from_secs_f64(1000.0 / f64::from(rate)));
            }
            interval
        })
    } else {
        None
    };
    let Some(sample) = watch.observe(now, target) else {
        return;
    };
    if let Some(metric) = &metric.0 {
        metric.record(sample.ratio, &[KeyValue::new("window.focused", focused)]);
    }
    if sample.report
        && let Some(target) = target
    {
        let span = gotel::process::Span::start("client.fps_below_target");
        span.attribute("fps.observed", sample.fps);
        span.attribute("fps.target", 1.0 / target.as_secs_f64());
        span.attribute("fps.window_seconds", sample.elapsed.as_secs_f64());
        span.attribute("window.focused", focused);
        span.attribute("window.vsync", settings.values().vsync);
        crate::finish_span!(
            span,
            "client.fps_below_target",
            "degraded",
            Some("fps_below_target")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fps_watch_limits_reports_and_rearms_after_stable_recovery() {
        let start = Instant::now();
        let target = Some(Duration::from_millis(100));
        let mut watch = FrameRateWatch::default();
        assert!(watch.observe(start, target).is_none());
        let sample = watch
            .observe(start + Duration::from_secs(1), target)
            .unwrap();
        assert_eq!(sample.fps, 1.0);
        assert!(sample.report);
        for second in 2..=10 {
            assert!(
                watch
                    .observe(start + Duration::from_secs(second), target)
                    .is_some_and(|sample| !sample.report)
            );
        }
        assert!(
            watch
                .observe(start + Duration::from_secs(11), target)
                .is_some_and(|sample| sample.report)
        );
        for tick in 111..=130 {
            assert!(
                watch
                    .observe(start + Duration::from_millis(tick * 100), target)
                    .is_none_or(|sample| !sample.report)
            );
        }
        assert!(
            watch
                .observe(start + Duration::from_secs(14), target)
                .is_some_and(|sample| !sample.report)
        );
        for tick in 141..=170 {
            assert!(
                watch
                    .observe(start + Duration::from_millis(tick * 100), target)
                    .is_none_or(|sample| !sample.report)
            );
        }
        assert!(
            watch
                .observe(start + Duration::from_secs(18), target)
                .is_some_and(|sample| sample.report)
        );
    }

    #[test]
    fn development_defaults_to_sixty_and_release_follows_the_current_monitor() {
        assert_eq!(profile_limit(Some(144_000), true), 60_000);
        assert_eq!(profile_limit(Some(144_000), false), 144_000);
        assert_eq!(profile_limit(Some(0), false), 60_000);
        assert_eq!(profile_limit(None, false), 60_000);
        assert_eq!(
            frame_interval(None, Some(143_856), false, true, false),
            Some(Duration::from_secs_f64(1000.0 / 143_856.0))
        );
        assert_eq!(
            frame_interval(None, Some(165_000), false, true, false),
            Some(Duration::from_secs_f64(1.0 / 165.0))
        );
    }

    #[test]
    fn loading_limits_rendering_without_raising_lower_user_limits() {
        assert_eq!(
            frame_interval(Some(0), None, true, true, true),
            Some(Duration::from_secs_f64(1.0 / 15.0))
        );
        assert_eq!(
            frame_interval(Some(10), None, true, false, true),
            Some(Duration::from_secs_f64(1.0 / 10.0))
        );
    }

    #[test]
    fn explicit_foreground_limit_and_background_cap_override_the_default() {
        assert_eq!(
            frame_interval(Some(0), Some(144_000), false, true, false),
            None
        );
        assert_eq!(
            frame_interval(Some(0), Some(144_000), false, false, false),
            frame_interval(Some(30), None, true, true, false)
        );
        assert_eq!(
            frame_interval(None, Some(144_000), false, false, false),
            frame_interval(Some(30), None, true, true, false)
        );
        assert_eq!(
            frame_interval(Some(24), Some(144_000), false, false, false),
            frame_interval(Some(24), None, true, true, false)
        );
        assert_eq!(
            frame_interval(Some(73), Some(144_000), false, true, false),
            Some(Duration::from_secs_f64(1.0 / 73.0))
        );
    }
}
