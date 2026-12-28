use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use bevy::{
    app::AppExit,
    math::I64Vec2,
    prelude::*,
    window::{
        Monitor, MonitorSelection, PresentMode, PrimaryMonitor, PrimaryWindow, VideoMode,
        VideoModeSelection, WindowCloseRequested, WindowMode, WindowPosition, WindowResized,
        WindowResolution,
    },
};
use gotel::opentelemetry::{Context, KeyValue, trace::SpanKind};
use serde::{Deserialize, Serialize};

use crate::bindings::{Bindings, Control, KeyBinding};

pub(crate) const MAX_VIDEO_SIZE: UVec2 = UVec2::new(7680, 4320);
pub(crate) const MAX_DPI: f32 = 4.0;
pub(crate) const MIN_DPI: f32 = 0.5;
const RESIZE_SAVE_DEBOUNCE: Duration = Duration::from_millis(250);
const MAXIMIZE_POLL_INTERVAL: Duration = Duration::from_millis(250);
const PENDING_MAXIMIZE_TIMEOUT: Duration = Duration::from_secs(2);
const PENDING_SIZE_TIMEOUT: Duration = Duration::from_secs(1);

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
    pub(crate) recall_key: String,
    pub(crate) shop_key: String,
    pub(crate) relic_key: String,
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
    pub(crate) window_maximized: bool,
    pub(crate) dpi_scale: Option<f32>,
    pub(crate) window_mode: DisplayMode,
    pub(crate) vsync: bool,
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
            recall_key: "B".into(),
            shop_key: "I".into(),
            relic_key: "F".into(),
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
            window_maximized: false,
            dpi_scale: None,
            window_mode: DisplayMode::Windowed,
            vsync: false,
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

    pub(crate) fn load() -> Result<Self, String> {
        let path = settings_path();
        let local = path.as_deref().map(read_settings).transpose()?.flatten();
        let needs_save = path.is_some() && local.is_none();
        // Preserve preferences written before the directory name was standardized.
        let previous = needs_save
            .then(|| path.as_ref()?.parent()?.parent())
            .flatten()
            .filter(|_| std::env::var_os("CROSSWINDS_SETTINGS").is_none())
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
            path,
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
        Window {
            title: "Crosswinds".into(),
            visible: false,
            position: WindowPosition::Centered(MonitorSelection::Primary),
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

pub(crate) fn current_monitor<'a>(
    window: &Window,
    monitors: &'a Monitors,
) -> Option<(Entity, &'a Monitor)> {
    let position = match window.position {
        WindowPosition::At(position) => Some(position.as_i64vec2()),
        _ => None,
    };
    let size = window.physical_size().as_i64vec2();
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
/// window resizes and maximize toggles so the two never fight each other.
#[derive(Resource, Default)]
pub(crate) struct DisplaySync {
    change: DisplayChange,
    maximize_after_reveal: bool,
    was_visible: bool,
    pending_maximize: Option<(bool, Instant)>,
    pending_size: Option<(UVec2, Instant)>,
    last_observed_maximized: Option<bool>,
    last_observed_size: Option<UVec2>,
    pending_resize: Option<(UVec2, Instant)>,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ObservedWindowState {
    physical_size: UVec2,
    maximized: bool,
    minimized: bool,
    fullscreen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WindowStateUpdate {
    WindowedSize(UVec2),
    WindowedMaximized(bool),
    UnmaximizeFullscreenWindowed,
}

fn observe_winit_maximized(window_entity: Entity) -> Option<bool> {
    bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
        let winit_window = windows.get_window(window_entity)?;
        Some(winit_window.is_maximized())
    })
}

fn observe_winit_window(window_entity: Entity) -> Option<ObservedWindowState> {
    bevy::winit::WINIT_WINDOWS.with_borrow(|windows| {
        let winit_window = windows.get_window(window_entity)?;
        let inner = winit_window.inner_size();
        Some(ObservedWindowState {
            physical_size: UVec2::new(inner.width, inner.height),
            maximized: winit_window.is_maximized(),
            minimized: winit_window.is_minimized().unwrap_or(false),
            fullscreen: winit_window.fullscreen().is_some(),
        })
    })
}

fn record_display_applied(mode: DisplayMode, maximized: bool, startup: bool, size: UVec2) {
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

pub(crate) fn apply_display_mode(
    settings: Res<ClientSettings>,
    monitors: Monitors,
    chrome: Option<Res<WindowChrome>>,
    mut windows: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    sync: Option<ResMut<DisplaySync>>,
    mut fallback_sync: Local<DisplaySync>,
    mut notice: Option<ResMut<DisplayNotice>>,
) {
    let requested = settings.values.window_mode;
    let size = UVec2::new(settings.values.window_width, settings.values.window_height);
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
    let monitor = current_monitor(&window, &monitors);
    let monitor_entity = monitor.map(|(entity, _)| entity);
    let native_scale = window.resolution.base_scale_factor();
    let clamped_dpi = settings
        .values
        .dpi_scale
        .or_else(|| (native_scale > MAX_DPI).then_some(MAX_DPI));
    if window.resolution.scale_factor_override() != clamped_dpi {
        window.resolution.set_scale_factor_override(clamped_dpi);
    }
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
    let handled = DisplayChange::Handled(
        applied,
        size,
        maximized,
        (applied != DisplayMode::Windowed)
            .then_some(monitor_entity)
            .flatten(),
    );
    let now = Instant::now();
    if sync.change == handled {
        // X11 window managers ignore `_NET_WM_STATE` maximize ClientMessages sent
        // before the window is mapped. Re-send once on the frame after reveal if
        // the OS did not already honor the startup maximize request.
        if sync.maximize_after_reveal && sync.was_visible && window.visible && maximized {
            sync.maximize_after_reveal = false;
            if observe_winit_maximized(window_entity) == Some(false) {
                window.set_maximized(true);
                sync.pending_maximize = Some((true, now));
            }
        }
        sync.was_visible = window.visible;
        return;
    }
    let is_startup = sync.change == DisplayChange::Pending;
    let mut applied_size = size;
    match applied {
        DisplayMode::Windowed | DisplayMode::FullscreenWindowed => {
            let leaving_fullscreen = window.mode != WindowMode::Windowed;
            set_windowed_mode(&mut window, maximized);
            if applied == DisplayMode::Windowed {
                let effective_dpi = window.scale_factor().clamp(MIN_DPI, MAX_DPI);
                let min_fullscreen = crate::too_small::global_minimum_pixels(
                    effective_dpi,
                    settings.values.ui_scale,
                );
                let target = if let Some((_, mon)) = monitor {
                    let mon_px = monitor_size(mon);
                    let chrome_px = chrome.as_deref().map_or_else(
                        || estimated_window_chrome(native_scale.max(MIN_DPI)),
                        |c| c.size(native_scale.max(MIN_DPI)),
                    );
                    let (min_inner, max_inner) =
                        windowed_inner_bounds(Some(mon_px), min_fullscreen, chrome_px, true);
                    size.clamp(min_inner, max_inner)
                } else {
                    size
                };
                applied_size = target;
                if !maximized || is_startup || leaving_fullscreen {
                    let current_size = window.physical_size();
                    window
                        .resolution
                        .set_physical_resolution(target.x, target.y);
                    sync.last_observed_size = Some(target);
                    if !maximized && current_size != target {
                        sync.pending_size = Some((target, now));
                    } else {
                        sync.pending_size = None;
                    }
                }
            } else {
                sync.pending_size = None;
            }
            sync.pending_maximize = Some((maximized, now));
            sync.maximize_after_reveal = maximized && !window.visible;
            sync.pending_resize = None;
        }
        DisplayMode::Fullscreen => {
            // Winit publishes monitor video modes after it starts.
            let Some((entity, monitor)) = monitor else {
                return;
            };
            if let Some(mode) = exact_mode(&monitor.video_modes, size) {
                // Winit applies maximize requests after mode changes. Restore first so
                // an exclusive Windows window cannot retain the maximized work area.
                if cfg!(windows)
                    && window.mode == WindowMode::Windowed
                    && sync.change != DisplayChange::RestoringWindow
                {
                    window.set_maximized(false);
                    sync.change = DisplayChange::RestoringWindow;
                    sync.pending_maximize = Some((false, now));
                    sync.pending_size = None;
                    sync.pending_resize = None;
                    sync.was_visible = window.visible;
                    return;
                }
                window.decorations = false;
                window.mode = WindowMode::Fullscreen(
                    MonitorSelection::Entity(entity),
                    VideoModeSelection::Specific(mode),
                );
                sync.pending_maximize = None;
                sync.pending_size = None;
                sync.maximize_after_reveal = false;
                sync.pending_resize = None;
                sync.last_observed_maximized = None;
                sync.last_observed_size = None;
            }
        }
    }
    sync.change = handled;
    sync.was_visible = window.visible;
    record_display_applied(applied, maximized, is_startup, applied_size);
}

fn reconcile_window_state(
    observed: ObservedWindowState,
    window_mode_is_windowed: bool,
    now: Instant,
    exiting: bool,
    current: &PlayerSettings,
    sync: &mut DisplaySync,
) -> Option<WindowStateUpdate> {
    if observed.minimized || observed.fullscreen || !window_mode_is_windowed {
        sync.pending_resize = None;
        return None;
    }
    if current.window_mode == DisplayMode::Fullscreen {
        sync.pending_resize = None;
        return None;
    }

    if let Some((expected, requested_at)) = sync.pending_maximize {
        if observed.maximized == expected
            || now.saturating_duration_since(requested_at) >= PENDING_MAXIMIZE_TIMEOUT
        {
            sync.pending_maximize = None;
            sync.last_observed_maximized = Some(observed.maximized);
            if !observed.maximized && video_size_allowed(observed.physical_size) {
                sync.last_observed_size = Some(observed.physical_size);
            }
            sync.pending_resize = None;
        } else {
            sync.pending_resize = None;
            return None;
        }
    }

    let previous_maximized = sync.last_observed_maximized;
    sync.last_observed_maximized = Some(observed.maximized);
    if let Some(was_maximized) = previous_maximized
        && observed.maximized != was_maximized
    {
        sync.pending_resize = None;
        sync.pending_size = None;
        match current.window_mode {
            DisplayMode::Windowed => {
                if !observed.maximized && video_size_allowed(observed.physical_size) {
                    sync.last_observed_size = Some(observed.physical_size);
                }
                return Some(WindowStateUpdate::WindowedMaximized(observed.maximized));
            }
            DisplayMode::FullscreenWindowed if !observed.maximized => {
                if video_size_allowed(observed.physical_size) {
                    sync.last_observed_size = Some(observed.physical_size);
                }
                return Some(WindowStateUpdate::UnmaximizeFullscreenWindowed);
            }
            _ => {}
        }
    }

    if current.window_mode != DisplayMode::Windowed
        || observed.maximized
        || current.window_maximized
    {
        sync.pending_resize = None;
        return None;
    }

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
            return None;
        }
    }

    if video_size_allowed(observed.physical_size) {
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

    if let Some((new_size, changed_at)) = sync.pending_resize
        && (exiting || now.saturating_duration_since(changed_at) >= RESIZE_SAVE_DEBOUNCE)
    {
        sync.pending_resize = None;
        return Some(WindowStateUpdate::WindowedSize(new_size));
    }

    None
}

fn apply_window_state_update(
    update: WindowStateUpdate,
    settings: &mut ClientSettings,
    sync: &mut DisplaySync,
) {
    match update {
        WindowStateUpdate::WindowedSize(new_size) => {
            if !video_size_allowed(new_size) {
                return;
            }
            let current = UVec2::new(
                settings.values().window_width,
                settings.values().window_height,
            );
            if current != new_size {
                settings.change(|values| {
                    values.window_width = new_size.x;
                    values.window_height = new_size.y;
                });
                record_window_settings_change(
                    "window_size",
                    settings.values().window_mode,
                    settings.values().window_maximized,
                    new_size,
                );
            }
            sync.mark_applied(
                DisplayMode::Windowed,
                UVec2::new(
                    settings.values().window_width,
                    settings.values().window_height,
                ),
                settings.values().window_maximized,
                None,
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
                None,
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
                None,
            );
        }
    }
}

/// Persists OS-driven window resizes and maximize toggles back into `ClientSettings`
/// so the next launch restores the player's windowed dimensions, maximize state,
/// and display mode.
pub(crate) fn remember_window_state(
    mut settings: ResMut<ClientSettings>,
    mut sync: ResMut<DisplaySync>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    mut resized: MessageReader<WindowResized>,
    mut close_requests: MessageReader<WindowCloseRequested>,
    mut app_exits: MessageReader<AppExit>,
) {
    let now = Instant::now();
    let had_resize = resized.read().count() > 0;
    let exiting = close_requests.read().count() > 0 || app_exits.read().count() > 0;

    let Ok((window_entity, window)) = windows.single() else {
        if exiting
            && settings.values().window_mode == DisplayMode::Windowed
            && !settings.values().window_maximized
            && let Some((new_size, _)) = sync.pending_resize.take()
        {
            apply_window_state_update(
                WindowStateUpdate::WindowedSize(new_size),
                &mut settings,
                &mut sync,
            );
        }
        return;
    };

    if !window.visible {
        if exiting
            && settings.values().window_mode == DisplayMode::Windowed
            && !settings.values().window_maximized
            && let Some((new_size, _)) = sync.pending_resize.take()
        {
            apply_window_state_update(
                WindowStateUpdate::WindowedSize(new_size),
                &mut settings,
                &mut sync,
            );
        }
        return;
    }

    let should_poll = had_resize
        || exiting
        || sync.pending_maximize.is_some()
        || sync.pending_size.is_some()
        || sync.pending_resize.is_some()
        || sync.last_observed_maximized.is_none()
        || sync
            .last_poll
            .is_none_or(|last| now.saturating_duration_since(last) >= MAXIMIZE_POLL_INTERVAL);
    if !should_poll {
        return;
    }
    sync.last_poll = Some(now);

    let Some(observed) = observe_winit_window(window_entity) else {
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
        apply_window_state_update(update, &mut settings, &mut sync);
    }
}

/// Bound the extracted render surface and OS resize constraints even during
/// an OS resize, scale change, or monitor hotplug.
pub(crate) fn enforce_display_limits(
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
            values.window_maximized = true;
            values.window_mode = DisplayMode::FullscreenWindowed;
            values.dpi_scale = Some(2.25);
        });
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
    fn omitted_window_maximized_defaults_to_false() {
        let parsed: PlayerSettings =
            ron::from_str("(window_width: 1440, window_height: 900, window_mode: Windowed)")
                .unwrap();
        assert_eq!(parsed.window_width, 1440);
        assert_eq!(parsed.window_height, 900);
        assert!(!parsed.window_maximized);
        assert_eq!(parsed.window_mode, DisplayMode::Windowed);
    }

    #[test]
    fn startup_windowed_maximized_restores_size_and_requests_maximize() {
        let mut settings = ClientSettings::default();
        settings.change(|values| {
            values.window_mode = DisplayMode::Windowed;
            values.window_width = 1440;
            values.window_height = 900;
            values.window_maximized = true;
        });
        let window = settings.window();
        let mut app = App::new();
        app.insert_resource(settings)
            .init_resource::<DisplaySync>()
            .add_systems(Update, apply_display_mode);
        let id = app.world_mut().spawn((window, PrimaryWindow)).id();

        app.update();

        let mut window = app.world_mut().get_mut::<Window>(id).unwrap();
        assert_eq!(window.mode, WindowMode::Windowed);
        assert!(window.decorations);
        assert_eq!(window.physical_size(), UVec2::new(1440, 900));
        assert_eq!(window.internal.take_maximize_request(), Some(true));
    }

    #[test]
    fn os_resize_debounces_saves_and_flushes_immediately_on_exit() {
        let mut settings = ClientSettings::default();
        let mut sync = DisplaySync::default();
        let t0 = Instant::now();

        // Establish initial baseline at 1280x720.
        let initial = ObservedWindowState {
            physical_size: UVec2::new(1280, 720),
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(initial, true, t0, false, settings.values(), &mut sync),
            None
        );

        // User drags window border to 1500x880: debounced at first.
        let resized = ObservedWindowState {
            physical_size: UVec2::new(1500, 880),
            ..initial
        };
        assert_eq!(
            reconcile_window_state(
                resized,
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
            resized,
            true,
            t0 + Duration::from_millis(50) + RESIZE_SAVE_DEBOUNCE,
            false,
            settings.values(),
            &mut sync,
        );
        assert_eq!(
            update,
            Some(WindowStateUpdate::WindowedSize(UVec2::new(1500, 880)))
        );
        apply_window_state_update(update.unwrap(), &mut settings, &mut sync);
        assert_eq!(
            (
                settings.values().window_width,
                settings.values().window_height
            ),
            (1500, 880)
        );
        assert_eq!(
            sync.change,
            DisplayChange::Handled(DisplayMode::Windowed, UVec2::new(1500, 880), false, None)
        );

        // Another resize followed immediately by exit commits without waiting for debounce.
        let before_exit = ObservedWindowState {
            physical_size: UVec2::new(1620, 940),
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
            Some(WindowStateUpdate::WindowedSize(UVec2::new(1620, 940)))
        );
        apply_window_state_update(exit_update.unwrap(), &mut settings, &mut sync);
        assert_eq!(
            (
                settings.values().window_width,
                settings.values().window_height
            ),
            (1620, 940)
        );
    }

    #[test]
    fn os_maximize_cancels_pending_resize_and_preserves_windowed_size() {
        let mut settings = ClientSettings::default();
        let mut sync = DisplaySync::default();
        let t0 = Instant::now();

        let base = ObservedWindowState {
            physical_size: UVec2::new(1280, 720),
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(base, true, t0, false, settings.values(), &mut sync),
            None
        );

        // Simulate X11 emitting the maximized ConfigureNotify size 1 frame before _NET_WM_STATE.
        let resized_before_flag = ObservedWindowState {
            physical_size: UVec2::new(2560, 1368),
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(
                resized_before_flag,
                true,
                t0 + Duration::from_millis(16),
                false,
                settings.values(),
                &mut sync,
            ),
            None
        );

        // Next frame OS reports maximized = true: cancels pending resize and saves maximized.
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
        apply_window_state_update(update.unwrap(), &mut settings, &mut sync);
        assert!(settings.values().window_maximized);
        assert_eq!(
            (
                settings.values().window_width,
                settings.values().window_height
            ),
            (1280, 720)
        );
        assert!(sync.pending_resize.is_none());

        // Later user unmaximizes back to 1280x720.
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
        apply_window_state_update(unmax_update.unwrap(), &mut settings, &mut sync);
        assert!(!settings.values().window_maximized);
        assert_eq!(
            (
                settings.values().window_width,
                settings.values().window_height
            ),
            (1280, 720)
        );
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
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(
                not_yet,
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
                not_yet,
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
    fn minimized_window_and_async_preset_resize_do_not_corrupt_saved_size() {
        let mut settings = ClientSettings::default();
        settings.change(|values| {
            values.window_width = 1600;
            values.window_height = 900;
        });
        let t0 = Instant::now();
        let mut sync = DisplaySync {
            last_observed_maximized: Some(false),
            last_observed_size: Some(UVec2::new(1600, 900)),
            pending_size: Some((UVec2::new(1600, 900), t0)),
            ..default()
        };

        // While OS is still at old 1280x720 before applying the 1600x900 preset, don't revert.
        let stale = ObservedWindowState {
            physical_size: UVec2::new(1280, 720),
            maximized: false,
            minimized: false,
            fullscreen: false,
        };
        assert_eq!(
            reconcile_window_state(
                stale,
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

        // Minimizing produces 0x0 and must be ignored.
        let minimized = ObservedWindowState {
            physical_size: UVec2::ZERO,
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
        assert_eq!(settings.values().window_width, 1600);
        assert_eq!(settings.values().window_height, 900);
    }

    #[test]
    fn fullscreen_windowed_unmaximize_and_mode_switching_update_mode_consistently() {
        let mut settings = ClientSettings::default();
        settings.change(|values| {
            values.window_mode = DisplayMode::FullscreenWindowed;
            values.window_width = 1440;
            values.window_height = 900;
            values.window_maximized = true;
        });
        let t0 = Instant::now();
        let mut sync = DisplaySync {
            last_observed_maximized: Some(true),
            ..default()
        };

        // Maximized resize in FullscreenWindowed does not overwrite saved windowed size.
        let maximized = ObservedWindowState {
            physical_size: UVec2::new(2560, 1368),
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

        // Clicking OS unmaximize in FullscreenWindowed transitions cleanly to Windowed.
        let restored = ObservedWindowState {
            physical_size: UVec2::new(1440, 900),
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
        apply_window_state_update(update.unwrap(), &mut settings, &mut sync);
        assert_eq!(settings.values().window_mode, DisplayMode::Windowed);
        assert!(!settings.values().window_maximized);
        assert_eq!(
            (
                settings.values().window_width,
                settings.values().window_height
            ),
            (1440, 900)
        );

        // Switching FullscreenWindowed -> Windowed via select_mode clears window_maximized.
        settings.change(|values| {
            values.window_mode = DisplayMode::FullscreenWindowed;
            values.window_maximized = true;
        });
        select_mode(&mut settings, DisplayMode::Windowed, None);
        assert_eq!(settings.values().window_mode, DisplayMode::Windowed);
        assert!(!settings.values().window_maximized);

        // Switching Fullscreen -> Windowed via select_mode preserves window_maximized.
        settings.change(|values| {
            values.window_mode = DisplayMode::Fullscreen;
            values.window_maximized = true;
        });
        select_mode(&mut settings, DisplayMode::Windowed, None);
        assert_eq!(settings.values().window_mode, DisplayMode::Windowed);
        assert!(settings.values().window_maximized);
    }
}
