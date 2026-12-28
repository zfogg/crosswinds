use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use bevy::{
    app::AppExit,
    ecs::system::NonSendMarker,
    math::I64Vec2,
    prelude::*,
    window::{
        Monitor, MonitorSelection, OnMonitor, PresentMode, PrimaryMonitor, PrimaryWindow,
        VideoMode, VideoModeSelection, WindowCloseRequested, WindowMode, WindowMoved,
        WindowPosition, WindowResized, WindowResolution,
    },
};
use gotel::opentelemetry::{Context, KeyValue, trace::SpanKind};
use serde::{Deserialize, Serialize};

use crate::{
    bindings::{Bindings, Control, KeyBinding},
    devices::{self, CliDeviceOverrides, DeviceSelection, MonitorEntry},
};

pub(crate) const MAX_VIDEO_SIZE: UVec2 = UVec2::new(7680, 4320);
pub(crate) const MAX_DPI: f32 = 4.0;
pub(crate) const MIN_DPI: f32 = 0.5;
const RESIZE_SAVE_DEBOUNCE: Duration = Duration::from_millis(250);
const POSITION_SAVE_DEBOUNCE: Duration = Duration::from_millis(250);
const MAXIMIZE_POLL_INTERVAL: Duration = Duration::from_millis(250);
const PENDING_MAXIMIZE_TIMEOUT: Duration = Duration::from_secs(2);
const PENDING_SIZE_TIMEOUT: Duration = Duration::from_secs(1);
const PENDING_POSITION_TIMEOUT: Duration = Duration::from_secs(1);
const PENDING_MONITOR_TIMEOUT: Duration = Duration::from_millis(1500);
const STARTUP_SETTLE_GRACE: Duration = Duration::from_millis(400);
const UNMAXIMIZE_RESTORE_TIMEOUT: Duration = Duration::from_millis(500);
const MINIMIZED_COORD_SENTINEL: i32 = -30_000;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) enum DisplayMode {
    Windowed,
    FullscreenWindowed,
    Fullscreen,
}

impl DisplayMode {
    fn telemetry_label(self) -> &'static str {
        match self {
            Self::Windowed => "windowed",
            Self::FullscreenWindowed => "fullscreen_windowed",
            Self::Fullscreen => "fullscreen",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) enum CastMode {
    Regular,
    #[default]
    Quick,
    Instant,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) enum ReticleStyle {
    #[default]
    ThreeDimensional,
    FloorLine,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct PlayerSettings {
    pub(crate) move_forward: String,
    pub(crate) move_back: String,
    pub(crate) move_left: String,
    pub(crate) move_right: String,
    pub(crate) ability_keys: [String; 4],
    pub(crate) rank_keys: [String; 4],
    pub(crate) basic_attack: String,
    pub(crate) cast_mode: CastMode,
    pub(crate) reticle_style: ReticleStyle,
    pub(crate) reticle_color: [f32; 3],
    pub(crate) reticle_opacity: f32,
    pub(crate) mouse_sensitivity: f32,
    pub(crate) invert_y: bool,
    pub(crate) camera_shake: bool,
    pub(crate) debug_script_ui: bool,
    pub(crate) ui_scale: f32,
    pub(crate) minimap_opacity: f32,
    pub(crate) reduced_motion: bool,
    pub(crate) master_volume: f32,
    pub(crate) master_muted: bool,
    pub(crate) music_volume: f32,
    pub(crate) effects_volume: f32,
    pub(crate) voice_volume: f32,
    pub(crate) music_muted: bool,
    pub(crate) effects_muted: bool,
    pub(crate) voice_muted: bool,
    pub(crate) window_width: u32,
    pub(crate) window_height: u32,
    pub(crate) window_position: Option<[i32; 2]>,
    pub(crate) window_maximized: bool,
    pub(crate) dpi_scale: Option<f32>,
    pub(crate) window_mode: DisplayMode,
    pub(crate) vsync: bool,
    pub(crate) monitor: Option<DeviceSelection>,
    pub(crate) speakers: Option<DeviceSelection>,
    pub(crate) microphone: Option<DeviceSelection>,
    #[serde(
        default,
        with = "frame_limit_setting",
        skip_serializing_if = "Option::is_none"
    )]
    pub(crate) max_fps: Option<u32>,
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            move_forward: "W".into(),
            move_back: "S".into(),
            move_left: "A".into(),
            move_right: "D".into(),
            ability_keys: ["1".into(), "2".into(), "3".into(), "4".into()],
            rank_keys: ["F1", "F2", "F3", "F4"].map(str::to_owned),
            basic_attack: "Space".into(),
            cast_mode: CastMode::Quick,
            reticle_style: ReticleStyle::ThreeDimensional,
            reticle_color: [1.0, 0.82, 0.18],
            reticle_opacity: 0.7,
            mouse_sensitivity: 1.0,
            invert_y: false,
            camera_shake: true,
            debug_script_ui: cfg!(debug_assertions),
            ui_scale: 1.0,
            minimap_opacity: 1.0,
            reduced_motion: false,
            master_volume: 0.8,
            master_muted: false,
            music_volume: 1.0,
            effects_volume: 1.0,
            voice_volume: 1.0,
            music_muted: false,
            effects_muted: false,
            voice_muted: false,
            window_width: 1280,
            window_height: 720,
            window_position: None,
            window_maximized: false,
            dpi_scale: None,
            window_mode: DisplayMode::Windowed,
            vsync: false,
            monitor: None,
            speakers: None,
            microphone: None,
            max_fps: None,
        }
    }
}

mod frame_limit_setting {
    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(
        limit: &Option<u32>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_u32(limit.unwrap_or_default())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<u32>, D::Error> {
        u32::deserialize(deserializer).map(Some)
    }
}

#[derive(Resource)]
pub(crate) struct ClientSettings {
    values: PlayerSettings,
    bindings: Bindings,
    path: Option<PathBuf>,
    dirty: bool,
    last_save_failure: Option<Instant>,
}

impl Default for ClientSettings {
    fn default() -> Self {
        let values = PlayerSettings::default();
        let bindings = Bindings::parse(&values).expect("default controls must be valid");
        Self {
            values,
            bindings,
            path: None,
            dirty: false,
            last_save_failure: None,
        }
    }
}

impl ClientSettings {
    pub(crate) fn set_display_mode(&mut self, mode: DisplayMode) {
        if self.values.window_mode != mode {
            self.values.window_mode = mode;
            self.dirty = true;
        }
    }

    pub(crate) fn master_volume(&self) -> f32 {
        if self.values.master_muted {
            return 0.0;
        }
        if self.values.master_volume.is_finite() {
            self.values.master_volume.clamp(0.0, 1.0)
        } else {
            PlayerSettings::default().master_volume
        }
    }

    pub(crate) fn mouse_look(&self) -> (f32, bool) {
        let sensitivity = self.values.mouse_sensitivity;
        let sensitivity = if sensitivity.is_finite() {
            sensitivity.clamp(0.05, 10.0)
        } else {
            1.0
        };
        (sensitivity, self.values.invert_y)
    }

    pub(crate) fn bindings(&self) -> Bindings {
        self.bindings
    }

    pub(crate) fn rebind(&mut self, control: Control, key: KeyBinding) {
        self.bindings.rebind(&mut self.values, control, key);
        self.dirty = true;
    }

    pub(crate) fn values(&self) -> &PlayerSettings {
        &self.values
    }

    pub(crate) fn change(&mut self, update: impl FnOnce(&mut PlayerSettings)) {
        let mut updated = self.values.clone();
        update(&mut updated);
        if updated != self.values && valid(&updated) {
            self.bindings = Bindings::parse(&updated).expect("settings validated");
            self.values = updated;
            self.dirty = true;
        }
    }

    pub(crate) fn load_with_persistence(persist: bool) -> Result<Self, String> {
        let path = settings_path();
        let allow_legacy = std::env::var_os("CROSSWINDS_SETTINGS").is_none();
        Self::load_from_path(path, allow_legacy, persist)
    }

    fn load_from_path(
        path: Option<PathBuf>,
        allow_legacy_fallback: bool,
        persist: bool,
    ) -> Result<Self, String> {
        let local = path.as_deref().map(read_settings).transpose()?.flatten();
        let needs_save = persist && path.is_some() && local.is_none();
        // Preserve preferences written before the directory name was standardized.
        let previous = (path.is_some() && local.is_none())
            .then(|| path.as_ref()?.parent()?.parent())
            .flatten()
            .filter(|_| allow_legacy_fallback)
            .map(|base| read_settings(&base.join("Crosswinds/settings.ron")))
            .transpose()?
            .flatten();
        let values = match local.or(previous) {
            Some(values) => values,
            None => read_settings(Path::new("assets/settings.ron"))?.unwrap_or_default(),
        };
        let bindings = Bindings::parse(&values).expect("read_settings validates bindings");
        Ok(Self {
            values,
            bindings,
            path: persist.then_some(path).flatten(),
            dirty: needs_save,
            last_save_failure: None,
        })
    }

    pub(crate) fn save_failed(&self) -> bool {
        self.last_save_failure.is_some()
    }

    pub(crate) fn window(&self) -> Window {
        let mut resolution =
            WindowResolution::new(self.values.window_width, self.values.window_height);
        // With a physical size, give Winit an explicit scale until the OS
        // monitor scale is available in the display system.
        let initial_dpi = self.values.dpi_scale.unwrap_or(1.0).clamp(MIN_DPI, MAX_DPI);
        resolution.set_scale_factor_override(Some(initial_dpi));
        let min_inner = crate::too_small::global_minimum_pixels(initial_dpi, self.values.ui_scale)
            .as_vec2()
            / initial_dpi;
        let position = self
            .values
            .window_position
            .map(|[x, y]| IVec2::new(x, y))
            .filter(|pos| valid_observed_position(*pos))
            .map(WindowPosition::At)
            .unwrap_or(WindowPosition::Centered(MonitorSelection::Primary));
        Window {
            title: "Crosswinds".into(),
            visible: false,
            position,
            resolution,
            resize_constraints: bevy::window::WindowResizeConstraints {
                min_width: min_inner.x,
                min_height: min_inner.y,
                max_width: MAX_VIDEO_SIZE.x as f32,
                max_height: MAX_VIDEO_SIZE.y as f32,
            },
            present_mode: if self.values.vsync {
                PresentMode::AutoVsync
            } else {
                PresentMode::AutoNoVsync
            },
            ..default()
        }
    }
}

pub(crate) fn should_persist_settings(
    scripted: bool,
    capture_requested: bool,
    codex_thread: bool,
    explicit_settings_env: bool,
) -> bool {
    if scripted || capture_requested {
        return false;
    }
    if codex_thread && !explicit_settings_env {
        return false;
    }
    true
}

fn settings_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("CROSSWINDS_SETTINGS") {
        return Some(PathBuf::from(path));
    }

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    let base = dirs::data_local_dir();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let base = dirs::config_dir();
    base.map(|base| base.join("crosswinds").join("settings.ron"))
}

fn read_settings(path: &Path) -> Result<Option<PlayerSettings>, String> {
    let source = match fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Could not read {}: {error}", path.display())),
    };
    let settings = ron::from_str::<PlayerSettings>(&source)
        .map_err(|error| format!("Could not parse {}: {error}", path.display()))?;
    if let Some(error) = display_error(&settings) {
        return Err(format!(
            "Invalid display settings in {}: {error}",
            path.display()
        ));
    }
    if !valid(&settings) {
        return Err(format!("Invalid settings in {}", path.display()));
    }
    Ok(Some(settings))
}

pub(crate) fn video_size_allowed(size: UVec2) -> bool {
    size.cmpgt(UVec2::ZERO).all() && size.cmple(MAX_VIDEO_SIZE).all()
}

fn display_error(settings: &PlayerSettings) -> Option<String> {
    let (width, height) = (settings.window_width, settings.window_height);
    if !video_size_allowed(UVec2::new(width, height)) {
        return Some(format!(
            "{width} × {height} is outside the supported range of 1 × 1 through 7680 × 4320 pixels."
        ));
    }
    settings
        .dpi_scale
        .filter(|scale| !(MIN_DPI..=MAX_DPI).contains(scale))
        .map(|scale| {
            format!("DPI scale {scale}× is outside the supported range of 0.5× through 4×.")
        })
}

fn valid(settings: &PlayerSettings) -> bool {
    display_error(settings).is_none()
        && settings.mouse_sensitivity.is_finite()
        && (0.05..=10.0).contains(&settings.mouse_sensitivity)
        && settings.master_volume.is_finite()
        && (0.0..=1.0).contains(&settings.master_volume)
        && [
            settings.music_volume,
            settings.effects_volume,
            settings.voice_volume,
        ]
        .into_iter()
        .all(|value| value.is_finite() && (0.0..=1.0).contains(&value))
        && (0.75..=1.5).contains(&settings.ui_scale)
        && (0.0..=1.0).contains(&settings.minimap_opacity)
        && (0.0..=1.0).contains(&settings.reticle_opacity)
        && settings
            .reticle_color
            .iter()
            .all(|channel| (0.0..=1.0).contains(channel))
        && Bindings::parse(settings).is_some()
}

fn save_settings(path: &Path, values: &PlayerSettings) -> io::Result<()> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    let text = ron::ser::to_string_pretty(values, ron::ser::PrettyConfig::default())
        .map_err(io::Error::other)?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, text)?;
    fs::rename(&temporary, path)?;
    Ok(())
}

pub(crate) fn flush(mut settings: ResMut<ClientSettings>) {
    if !settings.dirty
        || settings
            .last_save_failure
            .is_some_and(|attempt| attempt.elapsed() < Duration::from_secs(2))
    {
        return;
    }
    if let Some(path) = settings.path.as_deref()
        && let Err(error) = save_settings(path, &settings.values)
    {
        warn!("Could not save {}: {error}", path.display());
        if let Some(meter) = gotel::process::meter("crosswinds") {
            meter
                .u64_counter("settings.save_failures")
                .build()
                .add(1, &[]);
        }
        settings.last_save_failure = Some(Instant::now());
        return;
    }
    settings.dirty = false;
    settings.last_save_failure = None;
}

fn exact_mode(modes: &[VideoMode], size: UVec2) -> Option<VideoMode> {
    modes
        .iter()
        .copied()
        .filter(|mode| mode.physical_size == size)
        .max_by_key(|mode| (mode.refresh_rate_millihertz, mode.bit_depth))
}

pub(crate) type Monitors<'w, 's> = Query<'w, 's, (Entity, &'static Monitor, Has<PrimaryMonitor>)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MonitorRect {
    position: IVec2,
    size: UVec2,
    primary: bool,
}

fn monitor_rects(monitors: &Monitors) -> Vec<MonitorRect> {
    monitors
        .iter()
        .map(|(_, monitor, primary)| MonitorRect {
            position: monitor.physical_position,
            size: monitor_size(monitor),
            primary,
        })
        .collect()
}

/// Ensures a restored desktop position leaves the window's titlebar grabbable
/// and body visible on at least one connected monitor. Positions already on a
/// connected monitor (including slight DWM frame shadow overhangs at screen
/// edges) are kept verbatim; off-screen or disconnected-monitor coordinates
/// are clamped onto the nearest connected monitor.
fn clamp_window_position(
    pos: IVec2,
    inner_size: UVec2,
    chrome: UVec2,
    monitors: &[MonitorRect],
) -> IVec2 {
    if monitors.is_empty() {
        return pos;
    }
    let outer = inner_size.saturating_add(chrome).max(UVec2::ONE);
    let outer_w = i64::from(outer.x);
    let outer_h = i64::from(outer.y);
    let titlebar_h = i64::from(chrome.y.max(32)).min(outer_h);
    let min_visible_x = (outer_w / 4).clamp(64, 160).min(outer_w);
    let min_visible_title_y = titlebar_h.min(24);
    let min_visible_body_y = outer_h.min(64);

    let win_left = i64::from(pos.x);
    let win_top = i64::from(pos.y);
    let win_right = win_left + outer_w;
    let win_bottom = win_top + outer_h;
    let title_bottom = win_top + titlebar_h;

    let visible_on_any = monitors.iter().any(|mon| {
        let mon_left = i64::from(mon.position.x);
        let mon_top = i64::from(mon.position.y);
        let mon_right = mon_left + i64::from(mon.size.x);
        let mon_bottom = mon_top + i64::from(mon.size.y);
        let overlap_x = (win_right.min(mon_right) - win_left.max(mon_left)).max(0);
        let title_overlap_y = (title_bottom.min(mon_bottom) - win_top.max(mon_top)).max(0);
        let body_overlap_y = (win_bottom.min(mon_bottom) - win_top.max(mon_top)).max(0);
        overlap_x >= min_visible_x
            && title_overlap_y >= min_visible_title_y
            && body_overlap_y >= min_visible_body_y
            && win_top >= mon_top - 16
    });
    if visible_on_any {
        return pos;
    }

    let center_x = win_left + outer_w / 2;
    let center_y = win_top + outer_h / 2;
    let nearest = monitors
        .iter()
        .min_by_key(|mon| {
            let mon_left = i64::from(mon.position.x);
            let mon_top = i64::from(mon.position.y);
            let mon_right = mon_left + i64::from(mon.size.x);
            let mon_bottom = mon_top + i64::from(mon.size.y);
            let nearest_x = center_x.clamp(mon_left, mon_right);
            let nearest_y = center_y.clamp(mon_top, mon_bottom);
            let dx = center_x - nearest_x;
            let dy = center_y - nearest_y;
            (
                dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)),
                !mon.primary,
            )
        })
        .expect("monitors is non-empty");

    let mon_left = i64::from(nearest.position.x);
    let mon_top = i64::from(nearest.position.y);
    let mon_right = mon_left + i64::from(nearest.size.x);
    let mon_bottom = mon_top + i64::from(nearest.size.y);
    let max_x = (mon_right - outer_w).max(mon_left);
    let max_y = (mon_bottom - outer_h).max(mon_top);
    IVec2::new(
        win_left.clamp(mon_left, max_x) as i32,
        win_top.clamp(mon_top, max_y) as i32,
    )
}

