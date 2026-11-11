//! CAM (F9): flat parts laid out on a sheet of stock, offset for the cutter, and sent to DXF;
//! and machining a part (`mill`): milling, drilling, G-code and a simulation.
//!
//! The sheet refers to its parts by file, never copies them. This is the document; the
//! recognition of a flat part, the toolpath and the export come in the steps that follow.

pub mod commands;
mod export;
mod format;
pub mod mill;
mod model;
mod rebuild;
mod sheet;
pub mod sheetcode;
mod toolpath;

pub use export::{export_document, toolpath_document};
pub use format::g3;
pub use model::{Cam, CutFace, PlacedPart, Sheet, Tool};
pub use rebuild::{
    CamReport, GAP_DIAMETERS, PartState, Rebuild, auto_arrange, move_part, part_path, rebuild,
    set_cut_face,
};
pub use sf_assembly::scope_of;
pub use sheet::{
    ANGLE_TOLERANCE, Detection, Loop, MIN_THICKNESS, OUTER_KEY, PROUD_TOLERANCE, Profile,
    detect_cut_face, flatten, opposite_face, place, placed_bbox, plane_of, thickness_between,
    wire_area, wire_bbox,
};
pub use toolpath::{
    COLLAPSE_AREA, INSIDE, Job, OUTSIDE, OVERLAP_AREA, Pass, ToolpathReport, generate, lead_edges,
    offset_wire, ordered_edges,
};
