use std::time::Duration;
#[cfg(target_os = "linux")]
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};

use bevy::{
    app::AppExit,
    prelude::*,
    window::{ExitCondition, WindowPlugin},
    winit::WinitPlugin,
};
use cpal::traits::{DeviceTrait, HostTrait};
use serde::{Deserialize, Serialize};

use crate::settings::{Monitors, monitor_size};

/// Persisted selection for a monitor, speaker output, or microphone input.
///
/// Stores the stable OS device name along with its last known 0-based index
/// so duplicate device names disambiguate cleanly while missing/unplugged
/// devices fall back gracefully to the OS default.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct DeviceSelection {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) index: Option<usize>,
}

/// Enumerated OS device entry (monitor, speaker output, or microphone input).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DeviceEntry {
    pub(crate) index: usize,
    pub(crate) name: String,
    pub(crate) is_default: bool,
}

impl DeviceEntry {
    pub(crate) fn display_label(&self) -> String {
        if self.is_default {
            format!("{}: {} (default)", self.index, self.name)
        } else {
            format!("{}: {}", self.index, self.name)
        }
    }

    pub(crate) fn selection(&self) -> DeviceSelection {
        DeviceSelection {
            name: self.name.clone(),
            index: Some(self.index),
        }
    }
}

/// Enumerated monitor paired with its Bevy ECS entity and physical geometry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MonitorEntry {
    pub(crate) entity: Entity,
    pub(crate) entry: DeviceEntry,
    pub(crate) position: IVec2,
    pub(crate) size: UVec2,
}

/// Runtime CLI overrides (`--monitor`, `--speakers`, `--microphone`) that take
/// precedence over `settings.ron` for the current run without clobbering saved
/// preferences unless the user picks a new device in Settings.
#[derive(Resource, Default, Clone, Debug, PartialEq, Eq)]
pub(crate) struct CliDeviceOverrides {
    pub(crate) monitor: Option<String>,
    pub(crate) speakers: Option<String>,
    pub(crate) microphone: Option<String>,
}

/// Cached audio output/input device lists for Settings UI dropdowns so the UI
/// does not re-query the OS audio backend every frame.
#[derive(Resource, Default, Clone, Debug)]
pub(crate) struct AudioDevices {
    pub(crate) speakers: Vec<DeviceEntry>,
    pub(crate) microphones: Vec<DeviceEntry>,
}

impl AudioDevices {
    pub(crate) fn refresh(&mut self) {
        self.speakers = enumerate_speakers();
        self.microphones = enumerate_microphones();
    }
}

pub(crate) fn format_device_list(devices: &[DeviceEntry]) -> String {
    devices
        .iter()
        .map(DeviceEntry::display_label)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Resolves a saved [`DeviceSelection`] against currently connected devices.
///
/// Returns `None` when a specifically saved device is no longer present so
/// callers can fall back gracefully to the OS default.
pub(crate) fn resolve_saved_device<'a>(
    devices: &'a [DeviceEntry],
    saved: Option<&DeviceSelection>,
) -> Option<&'a DeviceEntry> {
    let Some(saved) = saved else {
        return default_device(devices);
    };
    let target = saved.name.trim();
    if !target.is_empty() {
        if let Some(found) = pick_matching(devices, saved.index, |entry| entry.name == target) {
            return Some(found);
        }
        if let Some(found) = pick_matching(devices, saved.index, |entry| {
            entry.name.eq_ignore_ascii_case(target)
        }) {
            return Some(found);
        }
        // Match raw connector names (e.g. "HDMI-A-1") against EDID-enriched
        // monitor labels (e.g. "HDMI-A-1 — LG ULTRAGEAR") and vice versa.
        if let Some(found) = pick_matching(devices, saved.index, |entry| {
            connector_prefix_matches(&entry.name, target)
                || connector_prefix_matches(target, &entry.name)
        }) {
            return Some(found);
        }
        return None;
    }
    saved.index.and_then(|idx| devices.get(idx))
}

