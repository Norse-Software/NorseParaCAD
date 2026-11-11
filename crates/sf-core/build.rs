//! Reads the release label (`label` under `[workspace.metadata.release]` in the root
//! `Cargo.toml`) so that the version the program shows is made from the one place the version is
//! kept: `SF_RELEASE_LABEL` ("alpha") and `SF_DISPLAY_VERSION` ("26.11.1 alpha") for
//! `sf_core::RELEASE_LABEL` and `sf_core::DISPLAY_VERSION`. `tools/version.sh` reads the same two
//! lines for the scripts.

use std::path::Path;

fn main() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    println!("cargo:rerun-if-changed={}", manifest.display());
    let text = std::fs::read_to_string(&manifest)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", manifest.display()));
    let label = value(&text, "[workspace.metadata.release]", "label").unwrap_or_default();
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let shown = if label.is_empty() {
        version
    } else {
        format!("{version} {label}")
    };
    println!("cargo:rustc-env=SF_RELEASE_LABEL={label}");
    println!("cargo:rustc-env=SF_DISPLAY_VERSION={shown}");
}

/// The quoted value of `key` in the TOML table `section`, read line by line (the root manifest
/// keeps it as `key = "value"` on one line).
fn value(text: &str, section: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == section;
            continue;
        }
        if !inside {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        if k.trim() == key {
            let v = v.split('#').next().unwrap_or("").trim();
            return Some(v.trim_matches('"').to_owned());
        }
    }
    None
}
