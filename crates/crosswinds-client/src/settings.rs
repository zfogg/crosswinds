use bevy::{
    prelude::*,
    window::{
        Monitor, MonitorSelection, PrimaryMonitor, PrimaryWindow, VideoMode, VideoModeSelection,
        WindowMode, WindowResolution,
    },
};
use crosswinds_sim::PlayerSettings;

#[derive(Resource)]
pub(crate) struct ClientSettings(PlayerSettings);

impl ClientSettings {
    pub(crate) fn load() -> Self {
        let path = "assets/settings.ron";
        let source = match std::fs::read_to_string(path) {
            Ok(source) => source,
            Err(error) => {
                if error.kind() != std::io::ErrorKind::NotFound {
                    eprintln!("Could not read {path}: {error}. Using default display settings.");
                }
                return Self(PlayerSettings::default());
            }
        };
        match ron::from_str::<PlayerSettings>(&source) {
            Ok(settings) if settings.window_width > 0 && settings.window_height > 0 => {
                Self(settings)
            }
            Ok(_) => {
                eprintln!("Window dimensions in {path} must be positive. Using defaults.");
                Self(PlayerSettings::default())
            }
            Err(error) => {
                eprintln!("Could not parse {path}: {error}. Using default display settings.");
                Self(PlayerSettings::default())
            }
        }
    }

    pub(crate) fn window(&self) -> Window {
        Window {
            title: "Crosswinds — Gale Reach".into(),
            resolution: WindowResolution::new(self.0.window_width, self.0.window_height),
            mode: if self.0.fullscreen_windowed {
                WindowMode::BorderlessFullscreen(MonitorSelection::Primary)
            } else {
                WindowMode::Windowed
            },
            decorations: !self.0.fullscreen && !self.0.fullscreen_windowed,
            ..default()
        }
    }

    fn requests_exclusive_fullscreen(&self) -> bool {
        self.0.fullscreen && !self.0.fullscreen_windowed
    }
}

fn exact_mode(modes: &[VideoMode], size: UVec2) -> Option<VideoMode> {
    modes
        .iter()
        .copied()
        .filter(|mode| mode.physical_size == size)
        .max_by_key(|mode| (mode.refresh_rate_millihertz, mode.bit_depth))
}

pub(crate) fn apply_fullscreen(
    settings: Res<ClientSettings>,
    monitors: Query<&Monitor, With<PrimaryMonitor>>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut applied: Local<bool>,
) {
    if *applied || !settings.requests_exclusive_fullscreen() {
        return;
    }
    // Winit publishes monitor video modes after it starts.
    let (Ok(monitor), Ok(mut window)) = (monitors.single(), windows.single_mut()) else {
        return;
    };
    let size = UVec2::new(settings.0.window_width, settings.0.window_height);
    if let Some(mode) = exact_mode(&monitor.video_modes, size) {
        window.mode = WindowMode::Fullscreen(
            MonitorSelection::Primary,
            VideoModeSelection::Specific(mode),
        );
    } else {
        window.decorations = true;
        warn!(
            "Primary monitor has no exclusive mode at {}x{}. Using windowed mode.",
            size.x, size.y
        );
    }
    *applied = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fullscreen_requires_an_exact_display_mode() {
        let size = UVec2::new(1920, 1080);
        let mode = |physical_size, refresh_rate_millihertz| VideoMode {
            physical_size,
            refresh_rate_millihertz,
            bit_depth: 24,
        };
        let fast = mode(size, 120_000);
        let modes = [mode(size, 60_000), fast, mode(UVec2::new(3840, 2160), 144_000)];
        assert_eq!(exact_mode(&modes, size), Some(fast));
        assert_eq!(exact_mode(&modes, UVec2::new(1280, 720)), None);
    }

    #[test]
    fn settings_file_and_legacy_defaults_parse() {
        let defaults: PlayerSettings =
            ron::from_str(include_str!("../../../assets/settings.ron")).unwrap();
        assert_eq!(defaults, PlayerSettings::default());
        let legacy: PlayerSettings = ron::from_str("(window_width: 1920, window_height: 1080)").unwrap();
        assert!(!legacy.fullscreen);
        assert!(!legacy.fullscreen_windowed);
        assert_eq!(legacy.window_width, 1920);
    }

    #[test]
    fn fullscreen_windowed_takes_precedence_and_has_no_decorations() {
        let settings = ClientSettings(PlayerSettings {
            fullscreen: true,
            fullscreen_windowed: true,
            ..PlayerSettings::default()
        });
        let window = settings.window();
        assert_eq!(
            window.mode,
            WindowMode::BorderlessFullscreen(MonitorSelection::Primary)
        );
        assert!(!window.decorations);
        assert!(!settings.requests_exclusive_fullscreen());
    }
}
