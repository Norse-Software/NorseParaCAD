//! Norse ParaCAD core: document model, parameters, units, command bus.
//!
//! No GUI and no OpenCASCADE here: the command layer (register, session, undo) is
//! the surface every front end uses, and the other crates add commands to it.

pub mod appearances;
pub mod batch;
pub mod cmdsearch;
pub mod command;
pub mod credits;
pub mod expr;
pub mod extra;
pub mod format;
pub mod host;
pub mod look;
pub mod macros;
pub mod materials;
mod materials_data;
pub mod model;
pub mod names;
pub mod paramlink;
pub mod params;
pub mod progress;
pub mod properties;
pub mod session;
pub mod track;
pub mod units;

/// The product name, as shown to users. Written exactly like this everywhere.
pub const APP_NAME: &str = names::APP_NAME;

/// Who publishes the program, as shown in About and in the desktop metadata.
pub const PUBLISHER: &str = names::PUBLISHER;

/// Maker line shown in About and written into new files.
pub const MAKER: &str = "Tux of Valhalla for Norse Software";

/// Version of this build, from Cargo: year.month.number (`26.11.1`), the `version` under
/// `[workspace.package]` in the root `Cargo.toml`. Machine-read places (the self-test line, the
/// notes of the crash recovery) use this.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The word shown after the version while the program is in alpha (`alpha`): `label` under
/// `[workspace.metadata.release]` in the root `Cargo.toml` (read by `build.rs`).
pub const RELEASE_LABEL: &str = env!("SF_RELEASE_LABEL");

/// The version as people see it: [`VERSION`] and [`RELEASE_LABEL`] (`26.11.1 alpha`). Shown in
/// About, on the home screen, by `--version`, in the diagnostics, by the MCP server, and written
/// into saved documents and print files ([`application_id`]). `tools/version.sh` prints the same
/// text for the build scripts, and the AppImage is named with it (`26.11.1-alpha`).
pub const DISPLAY_VERSION: &str = env!("SF_DISPLAY_VERSION");

/// The program as written into files: `Norse ParaCAD 26.11.1 alpha`.
pub fn application_id() -> String {
    format!("{APP_NAME} {DISPLAY_VERSION}")
}
