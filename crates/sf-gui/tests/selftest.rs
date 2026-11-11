#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The self-check: it runs with no window, every check is green, a failed check is reported and
//! makes the exit code not zero, and the program itself says the same when started with the flag.

use sf_gui::selftest::{Check, exit_code, report, run};

#[test]
fn every_check_of_the_selftest_is_green_and_the_report_says_so() {
    let checks = run();
    assert!(checks.len() >= 8, "{} checks", checks.len());
    for c in &checks {
        assert!(c.ok, "{}: {}", c.name, c.detail);
        assert!(!c.detail.is_empty(), "{} says nothing", c.name);
    }
    let (text, ok) = report(&checks);
    assert!(ok);
    let last: serde_json::Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
    assert_eq!(last["event"], "selftest_done");
    assert_eq!(last["ok"], true);
    assert_eq!(last["checks"], checks.len());
    assert_eq!(text.lines().count(), checks.len() + 1);
}

#[test]
fn one_failed_check_fails_the_whole_report() {
    let checks = vec![
        Check {
            name: "fine",
            ok: true,
            detail: "yes".into(),
        },
        Check {
            name: "broken",
            ok: false,
            detail: "no".into(),
        },
    ];
    let (text, ok) = report(&checks);
    assert!(!ok);
    assert_eq!((exit_code(true), exit_code(false)), (0, 1));
    let broken: serde_json::Value = serde_json::from_str(text.lines().nth(1).unwrap()).unwrap();
    assert_eq!(broken["check"], "broken");
    assert_eq!(broken["ok"], false);
    assert_eq!(broken["detail"], "no");
    assert!(text.lines().last().unwrap().contains(r#""ok":false"#));
}

#[test]
fn the_program_started_with_the_flag_checks_itself_and_leaves_with_a_code() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_norseparacad"))
        .arg("--selftest")
        .env_remove("LD_LIBRARY_PATH")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}");
    assert!(text.contains(r#""event":"selftest_done""#));
    assert!(!text.contains(r#""ok":false"#), "{text}");
}

/// After the rename to Norse ParaCAD (1 Nov 2026): the program says its new name, its binary and
/// its publisher, and the old names are gone from what it says.
#[test]
fn the_program_says_its_name_and_version() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_norseparacad"))
        .arg("--version")
        .env_remove("LD_LIBRARY_PATH")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}");
    assert_eq!(
        text.trim(),
        format!(
            "Norse ParaCAD {} alpha (norseparacad, Norse Software)",
            env!("CARGO_PKG_VERSION")
        )
    );
}

/// `--help` prints the usage and leaves at once: no window, and nothing is read from or written to
/// the person's settings (found in a real-window run, where it started the whole program).
#[test]
fn help_prints_the_usage_and_leaves_without_a_window_or_touching_settings() {
    let home = std::env::temp_dir().join(format!("npc-help-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    for flag in ["--help", "-h"] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_norseparacad"))
            .arg(flag)
            .env_remove("LD_LIBRARY_PATH")
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_DATA_HOME", home.join("data"))
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DISPLAY")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{flag}: {text}");
        assert!(text.contains("usage:"), "{flag}: {text}");
        assert!(
            text.contains("--version") && text.contains("update check"),
            "{text}"
        );
        assert!(text.contains(sf_core::DISPLAY_VERSION), "{text}");
    }
    let left: Vec<_> = std::fs::read_dir(&home).unwrap().collect();
    assert!(left.is_empty(), "--help wrote into the settings: {left:?}");
    let _ = std::fs::remove_dir_all(&home);
}

/// `--agent --run-dir` with a folder too long for a socket's path is an error message and exit
/// code 2, said before any window or session starts (found in a real-window run, where it panicked).
#[test]
fn a_run_dir_too_long_for_a_socket_is_an_error_message_not_a_panic() {
    let home = std::env::temp_dir().join(format!("npc-rundir-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let long = home.join(
        "a-folder-name-long-enough-that-the-socket-in-it-cannot-be-made-on-linux-at-all-really",
    );
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_norseparacad"))
        .args(["--agent", "--no-settings", "--run-dir"])
        .arg(&long)
        .env_remove("LD_LIBRARY_PATH")
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("DISPLAY")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{err}");
    assert!(!err.contains("panicked"), "{err}");
    assert!(
        err.contains("--run-dir") && err.contains("at most 107"),
        "{err}"
    );
    assert!(
        !long.exists(),
        "the folder was made although it cannot be used"
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_skipped_check_is_green_and_says_why() {
    let checks = vec![Check {
        name: "mesh a cube with Netgen",
        ok: true,
        detail: format!("{}mesher not available", sf_gui::selftest::SKIPPED),
    }];
    let (text, ok) = report(&checks);
    assert!(ok);
    let line: serde_json::Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
    assert_eq!(line["skipped"], "mesher not available");
    assert_eq!(line["ok"], true);
    // a check that ran has no "skipped"
    let (text, _) = report(&[Check {
        name: "fine",
        ok: true,
        detail: "yes".into(),
    }]);
    assert!(!text.contains("skipped"));
}

#[test]
fn the_mesher_check_is_in_the_selftest_and_green_or_skipped() {
    let checks = run();
    let c = checks
        .iter()
        .find(|c| c.name == "mesh a cube with Netgen")
        .expect("the mesher check");
    assert!(c.ok, "{}", c.detail);
    assert!(
        c.detail.contains("volume 1000.000") || c.detail.contains("mesher not available"),
        "{}",
        c.detail
    );
}

#[test]
fn the_icon_is_a_picture_of_the_size_it_says() {
    let png = sf_gui::ICON_PNG;
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let (w, h) = (
        u32::from_be_bytes(png[16..20].try_into().unwrap()),
        u32::from_be_bytes(png[20..24].try_into().unwrap()),
    );
    assert_eq!((w, h), (256, 256));
}
