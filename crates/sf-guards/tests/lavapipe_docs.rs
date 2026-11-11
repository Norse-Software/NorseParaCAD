//! What the docs say about the software Vulkan driver (lavapipe) is what the code does: a release
//! AppImage carries no graphics driver; the program tries the system's own lavapipe once when the
//! GPU driver fails (`lavapipe_icd` in `crates/sf-gui/src/main.rs`); only a development AppImage
//! (`RF_APPDIR_MODE=host`) carries one (`tools/appdir.sh`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(rel: &str) -> String {
    fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

#[test]
fn the_code_looks_for_the_system_lavapipe_and_only_a_host_build_carries_one() {
    let main = read("crates/sf-gui/src/main.rs");
    assert!(
        main.contains("/usr/share/vulkan/icd.d/lvp_icd"),
        "the system driver is tried"
    );
    let appdir = read("tools/appdir.sh");
    assert!(
        appdir.contains("--host (development builds on the machine that builds)"),
        "only a host build carries the driver"
    );
}

#[test]
fn no_doc_says_the_appimage_carries_a_software_driver() {
    for rel in [
        "README.md",
        "docs/KNOWN-LIMITS.md",
        "docs/QUICKSTART.md",
        "docs/BUILDING-RELEASES.md",
    ] {
        let text = read(rel).replace('\n', " ");
        let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for bad in [
            "AppImage carries a software",
            "AppImage carries a Vulkan",
            "AppImage includes a software",
        ] {
            assert!(!flat.contains(bad), "{rel} says `{bad}`");
        }
    }
    // and the three places that talk about the fallback all say it is the system's driver
    for rel in ["README.md", "docs/QUICKSTART.md", "docs/KNOWN-LIMITS.md"] {
        let flat = read(rel).split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            flat.contains("lavapipe") && flat.contains("does not carry"),
            "{rel} must say that lavapipe is the system's and that the AppImage does not carry it"
        );
    }
}