/// Resolves a CLI `--monitor` / `--speakers` / `--microphone` argument by
/// 0-based index or case-insensitive device name / substring match.
pub(crate) fn resolve_cli_device<'a>(
    devices: &'a [DeviceEntry],
    query: &str,
) -> Option<&'a DeviceEntry> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    if query.eq_ignore_ascii_case("default") {
        return default_device(devices);
    }
    if let Ok(index) = query.parse::<usize>() {
        return devices.get(index);
    }
    if let Some(found) = devices.iter().find(|entry| entry.name == query) {
        return Some(found);
    }
    if let Some(found) = devices
        .iter()
        .find(|entry| entry.name.eq_ignore_ascii_case(query))
    {
        return Some(found);
    }
    let needle = query.to_ascii_lowercase();
    devices
        .iter()
        .find(|entry| entry.name.to_ascii_lowercase().contains(&needle))
}

pub(crate) fn default_device(devices: &[DeviceEntry]) -> Option<&DeviceEntry> {
    devices
        .iter()
        .find(|entry| entry.is_default)
        .or_else(|| devices.first())
}

/// Resolves the effective audio/display device entry using unified precedence:
/// CLI override -> saved `settings.ron` -> OS default.
///
/// If an explicit CLI override or saved selection does not match any connected
/// device, falls back directly to the OS default (never silently falling from
/// an unmatched CLI override into a different saved device) and returns
/// `used_fallback = true`.
pub(crate) fn resolve_device_entry<'a>(
    devices: &'a [DeviceEntry],
    saved: Option<&DeviceSelection>,
    cli_override: Option<&str>,
) -> (Option<&'a DeviceEntry>, bool) {
    if devices.is_empty() {
        return (None, cli_override.is_some() || saved.is_some());
    }
    if let Some(query) = cli_override {
        if let Some(matched) = resolve_cli_device(devices, query) {
            return (Some(matched), false);
        }
        return (default_device(devices), true);
    }
    if let Some(saved) = saved {
        if let Some(matched) = resolve_saved_device(devices, Some(saved)) {
            return (Some(matched), false);
        }
        return (default_device(devices), true);
    }
    (default_device(devices), false)
}

fn pick_matching(
    devices: &[DeviceEntry],
    preferred_index: Option<usize>,
    predicate: impl Fn(&DeviceEntry) -> bool,
) -> Option<&DeviceEntry> {
    let mut first = None;
    for entry in devices {
        if predicate(entry) {
            if preferred_index == Some(entry.index) {
                return Some(entry);
            }
            if first.is_none() {
                first = Some(entry);
            }
        }
    }
    first
}

fn connector_prefix_matches(full: &str, prefix: &str) -> bool {
    full.split_once(" — ")
        .is_some_and(|(head, _)| head.eq_ignore_ascii_case(prefix))
}

/// Parses an EDID monitor name descriptor (`00 00 00 FC`) from raw EDID bytes.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn parse_edid_monitor_name(edid: &[u8]) -> Option<String> {
    if edid.len() < 128 {
        return None;
    }
    for offset in [54, 72, 90, 108] {
        let block = edid.get(offset..offset + 18)?;
        if block[0..4] == [0x00, 0x00, 0x00, 0xFC] {
            let text = std::str::from_utf8(&block[5..18])
                .ok()?
                .trim_matches(|ch: char| ch.is_control() || ch.is_whitespace());
            if !text.is_empty() {
                return Some(text.to_owned());
            }
        }
    }
    None
}

#[cfg(target_os = "linux")]
static EDID_NAME_CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();

