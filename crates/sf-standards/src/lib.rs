//! What the standards say, as data and formulas, with nothing else in it: threads (sizes, pitches
//! and the basic profile), tap drills, clearance holes and the recesses for screw heads. The
//! catalogue of parts (F13.4) stands on the same tables.
//!
//! The thread profile is computed from the public formulas of the basic profile (60 degrees for
//! metric and unified threads). The tables of sizes are typed from the standards the names point
//! to; a person must compare them with the documents before a release (see docs/KNOWN-LIMITS.md).
//!
//! The catalogue's tables are data files (`data/`, see [`data`]), each row with its source, licence
//! and verified flag (docs/CATALOGUE-DATA.md).

pub mod data;
pub mod drives;
pub mod fasteners;
pub mod gears;
pub mod heads;
pub mod inch;
pub mod iso286;
pub mod parts;
pub mod special;
pub mod springs;
pub mod thread;
pub mod tolerance;

pub use heads::{Fit, Head, clearance_hole, head_recess};
pub use thread::{Family, Profile, Thread};
