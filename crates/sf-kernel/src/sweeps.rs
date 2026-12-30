//! Sweeps and lofts with more control: a point at a share of an edge's length, a loft through
//! sections with a chosen continuity (and closed round on itself), and a loft guided by one or two
//! rails (`cpp/sweeps.cpp`).

use crate::error::KernelError;
use crate::ffi;
use crate::modeling::list_of;
use crate::sanity;
use crate::shape::{Kind, Shape};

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
    let made = Shape::from_ptr(ffi::loft_ex(
        list.as_ref().expect("list exists"),
        options.solid,
        options.ruled,
        options.closed,
        options.continuity.code(),
        options.smoothing,
    )?);
    lofted(made, options.solid)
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
    let made = Shape::from_ptr(ffi::rail_sweep(
        list.as_ref().expect("list exists"),
        rail1.raw(),
        rail2.unwrap_or(&none).raw(),
        solid,
    )?);
    lofted(made, solid)
}

/// What turns (and sizes) a profile on its way along a sweep's path.
#[derive(Debug, Clone, Copy)]
pub enum SweepGuide<'a> {
    /// The profile turns `twist` radians about the path from start to end, evenly by length, on
    /// top of a frame that does not turn about the path by itself.
    Twist(f64),
    /// The profile turns to keep pointing at the guide curve (the guide stays where it is in the
    /// profile's plane, the size stays).
    Orient(&'a Shape),
    /// As `Orient`, and the profile is scaled about the path so that its rim keeps touching the
    /// guide (the guide must start on the rim). Holes are sized with it.
    Scale(&'a Shape),
}

/// Sweep the profile (a face or faces, holes allowed) along a smooth path
/// wire, turned by a twist or a guide curve. The result is a valid solid with positive volume.
pub fn guided_sweep(profile: &Shape, path: &Shape, guide: SweepGuide<'_>) -> R {
    let none = Shape::null();
    let (shape, mode, twist) = match guide {
        SweepGuide::Twist(a) => (&none, 0, a),
        SweepGuide::Orient(g) => (g, 1, 0.0),
        SweepGuide::Scale(g) => (g, 2, 0.0),
    };
    // a guide turns (and sizes) the profile in its own way: only a twist is followed here
    if mode == 0 {
        refuse_fold(profile, path, twist)?;
    }
    let made = Shape::from_ptr(ffi::guided_sweep(
        profile.raw(),
        path.raw(),
        shape.raw(),
        mode,
        twist,
    )?);
    swept(profile, made)
}

/// A solid loft must enclose something (sections in one plane do not).
pub(crate) fn lofted(made: Shape, solid: bool) -> R {
    if !solid {
        return Ok(made);
    }
    sanity::enclosing_solid(
        made,
        "loft failed - the sections enclose no volume (they lie in one plane or on top of each other); move a section off the plane of the others",
    )
}

/// A swept face must give a solid with a volume.
pub(crate) fn swept(profile: &Shape, made: Shape) -> R {
    if profile.count(Kind::Face) == 0 {
        return Ok(made);
    }
    sanity::enclosing_solid(
        made,
        "sweep failed - the result encloses no volume; check that the path leaves the plane of the profile",
    )
}

/// Refuse a sweep that would pass through itself: at a bend the profile may not reach as far
/// towards the inside as the radius of the bend. `twist` (radians) turns the profile on its way.
/// A path that comes back and crosses itself elsewhere, or a mitred corner, is not looked for.
pub(crate) fn refuse_fold(profile: &Shape, path: &Shape, twist: f64) -> Result<(), KernelError> {
    let worst = ffi::sweep_fold(profile.raw(), path.raw(), twist)?;
    if worst.y > 0.0 {
        return Err(KernelError(format!(
            "sweep failed - the profile reaches {:.3} from the path towards the inside of a bend of radius {:.3}, so the sweep would pass through itself; the bend radius must be at least that reach (widen the bend or make the profile smaller)",
            worst.x, worst.y
        )));
    }
    Ok(())
}
