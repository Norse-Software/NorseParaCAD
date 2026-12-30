//! What a shape operation gives back is looked at before it is handed out. The builders of the
//! kernel report success for some requests that cannot be met: a body with no solid or a negative
//! volume, the body unchanged, or the cavity of a shell in place of its wall. Those are refused
//! here with a message that says why. (Whether the shape is valid is checked where it is built.)

use crate::error::KernelError;
use crate::ffi;
use crate::shape::{Kind, Shape};

type R = Result<Shape, KernelError>;

/// Solids and volume (the area is not worked out: that would be time for nothing). A shape the
/// kernel cannot measure counts as nothing.
fn solids_and_volume(shape: &Shape) -> (usize, f64) {
    let volume = ffi::solid_volume(shape.raw()).unwrap_or(0.0);
    (shape.count(Kind::Solid), volume)
}

/// Whether two volumes are the same to the accuracy of the integration.
fn same_volume(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1e-3)
}

fn corners(shape: &Shape) -> Option<Vec<[f64; 3]>> {
    let mut out = Vec::new();
    for v in shape.vertices().ok()? {
        out.push(v.bounding_box().ok()??.min);
    }
    Some(out)
}

/// Whether `out` is the same geometry as `input`: as many faces, the same volume and every corner
/// where a corner was.
fn unchanged(input: &Shape, out: &Shape) -> bool {
    if input.count(Kind::Face) != out.count(Kind::Face)
        || !same_volume(solids_and_volume(input).1, solids_and_volume(out).1)
    {
        return false;
    }
    let (Some(a), Some(b)) = (corners(input), corners(out)) else {
        return false;
    };
    a.len() == b.len()
        && b.iter()
            .all(|p| a.iter().any(|q| (0..3).all(|k| (p[k] - q[k]).abs() < 1e-7)))
}

/// A body that was changed in place (fillet, chamfer, draft): it must still be there, with a
/// volume, and it must not be what it was. A body with no solid to begin with is left alone.
pub(crate) fn changed_body(input: &Shape, out: Shape, gone: &str, same: &str) -> R {
    let solids = input.count(Kind::Solid);
    if solids == 0 {
        return Ok(out);
    }
    let (made, left) = solids_and_volume(&out);
    if made < solids || left <= 0.0 {
        // only now is the body before measured: it may have had no volume to lose
        if solids_and_volume(input).1 <= 0.0 {
            return Ok(out);
        }
        return Err(KernelError(gone.to_owned()));
    }
    if unchanged(input, &out) {
        return Err(KernelError(same.to_owned()));
    }
    Ok(out)
}

/// A new solid (sweep, loft): there must be a solid and it must enclose something.
pub(crate) fn enclosing_solid(out: Shape, message: &str) -> R {
    let (solids, volume) = solids_and_volume(&out);
    let size = out
        .bounding_box()
        .ok()
        .flatten()
        .map_or(0.0, |b| b.size().into_iter().fold(0.0_f64, f64::max));
    if solids == 0 || volume <= 1e-9 + 1e-12 * size.powi(3) {
        return Err(KernelError(message.to_owned()));
    }
    Ok(out)
}

/// About the largest blend the faces beside the chosen edges have room for: a face's area over
/// the length of the chosen edge (its width there), halved where two chosen edges share it.
/// `None` when it cannot be told.
pub(crate) fn blend_room(shape: &Shape, edges: &[usize]) -> Option<f64> {
    let table = shape.edge_faces().ok()?;
    let faces = shape.faces().ok()?;
    let all = shape.edges().ok()?;
    let mut picked_on = vec![Vec::new(); faces.len()];
    for &e in edges {
        for &f in table.get(e)? {
            picked_on.get_mut(f)?.push(e);
        }
    }
    let mut least: Option<f64> = None;
    for (face, on) in faces.iter().zip(&picked_on) {
        let Some(&first) = on.first() else {
            continue;
        };
        let mut length = 0.0_f64;
        for &e in on {
            length = length.max(all.get(e)?.length().ok()?);
        }
        let area = face.area().ok()?;
        if length <= 0.0 || all.get(first).is_none() {
            continue;
        }
        let mut width = area / length;
        if face.count(Kind::Edge) == 1 {
            // a disc bounded by the one edge: its radius is what there is
            width = 2.0 * area / length;
        } else if facing(&all, on)? {
            width /= 2.0;
        }
        least = Some(least.map_or(width, |w: f64| w.min(width)));
    }
    least.filter(|w| w.is_finite() && *w > 0.0)
}

