#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Unsafe-code guard.
//!
//! Rust code in Norse ParaCAD is safe code. There are two exceptions: the generated
//! glue to OpenCASCADE in `crates/sf-kernel/src/ffi.rs`, which the bridge macro
//! writes, and the run-time loading of the optional mesher library in
//! `crates/sf-netgen/src/ffi.rs` (a library opened while the program runs cannot
//! be called without it; F17.5 phase A). Nothing else may contain `unsafe`, and
//! no crate other than `sf-kernel` and `sf-netgen` may relax the workspace ban
//! (and those only to `deny`, so each file must allow it by name).

use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read dir").flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Whether a line of code (not a comment) uses the keyword.
fn uses_unsafe(line: &str) -> bool {
    let code = line.split("//").next().unwrap_or("");
    code.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|w| w == "unsafe")
}

#[test]
fn only_the_generated_bridge_contains_unsafe() {
    let mut files = Vec::new();
    rust_files(&root().join("crates"), &mut files);
    let allowed = [
        "crates/sf-kernel/src/ffi.rs",
        "crates/sf-netgen/src/ffi.rs",
        "crates/sf-guards/tests/no_unsafe.rs",
    ];
    let mut found = Vec::new();
    for path in files {
        let shown = path
            .strip_prefix(root())
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if allowed.contains(&shown.as_str()) {
            continue;
        }
        for (n, line) in fs::read_to_string(&path).unwrap().lines().enumerate() {
            if uses_unsafe(line) {
                found.push(format!("{shown}:{}: {}", n + 1, line.trim()));
            }
        }
    }
    assert!(
        found.is_empty(),
        "unsafe code outside the bridge:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_workspace_forbids_unsafe_and_only_the_two_bridges_relax_it() {
    let workspace = fs::read_to_string(root().join("Cargo.toml")).unwrap();
    assert!(
        workspace.contains("unsafe_code = \"forbid\""),
        "the workspace ban is gone"
    );
    for entry in fs::read_dir(root().join("crates")).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let manifest = fs::read_to_string(entry.path().join("Cargo.toml")).unwrap();
        let relaxes = manifest.contains("unsafe_code = \"deny\"")
            || manifest.contains("unsafe_code = \"allow\"");
        let inherits = manifest.contains("[lints]\nworkspace = true");
        if name == "sf-kernel" || name == "sf-netgen" {
            assert!(relaxes, "{name} is expected to own an exception");
            assert!(
                !manifest.contains("unsafe_code = \"allow\""),
                "{name} may relax the ban to deny only"
            );
        } else {
            assert!(
                inherits && !relaxes,
                "crate {name} must inherit the workspace ban"
            );
        }
    }
}

/// Mutation check: the scan must see an unsafe block, and not a comment about one.
#[test]
fn the_scan_sees_unsafe_and_ignores_talk_about_it() {
    assert!(uses_unsafe("    unsafe { call() }"));
    assert!(uses_unsafe("unsafe impl Send for X {}"));
    assert!(!uses_unsafe("// this is not unsafe code"));
    assert!(!uses_unsafe("let unsafely = 1;"));
}
