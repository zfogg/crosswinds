#![cfg(debug_assertions)]

use std::{
    env, fs,
    io::BufReader,
    ops::Range,
    path::{Path, PathBuf},
    process::Command,
};

#[test]
#[ignore = "requires a graphical desktop and a working renderer"]
fn rendered_combat_hud() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let parent =
        env::var_os("CROSSWINDS_HUD_TEST_OUTPUT").map_or_else(env::temp_dir, PathBuf::from);
    let output = parent.join(format!("combat-hud-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&output).unwrap();
    let output = output.canonicalize().unwrap();
    println!("Combat HUD screenshots: {}", output.display());
    let settings = output.join("settings.ron");
    fs::write(
        &settings,
        "(window_width: 1280, window_height: 720, debug_script_ui: false, minimap_opacity: 1.0)",
    )
    .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_crosswinds-client"))
        .current_dir(&root)
        .env("CROSSWINDS_SETTINGS", settings)
        .arg("--script-file")
        .arg(root.join("share/scripts/features/combat-hud.crosswinds-script"))
        .arg("--screenshot-dir")
        .arg(&output)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");

    let mut files = fs::read_dir(&output)
        .unwrap()
        .map(|file| file.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "png"))
        .collect::<Vec<_>>();
    files.sort_by_key(|path| {
        path.file_stem()
            .unwrap()
            .to_string_lossy()
            .rsplit('-')
            .next()
            .unwrap()
            .to_owned()
    });
    let frames = files
        .iter()
        .map(|path| Frame::open(path))
        .collect::<Vec<_>>();
    let [
        aim,
        ability,
        ping,
        contest,
        zoom,
        pan,
        near,
        full,
        tab,
        pause,
        settings,
        debug,
        resumed,
    ] = frames.as_slice()
    else {
        panic!("Expected 13 screenshots, got {}", frames.len());
    };

    let scene = (720..980, 80..320);
    let tooltip = (12..296, 499..601);
    let tooltip_panel = (216..279, 524..540);
    let tooltip_ink = [27, 27, 43];
    assert!(
        aim.difference(ability, &scene) < 0.08,
        "mouse motion and scroll moved the camera under Alt"
    );
    assert!(
        aim.difference(resumed, &scene) > 0.18,
        "camera did not move after releasing Alt"
    );
    assert!(
        aim.difference(ability, &tooltip) > 0.18,
        "no ability tooltip appeared"
    );
    assert!(ability.contains_color(tooltip_panel.clone(), tooltip_ink));
    assert!(
        ability.difference(ping, &tooltip) > 0.18,
        "tooltip stayed open away from the ability"
    );
    assert!(
        !ability.contains_color((1140..1161, 515..536), [249, 241, 163])
            && ping.contains_color((1140..1161, 515..536), [249, 241, 163]),
        "default ping missed its click"
    );
    assert!(
        contest.contains_color((1160..1181, 545..566), [255, 188, 212]),
        "Contest ping missed its click"
    );

    let map = (1040..1270, 474..657);
    assert!(
        contest.difference(zoom, &map) > 0.07,
        "scroll did not zoom the minimap"
    );
    assert!(
        zoom.difference(pan, &map) > 0.07,
        "middle drag did not pan the minimap"
    );
    assert!(
        near.contains_color((1142..1171, 543..572), [249, 241, 163]),
        "closest zoom did not center on the local player"
    );
    assert!(
        !near.contains_color(map.clone(), [244, 107, 96]),
        "closest zoom still showed the opponent across the map"
    );
    assert!(
        aim.difference(full, &map) < 0.06,
        "zooming out did not restore the full map"
    );
    assert!(
        pan.difference(tab, &(360..920, 57..280)) > 0.25,
        "Tab did not open the scoreboard"
    );
    assert!(
        !tab.contains_color(tooltip_panel.clone(), tooltip_ink),
        "Tab let the ability tooltip cover the scoreboard"
    );

    let menu = (370..910, 195..520);
    for (name, frame) in [("pause", pause), ("settings", settings), ("debug", debug)] {
        assert!(
            aim.difference(frame, &menu) > 0.18,
            "{name} overlay did not appear"
        );
        assert!(
            !frame.contains_color(tooltip_panel.clone(), tooltip_ink),
            "{name} showed the combat tooltip"
        );
    }
}

struct Frame {
    pixels: Vec<u8>,
    width: usize,
    height: usize,
    channels: usize,
}

type Region = (Range<usize>, Range<usize>);

impl Frame {
    fn open(path: &Path) -> Self {
        let mut decoder = png::Decoder::new(BufReader::new(fs::File::open(path).unwrap()));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let frame = reader.next_frame(&mut pixels).unwrap();
        assert!(frame.width >= 1280 && frame.height >= 720);
        assert!((frame.width as f32 / frame.height as f32 - 1280.0 / 720.0).abs() < 0.01);
        assert!(matches!(
            frame.color_type,
            png::ColorType::Rgb | png::ColorType::Rgba
        ));
        Self {
            pixels,
            width: frame.width as usize,
            height: frame.height as usize,
            channels: frame.color_type.samples(),
        }
    }

    fn pixel(&self, x: usize, y: usize) -> &[u8] {
        let x = (x * self.width + self.width / 2) / 1280;
        let y = (y * self.height + self.height / 2) / 720;
        let start = (y * self.width + x) * self.channels;
        &self.pixels[start..start + 3]
    }

    fn difference(&self, other: &Self, (xs, ys): &Region) -> f32 {
        let different = ys
            .clone()
            .flat_map(|y| xs.clone().map(move |x| (x, y)))
            .filter(|&(x, y)| {
                self.pixel(x, y)
                    .iter()
                    .zip(other.pixel(x, y))
                    .any(|(a, b)| a.abs_diff(*b) > 12)
            })
            .count();
        different as f32 / (xs.len() * ys.len()) as f32
    }

    fn contains_color(&self, (xs, ys): Region, color: [u8; 3]) -> bool {
        ys.flat_map(|y| xs.clone().map(move |x| (x, y)))
            .filter(|&(x, y)| {
                self.pixel(x, y)
                    .iter()
                    .zip(color)
                    .all(|(a, b)| a.abs_diff(b) < 16)
            })
            .take(8)
            .count()
            == 8
    }
}
