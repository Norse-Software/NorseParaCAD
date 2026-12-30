//! What a solid looks like on paper: hidden lines removed by the exact algorithm, the wires of a
//! face as points, and the part of a shape behind a plane.

use crate::error::KernelError;
use crate::ffi;
use crate::shape::Shape;

/// What sort of edge a projected line came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Visible,
    /// The silhouette of a curved face.
    Outline,
    /// An edge where two faces join smoothly.
    Smooth,
    Hidden,
}

/// One projected edge, already broken into straight pieces.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectedLine {
    pub kind: LineKind,
    /// On the paper: x across, y up.
    pub points: Vec<[f64; 2]>,
}

fn v3(p: [f64; 3]) -> ffi::Vec3 {
    ffi::Vec3 {
        x: p[0],
        y: p[1],
        z: p[2],
    }
}

fn split(lines: &ffi::Lines, dim: usize) -> Vec<(u8, Vec<&[f64]>)> {
    let mut at = 0;
    let mut out = Vec::new();
    for (kind, count) in lines.kinds.iter().zip(&lines.counts) {
        let n = *count as usize;
        let points: Vec<&[f64]> = lines.coords[at..at + n * dim].chunks(dim).collect();
        at += n * dim;
        out.push((*kind, points));
    }
    out
}

/// Look at `shape` from the direction `out` points away from (`out` points out of the paper
/// towards the viewer, `xdir` across the page to the right) and give the lines of the view, in
/// the order visible, outline, smooth (when asked), hidden (when asked). The sampler that
/// spaces points evenly answers a smooth spline with its two ends, a chord that can be far from
/// the curve; with `refine` such a curve is sampled again so it keeps its shape.
pub fn project_lines(
    shape: &Shape,
    out: [f64; 3],
    xdir: [f64; 3],
    hidden: bool,
    tangents: bool,
    refine: bool,
) -> Result<Vec<ProjectedLine>, KernelError> {
    // The hidden-line algorithm keeps state that is not meant to be shared: two views being worked
    // out at the same moment in one process (as when tests run side by side) crash it.
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _only = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let lines = ffi::hlr_project(shape.raw(), v3(out), v3(xdir), hidden, tangents, refine)?;
    Ok(split(&lines, 2)
        .into_iter()
        .map(|(kind, pts)| ProjectedLine {
            kind: match kind {
                0 => LineKind::Visible,
                1 => LineKind::Outline,
                2 => LineKind::Smooth,
                _ => LineKind::Hidden,
            },
            points: pts.iter().map(|p| [p[0], p[1]]).collect(),
        })
        .collect())
}

/// The wires of a face as 3D points, each walked the way the wire runs through its edges.
pub fn wire_loops(face: &Shape, refine: bool) -> Result<Vec<Vec<[f64; 3]>>, KernelError> {
    let lines = ffi::wire_points(face.raw(), refine)?;
    Ok(split(&lines, 3)
        .into_iter()
        .map(|(_, pts)| pts.iter().map(|p| [p[0], p[1], p[2]]).collect())
        .collect())
}

/// The part of `shape` behind the plane through `point` whose normal is `normal` (the side the
/// normal points away from), cut with a box `reach` big. An error when nothing is left.
///
/// A shape of several bodies (an assembly, a part with more than one body) is cut one body at a
/// time. The boolean takes for granted that the bodies of one argument do not run into each other;
/// given a screw standing in its tapped hole as one shape with the housing, it answers with the
/// housing, the screw or both gone, and says nothing. A body that has something behind the plane
/// and comes back with nothing, or with more than it had, is an error rather than a hole in the
/// picture.
pub fn behind_plane(
    shape: &Shape,
    point: [f64; 3],
    normal: [f64; 3],
    reach: f64,
) -> Result<Shape, KernelError> {
    let pieces = shape.pieces();
    if pieces.len() < 2 {
        return one_behind(shape, point, normal, reach);
    }
    let mut left = Vec::new();
    for piece in &pieces {
        let cut = one_behind(piece, point, normal, reach)?;
        if has_something(&cut, piece) {
            left.push(cut);
        }
    }
    if left.is_empty() {
        return Err(KernelError(
            "the cut line does not pass through the model".into(),
        ));
    }
    Ok(crate::modeling::compound(&left.iter().collect::<Vec<_>>()))
}

/// Whether anything is left of `body` in `cut`: faces, or edges of a body that is only edges.
fn has_something(cut: &Shape, body: &Shape) -> bool {
    use crate::shape::Kind;
    !cut.is_null()
        && (cut.count(Kind::Face) > 0 || body.count(Kind::Face) == 0 && cut.count(Kind::Edge) > 0)
}

/// Whether the surface of a body comes behind the plane at all: if it does, a cut that keeps that
/// side and answers with nothing has lost the body. A body whose surface cannot be followed is
/// taken to come behind it, so that nobody leaves it out without a word.
pub fn reaches_behind(body: &Shape, point: [f64; 3], normal: [f64; 3]) -> bool {
    let deep =
        |p: &[f64]| (0..3).map(|i| (p[i] - point[i]) * normal[i]).sum::<f64>() < -REACH_TOLERANCE;
    let Ok(mesh) = crate::mesh::mesh_data(body, None) else {
        return true;
    };
    mesh.faces.is_empty()
        || mesh.faces.iter().any(|f| {
            f.as_ref()
                .is_none_or(|f| f.positions.as_chunks::<3>().0.iter().any(|p| deep(p)))
        })
}

/// How far behind the plane something must come before its loss counts, in millimetres.
const REACH_TOLERANCE: f64 = 1e-3;

fn one_behind(
    shape: &Shape,
    point: [f64; 3],
    normal: [f64; 3],
    reach: f64,
) -> Result<Shape, KernelError> {
    let cut = Shape::from_ptr(ffi::behind_plane(
        shape.raw(),
        v3(point),
        v3(normal),
        reach,
    )?);
    if !has_something(&cut, shape) {
        if reaches_behind(shape, point, normal) {
            return Err(KernelError("the body was lost when it was cut".into()));
        }
        return Ok(cut);
    }
    let volume = |s: &Shape| s.properties().map(|p| p.volume);
    if let (Ok(whole), Ok(kept)) = (volume(shape), volume(&cut))
        && whole > 0.0
        && !(kept >= 0.0 && kept <= whole * (1.0 + 1e-4))
    {
        return Err(KernelError(
            "the body came out wrong when it was cut".into(),
        ));
    }
    Ok(cut)
}
