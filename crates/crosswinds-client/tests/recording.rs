use std::{
    fs::{self, File},
    io::BufReader,
    path::Path,
    process::Command,
};

#[test]
#[ignore = "requires a graphical desktop and a working renderer"]
fn rendered_recordings_keep_game_time_at_both_speeds() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = tempfile::tempdir().unwrap();
    let settings = output.path().join("settings.ron");
    fs::write(
        &settings,
        "(window_width: 640, window_height: 480, debug_script_ui: false)",
    )
    .unwrap();
    let mut normal_mp4_samples = None;
    for speed in ["1x", "uncapped"] {
        let captures = output.path().join(speed);
        let gif = captures.join("opening.gif");
        let result = Command::new(env!("CARGO_BIN_EXE_crosswinds-client"))
            .current_dir(&root)
            .env("CROSSWINDS_SETTINGS", &settings)
            .args([
                "--script",
                &format!(
                    "new game: bot-match|speed: {speed}|key: w down|sleep: 1.4|                     record start: action.mp4|sleep: 0.4|screenshot|sleep: 0.6|                     record stop|key: w up|record start: tail.gif|sleep: 0.1|quit: crosswinds"
                ),
                "--screenshot-dir",
            ])
            .arg(&captures)
            .arg("--record")
            .arg(&gif)
            .args(["0.2", "1.2"])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{speed}: {}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );

        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut gif = options
            .read_info(BufReader::new(File::open(gif).unwrap()))
            .unwrap();
        assert!(gif.width() >= 640 && gif.height() >= 480);
        assert_eq!(gif.repeat(), gif::Repeat::Infinite);
        let mut first: Option<Vec<u8>> = None;
        let mut changed = false;
        let mut frames = 0;
        let mut centiseconds = 0;
        while let Some(frame) = gif.read_next_frame().unwrap() {
            if let Some(first) = &first {
                changed |= first.as_slice() != frame.buffer.as_ref();
            } else {
                first = Some(frame.buffer.clone().into_owned());
            }
            frames += 1;
            centiseconds += u32::from(frame.delay);
        }
        assert_eq!((frames, centiseconds), (20, 100), "{speed}");
        assert!(changed, "{speed}: GIF frames should show motion");

        let path = captures.join("action.mp4");
        let file = File::open(path).unwrap();
        let size = file.metadata().unwrap().len();
        let mut mp4 = mp4::Mp4Reader::read_header(BufReader::new(file), size).unwrap();
        let track = mp4.tracks().get(&1).unwrap();
        assert_eq!(track.media_type().unwrap(), mp4::MediaType::H264);
        assert!(track.width() >= 640 && track.height() >= 480);
        let samples = track.sample_count();
        assert!(
            (30..=33).contains(&samples),
            "{speed}: {samples} MP4 samples"
        );
        if let Some(normal_mp4_samples) = normal_mp4_samples.replace(samples) {
            assert_eq!(samples, normal_mp4_samples);
        }
        assert!(mp4.read_sample(1, 1).unwrap().unwrap().is_sync);

        let tail = File::open(captures.join("tail.gif")).unwrap();
        let mut gif = gif::DecodeOptions::new().read_info(tail).unwrap();
        assert!(gif.read_next_frame().unwrap().is_some());
        assert!(
            captures.read_dir().unwrap().any(|entry| {
                entry
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|ext| ext == "png")
            }),
            "{speed}: the screenshot command should still save a PNG during recording"
        );
    }
}