#[cfg(target_os = "linux")]
pub(crate) fn invalidate_edid_cache() {
    if let Some(cache) = EDID_NAME_CACHE.get()
        && let Ok(mut map) = cache.lock()
    {
        map.clear();
    }
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn invalidate_edid_cache() {}

#[cfg(target_os = "linux")]
fn linux_edid_monitor_name(connector: &str) -> Option<String> {
    let cache = EDID_NAME_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock()
        && let Some(cached) = map.get(connector)
    {
        return cached.clone();
    }
    let resolved = read_linux_edid_monitor_name(connector);
    if let Ok(mut map) = cache.lock() {
        map.insert(connector.to_owned(), resolved.clone());
    }
    resolved
}

#[cfg(target_os = "linux")]
fn read_linux_edid_monitor_name(connector: &str) -> Option<String> {
    let entries = std::fs::read_dir("/sys/class/drm").ok()?;
    let suffix = format!("-{connector}");
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        if !name.starts_with("card") || !name.ends_with(&suffix) {
            continue;
        }
        let dir = entry.path();
        if std::fs::read_to_string(dir.join("status"))
            .ok()
            .is_none_or(|status| status.trim() != "connected")
        {
            continue;
        }
        if let Ok(edid) = std::fs::read(dir.join("edid"))
            && let Some(model) = parse_edid_monitor_name(&edid)
        {
            return Some(model);
        }
    }
    None
}

pub(crate) fn monitor_display_name(raw_name: Option<&str>, index: usize) -> String {
    let trimmed = raw_name.map(str::trim).filter(|name| !name.is_empty());
    match trimmed {
        Some(name) => {
            #[cfg(target_os = "linux")]
            if let Some(model) = linux_edid_monitor_name(name)
                && !name
                    .to_ascii_lowercase()
                    .contains(&model.to_ascii_lowercase())
            {
                return format!("{name} — {model}");
            }
            name.to_owned()
        }
        None => format!("Monitor {index}"),
    }
}

/// Enumerates connected Bevy [`Monitor`] entities in deterministic spatial
/// order `(x, y, name)` with 0-based indices and a single `(default)` marker.
pub(crate) fn enumerate_monitors(monitors: &Monitors) -> Vec<MonitorEntry> {
    let mut raw: Vec<(Entity, Option<String>, IVec2, UVec2, bool)> = monitors
        .iter()
        .map(|(entity, monitor, primary)| {
            (
                entity,
                monitor.name.clone(),
                monitor.physical_position,
                monitor_size(monitor),
                primary,
            )
        })
        .collect();
    raw.sort_by(|a, b| {
        (a.2.x, a.2.y, a.1.as_deref().unwrap_or("")).cmp(&(
            b.2.x,
            b.2.y,
            b.1.as_deref().unwrap_or(""),
        ))
    });
    let default_index = raw
        .iter()
        .position(|(_, _, _, _, primary)| *primary)
        .or_else(|| raw.iter().position(|(_, _, pos, _, _)| *pos == IVec2::ZERO))
        .unwrap_or(0);
    raw.into_iter()
        .enumerate()
        .map(|(index, (entity, name, position, size, _))| MonitorEntry {
            entity,
            entry: DeviceEntry {
                index,
                name: monitor_display_name(name.as_deref(), index),
                is_default: index == default_index,
            },
            position,
            size,
        })
        .collect()
}

/// Resolves the active monitor entry from CLI override -> saved settings -> OS default.
/// Returns `(entry, used_fallback)` where `used_fallback` is true if an explicit
/// CLI or saved monitor was not found among connected monitors.
pub(crate) fn resolve_monitor_entry<'a>(
    monitors: &'a [MonitorEntry],
    saved: Option<&DeviceSelection>,
    cli_override: Option<&str>,
) -> (Option<&'a MonitorEntry>, bool) {
    if monitors.is_empty() {
        return (None, false);
    }
    let entries: Vec<DeviceEntry> = monitors.iter().map(|m| m.entry.clone()).collect();
    if let Some(query) = cli_override {
        if let Some(matched) = resolve_cli_device(&entries, query) {
            return (monitors.get(matched.index), false);
        }
        return (default_monitor(monitors), true);
    }
    if let Some(saved) = saved {
        if let Some(matched) = resolve_saved_device(&entries, Some(saved)) {
            return (monitors.get(matched.index), false);
        }
        return (default_monitor(monitors), true);
    }
    (default_monitor(monitors), false)
}

