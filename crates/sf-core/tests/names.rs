#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The product's names: what people see, the technical names, the settings folder and the
//! environment variables.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;

use sf_core::names::{
    self, APP_ID, APP_NAME, BINARY, CONFIG_FOLDER, ENV_PREFIX, config_dir_in, config_file_in,
    env_var_os_in,
};

fn base(tag: &str) -> PathBuf {
    let b = std::env::temp_dir().join(format!("sf-names-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&b);
    fs::create_dir_all(&b).unwrap();
    b
}

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |k| map.get(k).map(OsString::from)
}

#[test]
fn the_names() {
    assert_eq!(APP_NAME, "Norse ParaCAD");
    assert_eq!(sf_core::PUBLISHER, "Norse Software");
    assert_eq!(BINARY, "norseparacad");
    assert_eq!(APP_ID, "no.norsesoftware.norseparacad");
    assert_eq!(CONFIG_FOLDER, "norseparacad");
    assert_eq!(ENV_PREFIX, "NORSE_PARACAD_");
    assert_eq!(names::env_name("FFMPEG"), "NORSE_PARACAD_FFMPEG");
    assert_eq!(names::PRINT_WRITER, "norse_paracad");
    // what is written into files says the name
    assert!(sf_core::application_id().starts_with("Norse ParaCAD "));
}

#[test]
fn the_settings_folder_is_named_and_nothing_is_made_until_written() {
    let b = base("none");
    let dir = config_dir_in(&b);
    assert_eq!(dir, b.join("norseparacad"));
    assert!(!dir.exists());
    assert!(fs::read_dir(&b).unwrap().next().is_none());
    let f = config_file_in(&b, "trusted-folders.json");
    assert_eq!(f, b.join("norseparacad/trusted-folders.json"));
    assert!(!f.exists());
    let _ = fs::remove_dir_all(&b);
}

/// Only the settings folder is read: a folder of another name beside it is never looked at, and
/// nothing is copied from it.
#[test]
fn another_folder_beside_it_is_not_read() {
    let b = base("other");
    fs::create_dir_all(b.join("someprogram")).unwrap();
    fs::write(b.join("someprogram/gui.json"), "theirs").unwrap();
    let dir = config_dir_in(&b);
    assert!(!dir.exists());
    let f = config_file_in(&b, "gui.json");
    assert!(!f.exists());
    let _ = fs::remove_dir_all(&b);
}

#[test]
fn the_environment_is_read_under_the_name() {
    let get = |pairs: &[(&str, &str)]| env_var_os_in("FFMPEG", env(pairs));
    assert_eq!(get(&[]), None);
    assert_eq!(
        get(&[("NORSE_PARACAD_FFMPEG", "/new")]),
        Some("/new".into())
    );
    // an empty value is passed on as it is
    assert_eq!(get(&[("NORSE_PARACAD_FFMPEG", "")]), Some("".into()));
    // the bare name is somebody else's variable
    assert_eq!(get(&[("FFMPEG", "/bare")]), None);
    // another variable is another variable
    assert_eq!(
        env_var_os_in("FFPROBE", env(&[("NORSE_PARACAD_FFMPEG", "/new")])),
        None
    );
}
