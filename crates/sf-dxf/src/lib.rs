//! DXF (F9): a minimal AutoCAD R12 ASCII writer, enough to hand a flat profile to a cutting
//! machine, and what feeds it: a flat face, a sketch, a toolpath (in `sf-cam`).
//!
//! Lines, circles, arcs and polylines are all a 2D profile needs, and R12 is the dialect every
//! machine still reads. The files are the old program's, byte for byte: numbers with six
//! decimals, `\r\n` line ends, the same layers, the same entity order.

mod document;
mod flat;
pub mod read;

pub use document::{DEFLECTION, DxfDocument};
pub use flat::{face_document, face_to_dxf, sketch_document, sketch_to_dxf, write_edge};
