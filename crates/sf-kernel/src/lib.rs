//! The geometry kernel: a safe Rust face on OpenCASCADE.
//!
//! This is the only crate that touches OpenCASCADE. Everything else in
//! Norse ParaCAD asks it for shapes and measurements and never sees C++. The
//! operations and their messages follow the old Python kernel, so results can
//! be compared one for one (`oracle/kernel.json`).

mod curvature;
mod error;
mod faceparam;
mod ffi;
mod hlr;
pub mod io;
pub mod massprops;
pub mod mesh;
mod modeling;
pub mod products;
mod sanity;
mod shape;
pub mod surface;
pub mod sweeps;
pub mod threads;
pub mod wrap;

pub use curvature::FaceCurvature;
pub use error::KernelError;
pub use faceparam::{FaceEval, FaceProjection, UvMesh, UvNode};
pub use hlr::{LineKind, ProjectedLine, behind_plane, project_lines, reaches_behind, wire_loops};
pub use modeling::{
    BoolOp, CoilProfile, arc_edge, arc_edge_angles, boolean, box_shape, chamfer, check,
    circle_edge, circle_face, circle_wire, coil_solid, combine, compound, cone, cylinder,
    distance_between, edge_start, ellipse_edge, extrude, extrude_tapered, face_of_wire, fillet,
    first_hit, fuse_all, heal, helix_wire, init, limit_to_face, line_edge, loft, mirror,
    offset_wire, outer_wire, place_frame, planar_face, polygon_face, polygon_face_with_holes,
    polyline_wire, rational_bezier_edge, revolve, rotate, scale, shapes_touch, shared_area, shell,
    sphere, spline_edge, split_face, sweep, sweep_pipe, thread_ridge, to_xy, torus, translate,
    unify, vertex_at, wire_edges, wire_of,
};
pub use modeling::{
    ChamferSides, ShellSide, chamfer_sides, draft, face_outward_normal, fillet_variable,
    shell_sided,
};
pub use modeling::{env_flag, env_flag_in};
pub use shape::{
    BBox, CurveType, EdgeGeometry, EdgeKind, FramePlane, Kind, Properties, Shape, SurfaceGeometry,
    SurfaceType,
};
