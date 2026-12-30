//! The sculpt prototype (F14.0): a skin over a parametric frame, with sculpt layers that are
//! stored relative to the frame and not as absolute positions, so a change of dimensions
//! carries the sculpt along.
//!
//! The frame here is a box (the first body every test uses). Every skin point is anchored to
//! a place on the frame: the grid position on the unit cube surface, which is a face and a
//! (u, v) with the edge points shared between faces, so there are no seams. A layer holds one
//! offset per anchor and a stretch mode that says what happens to the offset when the frame
//! changes size. Z is up.

pub mod brush;
pub mod collide;
pub mod commands;
pub mod document;
pub mod eval;
pub mod export;
pub mod frame;
pub mod layer;
pub mod look;
pub mod loose;
pub mod pick;
pub mod remesh;
pub mod retarget;
pub mod rig;
pub mod skin;
pub mod spatial;

pub type V3 = [f64; 3];

pub use brush::{BrushKind, BrushSpec, Falloff, Symmetry};
pub use document::{Document, DocumentError};
pub use frame::{
    BodyFrame, BoxFace, BoxFrame, CylinderFace, CylinderFrame, Frame, FrameKind, FrameSpec, Param,
    SphereFrame,
};
pub use layer::{Brush, Layer, StretchMode, Stroke};
pub use remesh::{CarryReach, carry_between, remesh, remesh_between};
pub use retarget::Region;
pub use rig::{BrepBinding, BrepHooks, Rig, Shared, install_brep};
pub use skin::{Anchor, Skin};

pub use layer::{evaluate, stretch};
pub use skin::volume;
