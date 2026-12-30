//! The part model: an ordered list of features that build solids (F4).
//!
//! A part file keeps its features as JSON. Rebuilding walks that list in order
//! and hands each feature a [`BuildContext`] holding the bodies built so far,
//! the sketches and the work planes. The JSON is read, never rewritten, so a
//! field this version does not know survives a round trip.
//!
//! A feature that cannot be built does not stop the rebuild: its error is
//! recorded and the next feature is tried, as in the old program.

mod code;
pub mod commands;
mod context;
pub mod cosmetic;
mod error;
mod features;
mod fields;
pub mod flat_blank;
pub mod meshref;
mod planes;
pub mod problems;
mod profiles;
mod rebuild;
pub mod thread_form;
pub mod workgeo;

pub use code::{CodeHost, CodeOutput, CodeWho, code_epoch, code_host, set_code_host};
pub use context::{Body, BuildContext, Lineage, Operation, RefUpdate};
pub use error::FeatureError;
pub use planes::{distance_to, rotate_plane, standard_planes};
pub use profiles::{ProfileSelection, resolve_profile};
pub use rebuild::{Rebuilt, rebuild, rebuild_as, rebuild_with_lineage};
