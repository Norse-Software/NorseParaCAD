//! Where the settings and the measured axis maps are kept.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::settings::Settings;

/// The program's settings folder: `SF_CONFIG_DIR` (so a test cannot disturb a person's own
/// settings), else `norseparacad` in `XDG_CONFIG_HOME` or `~/.config`. See
/// `sf_core::names::config_dir`.
pub fn config_dir() -> PathBuf {
    sf_core::names::config_dir()
}

/// The settings folder under `base`.
pub fn config_dir_in(base: &Path) -> PathBuf {
    sf_core::names::config_dir_in(base)
}

/// The measured axis maps.
pub fn profile_file() -> PathBuf {
    config_dir().join("spacemouse_axes.json")
}

/// The tuning (speeds, dead zone, reversed axes).
pub fn settings_file() -> PathBuf {
    config_dir().join("spacemouse.json")
}

pub fn load_settings() -> Settings {
    let mut s = Settings::default();
    if let Ok(text) = std::fs::read_to_string(settings_file())
        && let Ok(v) = serde_json::from_str::<Value>(&text)
    {
        s.load(&v);
    }
    s
}

pub fn save_settings(s: &Settings) -> bool {
    let path = settings_file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    serde_json::to_string_pretty(&s.to_json())
        .ok()
        .is_some_and(|t| std::fs::write(path, t).is_ok())
}
