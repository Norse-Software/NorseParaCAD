//! 3Dconnexion SpaceMouse support, translated from the old program's: the device is read
//! straight from its HID interface (`/dev/hidraw*`, no vendor driver) or through the `spacenavd`
//! daemon's socket, both frames end up in one canonical frame through an axis map that can be
//! measured and kept per device, are shaped (dead zone, curve, inversion, sensitivity) and
//! drive the camera. Everything that decides something is pure and tested against the old
//! program's own behaviour (`oracle/spacemouse.json`); only `io` and `service` touch the
//! machine.
//!
//! Not translated: the Windows path through 3DxWare's COM interface (this is a Linux product).
//! The polling machine still takes a frame from "the vendor driver" so that path can be added
//! without changing it.

pub mod axes;
pub mod calibrate;
pub mod config;
pub mod io;
pub mod parse;
pub mod poll;
pub mod service;
pub mod settings;

/// Raw counts at full deflection.
pub const FULL_SCALE: f64 = 350.0;
/// How often the device is polled.
pub const POLL_MS: u64 = 16;
/// How often a newly plugged device is looked for.
pub const RESCAN_MS: u64 = 3000;