fn monitor_for_rect<'a>(
    position: Option<IVec2>,
    size: UVec2,
    monitors: &'a Monitors,
) -> Option<(Entity, &'a Monitor)> {
    let position = position.map(IVec2::as_i64vec2);
    let size = size.as_i64vec2();
    monitors
        .iter()
        .max_by_key(|(_, monitor, primary)| {
            let area = position.map_or(0, |start| {
                let monitor_start = monitor.physical_position.as_i64vec2();
                let monitor_end = monitor_start
                    + I64Vec2::new(
                        i64::from(monitor.physical_width),
                        i64::from(monitor.physical_height),
                    );
                let overlap =
                    (monitor_end.min(start + size) - monitor_start.max(start)).max(I64Vec2::ZERO);
                overlap.x * overlap.y
            });
            (area, *primary)
        })
        .map(|(entity, monitor, _)| (entity, monitor))
}

pub(crate) fn current_monitor<'a>(
    window: &Window,
    monitors: &'a Monitors,
) -> Option<(Entity, &'a Monitor)> {
    let position = match window.position {
        WindowPosition::At(position) => Some(position),
        _ => None,
    };
    monitor_for_rect(position, window.physical_size(), monitors)
}

pub(crate) fn monitor_size(monitor: &Monitor) -> UVec2 {
    UVec2::new(monitor.physical_width, monitor.physical_height)
}

/// Cached OS window decoration overhead (frame borders + titlebar height) in
/// physical pixels, measured live from Winit when decorated and falling back
/// to OS-specific metrics otherwise.
#[derive(Resource, Default, Clone, Copy, Debug)]
pub(crate) struct WindowChrome {
    measured: Option<UVec2>,
}

impl WindowChrome {
    pub(crate) fn record(&mut self, chrome: UVec2) {
        self.measured = Some(chrome);
    }

    pub(crate) fn size(&self, native_scale: f32) -> UVec2 {
        self.measured
            .unwrap_or_else(|| estimated_window_chrome(native_scale))
    }
}

fn measure_winit_chrome(window_entity: Entity) -> Option<UVec2> {
    bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
        let winit_window = windows.get_window(window_entity)?;
        let inner = winit_window.inner_size();
        let outer = winit_window.outer_size();
        let width = outer.width.saturating_sub(inner.width);
        let height = outer.height.saturating_sub(inner.height);
        (height > 0).then_some(UVec2::new(width, height))
    })
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn linux_titlebar_logical_height(desktop: Option<&str>, tiling_wm: bool) -> f32 {
    if let Some(desktop) = desktop {
        let lower = desktop.to_ascii_lowercase();
        if ["hyprland", "sway", "i3", "bspwm", "dwm"]
            .iter()
            .any(|wm| lower.contains(wm))
        {
            return 0.0;
        }
        if ["gnome", "unity", "pantheon", "budgie"]
            .iter()
            .any(|de| lower.contains(de))
        {
            return 38.0;
        }
        if ["kde", "plasma", "xfce", "mate", "cinnamon", "lxqt"]
            .iter()
            .any(|de| lower.contains(de))
        {
            return 30.0;
        }
    }
    if tiling_wm { 0.0 } else { 32.0 }
}

/// OS-specific fallback estimate for decorated window frame + titlebar size in
/// physical pixels when Winit cannot measure `outer_size - inner_size` yet.
pub(crate) fn estimated_window_chrome(native_scale: f32) -> UVec2 {
    let scale = native_scale.clamp(MIN_DPI, MAX_DPI);
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetSystemMetrics, SM_CXPADDEDBORDER, SM_CXSIZEFRAME, SM_CYCAPTION, SM_CYSIZEFRAME,
        };
        let caption = unsafe { GetSystemMetrics(SM_CYCAPTION) }.max(0) as u32;
        let frame_x = unsafe { GetSystemMetrics(SM_CXSIZEFRAME) }.max(0) as u32;
        let frame_y = unsafe { GetSystemMetrics(SM_CYSIZEFRAME) }.max(0) as u32;
        let padded = unsafe { GetSystemMetrics(SM_CXPADDEDBORDER) }.max(0) as u32;
        let width = 2 * (frame_x + padded);
        let height = caption + 2 * (frame_y + padded);
        if height > 0 {
            return UVec2::new(width, height);
        }
        UVec2::new((16.0 * scale).ceil() as u32, (39.0 * scale).ceil() as u32)
    }
    #[cfg(target_os = "macos")]
    {
        UVec2::new(0, (28.0 * scale).ceil() as u32)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP")
            .ok()
            .or_else(|| std::env::var("DESKTOP_SESSION").ok());
        let tiling_wm = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
            || std::env::var_os("SWAYSOCK").is_some()
            || std::env::var_os("I3SOCK").is_some();
        let logical_height = linux_titlebar_logical_height(desktop.as_deref(), tiling_wm);
        UVec2::new(0, (logical_height * scale).ceil() as u32)
    }
}

/// Computes `(min_inner_px, max_monitor_inner_px)` for the current monitor.
///
/// On normal monitors, `min_inner_px == min_fullscreen`. On a tight monitor
/// that fits `min_fullscreen` in fullscreen but cannot also fit the OS titlebar
/// height on top of `min_fullscreen`, a decorated windowed view scales its
/// allowed inner range down to `monitor - chrome` so the user can transition
/// cleanly between fullscreen-with-titlebar and the actual minimum.
pub(crate) fn windowed_inner_bounds(
    monitor_size: Option<UVec2>,
    min_fullscreen: UVec2,
    chrome: UVec2,
    decorated_windowed: bool,
) -> (UVec2, UVec2) {
    let clamped_min = min_fullscreen.min(MAX_VIDEO_SIZE);
    match monitor_size {
        Some(mon) => {
            let mon_clamped = mon.min(MAX_VIDEO_SIZE);
            if decorated_windowed {
                let decorated_max = mon_clamped.saturating_sub(chrome).max(UVec2::ONE);
                (clamped_min.min(decorated_max), decorated_max)
            } else {
                (clamped_min.min(mon_clamped), mon_clamped)
            }
        }
        None => (clamped_min, MAX_VIDEO_SIZE),
    }
}

pub(crate) fn resolution_presets(monitor: Option<&Monitor>, mode: DisplayMode) -> Vec<UVec2> {
    const HEIGHTS: [u32; 10] = [540, 720, 900, 1080, 1440, 1800, 2160, 2880, 3600, 4320];
    let mut presets = Vec::new();
    if mode != DisplayMode::Fullscreen {
        let desktop = monitor.map_or(UVec2::new(1920, 1080), monitor_size);
        presets.extend(
            HEIGHTS
                .map(|height| UVec2::new(height * 16 / 9, height))
                .into_iter()
                .filter(|size| size.cmple(desktop).all()),
        );
    }
    if let Some(monitor) = monitor {
        presets.extend(
            monitor
                .video_modes
                .iter()
                .map(|mode| mode.physical_size)
                .filter(|size| {
                    size.y >= 540
                        && video_size_allowed(*size)
                        && size.x * 9 == size.y * 16
                        && (mode == DisplayMode::Fullscreen
                            || size.cmple(monitor_size(monitor)).all())
                }),
        );
        // On tight monitors smaller than 960 × 540 that still fit our global
        // minimum layout, expose usable presets from the minimum up to
        // fullscreen-with-titlebar (or monitor video modes in fullscreen).
        if presets.is_empty() {
            let native_scale = (monitor.scale_factor as f32).clamp(MIN_DPI, MAX_DPI);
            let min_fullscreen = crate::too_small::global_minimum_pixels(native_scale, 1.0);
            let mon = monitor_size(monitor);
            if mon.cmpge(min_fullscreen).all() {
                if mode == DisplayMode::Fullscreen {
                    presets.extend(monitor.video_modes.iter().map(|m| m.physical_size).filter(
                        |size| video_size_allowed(*size) && size.cmpge(min_fullscreen).all(),
                    ));
                } else {
                    let chrome = estimated_window_chrome(native_scale);
                    let (min_inner, max_inner) =
                        windowed_inner_bounds(Some(mon), min_fullscreen, chrome, true);
                    for candidate in [min_inner, max_inner] {
                        if video_size_allowed(candidate) {
                            presets.push(candidate);
                        }
                    }
                }
            }
        }
    }
    presets.sort_unstable_by_key(|size| (size.x, size.y));
    presets.dedup();
    presets
}

#[derive(Resource, Default)]
pub(crate) struct DisplayNotice(pub(crate) Option<&'static str>);

pub(crate) fn mode_available(mode: DisplayMode, monitor: Option<&Monitor>) -> bool {
    match mode {
        DisplayMode::Windowed => true,
        DisplayMode::FullscreenWindowed => {
            monitor.is_some_and(|monitor| video_size_allowed(monitor_size(monitor)))
        }
        DisplayMode::Fullscreen => !resolution_presets(monitor, mode).is_empty(),
    }
}

pub(crate) fn select_mode(
    settings: &mut ClientSettings,
    mode: DisplayMode,
    monitor: Option<&Monitor>,
) {
    if !mode_available(mode, monitor) {
        return;
    }
    if mode == DisplayMode::Fullscreen {
        let current = UVec2::new(settings.values.window_width, settings.values.window_height);
        if let Some(size) = resolution_presets(monitor, mode)
            .into_iter()
            .min_by_key(|size| {
                u64::from(size.x.abs_diff(current.x)) + u64::from(size.y.abs_diff(current.y))
            })
        {
            settings.change(|values| {
                values.window_mode = mode;
                values.window_width = size.x;
                values.window_height = size.y;
            });
        }
    } else if mode == DisplayMode::Windowed
        && settings.values.window_mode == DisplayMode::FullscreenWindowed
    {
        settings.change(|values| {
            values.window_mode = DisplayMode::Windowed;
            values.window_maximized = false;
        });
    } else {
        settings.set_display_mode(mode);
    }
}

pub(crate) fn select_display_mode(
    keys: Res<ButtonInput<KeyCode>>,
    mut settings: ResMut<ClientSettings>,
    windows: Query<&Window, With<PrimaryWindow>>,
    monitors: Monitors,
) {
    for (key, mode) in [
        (KeyCode::F9, DisplayMode::Windowed),
        (KeyCode::F10, DisplayMode::FullscreenWindowed),
        (KeyCode::F11, DisplayMode::Fullscreen),
    ] {
        if keys.just_pressed(key) {
            let monitor = windows
                .single()
                .ok()
                .and_then(|window| current_monitor(window, &monitors));
            select_mode(&mut settings, mode, monitor.map(|(_, monitor)| monitor));
        }
    }
}

#[derive(Default, PartialEq, Eq, Debug, Clone, Copy)]
pub(crate) enum DisplayChange {
    #[default]
    Pending,
    RestoringWindow,
    Handled(DisplayMode, UVec2, bool, Option<Entity>),
}

/// Coordinates applying persisted display settings with observing OS-driven
/// window moves, resizes, monitor changes, and maximize toggles so the two
/// never fight each other.
#[derive(Resource, Default)]
pub(crate) struct DisplaySync {
    change: DisplayChange,
    validated_with_monitors: bool,
    logged_monitor_fallback: bool,
    reapply_after_reveal: bool,
    fullscreen_after_reveal: bool,
    was_visible: bool,
    startup_settle_until: Option<Instant>,
    pending_unmaximize_restore: Option<(UVec2, Option<IVec2>, bool, Instant)>,
    pending_maximize: Option<(bool, Instant)>,
    pending_size: Option<(UVec2, Instant)>,
    pending_position: Option<(IVec2, Instant)>,
    pending_monitor: Option<(DeviceSelection, Instant)>,
    last_observed_maximized: Option<bool>,
    last_observed_size: Option<UVec2>,
    last_observed_position: Option<IVec2>,
    last_observed_monitor: Option<DeviceSelection>,
    pending_resize: Option<(UVec2, Instant)>,
    pending_move: Option<(IVec2, Instant)>,
    pending_monitor_change: Option<(DeviceSelection, Instant)>,
    last_poll: Option<Instant>,
}

impl DisplaySync {
    fn mark_applied(
        &mut self,
        mode: DisplayMode,
        size: UVec2,
        maximized: bool,
        monitor: Option<Entity>,
    ) {
        self.change = DisplayChange::Handled(mode, size, maximized, monitor);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ObservedWindowState {
    physical_size: UVec2,
    outer_position: Option<IVec2>,
    monitor: Option<DeviceSelection>,
    maximized: bool,
    minimized: bool,
    fullscreen: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum WindowStateUpdate {
    WindowedGeometry {
        size: Option<UVec2>,
        position: Option<IVec2>,
        monitor: Option<DeviceSelection>,
    },
    MonitorChanged(DeviceSelection),
    WindowedMaximized(bool),
    UnmaximizeFullscreenWindowed,
}

fn observe_winit_maximized(window_entity: Entity) -> Option<bool> {
    bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
        let winit_window = windows.get_window(window_entity)?;
        Some(winit_window.is_maximized())
    })
}

fn observe_winit_fullscreen(window_entity: Entity) -> Option<bool> {
    bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
        let winit_window = windows.get_window(window_entity)?;
        Some(winit_window.fullscreen().is_some())
    })
}

fn is_wayland_window(window_entity: Entity) -> bool {
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if std::env::var_os("WAYLAND_DISPLAY").is_none()
            || std::env::var("WINIT_UNIX_BACKEND")
                .is_ok_and(|backend| backend.eq_ignore_ascii_case("x11"))
        {
            return false;
        }
        bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
            windows
                .get_window(window_entity)
                .is_some_and(|winit_window| winit_window.outer_position().is_err())
        })
    }
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    {
        let _ = window_entity;
        false
    }
}

fn apply_winit_outer_position(window_entity: Entity, pos: IVec2) {
    bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
        let Some(winit_window) = windows.get_window(window_entity) else {
            return;
        };
        if let Ok(mut current) = winit_window.outer_position()
            && (current.x != pos.x || current.y != pos.y)
        {
            current.x = pos.x;
            current.y = pos.y;
            winit_window.set_outer_position(current);
        }
    });
}

fn apply_winit_inner_size(window_entity: Entity, size: UVec2) {
    bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
        let Some(winit_window) = windows.get_window(window_entity) else {
            return;
        };
        let mut current = winit_window.inner_size();
        if current.width != size.x || current.height != size.y {
            current.width = size.x;
            current.height = size.y;
            let _ = winit_window.request_inner_size(current);
        }
    });
}

fn observe_winit_window(
    window_entity: Entity,
    monitor: Option<DeviceSelection>,
) -> Option<ObservedWindowState> {
    bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
        let winit_window = windows.get_window(window_entity)?;
        let inner = winit_window.inner_size();
        let outer_position = winit_window
            .outer_position()
            .ok()
            .map(|pos| IVec2::new(pos.x, pos.y));
        Some(ObservedWindowState {
            physical_size: UVec2::new(inner.width, inner.height),
            outer_position,
            monitor,
            maximized: winit_window.is_maximized(),
            minimized: winit_window.is_minimized().unwrap_or(false),
            fullscreen: winit_window.fullscreen().is_some(),
        })
    })
}

fn position_overlaps_monitor(
    pos: IVec2,
    inner_size: UVec2,
    chrome: UVec2,
    monitor: &MonitorEntry,
) -> bool {
    let rect = MonitorRect {
        position: monitor.position,
        size: monitor.size,
        primary: monitor.entry.is_default,
    };
    clamp_window_position(pos, inner_size, chrome, &[rect]) == pos
}

