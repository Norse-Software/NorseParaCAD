//! Sweeps and lofts with more control: a point at a share of an edge's length, a loft through
//! sections with a chosen continuity (and closed round on itself), and a loft guided by one or two
//! rails (`cpp/sweeps.cpp`).

use crate::error::KernelError;
use crate::ffi;
use crate::modeling::list_of;
use crate::shape::Shape;

type R = Result<Shape, KernelError>;

/// The point at `fraction` (0 to 1) of an edge's length, measured from the start of its curve, and
/// the unit tangent there (along the curve's own direction, not turned for a reversed edge).
/// `None` for anything but an edge, or where the curve has no direction.
pub fn edge_point_at(edge: &Shape, fraction: f64) -> Option<([f64; 3], [f64; 3])> {
    let s = ffi::edge_point_at(edge.raw(), fraction).ok()?;
    s.found.then_some((
        [s.point.x, s.point.y, s.point.z],
        [s.tangent.x, s.tangent.y, s.tangent.z],
    ))
}

/// How smooth a loft is between its sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Continuity {
    /// Only joined (a kink is allowed where sections meet the skin).
    C0,
    /// Tangent continuous.
    C1,
    /// Curvature continuous (the kernel's default).
    #[default]
    C2,
}

impl Continuity {
    pub fn parse(text: &str) -> Option<Continuity> {
        match text {
            "c0" | "C0" | "position" => Some(Continuity::C0),
            "c1" | "C1" | "tangent" => Some(Continuity::C1),
            "c2" | "C2" | "curvature" => Some(Continuity::C2),
            _ => None,
        }
    }

    fn code(self) -> i32 {
        match self {
            Continuity::C0 => 0,
            Continuity::C1 => 1,
            Continuity::C2 => 2,
        }
    }
}

/// Options of a loft through sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LoftOptions {
    /// Close the ends into a solid (otherwise a skin).
    pub solid: bool,
    /// Straight lines between neighbouring sections.
    pub ruled: bool,
    /// The skin runs from the last section back to the first (a ring); needs three or more.
    pub closed: bool,
    /// The continuity the smoothing aims at. OpenCASCADE 7.9.3 uses it only with `smoothing`:
    /// without it the skin interpolates the sections and comes out the same for every value.
    pub continuity: Continuity,
    /// Let the kernel smooth the skin (it then passes the sections less exactly).
    pub smoothing: bool,
}

/// A skin (or solid) through the first wire of each profile, in order. The result is checked: a
/// shape that is not valid, or a solid without volume, is an error.
pub fn loft_with(profiles: &[&Shape], options: LoftOptions) -> R {
    if profiles.len() < 2 {
        return Err(KernelError("a loft needs at least two sections".into()));
    }
    let list = list_of(profiles);
    Ok(Shape::from_ptr(ffi::loft_ex(
        list.as_ref().expect("list exists"),
        options.solid,
        options.ruled,
        options.closed,
        options.continuity.code(),
        options.smoothing,
    )?))
}

/// A loft through the profiles guided by a rail: the sections are swept along `rail1` (a wire that
/// touches every section, from the first to the last) and blended between; with `rail2` the
/// section turns and scales so that it keeps touching the second rail too.
pub fn rail_loft(profiles: &[&Shape], rail1: &Shape, rail2: Option<&Shape>, solid: bool) -> R {
    if profiles.len() < 2 {
        return Err(KernelError(
            "a loft with rails needs at least two sections".into(),
        ));
    }
    let list = list_of(profiles);
    let none = Shape::null();
    Ok(Shape::from_ptr(ffi::rail_sweep(
        list.as_ref().expect("list exists"),
        rail1.raw(),
        rail2.unwrap_or(&none).raw(),
        solid,
    )?))
}