pub(crate) fn default_monitor(monitors: &[MonitorEntry]) -> Option<&MonitorEntry> {
    monitors
        .iter()
        .find(|monitor| monitor.entry.is_default)
        .or_else(|| monitors.first())
}

/// Queries OS monitors via `WinitPlugin` without creating a game window, prints
/// `<index>: <OS monitor name> (default)` lines to stdout, and exits cleanly.
pub(crate) fn print_monitors_headless() -> AppExit {
    #[derive(Resource, Default)]
    struct ListState {
        frames: u8,
        printed: bool,
    }

    fn print_once(
        monitors: Monitors,
        mut state: ResMut<ListState>,
        mut exit: MessageWriter<AppExit>,
    ) {
        if state.printed {
            return;
        }
        state.frames = state.frames.saturating_add(1);
        let list = enumerate_monitors(&monitors);
        if list.is_empty() && state.frames < 3 {
            return;
        }
        state.printed = true;
        let entries: Vec<DeviceEntry> = list.into_iter().map(|m| m.entry).collect();
        let output = format_device_list(&entries);
        if !output.is_empty() {
            println!("{output}");
        }
        exit.write(AppExit::Success);
    }

    let mut app = App::new();
    app.init_resource::<ListState>()
        .add_plugins((
            MinimalPlugins,
            bevy::asset::AssetPlugin::default(),
            bevy::image::ImagePlugin::default(),
            bevy::input::InputPlugin,
            bevy::a11y::AccessibilityPlugin,
            WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            },
            WinitPlugin::default(),
        ))
        .add_systems(Update, print_once);
    app.run()
}

#[cfg(target_os = "linux")]
fn is_linux_alsa_virtual_alias(raw_id: &str) -> bool {
    let prefix = raw_id.split(':').next().unwrap_or(raw_id);
    matches!(
        prefix,
        "null"
            | "lavrate"
            | "samplerate"
            | "speexrate"
            | "speex"
            | "upmix"
            | "vdownmix"
            | "oss"
            | "surround21"
            | "surround40"
            | "surround41"
            | "surround50"
            | "surround51"
            | "surround71"
            | "dmix"
            | "dsnoop"
            | "hw"
            | "usbstream"
    )
}

fn cpal_device_name(device: &cpal::Device) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        #[allow(deprecated)]
        if let Ok(raw_id) = device.name()
            && is_linux_alsa_virtual_alias(raw_id.trim())
        {
            return None;
        }
    }
    if let Ok(desc) = device.description() {
        if desc.driver().is_some_and(|driver| driver == "null") {
            return None;
        }
        let name = desc.name().trim();
        if !name.is_empty() {
            return Some(name.to_owned());
        }
    }
    #[allow(deprecated)]
    device
        .name()
        .ok()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
}

fn enumerate_cpal_devices(
    devices: impl Iterator<Item = cpal::Device>,
    default_device: Option<cpal::Device>,
) -> Vec<(DeviceEntry, cpal::Device)> {
    let default_id = default_device.as_ref().and_then(|dev| dev.id().ok());
    let default_name = default_device.as_ref().and_then(cpal_device_name);
    let mut result: Vec<(DeviceEntry, cpal::Device)> = Vec::new();
    let mut marked_default = false;
    for device in devices {
        let Some(name) = cpal_device_name(&device) else {
            continue;
        };
        // On Linux ALSA, multiple PCM aliases (front:, plughw:, iec958:, etc.)
        // map to the exact same human-readable card description; keep one entry
        // per unique name so lists and dropdowns stay clean and readable.
        #[cfg(target_os = "linux")]
        if result.iter().any(|(existing, _)| existing.name == name) {
            continue;
        }
        let matches_default_id = default_id
            .as_ref()
            .is_some_and(|expected| device.id().ok().as_ref() == Some(expected));
        let is_default = !marked_default
            && (matches_default_id
                || (default_id.is_none() && default_name.as_deref() == Some(name.as_str())));
        if is_default {
            marked_default = true;
        }
        let index = result.len();
        result.push((
            DeviceEntry {
                index,
                name,
                is_default,
            },
            device,
        ));
    }
    if !marked_default
        && let Some(default_name) = default_name.as_deref()
        && let Some((entry, _)) = result
            .iter_mut()
            .find(|(existing, _)| existing.name == default_name)
    {
        entry.is_default = true;
        marked_default = true;
    }
    if !marked_default
        && let Some(device) = default_device
        && let Some(name) = cpal_device_name(&device)
    {
        let index = result.len();
        result.push((
            DeviceEntry {
                index,
                name,
                is_default: true,
            },
            device,
        ));
    } else if !marked_default && let Some((first, _)) = result.first_mut() {
        first.is_default = true;
    }
    result
}