fn resolve_target_position_for_monitor(
    saved_position: Option<IVec2>,
    target_size: UVec2,
    chrome_px: UVec2,
    rects: &[MonitorRect],
    explicit_monitor: Option<&MonitorEntry>,
) -> (Option<IVec2>, bool) {
    if let Some(target_mon) = explicit_monitor {
        if let Some(pos) = saved_position
            && position_overlaps_monitor(pos, target_size, chrome_px, target_mon)
        {
            return (Some(pos), false);
        }
        let outer = target_size.saturating_add(chrome_px);
        let centered =
            devices::centered_position_on_monitor(target_mon.position, target_mon.size, outer);
        return (Some(centered), saved_position != Some(centered));
    }
    let clamped =
        saved_position.map(|pos| clamp_window_position(pos, target_size, chrome_px, rects));
    let changed = saved_position.is_some() && clamped != saved_position;
    (clamped, changed)
}

fn valid_observed_position(pos: IVec2) -> bool {
    pos.x > MINIMIZED_COORD_SENTINEL && pos.y > MINIMIZED_COORD_SENTINEL
}

fn record_display_applied(
    mode: DisplayMode,
    maximized: bool,
    startup: bool,
    size: UVec2,
    has_position: bool,
    position_clamped: bool,
) {
    let span = gotel::process::Span::at(
        "window.display_applied",
        SpanKind::Internal,
        &Context::current(),
        std::time::SystemTime::now(),
    );
    span.attribute("window.mode", mode.telemetry_label());
    span.attribute("window.maximized", maximized);
    span.attribute("window.startup", startup);
    span.attribute("window.width", i64::from(size.x));
    span.attribute("window.height", i64::from(size.y));
    span.attribute("window.has_position", has_position);
    span.attribute("window.position_clamped", position_clamped);
    span.finish("applied", None);
    if let Some(meter) = gotel::process::meter("crosswinds") {
        meter.u64_counter("window.display_applied").build().add(
            1,
            &[
                KeyValue::new("mode", mode.telemetry_label()),
                KeyValue::new("maximized", maximized),
                KeyValue::new("startup", startup),
            ],
        );
    }
}

fn record_window_settings_change(
    setting_name: &'static str,
    mode: DisplayMode,
    maximized: bool,
    size: UVec2,
) {
    let span = gotel::process::Span::at(
        "settings.changed",
        SpanKind::Internal,
        &Context::current(),
        std::time::SystemTime::now(),
    );
    span.attribute("settings.name", setting_name);
    span.attribute("settings.control", "os_window");
    span.attribute("window.mode", mode.telemetry_label());
    span.attribute("window.maximized", maximized);
    span.attribute("window.width", i64::from(size.x));
    span.attribute("window.height", i64::from(size.y));
    span.finish("updated", None);
    if let Some(meter) = gotel::process::meter("crosswinds") {
        meter.u64_counter("window.state_persisted").build().add(
            1,
            &[
                KeyValue::new("setting", setting_name),
                KeyValue::new("mode", mode.telemetry_label()),
                KeyValue::new("maximized", maximized),
            ],
        );
    }
}

/// Windows Winit applies maximize requests after mode changes, so a live
/// transition from a possibly maximized windowed state into exclusive
/// fullscreen restores the window first on one frame and switches video mode
/// on the next. At startup (`DisplayChange::Pending`) the newly created window
/// is not maximized unless Winit explicitly reports so, avoiding an unnecessary
/// extra frame that would also discard startup monitor/clamp context.
fn should_restore_window_before_exclusive_fullscreen(
    is_windows: bool,
    window_mode: WindowMode,
    change: DisplayChange,
    observed_maximized: Option<bool>,
) -> bool {
    is_windows
        && window_mode == WindowMode::Windowed
        && change != DisplayChange::RestoringWindow
        && (change != DisplayChange::Pending || observed_maximized == Some(true))
}

pub(crate) fn apply_display_mode(
    _main_thread: NonSendMarker,
    settings: Res<ClientSettings>,
    monitors: Monitors,
    changed_monitors: Query<(), Added<Monitor>>,
    mut removed_monitors: RemovedComponents<Monitor>,
    chrome: Option<Res<WindowChrome>>,
    cli_devices: Option<Res<CliDeviceOverrides>>,
    mut windows: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    sync: Option<ResMut<DisplaySync>>,
    mut fallback_sync: Local<DisplaySync>,
    mut notice: Option<ResMut<DisplayNotice>>,
) {
    if !changed_monitors.is_empty() || removed_monitors.read().next().is_some() {
        devices::invalidate_edid_cache();
    }
    let requested = settings.values.window_mode;
    let size = UVec2::new(settings.values.window_width, settings.values.window_height);
    let saved_position = settings
        .values
        .window_position
        .map(|[x, y]| IVec2::new(x, y))
        .filter(|pos| valid_observed_position(*pos));
    let Ok((window_entity, mut window)) = windows.single_mut() else {
        return;
    };
    let sync = match sync {
        Some(sync) => sync.into_inner(),
        None => &mut *fallback_sync,
    };
    let present_mode = if settings.values.vsync {
        PresentMode::AutoVsync
    } else {
        PresentMode::AutoNoVsync
    };
    if window.present_mode != present_mode {
        window.present_mode = present_mode;
    }
    let native_scale = window.resolution.base_scale_factor();
    let clamped_dpi = settings
        .values
        .dpi_scale
        .or_else(|| (native_scale > MAX_DPI).then_some(MAX_DPI));
    if window.resolution.scale_factor_override() != clamped_dpi {
        window.resolution.set_scale_factor_override(clamped_dpi);
    }

    let rects = monitor_rects(&monitors);
    let cli_monitor = cli_devices.as_deref().and_then(|c| c.monitor.as_deref());
    let has_explicit_monitor = cli_monitor.is_some() || settings.values.monitor.is_some();
    let monitor_entries = if has_explicit_monitor {
        devices::enumerate_monitors(&monitors)
    } else {
        Vec::new()
    };
    let (resolved_monitor_entry, monitor_fallback) = if has_explicit_monitor {
        devices::resolve_monitor_entry(
            &monitor_entries,
            settings.values.monitor.as_ref(),
            cli_monitor,
        )
    } else {
        (None, false)
    };
    if monitor_fallback && !sync.logged_monitor_fallback {
        warn!("Selected monitor is unavailable; falling back to OS default.");
        sync.logged_monitor_fallback = true;
    } else if !monitor_fallback {
        sync.logged_monitor_fallback = false;
    }
    let chrome_px = chrome.as_deref().map_or_else(
        || estimated_window_chrome(native_scale.max(MIN_DPI)),
        |c| c.size(native_scale.max(MIN_DPI)),
    );
    let (resolved_position, _) = resolve_target_position_for_monitor(
        saved_position,
        size,
        chrome_px,
        &rects,
        resolved_monitor_entry,
    );
    let is_startup = sync.change == DisplayChange::Pending;
    let monitor = if let Some(target_mon) = resolved_monitor_entry {
        monitors
            .get(target_mon.entity)
            .ok()
            .map(|(entity, monitor, _)| (entity, monitor))
    } else if is_startup && resolved_position.is_some() {
        monitor_for_rect(resolved_position, size, &monitors)
    } else {
        current_monitor(&window, &monitors)
    };
    let monitor_entity = monitor.map(|(entity, _)| entity);

    let mode_error = match (requested, monitor) {
        (DisplayMode::FullscreenWindowed, Some((_, monitor)))
            if !video_size_allowed(monitor_size(monitor)) =>
        {
            Some("Fullscreen windowed is unavailable above 7680 × 4320.")
        }
        (DisplayMode::Fullscreen, Some((_, monitor)))
            if exact_mode(&monitor.video_modes, size).is_none() =>
        {
            Some("This monitor does not support the selected fullscreen resolution.")
        }
        _ => None,
    };
    if let Some(notice) = notice.as_deref_mut() {
        let message = mode_error.or_else(|| {
            (native_scale > MAX_DPI && settings.values.dpi_scale.is_none())
                .then_some("Automatic DPI is limited to 4× on this monitor.")
        });
        if notice.0 != message {
            notice.0 = message;
            if let Some(message) = message {
                warn!("{message}");
            }
        }
    }
    if requested != DisplayMode::Windowed && monitor.is_none() {
        return;
    }
    let applied = if mode_error.is_some() {
        DisplayMode::Windowed
    } else {
        requested
    };
    let maximized = match applied {
        DisplayMode::FullscreenWindowed => true,
        DisplayMode::Windowed => mode_error.is_none() && settings.values.window_maximized,
        DisplayMode::Fullscreen => false,
    };
    let tracked_monitor_entity = if applied != DisplayMode::Windowed || has_explicit_monitor {
        monitor_entity
    } else {
        None
    };
    let handled = DisplayChange::Handled(applied, size, maximized, tracked_monitor_entity);
    let now = Instant::now();
    let needs_monitor_validation = !sync.validated_with_monitors && !rects.is_empty();

    if sync.change == handled && !needs_monitor_validation {
        // Complete deferred unmaximize -> size/position restore (and optional
        // re-maximize after moving monitors) once Winit reports the window is
        // no longer maximized.
        if let Some((target_size, target_pos, remaximize, started_at)) =
            sync.pending_unmaximize_restore
            && (observe_winit_maximized(window_entity) != Some(true)
                || now.saturating_duration_since(started_at) >= UNMAXIMIZE_RESTORE_TIMEOUT)
        {
            sync.pending_unmaximize_restore = None;
            if let Some(pos) = target_pos {
                window.position = WindowPosition::At(pos);
                apply_winit_outer_position(window_entity, pos);
                sync.last_observed_position = Some(pos);
                sync.pending_position = Some((pos, now));
            }
            if !remaximize {
                window
                    .resolution
                    .set_physical_resolution(target_size.x, target_size.y);
                apply_winit_inner_size(window_entity, target_size);
                sync.last_observed_size = Some(target_size);
                sync.pending_size = Some((target_size, now));
            } else {
                window.set_maximized(true);
                sync.pending_maximize = Some((true, now));
            }
        }

        // X11 and some Wayland/Windows WMs ignore maximize, fullscreen, or
        // position requests sent while the window is unmapped (`visible: false`).
        // Re-verify once on the frame after reveal and start pending/settle
        // timers from the reveal instant instead of before shader warmup.
        if sync.reapply_after_reveal && sync.was_visible && window.visible {
            sync.reapply_after_reveal = false;
            sync.startup_settle_until = Some(now + STARTUP_SETTLE_GRACE);
            if let Some((expected, _)) = sync.pending_maximize {
                sync.pending_maximize = Some((expected, now));
            }
            if let Some((expected, _)) = sync.pending_size {
                sync.pending_size = Some((expected, now));
            }
            if let Some((expected, _)) = sync.pending_position {
                sync.pending_position = Some((expected, now));
            }
            if let Some((expected, _)) = sync.pending_monitor.clone() {
                sync.pending_monitor = Some((expected, now));
            }
            match applied {
                DisplayMode::Fullscreen => {
                    if sync.fullscreen_after_reveal
                        && observe_winit_fullscreen(window_entity) == Some(false)
                    {
                        sync.fullscreen_after_reveal = false;
                        window.mode = WindowMode::Windowed;
                        sync.change = DisplayChange::Pending;
                    } else {
                        sync.fullscreen_after_reveal = false;
                    }
                }
                DisplayMode::Windowed | DisplayMode::FullscreenWindowed if maximized => {
                    match observe_winit_maximized(window_entity) {
                        Some(false) => {
                            if let Some(pos) = resolved_position {
                                window.position = WindowPosition::At(pos);
                                apply_winit_outer_position(window_entity, pos);
                            }
                            window.set_maximized(true);
                            sync.pending_maximize = Some((true, now));
                        }
                        Some(true) => {
                            sync.pending_maximize = None;
                            sync.last_observed_maximized = Some(true);
                        }
                        None => {}
                    }
                }
                DisplayMode::Windowed | DisplayMode::FullscreenWindowed => {
                    if let Some(pos) = resolved_position {
                        window.position = WindowPosition::At(pos);
                        apply_winit_outer_position(window_entity, pos);
                        sync.pending_position = Some((pos, now));
                    }
                }
            }
        }
        sync.was_visible = window.visible;
        return;
    }

    let previous_monitor_entity = match sync.change {
        DisplayChange::Handled(_, _, _, prev_mon) => prev_mon,
        _ => None,
    };
    let monitor_changed = has_explicit_monitor
        && monitor_entity.is_some()
        && monitor_entity != previous_monitor_entity;

    sync.validated_with_monitors = !rects.is_empty();
    let mut applied_size = size;
    let mut position_clamped = false;
    match applied {
        DisplayMode::Windowed | DisplayMode::FullscreenWindowed => {
            let leaving_fullscreen = window.mode != WindowMode::Windowed;
            let effective_dpi = window.scale_factor().clamp(MIN_DPI, MAX_DPI);
            let min_fullscreen =
                crate::too_small::global_minimum_pixels(effective_dpi, settings.values.ui_scale);
            let target = if let Some((_, mon)) = monitor {
                let mon_px = monitor_size(mon);
                let (min_inner, max_inner) =
                    windowed_inner_bounds(Some(mon_px), min_fullscreen, chrome_px, true);
                size.clamp(min_inner, max_inner)
            } else {
                size
            };
            let (target_pos, pos_adjusted) = resolve_target_position_for_monitor(
                saved_position,
                target,
                chrome_px,
                &rects,
                resolved_monitor_entry,
            );
            position_clamped = pos_adjusted;

            let currently_maximized = observe_winit_maximized(window_entity) == Some(true);

            if currently_maximized
                && !is_startup
                && !leaving_fullscreen
                && (!maximized || monitor_changed)
            {
                // Unmaximize first; apply_display_mode applies size & position
                // (and re-maximizes if `maximized` is true) once Winit reports
                // `is_maximized() == false`.
                set_windowed_mode(&mut window, false);
                applied_size = target;
                sync.pending_unmaximize_restore = Some((target, target_pos, maximized, now));
                sync.pending_size = None;
                sync.pending_position = None;
            } else {
                set_windowed_mode(&mut window, maximized);
                sync.pending_unmaximize_restore = None;
                if let Some(pos) = target_pos
                    && (is_startup
                        || leaving_fullscreen
                        || needs_monitor_validation
                        || position_clamped
                        || monitor_changed)
                {
                    window.position = WindowPosition::At(pos);
                    if window.visible {
                        apply_winit_outer_position(window_entity, pos);
                    }
                    sync.last_observed_position = Some(pos);
                    sync.pending_position = Some((pos, now));
                }
                if (applied == DisplayMode::Windowed
                    && (!maximized || is_startup || leaving_fullscreen || needs_monitor_validation))
                    || (applied == DisplayMode::FullscreenWindowed
                        && (is_startup || leaving_fullscreen))
                {
                    applied_size = target;
                    let current_size = window.physical_size();
                    window
                        .resolution
                        .set_physical_resolution(target.x, target.y);
                    sync.last_observed_size = Some(target);
                    if applied == DisplayMode::Windowed && !maximized && current_size != target {
                        sync.pending_size = Some((target, now));
                    } else {
                        sync.pending_size = None;
                    }
                } else {
                    sync.pending_size = None;
                }
            }
            if let Some(target_mon) = resolved_monitor_entry {
                sync.pending_monitor = Some((target_mon.entry.selection(), now));
            }
            sync.pending_maximize = Some((maximized, now));
            sync.reapply_after_reveal = !window.visible;
            sync.fullscreen_after_reveal = false;
            sync.pending_resize = None;
            sync.pending_move = None;
            sync.pending_monitor_change = None;
        }
        DisplayMode::Fullscreen => {
            // Winit publishes monitor video modes after it starts.
            let Some((entity, monitor)) = monitor else {
                return;
            };
            if let Some(mode) = exact_mode(&monitor.video_modes, size) {
                // Winit applies maximize requests after mode changes. Restore first so
                // an exclusive Windows window cannot retain the maximized work area.
                if should_restore_window_before_exclusive_fullscreen(
                    cfg!(windows),
                    window.mode,
                    sync.change,
                    observe_winit_maximized(window_entity),
                ) {
                    window.set_maximized(false);
                    sync.change = DisplayChange::RestoringWindow;
                    sync.pending_maximize = Some((false, now));
                    sync.pending_size = None;
                    sync.pending_position = None;
                    sync.pending_resize = None;
                    sync.pending_move = None;
                    sync.pending_monitor_change = None;
                    sync.pending_unmaximize_restore = None;
                    sync.was_visible = window.visible;
                    return;
                }
                window.decorations = false;
                window.mode = if is_wayland_window(window_entity) {
                    // Winit ignores `Fullscreen::Exclusive` on Wayland; request
                    // borderless fullscreen (`xdg_toplevel::set_fullscreen`) on
                    // the target monitor so `DisplayMode::Fullscreen` actually
                    // enters full-display mode.
                    WindowMode::BorderlessFullscreen(MonitorSelection::Entity(entity))
                } else {
                    WindowMode::Fullscreen(
                        MonitorSelection::Entity(entity),
                        VideoModeSelection::Specific(mode),
                    )
                };
                if let Some(target_mon) = resolved_monitor_entry {
                    sync.pending_monitor = Some((target_mon.entry.selection(), now));
                }
                sync.pending_maximize = None;
                sync.pending_size = None;
                sync.pending_position = None;
                sync.pending_unmaximize_restore = None;
                sync.reapply_after_reveal = !window.visible;
                sync.fullscreen_after_reveal = !window.visible;
                sync.pending_resize = None;
                sync.pending_move = None;
                sync.pending_monitor_change = None;
                sync.last_observed_maximized = None;
                sync.last_observed_size = None;
                sync.last_observed_position = None;
            }
        }
    }
    sync.change = handled;
    sync.was_visible = window.visible;
    record_display_applied(
        applied,
        maximized,
        is_startup,
        applied_size,
        saved_position.is_some() || resolved_monitor_entry.is_some(),
        position_clamped,
    );
}

