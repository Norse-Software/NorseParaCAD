//! Licence and credit guard.
//!
//! MIT requires the copyright notice and licence text of the code this project
//! grew out of to travel with it. Keep the original text, and keep the credit
//! line in the notices file.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

#[test]
fn the_original_licence_text_is_kept() {
    let text = fs::read_to_string(root().join("LICENSES/Origin-MIT.txt")).expect("licence file");
    assert!(text.contains("MIT License"), "not an MIT text");
    assert!(text.contains("SIA IITEG"), "copyright holder missing");
    assert!(
        text.contains("Permission is hereby granted"),
        "licence body missing"
    );
}

#[test]
fn the_project_licence_is_mit_and_the_workspace_says_so() {
    let text = fs::read_to_string(root().join("LICENSE")).expect("LICENSE file");
    assert!(
        text.starts_with("MIT License"),
        "LICENSE is not an MIT text"
    );
    assert!(
        text.contains("Permission is hereby granted"),
        "licence body missing"
    );
    let cargo = fs::read_to_string(root().join("Cargo.toml")).expect("Cargo.toml");
    assert!(
        cargo.contains("license = \"MIT\""),
        "workspace.package must say license = \"MIT\""
    );
}

#[test]
fn the_notices_file_carries_the_credit_line() {
    let text = fs::read_to_string(root().join("THIRD-PARTY-NOTICES.md")).expect("notices file");
    assert!(
        text.contains(sf_core::credits::ORIGIN_CREDIT),
        "THIRD-PARTY-NOTICES.md must contain the exact credit line"
    );
}

#[test]
fn the_product_name_is_spelled_right() {
    assert_eq!(sf_core::APP_NAME, "Norse ParaCAD");
    assert_eq!(sf_core::PUBLISHER, "Norse Software");
    assert_eq!(sf_core::names::BINARY, "norseparacad");
    assert_eq!(sf_core::names::APP_ID, "no.norsesoftware.norseparacad");
}

#[test]
fn the_text_font_is_vendored_with_its_licence_and_is_listed() {
    let font = root().join("assets/fonts/NotoSans-Regular.ttf");
    let bytes = fs::read(&font).expect("the text font");
    assert!(
        bytes.len() < 1_500_000,
        "the font is {} bytes; a face over 1.5 MB does not belong in the program",
        bytes.len()
    );
    assert_eq!(&bytes[..4], &[0, 1, 0, 0], "not a TrueType file");
    let licence = fs::read_to_string(root().join("assets/fonts/NotoSans-LICENSE.txt")).unwrap();
    assert!(licence.contains("SIL OPEN FONT LICENSE Version 1.1"));
    assert!(licence.contains("The Noto Project Authors"));
    let notices = fs::read_to_string(root().join("THIRD-PARTY-NOTICES.md")).unwrap();
    assert!(notices.contains("Noto Sans Regular"));
    assert!(notices.contains("SIL Open Font License 1.1"));
    assert!(notices.contains("assets/fonts/NotoSans-LICENSE.txt"));
    // the program carries it, and so does the AppImage, with the licence
    let fonts = fs::read_to_string(root().join("crates/sf-gui/src/fonts.rs")).unwrap();
    assert!(fonts.contains("assets/fonts/NotoSans-Regular.ttf"));
    let appdir = fs::read_to_string(root().join("tools/appdir.sh")).unwrap();
    assert!(appdir.contains("assets/fonts/NotoSans-Regular.ttf"));
    assert!(appdir.contains("assets/fonts/NotoSans-LICENSE.txt"));
}

#[test]
fn the_title_weight_is_vendored_cut_down_with_its_licence_and_is_listed() {
    let bytes =
        fs::read(root().join("assets/fonts/NotoSans-Medium-subset.ttf")).expect("the title font");
    // cut down to Latin and signs: well under the full face's 0.6 MB
    assert!(bytes.len() < 300_000, "{} bytes", bytes.len());
    assert_eq!(&bytes[..4], &[0, 1, 0, 0], "not a TrueType file");
    let licence = fs::read_to_string(root().join("assets/fonts/NotoSans-LICENSE.txt")).unwrap();
    assert!(licence.contains("NotoSans-Medium-subset.ttf"));
    // the Open Font License lets a font be changed when it keeps no Reserved Font Name;
    // Noto declares none
    assert!(!licence.contains("with Reserved Font Name"));
    let notices = fs::read_to_string(root().join("THIRD-PARTY-NOTICES.md")).unwrap();
    assert!(notices.contains("Noto Sans Medium"));
    assert!(notices.contains("assets/fonts/NotoSans-Medium-subset.ttf"));
    let fonts = fs::read_to_string(root().join("crates/sf-gui/src/fonts.rs")).unwrap();
    assert!(fonts.contains("assets/fonts/NotoSans-Medium-subset.ttf"));
}