pub(crate) fn enumerate_speakers() -> Vec<DeviceEntry> {
    let host = cpal::default_host();
    let default = host.default_output_device();
    let Ok(devices) = host.output_devices() else {
        return default
            .as_ref()
            .and_then(cpal_device_name)
            .map(|name| {
                vec![DeviceEntry {
                    index: 0,
                    name,
                    is_default: true,
                }]
            })
            .unwrap_or_default();
    };
    enumerate_cpal_devices(devices, default)
        .into_iter()
        .map(|(entry, _)| entry)
        .collect()
}

pub(crate) fn enumerate_microphones() -> Vec<DeviceEntry> {
    let host = cpal::default_host();
    let default = host.default_input_device();
    let Ok(devices) = host.input_devices() else {
        return default
            .as_ref()
            .and_then(cpal_device_name)
            .map(|name| {
                vec![DeviceEntry {
                    index: 0,
                    name,
                    is_default: true,
                }]
            })
            .unwrap_or_default();
    };
    enumerate_cpal_devices(devices, default)
        .into_iter()
        .map(|(entry, _)| entry)
        .collect()
}

/// Opens a [`rodio::MixerDeviceSink`] for the requested speaker device (CLI
/// override -> saved `settings.ron` -> OS default), falling back gracefully to
/// the OS default sink when the requested device is missing or unavailable.
pub(crate) fn open_output_sink(
    saved: Option<&DeviceSelection>,
    cli_override: Option<&str>,
) -> Result<(rodio::MixerDeviceSink, bool), rodio::DeviceSinkError> {
    let host = cpal::default_host();
    let default = host.default_output_device();
    let enumerated = host
        .output_devices()
        .map(|devices| enumerate_cpal_devices(devices, default))
        .unwrap_or_default();
    let entries: Vec<DeviceEntry> = enumerated.iter().map(|(entry, _)| entry.clone()).collect();

    let (resolved, fallback) = resolve_device_entry(&entries, saved, cli_override);
    let requested = cli_override.is_some() || saved.is_some();
    if fallback {
        warn!("Selected speaker device is unavailable; falling back to OS default.");
    } else if requested
        && let Some(entry) = resolved
        && let Some((_, device)) = enumerated.into_iter().nth(entry.index)
    {
        match rodio::DeviceSinkBuilder::from_device(device)
            .and_then(|builder| builder.open_sink_or_fallback())
        {
            Ok(mut sink) => {
                sink.log_on_drop(false);
                return Ok((sink, false));
            }
            Err(error) => {
                warn!(
                    "Could not open selected speaker device (index {}): {error}; falling back to OS default.",
                    entry.index
                );
            }
        }
    }

    let mut sink = rodio::DeviceSinkBuilder::open_default_sink()?;
    sink.log_on_drop(false);
    Ok((sink, requested))
}

