#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The list of trusted folders lives in the settings folder (`norseparacad/trusted-folders.json`):
//! it is read from there and written there.

use std::fs;
use std::path::PathBuf;

use sf_script::{Trust, store_in};

fn base(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sf-script-store-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn the_list_is_read_from_the_settings_folder_and_written_back_there() {
    let b = base("list");
    let trusted = b.join("parts");
    fs::create_dir_all(&trusted).unwrap();
    fs::create_dir_all(b.join("norseparacad")).unwrap();
    let text = serde_json::to_string(&[trusted.display().to_string()]).unwrap();
    fs::write(b.join("norseparacad/trusted-folders.json"), &text).unwrap();

    let store = store_in(&b);
    assert_eq!(store, b.join("norseparacad/trusted-folders.json"));
    let mut trust = Trust::load(Some(store.clone()));
    assert!(trust.allows("", Some(&trusted.join("a.sforge")), true));

    let other = b.join("more");
    fs::create_dir_all(&other).unwrap();
    trust.allow_folder(&other).unwrap();
    let new_text = fs::read_to_string(&store).unwrap();
    assert!(
        new_text.contains("more") && new_text.contains("parts"),
        "{new_text}"
    );
}

#[test]
fn nothing_is_trusted_when_no_list_exists() {
    let b = base("none");
    let store = store_in(&b);
    assert!(!store.exists());
    let trust = Trust::load(Some(store));
    assert!(!trust.allows("", Some(&b.join("x/a.sforge")), true));
}

/// Another folder beside the settings folder is not read: only the list in it counts.
#[test]
fn a_list_in_another_folder_is_not_read() {
    let b = base("other");
    let trusted = b.join("parts");
    fs::create_dir_all(&trusted).unwrap();
    fs::create_dir_all(b.join("elsewhere")).unwrap();
    let text = serde_json::to_string(&[trusted.display().to_string()]).unwrap();
    fs::write(b.join("elsewhere/trusted-folders.json"), &text).unwrap();
    let store = store_in(&b);
    let trust = Trust::load(Some(store.clone()));
    assert!(!trust.allows("", Some(&trusted.join("a.sforge")), true));
    assert!(!store.exists());
}
