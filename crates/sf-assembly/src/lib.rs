//! Assemblies (F7): placed occurrences of parts, constraints between them, and (in later
//! steps) the frames constraints attach to, the solver that places the components, and
//! the rebuild that brings it all together.
//!
//! An assembly holds references to other files, not geometry of its own. The model is
//! read from the document's JSON and written back into it, never rewritten wholesale, so
//! a field this version does not know survives.

pub mod adaptive;
mod asm_family;
mod bolt_hole;
pub mod bolt_plan;
pub mod bolted;
mod bom;
pub mod bom_table;
pub mod cad_export;
pub mod commands;
mod conflicts;
pub mod datum;
mod drive_commands;
pub mod explode;
mod explode_commands;
mod flex;
mod frames;
mod interference;
mod joint;
mod joint_commands;
mod kinds_cmd;
pub mod kinds_more;
pub mod leaves;
mod library;
pub mod mass;
pub mod massprops;
pub mod measure;
mod model;
pub mod motion;
mod motion_commands;
pub mod owncatalog;
mod part_threads;
pub mod path_cam;
mod pattern;
mod pattern_commands;
mod placement;
pub mod presentation;
mod rebuild;
pub mod reps;
mod seat;
pub mod simplify;
pub mod skin_export;
pub mod skins;
mod solver;
mod standard;
mod subasm;
pub mod variants;
pub mod visibility;

pub use bom::{DEFAULT_COLUMNS, DEFAULT_WIDTHS, Row, property, rows_for};
pub use frames::{compatible, describe, frame_from_shape, kind_label};
pub use joint::{
    BALL, CYLINDRICAL, FIXED, JOINT_KINDS, Joint, PLANAR, REVOLUTE, SLIDER, nominal_dof,
};
pub use library::{
    ComponentError, Library, MAX_NESTING, key_for, normalise, read_document, scope_of,
};
pub use model::{
    ANGLE, AXIS, Assembly, Attachment, CIRCLE, ComponentRef, Constraint, FLUSH, Frame, INSERT,
    KINDS, MATE, Occurrence, PLANE, POINT, TANGENT,
};
pub use pattern::{CIRCULAR, Pattern, RECTANGULAR, flipped, mirrored_placement};
pub use placement::{M3, Placement, V3, compose, rotation_matrix, rotation_vector, shorten};
pub use rebuild::{
    AssemblyReport, DIRECTION_TOLERANCE, OccurrenceState, RADIUS_TOLERANCE, Rebuild,
    component_path, density_of, frame_for, label_of, mass_g, placed, placed_occurrence, rebuild,
};
pub use solver::{
    ANCHOR_MIN_SPAN, ANCHOR_ROTATION, ANCHOR_TRAVEL, NUDGE, ResolvedConstraint, SATISFIED,
    SolveReport, solve,
};

/// How a document's JSON is read the way the old program read it (text, flags, numbers,
/// keys left alone), for the other document kinds that refer to parts.
pub mod reading {
    pub use crate::model::{extra_of, finish, flag, float, int, text, triple};
}
