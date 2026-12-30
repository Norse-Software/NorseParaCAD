//! 2D sketches: geometry, constraints and the numeric constraint solver.
//!
//! A sketch owns a flat pool of points plus entities that index into it. All
//! solving happens on a plain vector of unknowns (every point's x and y, plus a
//! radius for each circle and arc), which keeps the solver independent of what
//! the entities are. The solver is damped Gauss-Newton (Levenberg-Marquardt)
//! with a numeric Jacobian, as the old app's was, and a sketch saved by the old
//! app solves here to the same answer.

pub mod angle;
mod conic;
mod draw;
pub mod lstsq;
mod model;
mod ops;
pub mod script;
mod slot;
mod solve;
pub mod space;
mod text;

pub use conic::{ConicFrame, OFFSET_TOLERANCE, OffsetPiece, is_conic};
pub use draw::{OpenEnd, point_in_polygon, polygon_area, spline_samples};
pub use model::{
    CONSTRAINT_KINDS, Constraint, DIMENSION_KINDS, Entity, Plane, Point, Projection, Sketch,
    SketchError, has_radius, is_ellipse,
};
pub use ops::{Edit, MirrorAxis, Move, OpError, Side};
pub use slot::{SlotKind, SlotMade};
pub use solve::{KEPT_EXPRESSION, SolveOptions};
pub use space::{SPACE_CONSTRAINT_KINDS, SpaceConstraint, SpaceEntity, SpacePoint, SpaceSketch};
pub use text::{
    FONTS, TextShape, TextStyle, check_style, layout as text_layout, width as text_width,
};

/// Two points closer than this are the same point when drawing welds them.
pub const POINT_MERGE_TOL: f64 = 1e-6;

/// Lengths below this are zero.
pub const TOL: f64 = 1e-7;
