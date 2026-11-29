use bevy::{
    prelude::*,
    window::{
        Monitor, MonitorSelection, PresentMode, PrimaryMonitor, PrimaryWindow, VideoMode,
        VideoModeSelection, WindowMode, WindowPosition, WindowResolution,
    },
};
use crosswinds_sim::{DisplayMode, PlayerSettings};

#[derive(Default, Resource)]
pub(crate) struct ClientSettings(PlayerSettings);

impl ClientSettings {
    pub(crate) fn set_display_mode(&mut self, mode: DisplayMode) {
        self.0.window_mode = mode;
    }

    pub(crate) fn master_volume(&self) -> f32 {
        if self.0.master_volume.is_finite() {
            self.0.master_volume.clamp(0.0, 1.0)
        } else {
            PlayerSettings::default().master_volume
        }
    }

    pub(crate) fn mouse_look(&self) -> (f32, bool) {
        let sensitivity = self.0.mouse_sensitivity;
        let sensitivity = if sensitivity.is_finite() {
            sensitivity.clamp(0.05, 10.0)
        } else {
            1.0
        };
        (sensitivity, self.0.invert_y)
    }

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
            position: WindowPosition::Centered(MonitorSelection::Primary),
            resolution: WindowResolution::new(self.0.window_width, self.0.window_height),
            present_mode: if self.0.vsync {
                PresentMode::AutoVsync
            } else {
                PresentMode::AutoNoVsync
            },
            ..default()
        }
    }
}

fn exact_mode(modes: &[VideoMode], size: UVec2) -> Option<VideoMode> {
    modes
        .iter()
        .copied()
        .filter(|mode| mode.physical_size == size)
        .max_by_key(|mode| (mode.refresh_rate_millihertz, mode.bit_depth))
}

pub(crate) fn select_display_mode(
    keys: Res<ButtonInput<KeyCode>>,
    mut settings: ResMut<ClientSettings>,
) {
    for (key, mode) in [
        (KeyCode::F9, DisplayMode::Windowed),
        (KeyCode::F10, DisplayMode::FullscreenWindowed),
        (KeyCode::F11, DisplayMode::Fullscreen),
    ] {
        if keys.just_pressed(key) {
            settings.set_display_mode(mode);
        }
    }
}

pub(crate) fn apply_display_mode(
    settings: Res<ClientSettings>,
    monitors: Query<&Monitor, With<PrimaryMonitor>>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut handled: Local<Option<DisplayMode>>,
) {
    let requested = settings.0.window_mode;
    if *handled == Some(requested) {
        return;
    }
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    match requested {
        DisplayMode::Windowed | DisplayMode::FullscreenWindowed => {
            set_windowed_mode(&mut window, requested == DisplayMode::FullscreenWindowed);
        }
        DisplayMode::Fullscreen => {
            // Winit publishes monitor video modes after it starts.
            let Ok(monitor) = monitors.single() else {
                return;
            };
            let size = UVec2::new(settings.0.window_width, settings.0.window_height);
            if let Some(mode) = exact_mode(&monitor.video_modes, size) {
                window.decorations = false;
                window.mode = WindowMode::Fullscreen(
                    MonitorSelection::Primary,
                    VideoModeSelection::Specific(mode),
                );
            } else {
                warn!(
                    "Primary monitor has no exclusive mode at {}x{}. Keeping the current display mode.",
                    size.x, size.y
                );
            }
        }
    }
    *handled = Some(requested);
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
    fn shipped_settings_match_defaults() {
        let defaults: PlayerSettings =
            ron::from_str(include_str!("../../../assets/settings.ron")).unwrap();
        assert_eq!(defaults, PlayerSettings::default());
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
}
