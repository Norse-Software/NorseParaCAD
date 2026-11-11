//! The product's names in one place: the name people see, the publisher, and the technical names
//! (settings folder, environment variables, the identifiers written into files).
//!
//! The `format` identifiers in the manifest of a document, a macro file and a feature template
//! ([`DOCUMENT_FORMAT`], [`MACRO_FORMAT`], [`TEMPLATE_FORMAT`]) are part of the file formats: a
//! file is read only when it carries exactly the identifier of its kind. They carry the product's
//! name; the identifiers used before 10 Nov 2026 are not read (no file with them left the team).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The product name, as shown to users. Written exactly like this everywhere.
pub const APP_NAME: &str = "Norse ParaCAD";

/// Who publishes the program.
pub const PUBLISHER: &str = "Norse Software";

/// The executable, the icon name stem and the settings folder name.
pub const BINARY: &str = "norseparacad";

/// The desktop application id: the Wayland app id, the X11 window class, the `.desktop` file's
/// name and its `StartupWMClass`, and the icon name. Same pattern as the publisher's other
/// programs (`no.norsesoftware.<binary>`).
pub const APP_ID: &str = "no.norsesoftware.norseparacad";

/// The settings folder, in `XDG_CONFIG_HOME` (or `~/.config`).
pub const CONFIG_FOLDER: &str = BINARY;

/// Environment variables of the program start with this (`NORSE_PARACAD_FFMPEG`, ...).
pub const ENV_PREFIX: &str = "NORSE_PARACAD_";

/// The `format` string in the manifest of a `.sforge` document. A fixed identifier of the file
/// format: a document opens in every version, older and newer.
pub const DOCUMENT_FORMAT: &str = "NORSEPARACAD";

/// The `format` string of a macro file (`.sfmacro`). Fixed, like [`DOCUMENT_FORMAT`].
pub const MACRO_FORMAT: &str = "NORSEPARACAD-MACRO";

/// The `format` string of a feature template file. Fixed, like [`DOCUMENT_FORMAT`].
pub const TEMPLATE_FORMAT: &str = "NORSEPARACAD-TEMPLATE";

/// The word for "this program" as the writer of an exported 3MF file (`print.set_options`).
pub const PRINT_WRITER: &str = "norse_paracad";

/// The full name of the environment variable `name` under the current prefix.
pub fn env_name(name: &str) -> String {
    format!("{ENV_PREFIX}{name}")
}

/// The variable `NORSE_PARACAD_<name>`, `None` when it is not set.
pub fn env_var_os(name: &str) -> Option<OsString> {
    env_var_os_in(name, |k| std::env::var_os(k))
}

/// [`env_var_os`] with the environment passed in, so that it can be tested.
pub fn env_var_os_in(name: &str, get: impl Fn(&str) -> Option<OsString>) -> Option<OsString> {
    get(&env_name(name))
}

/// [`env_var_os`] as text, `None` when it is not set, empty or not valid text.
pub fn env_var(name: &str) -> Option<String> {
    env_var_os(name)
        .and_then(|v| v.into_string().ok())
        .filter(|v| !v.is_empty())
}

/// The folder settings folders are in: `XDG_CONFIG_HOME`, else `~/.config`, else `.`.
pub fn config_base() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The settings folder: `SF_CONFIG_DIR` when it is set (so a test cannot disturb a person's own
/// settings, and it is used as it is), else [`CONFIG_FOLDER`] in [`config_base`].
pub fn config_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("SF_CONFIG_DIR").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    config_dir_in(&config_base())
}

/// The settings folder under `base`. Nothing is made: the folder is created when something is
/// written into it.
pub fn config_dir_in(base: &Path) -> PathBuf {
    base.join(CONFIG_FOLDER)
}

/// The file `name` in the settings folder under `base`.
pub fn config_file_in(base: &Path, name: &str) -> PathBuf {
    config_dir_in(base).join(name)
}