fn reconcile_window_state(
    observed: ObservedWindowState,
    window_mode_is_windowed: bool,
    now: Instant,
    exiting: bool,
    current: &PlayerSettings,
    sync: &mut DisplaySync,
) -> Option<WindowStateUpdate> {
    if sync.reapply_after_reveal || sync.pending_unmaximize_restore.is_some() {
        sync.pending_resize = None;
        sync.pending_move = None;
        sync.pending_monitor_change = None;
        return None;
    }
    if observed.minimized || observed.fullscreen || !window_mode_is_windowed {
        sync.pending_resize = None;
        sync.pending_move = None;
        sync.pending_monitor_change = None;
        return None;
    }
    if current.window_mode == DisplayMode::Fullscreen {
        sync.pending_resize = None;
        sync.pending_move = None;
        sync.pending_monitor_change = None;
        return None;
    }

    let observed_position = observed
        .outer_position
        .filter(|pos| valid_observed_position(*pos));
    let observed_monitor = observed.monitor;

    if let Some((expected, requested_at)) = sync.pending_maximize {
        if observed.maximized == expected
            || now.saturating_duration_since(requested_at) >= PENDING_MAXIMIZE_TIMEOUT
        {
            sync.pending_maximize = None;
            sync.last_observed_maximized = Some(observed.maximized);
            if !observed.maximized {
                if video_size_allowed(observed.physical_size) {
                    sync.last_observed_size = Some(observed.physical_size);
                }
                if let Some(pos) = observed_position {
                    sync.last_observed_position = Some(pos);
                }
            }
            if let Some(mon) = observed_monitor.clone() {
                sync.last_observed_monitor = Some(mon);
            }
            sync.pending_resize = None;
            sync.pending_move = None;
            sync.pending_monitor_change = None;
        } else {
            sync.pending_resize = None;
            sync.pending_move = None;
            sync.pending_monitor_change = None;
            return None;
        }
    }

    // Absorb startup map/configure/frame-gravity/compositor-placement events
    // after reveal without overwriting the saved settings.
    if let Some(settle_until) = sync.startup_settle_until {
        if now < settle_until {
            sync.last_observed_maximized = Some(observed.maximized);
            if let Some(mon) = observed_monitor {
                sync.last_observed_monitor = Some(mon);
            }
            if !observed.maximized
                && !current.window_maximized
                && current.window_mode == DisplayMode::Windowed
            {
                if video_size_allowed(observed.physical_size) {
                    sync.last_observed_size = Some(observed.physical_size);
                }
                if let Some(pos) = observed_position {
                    sync.last_observed_position = Some(pos);
                }
            }
            sync.pending_resize = None;
            sync.pending_move = None;
            sync.pending_monitor_change = None;
            return None;
        }
        sync.startup_settle_until = None;
        sync.pending_size = None;
        sync.pending_position = None;
        sync.pending_monitor = None;
    }

    let previous_maximized = sync.last_observed_maximized;
    sync.last_observed_maximized = Some(observed.maximized);
    if let Some(was_maximized) = previous_maximized
        && observed.maximized != was_maximized
    {
        sync.pending_resize = None;
        sync.pending_move = None;
        sync.pending_size = None;
        sync.pending_position = None;
        if let Some(mon) = observed_monitor.clone() {
            sync.last_observed_monitor = Some(mon);
        }
        match current.window_mode {
            DisplayMode::Windowed => {
                if !observed.maximized {
                    if video_size_allowed(observed.physical_size) {
                        sync.last_observed_size = Some(observed.physical_size);
                    }
                    if let Some(pos) = observed_position {
                        sync.last_observed_position = Some(pos);
                    }
                }
                return Some(WindowStateUpdate::WindowedMaximized(observed.maximized));
            }
            DisplayMode::FullscreenWindowed if !observed.maximized => {
                if video_size_allowed(observed.physical_size) {
                    sync.last_observed_size = Some(observed.physical_size);
                }
                if let Some(pos) = observed_position {
                    sync.last_observed_position = Some(pos);
                }
                return Some(WindowStateUpdate::UnmaximizeFullscreenWindowed);
            }
            _ => {}
        }
    }

    // Track live moves to a different monitor (both mouse drag and OS
    // keyboard shortcuts like Super+Shift+Left/Right), even when maximized
    // or in FullscreenWindowed.
    let mut track_monitor = true;
    if let Some((expected_mon, requested_at)) = sync.pending_monitor.clone() {
        if observed_monitor.as_ref() == Some(&expected_mon)
            || observed_monitor.is_none()
            || now.saturating_duration_since(requested_at) >= PENDING_MONITOR_TIMEOUT
        {
            sync.pending_monitor = None;
            if let Some(mon) = observed_monitor.clone() {
                sync.last_observed_monitor = Some(mon);
            }
            sync.pending_monitor_change = None;
        } else {
            track_monitor = false;
        }
    }

    if track_monitor && let Some(mon) = observed_monitor {
        match &sync.last_observed_monitor {
            None => {
                sync.last_observed_monitor = Some(mon);
            }
            Some(previous) if *previous != mon => {
                sync.last_observed_monitor = Some(mon.clone());
                sync.pending_monitor_change = Some((mon, now));
            }
            Some(_) => {}
        }
    }

    let commit_monitor = if let Some((new_mon, changed_at)) = sync.pending_monitor_change.clone()
        && (exiting || now.saturating_duration_since(changed_at) >= devices::MONITOR_SAVE_DEBOUNCE)
    {
        sync.pending_monitor_change = None;
        Some(new_mon)
    } else {
        None
    };

    if current.window_mode != DisplayMode::Windowed
        || observed.maximized
        || current.window_maximized
    {
        sync.pending_resize = None;
        sync.pending_move = None;
        return commit_monitor.map(WindowStateUpdate::MonitorChanged);
    }

    let mut track_size = true;
    if let Some((expected_size, requested_at)) = sync.pending_size {
        if observed.physical_size == expected_size
            || now.saturating_duration_since(requested_at) >= PENDING_SIZE_TIMEOUT
        {
            sync.pending_size = None;
            if video_size_allowed(observed.physical_size) {
                sync.last_observed_size = Some(observed.physical_size);
            }
            sync.pending_resize = None;
        } else {
            track_size = false;
        }
    }

    if track_size && video_size_allowed(observed.physical_size) {
        match sync.last_observed_size {
            None => {
                sync.last_observed_size = Some(observed.physical_size);
            }
            Some(previous) if observed.physical_size != previous => {
                sync.last_observed_size = Some(observed.physical_size);
                sync.pending_resize = Some((observed.physical_size, now));
            }
            Some(_) => {}
        }
    }

    let mut track_position = true;
    if let Some((expected_pos, requested_at)) = sync.pending_position {
        if observed_position == Some(expected_pos)
            || observed_position.is_none()
            || now.saturating_duration_since(requested_at) >= PENDING_POSITION_TIMEOUT
        {
            sync.pending_position = None;
            if let Some(pos) = observed_position {
                sync.last_observed_position = Some(pos);
            }
            sync.pending_move = None;
        } else {
            track_position = false;
        }
    }

    if track_position && let Some(pos) = observed_position {
        match sync.last_observed_position {
            None => {
                sync.last_observed_position = Some(pos);
            }
            Some(previous) if pos != previous => {
                sync.last_observed_position = Some(pos);
                sync.pending_move = Some((pos, now));
            }
            Some(_) => {}
        }
    }

    let commit_size = if let Some((new_size, changed_at)) = sync.pending_resize
        && (exiting || now.saturating_duration_since(changed_at) >= RESIZE_SAVE_DEBOUNCE)
    {
        sync.pending_resize = None;
        Some(new_size)
    } else {
        None
    };

    let commit_position = if let Some((new_pos, changed_at)) = sync.pending_move
        && (exiting || now.saturating_duration_since(changed_at) >= POSITION_SAVE_DEBOUNCE)
    {
        sync.pending_move = None;
        Some(new_pos)
    } else {
        None
    };

    if commit_size.is_some() || commit_position.is_some() || commit_monitor.is_some() {
        return Some(WindowStateUpdate::WindowedGeometry {
            size: commit_size,
            position: commit_position,
            monitor: commit_monitor,
        });
    }

    None
}

fn apply_window_state_update(
    update: WindowStateUpdate,
    settings: &mut ClientSettings,
    sync: &mut DisplaySync,
    observed_monitor_entity: Option<Entity>,
    has_cli_monitor: bool,
) {
    let tracked_monitor = |settings: &ClientSettings| {
        if settings.values().window_mode != DisplayMode::Windowed
            || settings.values().monitor.is_some()
            || has_cli_monitor
        {
            observed_monitor_entity
        } else {
            None
        }
    };
    match update {
        WindowStateUpdate::WindowedGeometry {
            size,
            position,
            monitor,
        } => {
            let valid_size = size.filter(|size| video_size_allowed(*size));
            let valid_pos = position.filter(|pos| valid_observed_position(*pos));
            let current_size = UVec2::new(
                settings.values().window_width,
                settings.values().window_height,
            );
            let current_pos = settings
                .values()
                .window_position
                .map(|[x, y]| IVec2::new(x, y));
            let size_changed = valid_size.is_some_and(|next| next != current_size);
            let pos_changed = valid_pos.is_some_and(|next| Some(next) != current_pos);
            let mon_changed = monitor
                .as_ref()
                .is_some_and(|next| settings.values().monitor.as_ref() != Some(next));
            if size_changed || pos_changed || mon_changed {
                settings.change(|values| {
                    if let Some(next_size) = valid_size {
                        values.window_width = next_size.x;
                        values.window_height = next_size.y;
                    }
                    if let Some(next_pos) = valid_pos {
                        values.window_position = Some([next_pos.x, next_pos.y]);
                    }
                    if let Some(next_mon) = monitor {
                        values.monitor = Some(next_mon);
                    }
                });
                let setting_name = match (size_changed, pos_changed, mon_changed) {
                    (false, false, true) => "monitor",
                    (true, false, false) => "window_size",
                    (false, true, false) => "window_position",
                    _ => "window_geometry",
                };
                record_window_settings_change(
                    setting_name,
                    settings.values().window_mode,
                    settings.values().window_maximized,
                    UVec2::new(
                        settings.values().window_width,
                        settings.values().window_height,
                    ),
                );
            }
            sync.mark_applied(
                DisplayMode::Windowed,
                UVec2::new(
                    settings.values().window_width,
                    settings.values().window_height,
                ),
                settings.values().window_maximized,
                tracked_monitor(settings),
            );
        }
        WindowStateUpdate::MonitorChanged(monitor) => {
            if settings.values().monitor.as_ref() != Some(&monitor) {
                settings.change(|values| {
                    values.monitor = Some(monitor);
                });
                record_window_settings_change(
                    "monitor",
                    settings.values().window_mode,
                    settings.values().window_maximized,
                    UVec2::new(
                        settings.values().window_width,
                        settings.values().window_height,
                    ),
                );
            }
            let applied_maximized = match settings.values().window_mode {
                DisplayMode::FullscreenWindowed => true,
                DisplayMode::Windowed => settings.values().window_maximized,
                DisplayMode::Fullscreen => false,
            };
            sync.mark_applied(
                settings.values().window_mode,
                UVec2::new(
                    settings.values().window_width,
                    settings.values().window_height,
                ),
                applied_maximized,
                tracked_monitor(settings),
            );
        }
        WindowStateUpdate::WindowedMaximized(maximized) => {
            if settings.values().window_maximized != maximized {
                settings.change(|values| {
                    values.window_maximized = maximized;
                });
                record_window_settings_change(
                    "window_maximized",
                    DisplayMode::Windowed,
                    maximized,
                    UVec2::new(
                        settings.values().window_width,
                        settings.values().window_height,
                    ),
                );
            }
            sync.mark_applied(
                DisplayMode::Windowed,
                UVec2::new(
                    settings.values().window_width,
                    settings.values().window_height,
                ),
                maximized,
                tracked_monitor(settings),
            );
        }
        WindowStateUpdate::UnmaximizeFullscreenWindowed => {
            if settings.values().window_mode != DisplayMode::Windowed
                || settings.values().window_maximized
            {
                settings.change(|values| {
                    values.window_mode = DisplayMode::Windowed;
                    values.window_maximized = false;
                });
                record_window_settings_change(
                    "window_mode",
                    DisplayMode::Windowed,
                    false,
                    UVec2::new(
                        settings.values().window_width,
                        settings.values().window_height,
                    ),
                );
            }
            sync.mark_applied(
                DisplayMode::Windowed,
                UVec2::new(
                    settings.values().window_width,
                    settings.values().window_height,
                ),
                false,
                tracked_monitor(settings),
            );
        }
    }
}

fn flush_pending_window_geometry(
    settings: &mut ClientSettings,
    sync: &mut DisplaySync,
    has_cli_monitor: bool,
) {
    let monitor = sync.pending_monitor_change.take().map(|(mon, _)| mon);
    if settings.values().window_mode != DisplayMode::Windowed || settings.values().window_maximized
    {
        sync.pending_resize = None;
        sync.pending_move = None;
        if let Some(mon) = monitor {
            apply_window_state_update(
                WindowStateUpdate::MonitorChanged(mon),
                settings,
                sync,
                None,
                has_cli_monitor,
            );
        }
        return;
    }
    let size = sync.pending_resize.take().map(|(size, _)| size);
    let position = sync.pending_move.take().map(|(pos, _)| pos);
    if size.is_some() || position.is_some() || monitor.is_some() {
        apply_window_state_update(
            WindowStateUpdate::WindowedGeometry {
                size,
                position,
                monitor,
            },
            settings,
            sync,
            None,
            has_cli_monitor,
        );
    }
}

/// Persists OS-driven window moves, resizes, monitor changes, and maximize
/// toggles back into `ClientSettings` so the next launch restores the player's
/// windowed geometry, monitor, maximize state, and display mode.
pub(crate) fn remember_window_state(
    _main_thread: NonSendMarker,
    mut settings: ResMut<ClientSettings>,
    mut sync: ResMut<DisplaySync>,
    monitors: Monitors,
    mut cli_devices: Option<ResMut<CliDeviceOverrides>>,
    windows: Query<(Entity, &Window, Option<&OnMonitor>), With<PrimaryWindow>>,
    mut resized: MessageReader<WindowResized>,
    mut moved: MessageReader<WindowMoved>,
    mut close_requests: MessageReader<WindowCloseRequested>,
    mut app_exits: MessageReader<AppExit>,
) {
    let now = Instant::now();
    let had_resize = resized.read().count() > 0;
    let had_move = moved.read().count() > 0;
    let exiting = close_requests.read().count() > 0 || app_exits.read().count() > 0;
    let has_cli_monitor = cli_devices.as_deref().is_some_and(|c| c.monitor.is_some());

    let Ok((window_entity, window, on_monitor)) = windows.single() else {
        if exiting {
            flush_pending_window_geometry(&mut settings, &mut sync, has_cli_monitor);
        }
        return;
    };

    if !window.visible {
        if exiting {
            flush_pending_window_geometry(&mut settings, &mut sync, has_cli_monitor);
        }
        return;
    }

    if sync.reapply_after_reveal || sync.pending_unmaximize_restore.is_some() {
        if exiting {
            flush_pending_window_geometry(&mut settings, &mut sync, has_cli_monitor);
        }
        return;
    }

    let should_poll = had_resize
        || had_move
        || exiting
        || sync.pending_maximize.is_some()
        || sync.pending_size.is_some()
        || sync.pending_position.is_some()
        || sync.pending_monitor.is_some()
        || sync.pending_resize.is_some()
        || sync.pending_move.is_some()
        || sync.pending_monitor_change.is_some()
        || sync.startup_settle_until.is_some()
        || sync.last_observed_maximized.is_none()
        || sync
            .last_poll
            .is_none_or(|last| now.saturating_duration_since(last) >= MAXIMIZE_POLL_INTERVAL);
    if !should_poll {
        return;
    }
    sync.last_poll = Some(now);

    let monitor_entries = devices::enumerate_monitors(&monitors);
    let current_mon_entity = on_monitor
        .map(|on| on.0)
        .or_else(|| current_monitor(window, &monitors).map(|(entity, _)| entity));
    let observed_monitor = current_mon_entity.and_then(|entity| {
        monitor_entries
            .iter()
            .find(|entry| entry.entity == entity)
            .map(|entry| entry.entry.selection())
    });

    let Some(observed) = observe_winit_window(window_entity, observed_monitor) else {
        if exiting {
            flush_pending_window_geometry(&mut settings, &mut sync, has_cli_monitor);
        }
        return;
    };

    if let Some(update) = reconcile_window_state(
        observed,
        window.mode == WindowMode::Windowed,
        now,
        exiting,
        settings.values(),
        &mut sync,
    ) {
        let monitor_updated = matches!(
            &update,
            WindowStateUpdate::MonitorChanged(_)
                | WindowStateUpdate::WindowedGeometry {
                    monitor: Some(_),
                    ..
                }
        );
        apply_window_state_update(
            update,
            &mut settings,
            &mut sync,
            current_mon_entity,
            has_cli_monitor,
        );
        if monitor_updated && let Some(cli) = cli_devices.as_deref_mut() {
            cli.monitor = None;
        }
    }
}

