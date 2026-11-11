//! Persistent references to the faces, edges and corners of a model.
//!
//! A feature that works on a particular edge (a fillet, say) cannot remember it as
//! "edge number 7": put a feature earlier in the list and number 7 is a different
//! edge. A reference here remembers what the thing was like instead: where it is,
//! how big, what kind of surface or curve, which way a face looks, and where it sat
//! inside the part's own box. After the part is rebuilt, the reference looks for the
//! candidate that matches best.
//!
//! That is a guess, and it says so: a reference that found something but is not sure
//! is marked `resolved = false`, and the feature using it reports a warning rather
//! than failing. Two faces that look the same (the two ends of a symmetric part) can
//! change places when the part changes. That is how the old program worked and what
//! the files it wrote assume.
//!
//! What a reference keeps is written to the document as a small JSON object. The
//! old program kept the names of the surface and curve kinds in OpenCASCADE's own
//! words (`GeomAbs_SurfaceType.GeomAbs_Plane`); they are read, and written back
//! as plain words (`plane`).

mod fingerprint;
mod set;
mod shape_ref;

pub use fingerprint::{Fingerprint, normalise_geom};
pub use set::RefSet;
pub use shape_ref::{RefKind, ShapeRef};

/// How far a candidate may have moved and still be the same entity.
pub const POSITION_TOLERANCE: f64 = 5.0;
/// How far a corner may have moved inside the part's own box and still be the same
/// corner, as a fraction of the box.
pub const VERTEX_TOLERANCE: f64 = 0.16;
/// How much an edge may have changed in length and still be the same edge.
pub const SIZE_TOLERANCE: f64 = 0.35;
