//! Surface modelling (F13.6): patches, extended faces, stitching into shells and solids, and
//! thickening a surface into a solid. Each checks its result and says in words what is wrong.

use crate::error::KernelError;
use crate::ffi;
use crate::shape::Shape;

type R = Result<Shape, KernelError>;

/// How many edges of a shape belong to only one face: the open border of a surface (0 for a
/// closed shell or a solid).
pub fn free_edges(a: &Shape) -> usize {
    ffi::free_edge_count(a.raw())
}

/// Sew the faces of a shape (a compound of faces or of surfaces) along the edges they share,
/// within `tolerance` millimetres: one shell where they meet, several where they do not.
pub fn stitch(a: &Shape, tolerance: f64) -> R {
    Ok(Shape::from_ptr(ffi::sew_faces(a.raw(), tolerance)?))
}

/// A closed shell made a solid, turned to face outwards. Refused, saying how many edges are
/// left open, when the shell is not closed.
pub fn solid_of(a: &Shape) -> R {
    Ok(Shape::from_ptr(ffi::solid_from_shell(a.raw())?))
}

/// A face filled into a closed loop of edges (a compound of them), meeting them with no gap.
pub fn patch(edges: &Shape) -> R {
    Ok(Shape::from_ptr(ffi::fill_edges(edges.raw())?))
}

/// Every face of a surface grown by `length` millimetres past each of its edges, along the
/// surface's own geometry.
pub fn extend(a: &Shape, length: f64) -> R {
    Ok(Shape::from_ptr(ffi::extend_faces(a.raw(), length)?))
}

/// A surface given a thickness: the solid between it and its offset by `offset` millimetres
/// along its normal (negative: the other side).
pub fn thicken(a: &Shape, offset: f64) -> R {
    Ok(Shape::from_ptr(ffi::thicken_surface(a.raw(), offset)?))
}

/// The profile (a wire, or the rim of a face) dragged along a path wire: a surface, open at the
/// ends; refused when it would come out a solid.
pub fn sweep_surface(profile: &Shape, path: &Shape) -> R {
    Ok(Shape::from_ptr(ffi::pipe_surface(
        profile.raw(),
        path.raw(),
    )?))
}

/// A surface cut by a tool (a solid or another surface): what lies outside it, or with
/// `keep_inside` what lies inside. Refused when nothing is left.
pub fn trim(surface: &Shape, tool: &Shape, keep_inside: bool) -> R {
    Ok(Shape::from_ptr(ffi::trim_surface(
        surface.raw(),
        tool.raw(),
        keep_inside,
    )?))
}

/// The faces (by index in `shape.faces()`) taken away, the neighbouring faces grown until they
/// meet and close the gap. Refused when they cannot, for example the top of a box (nothing
/// closes it).
pub fn delete_faces(body: &Shape, faces: &[usize]) -> R {
    let list: Result<Vec<i32>, KernelError> = faces
        .iter()
        .map(|&i| i32::try_from(i).map_err(|_| KernelError("face index out of range".to_owned())))
        .collect();
    Ok(Shape::from_ptr(ffi::delete_faces(body.raw(), &list?)?))
}

/// The shape scaled about a point by a different factor along each world axis (all above zero).
/// Flat faces stay flat faces; curved ones become free-form surfaces unless the factors are equal.
pub fn scale_axes(shape: &Shape, factors: [f64; 3], about: [f64; 3]) -> R {
    Ok(Shape::from_ptr(ffi::scale_axes(
        shape.raw(),
        factors[0],
        factors[1],
        factors[2],
        about[0],
        about[1],
        about[2],
    )?))
}

fn face_numbers(faces: &[usize]) -> Result<Vec<i32>, KernelError> {
    faces
        .iter()
        .map(|&i| i32::try_from(i).map_err(|_| KernelError("face index out of range".to_owned())))
        .collect()
}

/// Which feature made each face of `after` and which last changed it, from the same lists for the
/// faces of `before` (in `before.faces()` order) and the id of the feature that turned `before`
/// into `after`. A face that lies on an old face (a cut-down, grown or trimmed version of it) keeps
/// the old face's maker; any other face was made by `id`. Returns (makers, changers) in
/// `after.faces()` order.
pub fn face_lineage(
    before: &Shape,
    made: &[i64],
    changed: &[i64],
    after: &Shape,
    id: i64,
) -> Result<(Vec<i64>, Vec<i64>), KernelError> {
    let both = ffi::face_lineage(before.raw(), made, changed, after.raw(), id)?;
    let n = both.len() / 2;
    Ok((both[..n].to_vec(), both[n..].to_vec()))
}

/// The faces (by index in `body.faces()`) moved along their outward normals, each by its own
/// distance (negative goes into the part), the faces around them extended or trimmed to meet them:
/// a flat face between sloping walls, or a round face given a larger or smaller radius.
pub fn offset_faces(body: &Shape, faces: &[usize], by: &[f64]) -> R {
    Ok(Shape::from_ptr(ffi::offset_faces(
        body.raw(),
        &face_numbers(faces)?,
        by,
    )?))
}

/// The flat face number `face` of the body put onto the surface of the face `target` (flat, round
/// or free-form), the faces around it extended or trimmed to meet it. Seen along the face's normal
/// the surface must lie over the whole face; it is used only over the face, so it cuts nothing
/// else.
pub fn replace_face_by(body: &Shape, face: usize, target: &Shape) -> R {
    let i = i32::try_from(face).map_err(|_| KernelError("face index out of range".to_owned()))?;
    Ok(Shape::from_ptr(ffi::replace_face_by(
        body.raw(),
        i,
        target.raw(),
    )?))
}

/// Where `tool` (a surface or a solid) crosses `face`: edges lying on the face, as a compound.
pub fn face_section(face: &Shape, tool: &Shape) -> R {
    Ok(Shape::from_ptr(ffi::face_section(face.raw(), tool.raw())?))
}

/// Where a body is bent and how: a point on the bend line, the line's direction, the direction
/// across the line towards the part that moves, and the side the bend turns to (all unit and
/// square to one another).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BendFrame {
    pub origin: [f64; 3],
    pub line: [f64; 3],
    pub across: [f64; 3],
    pub up: [f64; 3],
}

/// The body bent about a line by `angle` radians: the plane through the line along `across` is the
/// neutral surface (it keeps its length), the bend zone is the stretch `radius * angle` long past
/// the line, turned about an axis `radius` away on the `up` side, and the part past the zone is
/// carried round with it. In the zone the body must keep one plain outline: a constant section is
/// turned exactly, a smoothly changing one (a taper, a loft) is lofted through its turned sections
/// and checked against Pappus with a changing section; holes and steps are refused.
pub fn bend_body(body: &Shape, frame: &BendFrame, radius: f64, angle: f64) -> R {
    let mut numbers = Vec::with_capacity(12);
    for v in [frame.origin, frame.line, frame.across, frame.up] {
        numbers.extend_from_slice(&v);
    }
    Ok(Shape::from_ptr(ffi::bend_body(
        body.raw(),
        &numbers,
        radius,
        angle,
    )?))
}