/// Bound the extracted render surface and OS resize constraints even during
/// an OS resize, scale change, or monitor hotplug.
pub(crate) fn enforce_display_limits(
    _main_thread: NonSendMarker,
    monitors: Monitors,
    settings: Option<Res<ClientSettings>>,
    mut chrome: Option<ResMut<WindowChrome>>,
    mut windows: Query<(Entity, &mut Window), With<PrimaryWindow>>,
) {
    let Ok((window_entity, mut window)) = windows.single_mut() else {
        return;
    };
    let native_scale = window.resolution.base_scale_factor().max(MIN_DPI);
    if window.resolution.scale_factor() > MAX_DPI {
        window.resolution.set_scale_factor_override(Some(MAX_DPI));
    }
    let effective_dpi = window.scale_factor().clamp(MIN_DPI, MAX_DPI);
    let ui_scale = settings.as_deref().map_or(1.0, |s| s.values().ui_scale);
    let decorated_windowed = window.decorations && window.mode == WindowMode::Windowed;
    if decorated_windowed
        && let Some(measured) = measure_winit_chrome(window_entity)
        && let Some(cache) = chrome.as_deref_mut()
    {
        cache.record(measured);
    }
    let chrome_px = chrome.as_deref().map_or_else(
        || estimated_window_chrome(native_scale),
        |c| c.size(native_scale),
    );
    let monitor_px = current_monitor(&window, &monitors).map(|(_, monitor)| monitor_size(monitor));
    let min_fullscreen = crate::too_small::global_minimum_pixels(effective_dpi, ui_scale);
    let (min_inner, _) =
        windowed_inner_bounds(monitor_px, min_fullscreen, chrome_px, decorated_windowed);

    let max = MAX_VIDEO_SIZE.as_vec2() / native_scale;
    let min = (min_inner.as_vec2() / native_scale).min(max);
    if window.resize_constraints.min_width != min.x
        || window.resize_constraints.min_height != min.y
        || window.resize_constraints.max_width != max.x
        || window.resize_constraints.max_height != max.y
    {
        window.resize_constraints.min_width = min.x;
        window.resize_constraints.min_height = min.y;
        window.resize_constraints.max_width = max.x;
        window.resize_constraints.max_height = max.y;
    }

    let size = window.physical_size();
    let monitor_fits_fullscreen = monitor_px.is_none_or(|mon| mon.cmpge(min_fullscreen).all());
    let mut bounded = size.min(MAX_VIDEO_SIZE);
    if decorated_windowed && monitor_fits_fullscreen {
        bounded = bounded.max(min_inner.min(MAX_VIDEO_SIZE));
    }
    if size != bounded {
        if size.cmpgt(MAX_VIDEO_SIZE).any() {
            window.set_maximized(false);
        }
        window
            .resolution
            .set_physical_resolution(bounded.x, bounded.y);
    }
}