/// Opens a [`cpal::Device`] input for the requested microphone (CLI override ->
/// saved `settings.ron` -> OS default), falling back gracefully to the OS
/// default input device if the requested microphone is disconnected.
pub(crate) fn open_input_device(
    saved: Option<&DeviceSelection>,
    cli_override: Option<&str>,
) -> Option<(cpal::Device, bool)> {
    let host = cpal::default_host();
    let default = host.default_input_device();
    let enumerated = host
        .input_devices()
        .map(|devices| enumerate_cpal_devices(devices, default))
        .unwrap_or_default();
    let entries: Vec<DeviceEntry> = enumerated.iter().map(|(entry, _)| entry.clone()).collect();

    let (resolved, fallback) = resolve_device_entry(&entries, saved, cli_override);
    let requested = cli_override.is_some() || saved.is_some();
    if fallback {
        warn!("Selected microphone device is unavailable; falling back to OS default.");
    } else if requested
        && let Some(entry) = resolved
        && let Some((_, device)) = enumerated.into_iter().nth(entry.index)
    {
        return Some((device, false));
    }
    host.default_input_device()
        .map(|device| (device, requested))
}

/// Computes a centered desktop position on `monitor` for a window with outer
/// size `outer_size`, clamped so the top-left stays inside the monitor bounds.
pub(crate) fn centered_position_on_monitor(
    monitor_pos: IVec2,
    monitor_size: UVec2,
    outer_size: UVec2,
) -> IVec2 {
    let dx = monitor_size.x.saturating_sub(outer_size.x) / 2;
    let dy = monitor_size.y.saturating_sub(outer_size.y) / 2;
    IVec2::new(
        monitor_pos.x.saturating_add(dx as i32),
        monitor_pos.y.saturating_add(dy as i32),
    )
}

