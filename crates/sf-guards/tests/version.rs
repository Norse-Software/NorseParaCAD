//! Version guard: the version the program shows is the workspace version plus " alpha", and the
//! AppImage the scripts deliver is named with that same version.
//!
//! The version is kept in two lines of the root `Cargo.toml` (`version` under
//! `[workspace.package]` and `label` under `[workspace.metadata.release]`); `crates/sf-core/build.rs`
//! builds `sf_core::DISPLAY_VERSION` from them and `tools/version.sh` prints the same text for the
//! scripts. So the next release is one line in `Cargo.toml`, and this guard catches any place that
//! builds the version another way.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

/// The `version` under `[workspace.package]` of the root `Cargo.toml`, read here on its own.
fn workspace_version() -> String {
    let text = fs::read_to_string(workspace_root().join("Cargo.toml")).expect("Cargo.toml");
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == "[workspace.package]";
        } else if inside && let Some(rest) = line.strip_prefix("version") {
            let value = rest.trim_start().trim_start_matches('=').trim();
            return value.trim_matches('"').to_owned();
        }
    }
    panic!("no version under [workspace.package] in Cargo.toml");
}

fn version_sh(arg: &[&str]) -> String {
    let out = Command::new("bash")
        .arg(workspace_root().join("tools/version.sh"))
        .args(arg)
        .output()
        .expect("run tools/version.sh");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// The release version is year.month.number: three numbers, the first two a year and a month.
#[test]
fn the_workspace_version_is_year_month_number() {
    let v = workspace_version();
    let parts: Vec<u32> = v
        .split('.')
        .map(|p| p.parse().unwrap_or_else(|_| panic!("{v}")))
        .collect();
    assert_eq!(parts.len(), 3, "{v}");
    assert!((26..=99).contains(&parts[0]), "the year in {v}");
    assert!((1..=12).contains(&parts[1]), "the month in {v}");
    assert!(parts[2] >= 1, "the number in {v}");
    assert_eq!(v, sf_core::VERSION);
    assert_eq!(v, env!("CARGO_PKG_VERSION"));
}

/// What About, the home screen, `--version`, the MCP server and saved documents show.
#[test]
fn the_shown_version_is_the_workspace_version_and_alpha() {
    let shown = format!("{} alpha", workspace_version());
    assert_eq!(sf_core::DISPLAY_VERSION, shown);
    assert_eq!(sf_core::RELEASE_LABEL, "alpha");
    assert_eq!(sf_core::application_id(), format!("Norse ParaCAD {shown}"));
    assert_eq!(version_sh(&[]), shown);
    assert_eq!(version_sh(&["--cargo"]), workspace_version());
    assert_eq!(version_sh(&["--file"]), shown.replace(' ', "-"));
}

/// The delivered AppImage (the file people download) is named with the shown version, and the
/// build scripts take the version from `tools/version.sh`, nowhere else.
#[test]
fn the_appimage_is_named_with_the_shown_version() {
    let root = workspace_root();
    let tmp = std::env::temp_dir().join(format!("sf-version-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let input = tmp.join("in.AppImage");
    fs::write(&input, b"not an AppImage").unwrap();
    let out = Command::new("bash")
        .arg(root.join("tools/deliver-appimage.sh"))
        .arg(&input)
        .arg("NorseParaCAD")
        .env("DIST_DIR", tmp.join("dist"))
        .env_remove("NORSE_PARACAD_RELEASES_DIR")
        .output()
        .expect("run tools/deliver-appimage.sh");
    let names: Vec<String> = fs::read_dir(tmp.join("dist"))
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    let _ = fs::remove_dir_all(&tmp);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let want = format!(
        "NorseParaCAD-{}-x86_64.AppImage",
        sf_core::DISPLAY_VERSION.replace(' ', "-")
    );
    assert_eq!(
        want,
        format!("NorseParaCAD-{}-alpha-x86_64.AppImage", workspace_version())
    );
    assert_eq!(names, vec![want]);

    for script in [
        "tools/appimage.sh",
        "tools/deliver-appimage.sh",
        "tools/test-deliver.sh",
    ] {
        let text = fs::read_to_string(root.join(script)).unwrap();
        assert!(
            text.contains("version.sh\" --file") || text.contains("version.sh --file"),
            "{script}"
        );
        assert!(
            !text.contains("^version"),
            "{script} reads Cargo.toml itself"
        );
    }
    let appdir = fs::read_to_string(root.join("tools/appdir.sh")).unwrap();
    assert!(
        appdir.contains("X-AppImage-Version=$(bash tools/version.sh)"),
        "the desktop entry of the AppImage carries the shown version"
    );
}