fn set_windowed_mode(window: &mut Window, maximized: bool) {
    window.mode = WindowMode::Windowed;
    window.decorations = true;
    window.set_maximized(maximized);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windowed_size_keeps_physical_pixels_on_a_dense_display() {
        let settings = ClientSettings::default();
        let (width, height) = (settings.values.window_width, settings.values.window_height);
        let mut window = settings.window();
        window.resolution.set_scale_factor(2.0);
        let mut app = App::new();
        app.insert_resource(settings)
            .add_systems(Update, apply_display_mode);
        let id = app.world_mut().spawn((window, PrimaryWindow)).id();

        app.update();

        let window = app.world().get::<Window>(id).unwrap();
        assert_eq!(window.physical_size(), UVec2::new(width, height));
        assert_eq!(
            window.size(),
            Vec2::new(width as f32 / 2.0, height as f32 / 2.0)
        );
    }

    #[test]
    fn display_validation_accepts_8k_and_rejects_invalid_resolution_and_dpi() {
        let settings = PlayerSettings {
            window_width: 7680,
            window_height: 4320,
            dpi_scale: Some(4.0),
            ..default()
        };
        assert!(valid(&settings));
        assert!(!valid(&PlayerSettings {
            window_width: 7681,
            ..settings.clone()
        }));
        assert!(!valid(&PlayerSettings {
            window_height: 4321,
            ..settings.clone()
        }));
        assert!(!valid(&PlayerSettings {
            window_height: 0,
            ..settings.clone()
        }));
        assert!(!valid(&PlayerSettings {
            dpi_scale: Some(4.01),
            ..settings.clone()
        }));
        assert!(!valid(&PlayerSettings {
            dpi_scale: Some(f32::NAN),
            ..settings
        }));
    }

    #[test]
    fn presets_fit_the_desktop_and_filter_exclusive_video_modes() {
        let mode = |x, y| VideoMode {
            physical_size: UVec2::new(x, y),
            refresh_rate_millihertz: 60_000,
            bit_depth: 24,
        };
        let monitor = Monitor {
            name: None,
            physical_width: 2560,
            physical_height: 1440,
            physical_position: IVec2::ZERO,
            refresh_rate_millihertz: None,
            scale_factor: 2.0,
            video_modes: vec![
                mode(640, 360),
                mode(1600, 900),
                mode(2560, 1440),
                mode(3440, 1440),
                mode(15360, 8640),
            ],
        };
        let windowed = resolution_presets(Some(&monitor), DisplayMode::Windowed);
        assert_eq!(windowed.first(), Some(&UVec2::new(960, 540)));
        assert_eq!(windowed.last(), Some(&UVec2::new(2560, 1440)));
        assert!(windowed.contains(&UVec2::new(1280, 720)));
        assert_eq!(
            resolution_presets(Some(&monitor), DisplayMode::Fullscreen),
            vec![UVec2::new(1600, 900), UVec2::new(2560, 1440)]
        );
    }

    #[test]
    fn an_oversize_os_surface_is_reduced_before_render() {
        let mut app = App::new();
        app.add_systems(Last, enforce_display_limits);
        let mut window = Window::default();
        window.resolution.set_scale_factor(5.0);
        window.resolution.set_physical_resolution(9000, 5000);
        let entity = app.world_mut().spawn((window, PrimaryWindow)).id();
        app.update();
        let window = app.world().get::<Window>(entity).unwrap();
        assert_eq!(window.physical_size(), MAX_VIDEO_SIZE);
        assert_eq!(window.scale_factor(), MAX_DPI);
    }

    #[test]
    fn minimum_resize_constraints_prevent_shrinking_and_account_for_titlebar_on_tight_displays() {
        let min_fullscreen = crate::too_small::global_minimum_pixels(1.0, 1.0);
        assert_eq!(min_fullscreen, UVec2::new(640, 384));

        // Normal monitor: cannot resize below 640x384.
        let (min_inner, max_inner) = windowed_inner_bounds(
            Some(UVec2::new(1920, 1080)),
            min_fullscreen,
            UVec2::new(0, 32),
            true,
        );
        assert_eq!(min_inner, UVec2::new(640, 384));
        assert_eq!(max_inner, UVec2::new(1920, 1048));

        // Tight monitor that fits fullscreen (640x400 >= 640x384) but needs a
        // 32px OS titlebar in windowed mode: windowed inner adjusts to 640x368.
        let (tight_min, tight_max) = windowed_inner_bounds(
            Some(UVec2::new(640, 400)),
            min_fullscreen,
            UVec2::new(0, 32),
            true,
        );
        assert_eq!(tight_min, UVec2::new(640, 368));
        assert_eq!(tight_max, UVec2::new(640, 368));

        // Medium-tight monitor (760x450, 32px titlebar): windowed can range
        // from actual minimum (640x384) up to fullscreen-with-titlebar (760x418).
        let (med_min, med_max) = windowed_inner_bounds(
            Some(UVec2::new(760, 450)),
            min_fullscreen,
            UVec2::new(0, 32),
            true,
        );
        assert_eq!(med_min, UVec2::new(640, 384));
        assert_eq!(med_max, UVec2::new(760, 418));

        // System enforces resize_constraints and raises an undersized window.
        let mut app = App::new();
        app.insert_resource(ClientSettings::default())
            .insert_resource(WindowChrome::default())
            .add_systems(Last, enforce_display_limits);
        let mut window = Window::default();
        window.resolution.set_physical_resolution(300, 200);
        let entity = app.world_mut().spawn((window, PrimaryWindow)).id();
        app.update();
        let window = app.world().get::<Window>(entity).unwrap();
        assert_eq!(window.resize_constraints.min_width, 640.0);
        assert_eq!(window.resize_constraints.min_height, 384.0);
        assert_eq!(window.physical_size(), UVec2::new(640, 384));
    }

    #[test]
    fn remapped_controls_and_other_preferences_round_trip() {
        let path = std::env::temp_dir().join(format!(
            "crosswinds-test-settings-{}.ron",
            std::process::id()
        ));
        let mut settings = ClientSettings::default();
        settings.rebind(
            Control::Forward,
            KeyBinding::from_key(KeyCode::ArrowUp).unwrap(),
        );
        settings.rebind(
            Control::Ability(0),
            KeyBinding::from_key(KeyCode::KeyS).unwrap(),
        );
        assert_eq!(settings.bindings().get(Control::Back).label(), "1");
        settings.rebind(Control::Rank(0), KeyBinding::from_key(KeyCode::F3).unwrap());
        assert_eq!(settings.bindings().get(Control::Rank(2)).label(), "F1");
        settings.change(|values| {
            values.invert_y = true;
            values.cast_mode = CastMode::Regular;
            values.reticle_style = ReticleStyle::FloorLine;
            values.reticle_color = [0.2, 0.4, 0.8];
            values.reticle_opacity = 0.65;
            values.music_volume = 0.2;
            values.effects_volume = 0.6;
            values.voice_volume = 0.4;
            values.master_muted = true;
            values.music_muted = true;
            values.effects_muted = true;
            values.voice_muted = true;
            values.camera_shake = false;
            values.master_volume = 0.43;
            values.minimap_opacity = 0.8;
            values.mouse_sensitivity = 1.3;
            values.vsync = true;
            values.window_width = 1600;
            values.window_height = 900;
            values.window_position = Some([-1720, 120]);
            values.window_maximized = true;
            values.window_mode = DisplayMode::FullscreenWindowed;
            values.dpi_scale = Some(2.25);
            values.monitor = Some(DeviceSelection {
                name: "HDMI-A-1 — LG ULTRAGEAR".into(),
                index: Some(1),
            });
            values.speakers = Some(DeviceSelection {
                name: "Studio Monitors".into(),
                index: Some(0),
            });
            values.microphone = Some(DeviceSelection {
                name: "USB Condenser Mic".into(),
                index: Some(2),
            });
        });
        save_settings(&path, settings.values()).unwrap();
        assert_eq!(&read_settings(&path).unwrap().unwrap(), settings.values());
        settings.set_display_mode(DisplayMode::Fullscreen);
        save_settings(&path, settings.values()).unwrap();
        assert_eq!(&read_settings(&path).unwrap().unwrap(), settings.values());
        settings.set_display_mode(DisplayMode::Windowed);
        save_settings(&path, settings.values()).unwrap();
        assert_eq!(&read_settings(&path).unwrap().unwrap(), settings.values());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn master_mute_silences_without_losing_the_saved_level() {
        let mut settings = ClientSettings::default();
        settings.change(|values| {
            values.master_volume = 0.37;
            values.master_muted = true;
        });
        assert_eq!(settings.master_volume(), 0.0);
        settings.change(|values| values.master_muted = false);
        assert_eq!(settings.master_volume(), 0.37);
    }

    #[test]
    fn fullscreen_requires_an_exact_display_mode() {
        let size = UVec2::new(1920, 1080);
        let mode = |physical_size, refresh_rate_millihertz| VideoMode {
            physical_size,
            refresh_rate_millihertz,
            bit_depth: 24,
        };
        let fast = mode(size, 120_000);
        let modes = [
            mode(size, 60_000),
            fast,
            mode(UVec2::new(3840, 2160), 144_000),
        ];
        assert_eq!(exact_mode(&modes, size), Some(fast));
        assert_eq!(exact_mode(&modes, UVec2::new(1280, 720)), None);
    }

    #[test]
    fn frame_limit_setting_uses_the_build_default_until_overridden() {
        let automatic = ron::from_str::<PlayerSettings>("()").unwrap();
        assert_eq!(automatic.max_fps, None);
        assert!(!ron::to_string(&automatic).unwrap().contains("max_fps"));
        for limit in [0, 73, 144] {
            let settings = ron::from_str::<PlayerSettings>(&format!("(max_fps: {limit})")).unwrap();
            assert_eq!(settings.max_fps, Some(limit));
            assert_eq!(
                ron::from_str::<PlayerSettings>(&ron::to_string(&settings).unwrap())
                    .unwrap()
                    .max_fps,
                Some(limit)
            );
        }
    }

    #[test]
    fn shipped_settings_match_defaults() {
        let shipped = include_str!("../../../assets/settings.ron");
        let defaults: PlayerSettings = ron::from_str(shipped).unwrap();
        assert_eq!(defaults, PlayerSettings::default());
        assert_eq!(defaults.debug_script_ui, cfg!(debug_assertions));
        assert_eq!(defaults.ability_keys, ["1", "2", "3", "4"]);
        assert_eq!(defaults.rank_keys, ["F1", "F2", "F3", "F4"]);
        assert!(defaults.window_width >= 640 && defaults.window_height >= 360);
    }

    #[test]
    fn leaving_exclusive_fullscreen_restores_decorations_and_requests_maximize() {
        let mut window = Window {
            decorations: false,
            mode: WindowMode::Fullscreen(MonitorSelection::Primary, VideoModeSelection::Current),
            ..default()
        };
        set_windowed_mode(&mut window, true);
        assert_eq!(window.mode, WindowMode::Windowed);
        assert!(window.decorations);
        assert_eq!(window.internal.take_maximize_request(), Some(true));

        set_windowed_mode(&mut window, false);
        assert_eq!(window.internal.take_maximize_request(), Some(false));
    }

    #[test]
    #[cfg(windows)]
    fn live_exclusive_mode_restores_the_window_before_changing_video_modes() {
        let mut app = App::new();
        let mut settings = ClientSettings::default();
        let size = UVec2::new(settings.values.window_width, settings.values.window_height);
        let mode = VideoMode {
            physical_size: size,
            refresh_rate_millihertz: 60_000,
            bit_depth: 32,
        };
        settings.set_display_mode(DisplayMode::FullscreenWindowed);
        app.insert_resource(settings)
            .add_systems(Update, apply_display_mode);
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        let monitor = app
            .world_mut()
            .spawn((
                Monitor {
                    name: None,
                    physical_width: size.x,
                    physical_height: size.y,
                    physical_position: IVec2::ZERO,
                    refresh_rate_millihertz: Some(mode.refresh_rate_millihertz),
                    scale_factor: 1.0,
                    video_modes: vec![mode],
                },
                PrimaryMonitor,
            ))
            .id();
        app.update();
        let maximize_request = |app: &mut App| {
            app.world_mut()
                .get_mut::<Window>(window)
                .unwrap()
                .internal
                .take_maximize_request()
        };
        assert_eq!(maximize_request(&mut app), Some(true));

        app.world_mut()
            .resource_mut::<ClientSettings>()
            .set_display_mode(DisplayMode::Fullscreen);
        app.update();
        assert_eq!(maximize_request(&mut app), Some(false));
        assert_eq!(
            app.world().get::<Window>(window).unwrap().mode,
            WindowMode::Windowed
        );

        app.update();
        let window = app.world().get::<Window>(window).unwrap();
        assert_eq!(
            window.mode,
            WindowMode::Fullscreen(
                MonitorSelection::Entity(monitor),
                VideoModeSelection::Specific(mode)
            )
        );
        assert!(!window.decorations);
    }

    #[test]
    fn omitted_window_maximized_and_position_default_cleanly() {
        let parsed: PlayerSettings =
            ron::from_str("(window_width: 1440, window_height: 900, window_mode: Windowed)")
                .unwrap();
        assert_eq!(parsed.window_width, 1440);
        assert_eq!(parsed.window_height, 900);
        assert_eq!(parsed.window_position, None);
        assert!(!parsed.window_maximized);
        assert_eq!(parsed.window_mode, DisplayMode::Windowed);

        // Existing settings.ron with window_maximized but without window_position.
        let legacy: PlayerSettings = ron::from_str(
            "(window_width: 1600, window_height: 900, window_maximized: true, window_mode: Windowed)",
        )
        .unwrap();
        assert_eq!(legacy.window_position, None);
        assert!(legacy.window_maximized);
    }

    #[test]
    fn startup_windowed_maximized_restores_size_position_and_requests_maximize() {
        let mut settings = ClientSettings::default();
        settings.change(|values| {
            values.window_mode = DisplayMode::Windowed;
            values.window_width = 1440;
            values.window_height = 900;
            values.window_position = Some([220, 140]);
            values.window_maximized = true;
        });
        let window = settings.window();
        assert_eq!(window.position, WindowPosition::At(IVec2::new(220, 140)));
        let mut app = App::new();
        app.insert_resource(settings)
            .init_resource::<DisplaySync>()
            .add_systems(Update, apply_display_mode);
        let id = app.world_mut().spawn((window, PrimaryWindow)).id();
        app.world_mut().spawn((
            Monitor {
                name: None,
                physical_width: 2560,
                physical_height: 1440,
                physical_position: IVec2::ZERO,
                refresh_rate_millihertz: Some(60_000),
                scale_factor: 1.0,
                video_modes: Vec::new(),
            },
            PrimaryMonitor,
        ));

        app.update();

        let mut window = app.world_mut().get_mut::<Window>(id).unwrap();
        assert_eq!(window.mode, WindowMode::Windowed);
        assert!(window.decorations);
        assert_eq!(window.position, WindowPosition::At(IVec2::new(220, 140)));
        assert_eq!(window.physical_size(), UVec2::new(1440, 900));
        assert_eq!(window.internal.take_maximize_request(), Some(true));
    }

    #[test]
    fn os_resize_and_move_debounce_saves_and_flush_immediately_on_exit() {
        let mut settings = ClientSettings::default();
        let mut sync = DisplaySync::default();
        let t0 = Instant::now();

        // Establish initial baseline at 1280x720 at (100, 100).
        let initial = ObservedWindowState {
            physical_size: UVec2::new(1280, 720),
            outer_position: Some(IVec2::new(100, 100)),
            monitor: None,
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(
                initial.clone(),
                true,
                t0,
                false,
                settings.values(),
                &mut sync,
            ),
            None
        );

        // User drags window border to 1500x880: debounced at first.
        let resized = ObservedWindowState {
            physical_size: UVec2::new(1500, 880),
            ..initial.clone()
        };
        assert_eq!(
            reconcile_window_state(
                resized.clone(),
                true,
                t0 + Duration::from_millis(50),
                false,
                settings.values(),
                &mut sync,
            ),
            None
        );
        assert_eq!(settings.values().window_width, 1280);

        // Once debounce elapses, update is emitted and applied cleanly.
        let update = reconcile_window_state(
            resized.clone(),
            true,
            t0 + Duration::from_millis(50) + RESIZE_SAVE_DEBOUNCE,
            false,
            settings.values(),
            &mut sync,
        );
        assert_eq!(
            update,
            Some(WindowStateUpdate::WindowedGeometry {
                size: Some(UVec2::new(1500, 880)),
                position: None,
                monitor: None,
            })
        );
        apply_window_state_update(update.unwrap(), &mut settings, &mut sync, None, false);
        assert_eq!(
            (
                settings.values().window_width,
                settings.values().window_height
            ),
            (1500, 880)
        );
        assert_eq!(settings.values().window_position, None);
        assert_eq!(
            sync.change,
            DisplayChange::Handled(DisplayMode::Windowed, UVec2::new(1500, 880), false, None)
        );

        // User drags the window to (340, 210): debounced then committed.
        let moved = ObservedWindowState {
            outer_position: Some(IVec2::new(340, 210)),
            ..resized
        };
        assert_eq!(
            reconcile_window_state(
                moved.clone(),
                true,
                t0 + Duration::from_millis(500),
                false,
                settings.values(),
                &mut sync,
            ),
            None
        );
        let move_update = reconcile_window_state(
            moved,
            true,
            t0 + Duration::from_millis(500) + POSITION_SAVE_DEBOUNCE,
            false,
            settings.values(),
            &mut sync,
        );
        assert_eq!(
            move_update,
            Some(WindowStateUpdate::WindowedGeometry {
                size: None,
                position: Some(IVec2::new(340, 210)),
                monitor: None,
            })
        );
        apply_window_state_update(move_update.unwrap(), &mut settings, &mut sync, None, false);
        assert_eq!(settings.values().window_position, Some([340, 210]));

        // Simultaneous resize + move (e.g. top-left corner drag) followed immediately
        // by exit commits BOTH size and position atomically without waiting for debounce.
        let before_exit = ObservedWindowState {
            physical_size: UVec2::new(1620, 940),
            outer_position: Some(IVec2::new(220, 150)),
            ..initial
        };
        let exit_update = reconcile_window_state(
            before_exit,
            true,
            t0 + Duration::from_secs(1),
            true,
            settings.values(),
            &mut sync,
        );
        assert_eq!(
            exit_update,
            Some(WindowStateUpdate::WindowedGeometry {
                size: Some(UVec2::new(1620, 940)),
                position: Some(IVec2::new(220, 150)),
                monitor: None,
            })
        );
        apply_window_state_update(exit_update.unwrap(), &mut settings, &mut sync, None, false);
        assert_eq!(
            (
                settings.values().window_width,
                settings.values().window_height
            ),
            (1620, 940)
        );
        assert_eq!(settings.values().window_position, Some([220, 150]));
    }

    #[test]
    fn os_maximize_cancels_pending_resize_and_move_and_preserves_windowed_geometry() {
        let mut settings = ClientSettings::default();
        settings.change(|values| {
            values.window_position = Some([240, 160]);
        });
        let mut sync = DisplaySync::default();
        let t0 = Instant::now();

        let base = ObservedWindowState {
            physical_size: UVec2::new(1280, 720),
            outer_position: Some(IVec2::new(240, 160)),
            monitor: None,
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(base.clone(), true, t0, false, settings.values(), &mut sync),
            None
        );

        // Simulate X11/Windows emitting the maximized size & (0, 0) position
        // 1 frame before is_maximized() flips to true.
        let resized_before_flag = ObservedWindowState {
            physical_size: UVec2::new(2560, 1368),
            outer_position: Some(IVec2::ZERO),
            monitor: None,
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(
                resized_before_flag.clone(),
                true,
                t0 + Duration::from_millis(16),
                false,
                settings.values(),
                &mut sync,
            ),
            None
        );

        // Next frame OS reports maximized = true: cancels pending resize AND pending
        // move and saves maximized while preserving pre-maximized size & position.
        let maximized_state = ObservedWindowState {
            maximized: true,
            ..resized_before_flag
        };
        let update = reconcile_window_state(
            maximized_state,
            true,
            t0 + Duration::from_millis(32),
            false,
            settings.values(),
            &mut sync,
        );
        assert_eq!(update, Some(WindowStateUpdate::WindowedMaximized(true)));
        apply_window_state_update(update.unwrap(), &mut settings, &mut sync, None, false);
        assert!(settings.values().window_maximized);
        assert_eq!(
            (
                settings.values().window_width,
                settings.values().window_height
            ),
            (1280, 720)
        );
        assert_eq!(settings.values().window_position, Some([240, 160]));
        assert!(sync.pending_resize.is_none());
        assert!(sync.pending_move.is_none());

        // Later user unmaximizes back to 1280x720 at (240, 160).
        let unmax_update = reconcile_window_state(
            base,
            true,
            t0 + Duration::from_secs(2),
            false,
            settings.values(),
            &mut sync,
        );
        assert_eq!(
            unmax_update,
            Some(WindowStateUpdate::WindowedMaximized(false))
        );
        apply_window_state_update(unmax_update.unwrap(), &mut settings, &mut sync, None, false);
        assert!(!settings.values().window_maximized);
        assert_eq!(
            (
                settings.values().window_width,
                settings.values().window_height
            ),
            (1280, 720)
        );
        assert_eq!(settings.values().window_position, Some([240, 160]));
    }

    #[test]
    fn async_startup_maximize_and_tiling_wm_do_not_clobber_saved_maximized_flag() {
        let mut settings = ClientSettings::default();
        settings.change(|values| {
            values.window_mode = DisplayMode::Windowed;
            values.window_maximized = true;
        });
        let t0 = Instant::now();
        let mut sync = DisplaySync {
            pending_maximize: Some((true, t0)),
            ..default()
        };

        // Before compositor applies maximize, OS still reports maximized = false.
        let not_yet = ObservedWindowState {
            physical_size: UVec2::new(1280, 720),
            outer_position: Some(IVec2::new(160, 100)),
            monitor: None,
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(
                not_yet.clone(),
                true,
                t0 + Duration::from_millis(100),
                false,
                settings.values(),
                &mut sync,
            ),
            None
        );
        assert!(settings.values().window_maximized);

        // Even after timeout (e.g. tiling WM ignores maximize), setting is preserved.
        assert_eq!(
            reconcile_window_state(
                not_yet.clone(),
                true,
                t0 + PENDING_MAXIMIZE_TIMEOUT + Duration::from_millis(10),
                false,
                settings.values(),
                &mut sync,
            ),
            None
        );
        assert!(settings.values().window_maximized);
        assert!(sync.pending_maximize.is_none());

        // Now test normal desktop where compositor DOES confirm maximize, then user unmaximizes.
        let mut desktop_sync = DisplaySync {
            pending_maximize: Some((true, t0)),
            ..default()
        };
        let confirmed = ObservedWindowState {
            physical_size: UVec2::new(2560, 1368),
            outer_position: Some(IVec2::ZERO),
            monitor: None,
            maximized: true,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(
                confirmed,
                true,
                t0 + Duration::from_millis(50),
                false,
                settings.values(),
                &mut desktop_sync,
            ),
            None
        );
        assert!(desktop_sync.pending_maximize.is_none());

        let unmaximized = reconcile_window_state(
            not_yet,
            true,
            t0 + Duration::from_secs(1),
            false,
            settings.values(),
            &mut desktop_sync,
        );
        assert_eq!(
            unmaximized,
            Some(WindowStateUpdate::WindowedMaximized(false))
        );
    }

    #[test]
    fn minimized_window_and_async_preset_resize_do_not_corrupt_saved_geometry() {
        let mut settings = ClientSettings::default();
        settings.change(|values| {
            values.window_width = 1600;
            values.window_height = 900;
            values.window_position = Some([200, 120]);
        });
        let t0 = Instant::now();
        let mut sync = DisplaySync {
            last_observed_maximized: Some(false),
            last_observed_size: Some(UVec2::new(1600, 900)),
            last_observed_position: Some(IVec2::new(200, 120)),
            pending_size: Some((UVec2::new(1600, 900), t0)),
            ..default()
        };

        // While OS is still at old 1280x720 before applying the 1600x900 preset, don't revert.
        let stale = ObservedWindowState {
            physical_size: UVec2::new(1280, 720),
            outer_position: Some(IVec2::new(200, 120)),
            monitor: None,
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(
                stale.clone(),
                true,
                t0 + Duration::from_millis(300),
                true,
                settings.values(),
                &mut sync,
            ),
            None
        );
        assert_eq!(settings.values().window_width, 1600);

        // Once OS reaches 1600x900, pending_size clears.
        let settled = ObservedWindowState {
            physical_size: UVec2::new(1600, 900),
            ..stale
        };
        assert_eq!(
            reconcile_window_state(
                settled,
                true,
                t0 + Duration::from_millis(350),
                false,
                settings.values(),
                &mut sync,
            ),
            None
        );
        assert!(sync.pending_size.is_none());

        // Minimizing produces 0x0 and Windows (-32000, -32000) sentinel; both must be ignored.
        let minimized = ObservedWindowState {
            physical_size: UVec2::ZERO,
            outer_position: Some(IVec2::new(-32000, -32000)),
            monitor: None,
            maximized: false,
            minimized: true,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(
                minimized,
                true,
                t0 + Duration::from_secs(1),
                true,
                settings.values(),
                &mut sync,
            ),
            None
        );
        // Even if is_minimized() lags by a frame behind Windows' (-32000, -32000) WM_MOVE,
        // the sentinel guard rejects it.
        let windows_sentinel_lag = ObservedWindowState {
            physical_size: UVec2::new(1600, 900),
            outer_position: Some(IVec2::new(-32000, -32000)),
            monitor: None,
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(
                windows_sentinel_lag,
                true,
                t0 + Duration::from_secs(2),
                true,
                settings.values(),
                &mut sync,
            ),
            None
        );
        assert_eq!(settings.values().window_width, 1600);
        assert_eq!(settings.values().window_height, 900);
        assert_eq!(settings.values().window_position, Some([200, 120]));
    }

    #[test]
    fn fullscreen_windowed_unmaximize_and_mode_switching_update_mode_consistently() {
        let mut settings = ClientSettings::default();
        settings.change(|values| {
            values.window_mode = DisplayMode::FullscreenWindowed;
            values.window_width = 1440;
            values.window_height = 900;
            values.window_position = Some([180, 90]);
            values.window_maximized = true;
        });
        let t0 = Instant::now();
        let mut sync = DisplaySync {
            last_observed_maximized: Some(true),
            ..default()
        };

        // Maximized resize/move in FullscreenWindowed does not overwrite saved windowed geometry.
        let maximized = ObservedWindowState {
            physical_size: UVec2::new(2560, 1368),
            outer_position: Some(IVec2::ZERO),
            monitor: None,
            maximized: true,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(maximized, true, t0, false, settings.values(), &mut sync),
            None
        );
        assert_eq!(
            (
                settings.values().window_width,
                settings.values().window_height
            ),
            (1440, 900)
        );
        assert_eq!(settings.values().window_position, Some([180, 90]));

        // Clicking OS unmaximize in FullscreenWindowed transitions cleanly to Windowed.
        let restored = ObservedWindowState {
            physical_size: UVec2::new(1440, 900),
            outer_position: Some(IVec2::new(180, 90)),
            monitor: None,
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        let update = reconcile_window_state(
            restored,
            true,
            t0 + Duration::from_millis(50),
            false,
            settings.values(),
            &mut sync,
        );
        assert_eq!(
            update,
            Some(WindowStateUpdate::UnmaximizeFullscreenWindowed)
        );
        apply_window_state_update(update.unwrap(), &mut settings, &mut sync, None, false);
        assert_eq!(settings.values().window_mode, DisplayMode::Windowed);
        assert!(!settings.values().window_maximized);
        assert_eq!(
            (
                settings.values().window_width,
                settings.values().window_height
            ),
            (1440, 900)
        );
        assert_eq!(settings.values().window_position, Some([180, 90]));

        // Switching FullscreenWindowed -> Windowed via select_mode clears window_maximized.
        settings.change(|values| {
            values.window_mode = DisplayMode::FullscreenWindowed;
            values.window_maximized = true;
        });
        select_mode(&mut settings, DisplayMode::Windowed, None);
        assert_eq!(settings.values().window_mode, DisplayMode::Windowed);
        assert!(!settings.values().window_maximized);

        // Switching Fullscreen -> Windowed via select_mode preserves window_maximized & position.
        settings.change(|values| {
            values.window_mode = DisplayMode::Fullscreen;
            values.window_maximized = true;
        });
        select_mode(&mut settings, DisplayMode::Windowed, None);
        assert_eq!(settings.values().window_mode, DisplayMode::Windowed);
        assert!(settings.values().window_maximized);
        assert_eq!(settings.values().window_position, Some([180, 90]));
    }

    #[test]
    fn offscreen_and_disconnected_monitor_positions_are_clamped_safely() {
        let primary = MonitorRect {
            position: IVec2::ZERO,
            size: UVec2::new(1920, 1080),
            primary: true,
        };
        let left_secondary = MonitorRect {
            position: IVec2::new(-1920, 0),
            size: UVec2::new(1920, 1080),
            primary: false,
        };
        let inner = UVec2::new(1280, 720);
        let chrome = UVec2::new(0, 32);

        // Normal visible position on primary is kept verbatim.
        assert_eq!(
            clamp_window_position(IVec2::new(200, 150), inner, chrome, &[primary]),
            IVec2::new(200, 150)
        );
        // Windows DWM invisible left-edge shadow (-8, 0) is kept verbatim.
        assert_eq!(
            clamp_window_position(IVec2::new(-8, 0), inner, chrome, &[primary]),
            IVec2::new(-8, 0)
        );
        // Multi-monitor negative coordinate is kept when the left monitor is connected.
        assert_eq!(
            clamp_window_position(
                IVec2::new(-1700, 120),
                inner,
                chrome,
                &[primary, left_secondary]
            ),
            IVec2::new(-1700, 120)
        );
        // Disconnecting the left monitor clamps the window cleanly onto primary.
        assert_eq!(
            clamp_window_position(IVec2::new(-1700, 120), inner, chrome, &[primary]),
            IVec2::new(0, 120)
        );
        // Right-side disconnected monitor clamps back inside primary.
        assert_eq!(
            clamp_window_position(IVec2::new(3000, 200), inner, chrome, &[primary]),
            IVec2::new(1920 - 1280, 200)
        );
        // Titlebar pushed above the top of the monitor clamps y to 0 so it stays grabbable.
        assert_eq!(
            clamp_window_position(IVec2::new(100, -400), inner, chrome, &[primary]),
            IVec2::new(100, 0)
        );
        // Barely poking a tiny corner into the bottom-right clamps fully onto primary.
        assert_eq!(
            clamp_window_position(IVec2::new(1890, 1060), inner, chrome, &[primary]),
            IVec2::new(1920 - 1280, 1080 - 752)
        );
        // Empty monitor list leaves position unchanged until monitors are discovered.
        assert_eq!(
            clamp_window_position(IVec2::new(-1700, 120), inner, chrome, &[]),
            IVec2::new(-1700, 120)
        );
    }

    #[test]
    fn startup_clamps_disconnected_position_once_monitors_arrive_and_restores_on_secondary_monitor()
    {
        // Secondary monitor connected: Fullscreen restores onto the saved secondary monitor.
        let mode_4k = VideoMode {
            physical_size: UVec2::new(2560, 1440),
            refresh_rate_millihertz: 144_000,
            bit_depth: 24,
        };
        let mode_1080 = VideoMode {
            physical_size: UVec2::new(1920, 1080),
            refresh_rate_millihertz: 60_000,
            bit_depth: 24,
        };
        let mut settings = ClientSettings::default();
        settings.change(|values| {
            values.window_mode = DisplayMode::Fullscreen;
            values.window_width = 2560;
            values.window_height = 1440;
            values.window_position = Some([-2400, 100]);
        });
        let window = settings.window();
        let mut app = App::new();
        app.insert_resource(settings)
            .init_resource::<DisplaySync>()
            .add_systems(Update, apply_display_mode);
        let win_id = app.world_mut().spawn((window, PrimaryWindow)).id();
        app.world_mut().spawn((
            Monitor {
                name: None,
                physical_width: 1920,
                physical_height: 1080,
                physical_position: IVec2::ZERO,
                refresh_rate_millihertz: Some(60_000),
                scale_factor: 1.0,
                video_modes: vec![mode_1080],
            },
            PrimaryMonitor,
        ));
        let secondary_id = app
            .world_mut()
            .spawn(Monitor {
                name: None,
                physical_width: 2560,
                physical_height: 1440,
                physical_position: IVec2::new(-2560, 0),
                refresh_rate_millihertz: Some(144_000),
                scale_factor: 1.0,
                video_modes: vec![mode_4k],
            })
            .id();

        app.update();

        let window = app.world().get::<Window>(win_id).unwrap();
        assert_eq!(
            window.mode,
            WindowMode::Fullscreen(
                MonitorSelection::Entity(secondary_id),
                VideoModeSelection::Specific(mode_4k),
            )
        );
        assert!(!window.decorations);

        // Now simulate Windowed startup when monitors arrive AFTER frame 1 and the saved
        // secondary monitor was disconnected: frame 2 must clamp the off-screen position!
        let mut windowed_settings = ClientSettings::default();
        windowed_settings.change(|values| {
            values.window_mode = DisplayMode::Windowed;
            values.window_width = 1280;
            values.window_height = 720;
            values.window_position = Some([-2400, 100]);
        });
        let window = windowed_settings.window();
        let mut delayed_app = App::new();
        delayed_app
            .insert_resource(windowed_settings)
            .init_resource::<DisplaySync>()
            .add_systems(Update, apply_display_mode);
        let win_id = delayed_app.world_mut().spawn((window, PrimaryWindow)).id();

        // Frame 1: no monitors spawned yet.
        delayed_app.update();
        assert_eq!(
            delayed_app.world().get::<Window>(win_id).unwrap().position,
            WindowPosition::At(IVec2::new(-2400, 100))
        );

        // Frame 2: only primary monitor arrives; off-screen position is clamped onto primary.
        delayed_app.world_mut().spawn((
            Monitor {
                name: None,
                physical_width: 1920,
                physical_height: 1080,
                physical_position: IVec2::ZERO,
                refresh_rate_millihertz: Some(60_000),
                scale_factor: 1.0,
                video_modes: vec![mode_1080],
            },
            PrimaryMonitor,
        ));
        delayed_app.update();
        assert_eq!(
            delayed_app.world().get::<Window>(win_id).unwrap().position,
            WindowPosition::At(IVec2::new(0, 100))
        );
        // Saved settings.ron position is NOT overwritten by the disconnected-monitor clamp.
        assert_eq!(
            delayed_app
                .world()
                .resource::<ClientSettings>()
                .values()
                .window_position,
            Some([-2400, 100])
        );
    }

    #[test]
    fn startup_race_suppression_ignores_hidden_and_post_reveal_settle_noise() {
        let mut settings = ClientSettings::default();
        settings.change(|values| {
            values.window_width = 1440;
            values.window_height = 900;
            values.window_position = Some([220, 140]);
            values.window_maximized = false;
        });
        let t0 = Instant::now();
        let mut sync = DisplaySync {
            reapply_after_reveal: true,
            pending_size: Some((UVec2::new(1440, 900), t0)),
            pending_position: Some((IVec2::new(220, 140), t0)),
            ..default()
        };

        // Even 5 seconds later (e.g. cold shader warmup) before post-reveal runs,
        // startup OS events are suppressed and do not overwrite saved geometry.
        let wm_noise = ObservedWindowState {
            physical_size: UVec2::new(1280, 720),
            outer_position: Some(IVec2::new(40, 40)),
            monitor: None,
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(
                wm_noise,
                true,
                t0 + Duration::from_secs(5),
                true,
                settings.values(),
                &mut sync,
            ),
            None
        );

        // Once post-reveal finishes, STARTUP_SETTLE_GRACE absorbs WM configure/gravity
        // nudges as the new baseline without overwriting settings.ron.
        let reveal_at = t0 + Duration::from_secs(5);
        sync.reapply_after_reveal = false;
        sync.pending_size = Some((UVec2::new(1440, 900), reveal_at));
        sync.pending_position = Some((IVec2::new(220, 140), reveal_at));
        sync.startup_settle_until = Some(reveal_at + STARTUP_SETTLE_GRACE);

        let gravity_nudge = ObservedWindowState {
            physical_size: UVec2::new(1440, 900),
            outer_position: Some(IVec2::new(220, 172)),
            monitor: None,
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(
                gravity_nudge.clone(),
                true,
                reveal_at + Duration::from_millis(100),
                true,
                settings.values(),
                &mut sync,
            ),
            None
        );
        assert_eq!(settings.values().window_position, Some([220, 140]));

        // After STARTUP_SETTLE_GRACE elapses, pending_size/pending_position clear
        // immediately so a genuine user drag right after 400ms registers without
        // waiting for the full 1s PENDING_POSITION_TIMEOUT.
        let settled_at = reveal_at + STARTUP_SETTLE_GRACE + Duration::from_millis(10);
        assert_eq!(
            reconcile_window_state(
                gravity_nudge.clone(),
                true,
                settled_at,
                false,
                settings.values(),
                &mut sync,
            ),
            None
        );
        assert!(sync.pending_position.is_none());
        assert!(sync.pending_size.is_none());
        let user_drag = ObservedWindowState {
            outer_position: Some(IVec2::new(500, 300)),
            ..gravity_nudge
        };
        assert_eq!(
            reconcile_window_state(
                user_drag.clone(),
                true,
                settled_at + Duration::from_millis(50),
                false,
                settings.values(),
                &mut sync,
            ),
            None
        );
        let update = reconcile_window_state(
            user_drag,
            true,
            settled_at + Duration::from_millis(50) + POSITION_SAVE_DEBOUNCE,
            false,
            settings.values(),
            &mut sync,
        );
        assert_eq!(
            update,
            Some(WindowStateUpdate::WindowedGeometry {
                size: None,
                position: Some(IVec2::new(500, 300)),
                monitor: None,
            })
        );
    }

    #[test]
    fn wayland_without_outer_position_still_persists_size_and_maximized_state() {
        let mut settings = ClientSettings::default();
        settings.change(|values| {
            values.window_position = Some([200, 150]);
        });
        let mut sync = DisplaySync {
            pending_position: Some((IVec2::new(200, 150), Instant::now())),
            ..default()
        };
        let t0 = Instant::now();

        let initial = ObservedWindowState {
            physical_size: UVec2::new(1280, 720),
            outer_position: None,
            monitor: None,
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(
                initial.clone(),
                true,
                t0,
                false,
                settings.values(),
                &mut sync,
            ),
            None
        );
        // pending_position clears immediately on Wayland instead of stalling.
        assert!(sync.pending_position.is_none());

        let resized = ObservedWindowState {
            physical_size: UVec2::new(1600, 900),
            outer_position: None,
            ..initial
        };
        assert_eq!(
            reconcile_window_state(
                resized.clone(),
                true,
                t0 + Duration::from_millis(20),
                false,
                settings.values(),
                &mut sync,
            ),
            None
        );
        let update = reconcile_window_state(
            resized,
            true,
            t0 + Duration::from_millis(20) + RESIZE_SAVE_DEBOUNCE,
            false,
            settings.values(),
            &mut sync,
        );
        assert_eq!(
            update,
            Some(WindowStateUpdate::WindowedGeometry {
                size: Some(UVec2::new(1600, 900)),
                position: None,
                monitor: None,
            })
        );
        apply_window_state_update(update.unwrap(), &mut settings, &mut sync, None, false);
        assert_eq!(
            (
                settings.values().window_width,
                settings.values().window_height
            ),
            (1600, 900)
        );
        // Existing saved position is preserved when running under Wayland.
        assert_eq!(settings.values().window_position, Some([200, 150]));
    }

    #[test]
    fn fullscreen_fallback_preserves_saved_display_mode_in_settings() {
        let mut settings = ClientSettings::default();
        settings.change(|values| {
            values.window_mode = DisplayMode::Fullscreen;
            values.window_width = 3840;
            values.window_height = 2160;
        });
        let window = settings.window();
        let mut app = App::new();
        app.insert_resource(settings)
            .init_resource::<DisplaySync>()
            .init_resource::<DisplayNotice>()
            .add_systems(Update, apply_display_mode);
        let win_id = app.world_mut().spawn((window, PrimaryWindow)).id();
        app.world_mut().spawn((
            Monitor {
                name: None,
                physical_width: 1920,
                physical_height: 1080,
                physical_position: IVec2::ZERO,
                refresh_rate_millihertz: Some(60_000),
                scale_factor: 1.0,
                video_modes: vec![VideoMode {
                    physical_size: UVec2::new(1920, 1080),
                    refresh_rate_millihertz: 60_000,
                    bit_depth: 24,
                }],
            },
            PrimaryMonitor,
        ));

        app.update();

        // Live window falls back safely to Windowed with a DisplayNotice...
        assert_eq!(
            app.world().get::<Window>(win_id).unwrap().mode,
            WindowMode::Windowed
        );
        assert!(app.world().resource::<DisplayNotice>().0.is_some());
        // ...while persisted settings keep Fullscreen intact and remember_window_state
        // ignores windowed observations while Fullscreen is configured.
        let current = app.world().resource::<ClientSettings>().values().clone();
        assert_eq!(current.window_mode, DisplayMode::Fullscreen);
        let mut sync = DisplaySync::default();
        let t0 = Instant::now();
        let obs = ObservedWindowState {
            physical_size: UVec2::new(1920, 1048),
            outer_position: Some(IVec2::new(0, 0)),
            monitor: None,
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(obs, true, t0, true, &current, &mut sync),
            None
        );
    }

    #[test]
    fn scripted_and_capture_runs_do_not_clobber_settings_file() {
        assert!(should_persist_settings(false, false, false, false));
        assert!(should_persist_settings(false, false, false, true));
        assert!(!should_persist_settings(true, false, false, false));
        assert!(!should_persist_settings(true, false, false, true));
        assert!(!should_persist_settings(false, true, false, false));
        assert!(!should_persist_settings(false, true, false, true));
        assert!(!should_persist_settings(false, false, true, false));
        assert!(should_persist_settings(false, false, true, true));

        let dir = tempfile::tempdir().unwrap();
        let existing_path = dir.path().join("settings.ron");
        let original = "(window_width: 1440, window_height: 900, window_position: Some((150, 90)), window_maximized: true, window_mode: FullscreenWindowed)";
        fs::write(&existing_path, original).unwrap();

        // Non-persistent load reads the existing settings, allows live changes in memory,
        // and flush() leaves the file untouched on disk.
        let loaded =
            ClientSettings::load_from_path(Some(existing_path.clone()), false, false).unwrap();
        assert_eq!(loaded.values().window_width, 1440);
        assert_eq!(loaded.values().window_position, Some([150, 90]));
        assert_eq!(loaded.values().window_mode, DisplayMode::FullscreenWindowed);

        let mut app = App::new();
        app.insert_resource(loaded).add_systems(Last, flush);
        app.world_mut()
            .resource_mut::<ClientSettings>()
            .change(|values| {
                values.window_width = 800;
                values.window_height = 600;
                values.window_position = Some([10, 10]);
                values.window_maximized = false;
                values.window_mode = DisplayMode::Windowed;
            });
        app.update();
        assert_eq!(fs::read_to_string(&existing_path).unwrap(), original);

        // Non-persistent load against a non-existent path does not create a file either.
        let missing_path = dir.path().join("never-created.ron");
        let fresh =
            ClientSettings::load_from_path(Some(missing_path.clone()), false, false).unwrap();
        let mut app2 = App::new();
        app2.insert_resource(fresh).add_systems(Last, flush);
        app2.update();
        assert!(!missing_path.exists());

        // Persistent load DOES save changes to disk.
        let persistent =
            ClientSettings::load_from_path(Some(existing_path.clone()), false, true).unwrap();
        let mut app3 = App::new();
        app3.insert_resource(persistent).add_systems(Last, flush);
        app3.world_mut()
            .resource_mut::<ClientSettings>()
            .change(|values| {
                values.window_width = 1600;
                values.window_height = 900;
                values.window_position = Some([300, 180]);
                values.window_maximized = false;
                values.window_mode = DisplayMode::Windowed;
            });
        app3.update();
        let saved = read_settings(&existing_path).unwrap().unwrap();
        assert_eq!(saved.window_width, 1600);
        assert_eq!(saved.window_height, 900);
        assert_eq!(saved.window_position, Some([300, 180]));
        assert!(!saved.window_maximized);
        assert_eq!(saved.window_mode, DisplayMode::Windowed);
    }

    #[test]
    fn f9_f10_f11_shortcuts_update_and_persist_display_mode() {
        let mode = VideoMode {
            physical_size: UVec2::new(1920, 1080),
            refresh_rate_millihertz: 60_000,
            bit_depth: 24,
        };
        let mut app = App::new();
        app.insert_resource(ClientSettings::default())
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, select_display_mode);
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app.world_mut().spawn((
            Monitor {
                name: None,
                physical_width: 1920,
                physical_height: 1080,
                physical_position: IVec2::ZERO,
                refresh_rate_millihertz: Some(60_000),
                scale_factor: 1.0,
                video_modes: vec![mode],
            },
            PrimaryMonitor,
        ));

        // F10 -> FullscreenWindowed
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F10);
        app.update();
        assert_eq!(
            app.world()
                .resource::<ClientSettings>()
                .values()
                .window_mode,
            DisplayMode::FullscreenWindowed
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();

        // F11 -> Fullscreen
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F11);
        app.update();
        assert_eq!(
            app.world()
                .resource::<ClientSettings>()
                .values()
                .window_mode,
            DisplayMode::Fullscreen
        );
        assert_eq!(
            app.world()
                .resource::<ClientSettings>()
                .values()
                .window_width,
            1920
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();

        // F9 -> Windowed
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F9);
        app.update();
        assert_eq!(
            app.world()
                .resource::<ClientSettings>()
                .values()
                .window_mode,
            DisplayMode::Windowed
        );
    }

    #[test]
    fn post_reveal_reapply_refreshes_pending_timers_and_arms_settle_grace() {
        let mut settings = ClientSettings::default();
        settings.change(|values| {
            values.window_mode = DisplayMode::Windowed;
            values.window_width = 1440;
            values.window_height = 900;
            values.window_position = Some([220, 140]);
            values.window_maximized = true;
        });
        let window = settings.window();
        assert!(!window.visible);
        let mut app = App::new();
        app.insert_resource(settings)
            .init_resource::<DisplaySync>()
            .add_systems(Update, apply_display_mode);
        let win_id = app.world_mut().spawn((window, PrimaryWindow)).id();
        app.world_mut().spawn((
            Monitor {
                name: None,
                physical_width: 2560,
                physical_height: 1440,
                physical_position: IVec2::ZERO,
                refresh_rate_millihertz: Some(60_000),
                scale_factor: 1.0,
                video_modes: Vec::new(),
            },
            PrimaryMonitor,
        ));

        // Frame 1 (hidden): arms reapply_after_reveal and pending_maximize.
        app.update();
        {
            let sync = app.world().resource::<DisplaySync>();
            assert!(sync.reapply_after_reveal);
            assert!(sync.pending_maximize.is_some());
            assert!(sync.startup_settle_until.is_none());
        }

        // Simulate a 5-second shader warmup by backdating pending_maximize before reveal.
        let stale_ts = Instant::now() - Duration::from_secs(5);
        app.world_mut()
            .resource_mut::<DisplaySync>()
            .pending_maximize = Some((true, stale_ts));

        // Frame 2 (reveal frame): window.visible flips true; apply_display_mode waits 1 frame
        // for changed_windows to map the window before running post-reveal verification.
        app.world_mut().get_mut::<Window>(win_id).unwrap().visible = true;
        app.update();
        {
            let sync = app.world().resource::<DisplaySync>();
            assert!(sync.reapply_after_reveal);
            assert!(sync.was_visible);
        }

        // Frame 3 (first frame after mapping): post-reveal finishes, refreshes pending_maximize
        // timestamp from stale_ts to now, and arms startup_settle_until!
        let before_post_reveal = Instant::now();
        app.update();
        {
            let sync = app.world().resource::<DisplaySync>();
            assert!(!sync.reapply_after_reveal);
            let (_, refreshed_at) = sync.pending_maximize.unwrap();
            assert!(refreshed_at >= before_post_reveal);
            assert!(sync.startup_settle_until.is_some());
        }
    }

    #[test]
    fn sentinel_saved_position_falls_back_to_centered_on_window_creation() {
        let mut settings = ClientSettings::default();
        settings.change(|values| {
            values.window_position = Some([-32000, -32000]);
        });
        let window = settings.window();
        assert_eq!(
            window.position,
            WindowPosition::Centered(MonitorSelection::Primary)
        );
    }

    #[test]
    fn pending_unmaximize_restore_suppresses_reconcile_and_completes_geometry_restore() {
        let mut settings = ClientSettings::default();
        settings.change(|values| {
            values.window_mode = DisplayMode::Windowed;
            values.window_width = 1440;
            values.window_height = 900;
            values.window_position = Some([220, 140]);
            values.window_maximized = false;
        });
        let target_size = UVec2::new(1440, 900);
        let target_pos = IVec2::new(220, 140);
        let t0 = Instant::now();

        // While pending_unmaximize_restore is active, reconcile_window_state suppresses
        // transitional OS events so intermediate maximized coordinates never overwrite settings.
        let mut sync = DisplaySync {
            change: DisplayChange::Handled(DisplayMode::Windowed, target_size, false, None),
            validated_with_monitors: true,
            pending_unmaximize_restore: Some((target_size, Some(target_pos), false, t0)),
            ..default()
        };
        let transitional = ObservedWindowState {
            physical_size: UVec2::new(2560, 1368),
            outer_position: Some(IVec2::ZERO),
            monitor: None,
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(
                transitional,
                true,
                t0 + Duration::from_millis(50),
                true,
                settings.values(),
                &mut sync,
            ),
            None
        );
        assert_eq!(settings.values().window_width, 1440);
        assert_eq!(settings.values().window_position, Some([220, 140]));

        // In apply_display_mode, once Winit is no longer maximized (headless returns None),
        // pending_unmaximize_restore clears and restores both position and size on Window.
        let mut window = Window {
            position: WindowPosition::At(IVec2::ZERO),
            visible: true,
            ..default()
        };
        window.resolution.set_physical_resolution(2560, 1368);
        let mut app = App::new();
        app.insert_resource(settings)
            .insert_resource(sync)
            .add_systems(Update, apply_display_mode);
        let win_id = app.world_mut().spawn((window, PrimaryWindow)).id();
        app.world_mut().spawn((
            Monitor {
                name: None,
                physical_width: 2560,
                physical_height: 1440,
                physical_position: IVec2::ZERO,
                refresh_rate_millihertz: Some(60_000),
                scale_factor: 1.0,
                video_modes: Vec::new(),
            },
            PrimaryMonitor,
        ));

        app.update();

        let win = app.world().get::<Window>(win_id).unwrap();
        assert_eq!(win.position, WindowPosition::At(target_pos));
        assert_eq!(win.physical_size(), target_size);
        let sync = app.world().resource::<DisplaySync>();
        assert!(sync.pending_unmaximize_restore.is_none());
        assert_eq!(sync.last_observed_size, Some(target_size));
        assert_eq!(sync.last_observed_position, Some(target_pos));
    }

    #[test]
    fn saved_monitor_restores_window_on_target_monitor_and_falls_back_when_unplugged() {
        let mut settings = ClientSettings::default();
        settings.change(|values| {
            values.window_mode = DisplayMode::Windowed;
            values.window_width = 1280;
            values.window_height = 720;
            values.monitor = Some(DeviceSelection {
                name: "Right-LG".into(),
                index: Some(1),
            });
        });
        let window = settings.window();
        let mut app = App::new();
        app.insert_resource(settings)
            .init_resource::<DisplaySync>()
            .add_systems(Update, apply_display_mode);
        let win_id = app.world_mut().spawn((window, PrimaryWindow)).id();
        app.world_mut().spawn((
            Monitor {
                name: Some("Left-Primary".into()),
                physical_width: 2560,
                physical_height: 1440,
                physical_position: IVec2::ZERO,
                refresh_rate_millihertz: Some(60_000),
                scale_factor: 1.0,
                video_modes: Vec::new(),
            },
            PrimaryMonitor,
        ));
        app.world_mut().spawn(Monitor {
            name: Some("Right-LG".into()),
            physical_width: 2560,
            physical_height: 1440,
            physical_position: IVec2::new(2560, 0),
            refresh_rate_millihertz: Some(100_000),
            scale_factor: 1.0,
            video_modes: Vec::new(),
        });

        app.update();

        // Window is centered on the right-hand LG monitor (x >= 2560).
        let WindowPosition::At(pos) = app.world().get::<Window>(win_id).unwrap().position else {
            panic!("expected explicit WindowPosition::At on target monitor");
        };
        assert!(pos.x >= 2560 && pos.x < 5120, "unexpected pos: {pos:?}");

        // Switching to Left-Primary in settings relocates the window back to x < 2560.
        app.world_mut()
            .resource_mut::<ClientSettings>()
            .change(|values| {
                values.monitor = Some(DeviceSelection {
                    name: "Left-Primary".into(),
                    index: Some(0),
                });
            });
        app.update();
        let WindowPosition::At(moved) = app.world().get::<Window>(win_id).unwrap().position else {
            panic!("expected explicit WindowPosition::At on left monitor");
        };
        assert!(
            moved.x >= 0 && moved.x < 2560,
            "unexpected moved pos: {moved:?}"
        );
    }

    #[test]
    fn dragging_window_to_new_monitor_persists_monitor_in_windowed_and_maximized_modes() {
        let mon0 = DeviceSelection {
            name: "DP-1 — U2790B".into(),
            index: Some(0),
        };
        let mon1 = DeviceSelection {
            name: "HDMI-A-1 — LG ULTRAGEAR".into(),
            index: Some(1),
        };
        let mut settings = ClientSettings::default();
        settings.change(|values| {
            values.monitor = Some(mon1.clone());
        });
        let t0 = Instant::now();

        // During STARTUP_SETTLE_GRACE (e.g. Wayland initially places floating window on mon0),
        // saved mon1 in settings.ron is NOT clobbered.
        let mut sync = DisplaySync {
            startup_settle_until: Some(t0 + STARTUP_SETTLE_GRACE),
            ..default()
        };
        let startup_obs = ObservedWindowState {
            physical_size: UVec2::new(1280, 720),
            outer_position: None,
            monitor: Some(mon0.clone()),
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(
                startup_obs.clone(),
                true,
                t0 + Duration::from_millis(100),
                false,
                settings.values(),
                &mut sync,
            ),
            None
        );
        assert_eq!(settings.values().monitor.as_ref(), Some(&mon1));

        // After settle elapses, dragging the window to mon1 persists mon1 after debounce.
        let after_settle = t0 + STARTUP_SETTLE_GRACE + Duration::from_millis(20);
        assert_eq!(
            reconcile_window_state(
                startup_obs,
                true,
                after_settle,
                false,
                settings.values(),
                &mut sync,
            ),
            None
        );
        let dragged_to_mon1 = ObservedWindowState {
            physical_size: UVec2::new(1280, 720),
            outer_position: Some(IVec2::new(2800, 140)),
            monitor: Some(mon1.clone()),
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(
                dragged_to_mon1.clone(),
                true,
                after_settle + Duration::from_millis(50),
                false,
                settings.values(),
                &mut sync,
            ),
            None
        );
        let update = reconcile_window_state(
            dragged_to_mon1,
            true,
            after_settle + Duration::from_millis(50) + devices::MONITOR_SAVE_DEBOUNCE,
            false,
            settings.values(),
            &mut sync,
        );
        assert_eq!(
            update,
            Some(WindowStateUpdate::WindowedGeometry {
                size: None,
                position: None,
                monitor: Some(mon1.clone()),
            })
        );

        // Moving a maximized/FullscreenWindowed window via OS shortcut (e.g. Super+Shift+Left)
        // to mon0 ALSO persists the new monitor without touching saved windowed size/position.
        settings.change(|values| {
            values.window_mode = DisplayMode::FullscreenWindowed;
            values.window_width = 1440;
            values.window_height = 900;
            values.monitor = Some(mon1.clone());
        });
        sync.last_observed_maximized = Some(true);
        sync.last_observed_monitor = Some(mon1);
        let shifted_max = ObservedWindowState {
            physical_size: UVec2::new(3840, 2052),
            outer_position: Some(IVec2::ZERO),
            monitor: Some(mon0.clone()),
            maximized: true,
            minimized: false,
            fullscreen: false,
        };
        let mon_update = reconcile_window_state(
            shifted_max,
            true,
            after_settle + Duration::from_secs(2),
            true,
            settings.values(),
            &mut sync,
        );
        assert_eq!(
            mon_update,
            Some(WindowStateUpdate::MonitorChanged(mon0.clone()))
        );
        apply_window_state_update(mon_update.unwrap(), &mut settings, &mut sync, None, false);
        assert_eq!(settings.values().monitor, Some(mon0));
        assert_eq!(
            (
                settings.values().window_width,
                settings.values().window_height
            ),
            (1440, 900)
        );
    }

    #[test]
    fn cli_monitor_override_preserves_tracked_monitor_on_resize_and_maximize() {
        let settings = ClientSettings::default();
        assert_eq!(settings.values().monitor, None);
        let mut app = App::new();
        app.insert_resource(settings)
            .insert_resource(CliDeviceOverrides {
                monitor: Some("Right-LG".into()),
                ..default()
            })
            .init_resource::<DisplaySync>()
            .add_systems(Update, apply_display_mode);
        let window = app.world().resource::<ClientSettings>().window();
        let win_id = app.world_mut().spawn((window, PrimaryWindow)).id();
        app.world_mut().spawn((
            Monitor {
                name: Some("Left-Primary".into()),
                physical_width: 2560,
                physical_height: 1440,
                physical_position: IVec2::ZERO,
                refresh_rate_millihertz: Some(60_000),
                scale_factor: 1.0,
                video_modes: Vec::new(),
            },
            PrimaryMonitor,
        ));
        let lg_id = app
            .world_mut()
            .spawn(Monitor {
                name: Some("Right-LG".into()),
                physical_width: 2560,
                physical_height: 1440,
                physical_position: IVec2::new(2560, 0),
                refresh_rate_millihertz: Some(100_000),
                scale_factor: 1.0,
                video_modes: Vec::new(),
            })
            .id();

        app.update();
        assert_eq!(
            app.world().resource::<DisplaySync>().change,
            DisplayChange::Handled(
                DisplayMode::Windowed,
                UVec2::new(1280, 720),
                false,
                Some(lg_id),
            )
        );

        // User resizes and then maximizes while --monitor is active and settings.ron
        // still has monitor: None. Both updates must retain Some(lg_id) in sync.change
        // so apply_display_mode does not see a spurious monitor_changed flicker!
        {
            let mut settings = app.world_mut().remove_resource::<ClientSettings>().unwrap();
            let mut sync = app.world_mut().remove_resource::<DisplaySync>().unwrap();
            apply_window_state_update(
                WindowStateUpdate::WindowedGeometry {
                    size: Some(UVec2::new(1500, 860)),
                    position: None,
                    monitor: None,
                },
                &mut settings,
                &mut sync,
                Some(lg_id),
                true,
            );
            assert_eq!(
                sync.change,
                DisplayChange::Handled(
                    DisplayMode::Windowed,
                    UVec2::new(1500, 860),
                    false,
                    Some(lg_id),
                )
            );
            apply_window_state_update(
                WindowStateUpdate::WindowedMaximized(true),
                &mut settings,
                &mut sync,
                Some(lg_id),
                true,
            );
            assert_eq!(
                sync.change,
                DisplayChange::Handled(
                    DisplayMode::Windowed,
                    UVec2::new(1500, 860),
                    true,
                    Some(lg_id),
                )
            );
            app.insert_resource(settings);
            app.insert_resource(sync);
        }

        // Next apply_display_mode tick must be a complete no-op (no maximize request re-sent).
        let _ = app
            .world_mut()
            .get_mut::<Window>(win_id)
            .unwrap()
            .internal
            .take_maximize_request();
        app.update();
        assert_eq!(
            app.world_mut()
                .get_mut::<Window>(win_id)
                .unwrap()
                .internal
                .take_maximize_request(),
            None
        );
    }

    #[test]
    fn windows_exclusive_fullscreen_restore_skips_unmaximized_startup_and_runs_on_live_transitions()
    {
        let size = UVec2::new(1920, 1080);
        let handled_windowed = DisplayChange::Handled(DisplayMode::Windowed, size, false, None);
        let handled_fs_win =
            DisplayChange::Handled(DisplayMode::FullscreenWindowed, size, true, None);
        let active_fullscreen =
            WindowMode::Fullscreen(MonitorSelection::Primary, VideoModeSelection::Current);

        // Fresh Windows startup window is unmaximized: enter fullscreen immediately.
        assert!(!should_restore_window_before_exclusive_fullscreen(
            true,
            WindowMode::Windowed,
            DisplayChange::Pending,
            None,
        ));
        assert!(!should_restore_window_before_exclusive_fullscreen(
            true,
            WindowMode::Windowed,
            DisplayChange::Pending,
            Some(false),
        ));
        // If Winit somehow reports the startup window already maximized, restore first.
        assert!(should_restore_window_before_exclusive_fullscreen(
            true,
            WindowMode::Windowed,
            DisplayChange::Pending,
            Some(true),
        ));

        // Live transitions on Windows from Windowed / FullscreenWindowed restore first,
        // then apply exclusive fullscreen on the next frame (RestoringWindow).
        assert!(should_restore_window_before_exclusive_fullscreen(
            true,
            WindowMode::Windowed,
            handled_fs_win,
            None,
        ));
        assert!(should_restore_window_before_exclusive_fullscreen(
            true,
            WindowMode::Windowed,
            handled_windowed,
            None,
        ));
        assert!(!should_restore_window_before_exclusive_fullscreen(
            true,
            WindowMode::Windowed,
            DisplayChange::RestoringWindow,
            None,
        ));
        // Already in exclusive fullscreen (e.g. resolution/monitor switch): no restore needed.
        assert!(!should_restore_window_before_exclusive_fullscreen(
            true,
            active_fullscreen,
            handled_fs_win,
            Some(true),
        ));
        // Non-Windows platforms never use the Windows restore hop.
        assert!(!should_restore_window_before_exclusive_fullscreen(
            false,
            WindowMode::Windowed,
            handled_fs_win,
            Some(true),
        ));
    }
}
