use std::process::{Command, Output};

fn run(source: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_crosswinds-client"))
        .args(["--headless", "--script", source])
        .output()
        .expect("run crosswinds-client")
}

#[test]
fn minion_wave_screenshot_fixtures_pass_in_headless_playback() {
    let fixtures =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../share/scripts/features");
    for file in [
        "minion-wave-composition.crosswinds-script",
        "minion-wave-clash.crosswinds-script",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_crosswinds-client"))
            .args(["--headless", "--script-file"])
            .arg(fixtures.join(file))
            .output()
            .expect("run minion wave fixture");
        assert!(output.status.success(), "{file}: {output:?}");
    }
}

#[test]
fn accelerated_cli_finishes_the_same_duel_at_the_same_tick() {
    let duel =
        include_str!("../../../share/scripts/builtins/defeat-stormway-bot.crosswinds-script");
    let mut lines = duel.lines();
    let start = lines.next().unwrap();
    let commands = lines.collect::<Vec<_>>().join("|");
    let mut previous = None;
    for rate in ["1", "8x", "0"] {
        let output = run(&format!("{start}|speed: {rate}|{commands}"));
        assert!(output.status.success(), "{rate}: {:?}", output);
        assert!(String::from_utf8_lossy(&output.stdout).starts_with("Script passed at "));
        if let Some(normal) = previous.as_ref() {
            assert_eq!(&output.stdout, normal, "{rate}");
        }
        previous = Some(output.stdout);
    }
}

#[test]
fn uncapped_cli_still_observes_timeouts_in_simulation_time() {
    let body = "wait: player death timeout=0.25";
    let normal = run(&format!("new game: bot-match|speed: 1|{body}"));
    let uncapped = run(&format!("new game: bot-match|speed: uncapped|{body}"));
    assert_eq!(normal.status.code(), Some(1));
    assert_eq!(uncapped.status.code(), Some(1));
    let normal_stderr = String::from_utf8_lossy(&normal.stderr);
    let uncapped_stderr = String::from_utf8_lossy(&uncapped.stderr);
    let normal_timeout = normal_stderr
        .lines()
        .find(|line| line.starts_with("Script line "));
    let uncapped_timeout = uncapped_stderr
        .lines()
        .find(|line| line.starts_with("Script line "));
    assert!(normal_timeout.is_some_and(|line| line.contains("tick ")));
    assert_eq!(uncapped_timeout, normal_timeout);
}

#[test]
fn uncapped_playback_returns_to_the_game_after_using_the_match_menu() {
    let output = run(
        "new game: bot-match|speed: uncapped|Escape|screenshot|Escape|skill level: 2 up|2|wait: player=self: mana: < 335 timeout=2|quit: crosswinds",
    );
    assert!(output.status.success(), "{output:?}");
}

#[test]
fn explicit_script_file_wins_and_extension_is_only_appended_once() {
    let base = std::env::temp_dir().join(format!("crosswinds-source-{}", uuid::Uuid::new_v4()));
    let canonical = base.with_extension("crosswinds-script");
    let doubled = base.with_extension("crosswinds-script.crosswinds-script");
    let run_file = |path: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_crosswinds-client"))
            .args(["--headless", "--script-file"])
            .arg(path)
            .output()
            .unwrap()
    };
    let valid = "new game: bot-match\nassert: player=self: alive";
    std::fs::write(&canonical, valid).unwrap();
    let fallback = run_file(&base);
    std::fs::write(&base, "not an instruction").unwrap();
    let exact = run_file(&base);
    std::fs::remove_file(&base).unwrap();
    std::fs::remove_file(&canonical).unwrap();

    std::fs::write(&doubled, valid).unwrap();
    let already_suffixed = run_file(&canonical);
    std::fs::remove_file(&doubled).unwrap();

    assert!(fallback.status.success(), "{fallback:?}");
    assert!(!exact.status.success(), "{exact:?}");
    assert!(!already_suffixed.status.success(), "{already_suffixed:?}");
}

#[cfg(debug_assertions)]
mod batches {
    use super::*;
    use std::fs;

    fn headless(args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_crosswinds-client"))
            .arg("--headless")
            .args(args)
            .output()
            .unwrap()
    }

    #[test]
    fn one_opponent_script_can_run_without_a_primary_script() {
        let result = headless(&[
            "--script-for-player",
            "foe",
            "adc",
            "F2|2|wait: player=self: mana: < 335 timeout=1",
        ]);
        assert!(result.status.success(), "{result:?}");
    }

    #[test]
    fn a_file_script_can_outlast_the_primary_scripts_quit() {
        let base = std::env::temp_dir().join(format!("crosswinds-{}.txt", uuid::Uuid::new_v4()));
        for fallback in [false, true] {
            let file = if fallback {
                base.with_extension("txt.crosswinds-script")
            } else {
                base.clone()
            };
            fs::write(
                &file,
                "sleep: 1.0\n2\nwait: player=self: mana: < 335 timeout=1\nquit: crosswinds\n",
            )
            .unwrap();
            let result = headless(&[
                "--script",
                "new game: bot-match|speed: 0|quit: game",
                "--script-file-for-player",
                "friend",
                "support",
                base.to_str().unwrap(),
            ]);
            fs::remove_file(file).unwrap();
            assert!(result.status.success(), "{result:?}");
            let output = String::from_utf8(result.stdout).unwrap();
            let time = output
                .trim()
                .trim_start_matches("Script passed at ")
                .trim_end_matches('s')
                .parse::<f32>()
                .unwrap();
            assert!(time >= 1.0, "{output}");
        }
    }

    #[test]
    fn conflicts_fail_before_a_bot_match_starts() {
        let result = headless(&[
            "--script",
            "player select: 3|w",
            "--script-for-player",
            "friend",
            "mid",
            "2",
        ]);
        assert_eq!(result.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&result.stderr).contains("another script"));
    }

    #[test]
    fn ten_scripts_can_run_both_teams_in_one_bot_match() {
        let mut args = vec![
            "--script",
            "speed: uncapped|F2|2|wait: player=self: mana: < 335 timeout=1",
        ];
        let sable = "F2|2|wait: player=self: mana: < 335 timeout=1|sleep: 0.3";
        let brann = "F2|2|wait: player=self: mana: < 255 timeout=1|sleep: 0.3";
        let ione = "F2|2|wait: player=self: mana: < 400 timeout=1|sleep: 0.3";
        for (team, role, script) in [
            ("friend", "jungler", brann),
            ("friend", "mid", ione),
            ("friend", "support", brann),
            ("friend", "adc", sable),
            ("foe", "top", sable),
            ("foe", "jungler", sable),
            ("foe", "mid", sable),
            ("foe", "support", sable),
            ("foe", "adc", sable),
        ] {
            args.extend(["--script-for-player", team, role, script]);
        }
        let result = headless(&args);
        assert!(result.status.success(), "{result:?}");
    }
}