pub(crate) const MONITOR_SAVE_DEBOUNCE: Duration = Duration::from_millis(250);

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_devices() -> Vec<DeviceEntry> {
        vec![
            DeviceEntry {
                index: 0,
                name: "DP-1 — U2790B".into(),
                is_default: true,
            },
            DeviceEntry {
                index: 1,
                name: "HDMI-A-1 — LG ULTRAGEAR".into(),
                is_default: false,
            },
            DeviceEntry {
                index: 2,
                name: "USB Headset".into(),
                is_default: false,
            },
        ]
    }

    #[test]
    fn device_list_formatting_marks_only_os_default() {
        let formatted = format_device_list(&sample_devices());
        assert_eq!(
            formatted,
            "0: DP-1 — U2790B (default)\n1: HDMI-A-1 — LG ULTRAGEAR\n2: USB Headset"
        );
    }

    #[test]
    fn cli_device_resolution_supports_index_default_exact_and_substring() {
        let devices = sample_devices();
        assert_eq!(resolve_cli_device(&devices, "0").map(|d| d.index), Some(0));
        assert_eq!(resolve_cli_device(&devices, "1").map(|d| d.index), Some(1));
        assert_eq!(
            resolve_cli_device(&devices, "default").map(|d| d.index),
            Some(0)
        );
        assert_eq!(
            resolve_cli_device(&devices, "lg ultragear").map(|d| d.index),
            Some(1)
        );
        assert_eq!(
            resolve_cli_device(&devices, "HDMI-A-1").map(|d| d.index),
            Some(1)
        );
        assert_eq!(
            resolve_cli_device(&devices, "USB Headset").map(|d| d.index),
            Some(2)
        );
        assert_eq!(resolve_cli_device(&devices, "99"), None);
        assert_eq!(resolve_cli_device(&devices, "nonexistent"), None);
    }

    #[test]
    fn saved_device_resolution_disambiguates_duplicates_and_falls_back_when_missing() {
        let duplicates = vec![
            DeviceEntry {
                index: 0,
                name: "Studio Display".into(),
                is_default: true,
            },
            DeviceEntry {
                index: 1,
                name: "Studio Display".into(),
                is_default: false,
            },
        ];
        let second = DeviceSelection {
            name: "Studio Display".into(),
            index: Some(1),
        };
        assert_eq!(
            resolve_saved_device(&duplicates, Some(&second)).map(|d| d.index),
            Some(1)
        );

        // Connector-prefix compatibility (raw "HDMI-A-1" matches "HDMI-A-1 — LG ULTRAGEAR").
        let devices = sample_devices();
        let raw_connector = DeviceSelection {
            name: "HDMI-A-1".into(),
            index: Some(1),
        };
        assert_eq!(
            resolve_saved_device(&devices, Some(&raw_connector)).map(|d| d.index),
            Some(1)
        );

        // Unplugged device returns None so callers fall back gracefully to OS default.
        let unplugged = DeviceSelection {
            name: "Disconnected Monitor".into(),
            index: Some(1),
        };
        assert_eq!(resolve_saved_device(&devices, Some(&unplugged)), None);

        // None selection resolves to OS default.
        assert_eq!(
            resolve_saved_device(&devices, None).map(|d| d.index),
            Some(0)
        );
    }

    #[test]
    fn monitor_resolution_prefers_cli_over_saved_and_falls_back_when_unplugged() {
        let mut world = World::new();
        let e0 = world.spawn_empty().id();
        let e1 = world.spawn_empty().id();
        let monitors = vec![
            MonitorEntry {
                entity: e0,
                entry: DeviceEntry {
                    index: 0,
                    name: "DP-1 — U2790B".into(),
                    is_default: true,
                },
                position: IVec2::ZERO,
                size: UVec2::new(3840, 2160),
            },
            MonitorEntry {
                entity: e1,
                entry: DeviceEntry {
                    index: 1,
                    name: "HDMI-A-1 — LG ULTRAGEAR".into(),
                    is_default: false,
                },
                position: IVec2::new(2560, 0),
                size: UVec2::new(2560, 1440),
            },
        ];
        let saved_lg = DeviceSelection {
            name: "HDMI-A-1 — LG ULTRAGEAR".into(),
            index: Some(1),
        };
        let (picked, fallback) = resolve_monitor_entry(&monitors, Some(&saved_lg), None);
        assert_eq!(picked.map(|m| m.entity), Some(e1));
        assert!(!fallback);

        // CLI override beats saved selection.
        let (picked, fallback) = resolve_monitor_entry(&monitors, Some(&saved_lg), Some("0"));
        assert_eq!(picked.map(|m| m.entity), Some(e0));
        assert!(!fallback);

        // Missing saved monitor falls back to default and flags fallback = true.
        let unplugged = DeviceSelection {
            name: "Samsung Odyssey".into(),
            index: Some(2),
        };
        let (picked, fallback) = resolve_monitor_entry(&monitors, Some(&unplugged), None);
        assert_eq!(picked.map(|m| m.entity), Some(e0));
        assert!(fallback);
    }

    #[test]
    fn edid_monitor_name_parser_extracts_model_and_rejects_short_buffers() {
        assert_eq!(parse_edid_monitor_name(&[0; 64]), None);
        let mut edid = [0u8; 128];
        edid[72..76].copy_from_slice(&[0x00, 0x00, 0x00, 0xFC]);
        edid[77..89].copy_from_slice(b"LG ULTRAGEAR");
        edid[89] = b'\n';
        assert_eq!(
            parse_edid_monitor_name(&edid).as_deref(),
            Some("LG ULTRAGEAR")
        );
    }

    #[test]
    fn device_selection_ron_round_trip() {
        let sel = DeviceSelection {
            name: "HDMI-A-1 — LG ULTRAGEAR".into(),
            index: Some(1),
        };
        let encoded = ron::to_string(&sel).unwrap();
        let decoded: DeviceSelection = ron::from_str(&encoded).unwrap();
        assert_eq!(decoded, sel);

        // Omitted index defaults cleanly to None.
        let minimal: DeviceSelection = ron::from_str("(name: \"HDMI-A-1\")").unwrap();
        assert_eq!(minimal.index, None);
    }

    #[test]
    fn unmatched_cli_override_falls_back_to_os_default_not_saved_device() {
        let devices = sample_devices();
        let saved = DeviceSelection {
            name: "USB Headset".into(),
            index: Some(2),
        };
        let (resolved, fallback) = resolve_device_entry(&devices, Some(&saved), Some("missing"));
        assert_eq!(resolved.map(|d| d.index), Some(0));
        assert!(fallback);
    }
}
