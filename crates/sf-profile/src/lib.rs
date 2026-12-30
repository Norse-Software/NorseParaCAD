//! From a sketch to geometry: the step between drawing and modelling.
//!
//! A sketch is curves in a plane. This turns them into what the modelling
//! operations take: edges, wires (a closed one is a profile, an open one a sweep
//! path), faces with nested loops made into holes, and the regions the curves
//! cut each other into (three overlapping circles bound seven). It also goes the
//! other way, flattening edges of the model onto a sketch plane.
//!
//! Sketch topology (which curves chain into loops) lives in `sf-sketch`, which
//! knows nothing of OpenCASCADE; this crate joins it to `sf-kernel`.

mod faces;
mod project;
mod regions;
mod wires;

pub use faces::{sketch_faces, text_faces};
pub use project::{Projected, project_for_sketch, project_to_plane};
pub use regions::{
    Region, open_gap_words, short_number, sketch_profile, sketch_regions, sketch_regions_faces,
};
pub use wires::{sketch_edge, sketch_path_wire, sketch_wires, space_path_wire};
