use std::process::{Command, Output};

fn run(source: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_crosswinds-client"))
        .args(["--headless", "--script", source])
        .output()
        .expect("run crosswinds-client")
}

#[test]
fn accelerated_cli_finishes_the_same_duel_at_the_same_tick() {
    let duel = include_str!("../../../share/scripts/builtins/defeat-stormway-bot.script");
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
    assert_eq!(uncapped.stderr, normal.stderr);
    assert!(String::from_utf8_lossy(&uncapped.stderr).contains("tick "));
}

#[test]
fn uncapped_playback_returns_to_the_game_after_using_the_match_menu() {
    let output = run(
        "new game: bot-match|speed: uncapped|Escape|screenshot|Escape|2|wait: player=self: mana: < 335 timeout=2|quit: crosswinds",
    );
    assert!(output.status.success(), "{output:?}");
}
