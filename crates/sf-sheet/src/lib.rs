//! Sheet metal: the model of a sheet-metal part and the maths of its flat pattern. No kernel here:
//! the folded solid is built from the frames this crate works out (see `sf-part`).
//!
//! # The model
//!
//! A [`SheetDef`] says what the sheet is (thickness `t`, default bend radius `r`, K-factor `k`,
//! material). A [`Base`] is a closed polygon in the XY plane, a plate of thickness `t` standing on
//! `z0` and going up to `z0 + t`. The *top* face is the one at `z0 + t`. A [`Flange`] is attached
//! to a straight edge of the base (the edge from point `i` to point `i + 1`) or to the free end of
//! another flange, and bends up (towards the top face's side) or down.
//!
//! # Conventions
//!
//! * The inner radius `r` of a bend is the radius of its inner surface: the top face's side for an
//!   up bend, the bottom face's side for a down bend.
//! * A flange's `length` is the length of the straight leg after the bend: from where the bend
//!   ends to the free edge, measured along the leg. A flange on the base of an L bracket that is
//!   bent 90 degrees up therefore stands `t + r + length` above the underside of the base.
//! * The base polygon ends exactly where the bend begins (the polygon edge is the bend's start
//!   line), and the leg starts where the bend ends.
//! * Bend allowance `BA = angle * (r + k * t)`, the angle in radians: the length of the neutral
//!   line of the bend, which is where the sheet neither stretches nor shortens when the K-factor
//!   is right. The flat blank of a flange is the bend zone `BA` followed by the leg.
//! * `offset` and `width` place a flange along its edge: from `offset` to `offset + width`
//!   measured from the edge's start point (point `i` of a base edge; the start side of the parent
//!   flange's free edge). A blank width means the rest of the edge.
//! * The flat pattern is drawn in the base's own coordinates, seen from the top face.
//!
//! # Relief and hems
//!
//! A [`Relief`] on a flange on the base cuts a notch (rectangular, or a slot with a round bottom)
//! out of the plate at each end of the bend where the plate goes on beside the flange: `width`
//! along the edge, `depth` into the plate from the bend's start line. The notch is part of the
//! outline of the flat pattern and its area is taken from the blank's. A [`Hem`] is a flange of
//! 180 degrees (closed) or 180 degrees less a gap angle (open); its developed length is the return
//! leg plus the bend allowance of that bend. Flanges that fold into each other, and flanges whose
//! flat blank would overlap another piece of the blank, are not modelled: they are refused.

mod bend;
mod corner_overlap;
mod cut;
mod extras;
mod geom;
mod layout;
mod model;
pub mod rules;

pub use bend::BendCut;
pub use corner_overlap::CornerTab;
pub use cut::{
    CUT_ARC_SEGMENTS, CutPiece, CutRegion, PlacedLoop, SheetCut, is_convex, span_at, triangles,
};
pub use extras::{
    CORNER_ARC_SEGMENTS, Corner, CornerKind, CornerRelief, CornerReliefCut, CornerReliefKind,
    Cutout, Form, FormKind, FormMark, FormPlaced, HoleCut, circle_polygon, contour_flange_id,
    contour_segments,
};
pub use geom::{P2, ccw, overlap_area, signed_area, tidy};
pub use layout::{BendLine, FlatPattern, Frame, Layout, Placed, RELIEF_ARC_SEGMENTS, ReliefCut};
pub use model::{
    Base, BendDeduction, Direction, EdgeSel, Flange, Hem, HemKind, Relief, ReliefKind, SheetDef,
    SheetError, Tree, bend_allowance, edge_geometry,
};
