//! Print preparation (F16, the "pre-slicer"): Norse ParaCAD gets a part ready for a real slicer. It
//! is not a slicer: it makes no layers and no machine code. What it owns is where the bodies
//! stand on the build plate, how they are turned, which filament slot (display colour) each is
//! printed in and whether it is a model or a support, a print check of the bodies as they stand
//! (from `sculpt.health`), and a 3MF file with one object per body for the slicer.
//!
//! * [`model`]: the recipe (plate, filaments, one plan per body) and the rotation arithmetic;
//! * [`store`]: the recipe in the document (`extra/print.json`), so undo, redo and save carry it;
//! * [`place`]: where each body stands (turned, dropped onto the plate, moved to its place);
//! * [`check`]: the print check on the placed meshes;
//! * [`threemf`]: the 3MF package (core specification) and a reader for it;
//! * [`slicer_hints`]: slicer-specific extras in the package, kept apart on purpose;
//! * [`bodies`]: the part's bodies as triangle meshes (the only part that needs the kernel);
//! * [`bottom`], [`bottom_cmds`]: the chamfer with brim and the rafts (`print.chamfer_brim`,
//!   `print.raft`); [`support_check`]: the supports in the print check;
//! * [`cavity`], [`cavity_cmds`]: the experimental cavities cut into the printed body
//!   (`print.cavity_*`);
//! * [`plate_cmds`]: several plates per document (`print.plate_*`, `print.assign`);
//! * [`layers`]: the layer preview (`print.layers`, `print.layer_section`): where layers fall;
//! * [`commands`]: the `print.*` commands (call [`commands::register`] beside the other modules).

pub mod bed;
pub mod bodies;
pub mod bottom;
pub mod bottom_cmds;
pub mod brush;
pub mod cavity;
pub mod cavity_cmds;
pub mod check;
pub mod commands;
pub mod layers;
pub mod model;
pub mod place;
pub mod plate_cmds;
pub mod region_cmds;
pub mod regions;
pub mod slicer_hints;
pub mod split;
pub mod store;
pub mod support;
pub mod support_check;
pub mod threemf;
pub mod xml;