/// Whether two of these edges lie on different sides of their face (they share no corner), so
/// that a blend on each has only half the width.
fn facing(all: &[Shape], on: &[usize]) -> Option<bool> {
    let mut ends = Vec::new();
    for &e in on {
        ends.push(corners(all.get(e)?)?);
    }
    let meet = |a: &[[f64; 3]], b: &[[f64; 3]]| {
        a.iter()
            .any(|p| b.iter().any(|q| (0..3).all(|k| (p[k] - q[k]).abs() < 1e-7)))
    };
    Some(
        ends.iter()
            .enumerate()
            .any(|(i, a)| ends[i + 1..].iter().any(|b| !meet(a, b))),
    )
}

/// A sentence with the room there is, or nothing.
pub(crate) fn room_hint(shape: &Shape, edges: &[usize]) -> String {
    blend_room(shape, edges).map_or_else(String::new, |w| {
        format!("; it has to be smaller than about {w:.3}, the room on the faces beside the chosen edges")
    })
}

/// What is asked of the walls of a shell, to check what the builder made of it.
pub(crate) struct Wall<'a> {
    /// The body before.
    pub body: &'a Shape,
    /// Faces of it that are left open (indices).
    pub open: &'a [usize],
    /// The smallest wall asked for.
    pub thickness: f64,
}

/// Whether every new face of a shell lies at least a wall's thickness from the faces that are
/// kept. A builder asked for too thick a wall turns the offset inside out, and its faces then
/// stand too close (or on the wrong side). Faces that are part of the old surface, and the rim in
/// the plane of an open face, are not new walls. Where an open face is curved the rim cannot be
/// told from the wall, and nothing is checked.
pub(crate) fn walls_are_thick_enough(out: &Shape, wall: &Wall<'_>) -> Result<bool, KernelError> {
    let faces = wall.body.faces()?;
    let mut planes = Vec::new();
    for &i in wall.open {
        let Some(plane) = faces.get(i).and_then(|f| f.face_plane().ok().flatten()) else {
            return Ok(true);
        };
        planes.push(plane);
    }
    let kept: Vec<&Shape> = faces
        .iter()
        .enumerate()
        .filter(|(i, _)| !wall.open.contains(i))
        .map(|(_, f)| f)
        .collect();
    if kept.is_empty() {
        return Ok(true);
    }
    // faces, not the solid: a point inside a solid is at no distance from it
    let kept = crate::modeling::compound(&kept);
    let old = crate::modeling::compound(&faces.iter().collect::<Vec<_>>());
    let slack = 2e-3 + 1e-3 * wall.thickness;
    let new = out.faces()?;
    // a sample: an offset gone wrong does so round a whole feature, not on one face in hundreds
    let step = new.len().div_ceil(96).max(1);
    for face in new.iter().step_by(step) {
        let Some(p) = face.interior_point()? else {
            continue;
        };
        let in_rim = planes.iter().any(|plane| {
            let d: f64 = (0..3)
                .map(|k| (p[k] - plane.origin[k]) * plane.normal[k])
                .sum();
            d.abs() < 1e-6
        });
        if in_rim {
            continue;
        }
        // too near a kept face, and not simply a part of the old surface
        if kept.distance_to(p)? < wall.thickness - slack && old.distance_to(p)? >= 1e-6 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The message for a wall that does not fit, with the narrowest outside size of the body.
pub(crate) fn too_thick(body: &Shape, thickness: f64) -> KernelError {
    let narrow = body
        .bounding_box()
        .ok()
        .flatten()
        .map(|b| b.size().into_iter().fold(f64::INFINITY, f64::min));
    let limit = narrow.map_or_else(String::new, |n| {
        format!(
            " The body is {n:.3} across at its narrowest; walls on both sides of a part need less than half of that part's width"
        )
    });
    KernelError(format!(
        "shell failed - a wall of {thickness:.3} is too thick for this body: it leaves no room for the hollow, or the walls run into each other.{limit}"
    ))
}
