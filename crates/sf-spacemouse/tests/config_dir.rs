#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The settings folder is `norseparacad` under the base folder, and naming it makes nothing.

use std::fs;
use std::path::PathBuf;

use sf_spacemouse::config::config_dir_in;

fn base(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sf-spacemouse-dir-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn the_folder_is_named_and_nothing_is_made() {
    let b = base("none");
    let dir = config_dir_in(&b);
    assert_eq!(dir, b.join("norseparacad"));
    assert!(!dir.exists());
    assert!(fs::read_dir(&b).unwrap().next().is_none());
}

#[test]
fn a_folder_that_is_there_is_used_as_it_is() {
    let b = base("there");
    fs::create_dir_all(b.join("norseparacad")).unwrap();
    fs::write(b.join("norseparacad/spacemouse.json"), "mine").unwrap();
    let dir = config_dir_in(&b);
    assert_eq!(
        fs::read_to_string(dir.join("spacemouse.json")).unwrap(),
        "mine"
    );
}
