use std::process::Command;

use uuid::Uuid;

#[test]
fn serve_checks_account_configuration_before_opening_resources() {
    let missing_regions = std::env::temp_dir().join(format!("crosswinds-{}.json", Uuid::new_v4()));
    let legacy_only = if cfg!(debug_assertions) {
        "kind: NotFound"
    } else {
        "Running without PlayFab requires a debug build"
    };
    for (title, secret, legacy, expected) in [
        (None, None, false, "Set CROSSWINDS_PLAYFAB_TITLE_ID"),
        (None, None, true, legacy_only),
        (Some("A42"), Some("test-key"), false, "kind: NotFound"),
        (Some("A42"), Some("test-key"), true, "kind: NotFound"),
        (
            Some("A42"),
            None,
            true,
            "Configure both a valid PlayFab title ID",
        ),
        (
            None,
            Some("test-key"),
            false,
            "Configure both a valid PlayFab title ID",
        ),
        (
            Some("A42"),
            Some(""),
            true,
            "Configure both a valid PlayFab title ID",
        ),
        (
            Some("bad/title"),
            Some("test-key"),
            true,
            "Configure both a valid PlayFab title ID",
        ),
    ] {
        // Every invocation exits before opening a database connection or listener.
        let mut command = Command::new(env!("CARGO_BIN_EXE_crosswinds-matchmaker"));
        command
            .env_remove("CROSSWINDS_PLAYFAB_TITLE_ID")
            .env_remove("CROSSWINDS_PLAYFAB_SECRET_KEY")
            .env_remove("CROSSWINDS_ALLOW_LEGACY_CREDENTIALS")
            .args(["serve", "--database-url", "invalid", "--regions"])
            .arg(&missing_regions)
            .args(["--server", ".", "--room-dir", "."]);
        if let Some(title) = title {
            command.env("CROSSWINDS_PLAYFAB_TITLE_ID", title);
        }
        if let Some(secret) = secret {
            command.env("CROSSWINDS_PLAYFAB_SECRET_KEY", secret);
        }
        if legacy {
            command.arg("--allow-legacy-credentials");
        }
        let output = command.output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success() && stderr.contains(expected),
            "legacy={legacy}, title={title:?}, key present={}, expected {expected:?}, got {stderr}",
            secret.is_some(),
        );
    }
}
