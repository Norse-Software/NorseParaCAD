//! Building and changing shapes. Each operation checks its input and its result
//! and gives a readable error instead of a null shape that fails three calls
//! later. Rules and messages follow the old Python kernel.

use crate::error::{KernelError, fail};
use crate::ffi;
use crate::sanity;
use crate::shape::{BBox, Shape};

type R = Result<Shape, KernelError>;

fn wrap(p: cxx::UniquePtr<ffi::Shape>) -> Shape {
    Shape::from_ptr(p)
}

/// Is `NORSE_PARACAD_<name>` set and not empty?
pub fn env_flag(name: &str) -> bool {
    env_flag_in(name, |k| std::env::var_os(k))
}

/// [`env_flag`] with the environment passed in, so that it can be tested.
pub fn env_flag_in(name: &str, get: impl Fn(&str) -> Option<std::ffi::OsString>) -> bool {
    sf_core::names::env_var_os_in(name, get).is_some_and(|v| !v.is_empty())
}

/// Prepare the kernel. Call once at start.
///
/// Booleans and meshing run across cores unless the environment says not to
/// (`NORSE_PARACAD_SERIAL_BOOLEANS`, `NORSE_PARACAD_SERIAL_MESH`): the old app did
/// the same, and the result is identical to the last decimal. OpenCASCADE's own
/// transfer statistics stay silent unless `NORSE_PARACAD_OCCT_LOG` is set.
pub fn init() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        ffi::init(
            !env_flag("SERIAL_BOOLEANS"),
            !env_flag("SERIAL_MESH"),
            env_flag("OCCT_LOG"),
        );
    });
}

// ----------------------------------------------------------------- primitives

pub fn box_shape(dx: f64, dy: f64, dz: f64, origin: [f64; 3], centred: bool) -> R {
    if dx.min(dy).min(dz) <= 0.0 {
        return fail("box dimensions must be positive");
    }
    let o = if centred {
        [
            origin[0] - dx / 2.0,
            origin[1] - dy / 2.0,
            origin[2] - dz / 2.0,
        ]
    } else {
        origin
    };
    Ok(wrap(ffi::make_box(dx, dy, dz, o[0], o[1], o[2])?))
}

pub fn cylinder(radius: f64, height: f64, origin: [f64; 3], axis: [f64; 3]) -> R {
    if radius <= 0.0 || height <= 0.0 {
        return fail("cylinder radius and height must be positive");
    }
    Ok(wrap(ffi::make_cylinder(
        radius, height, origin[0], origin[1], origin[2], axis[0], axis[1], axis[2],
    )?))
}

pub fn cone(r1: f64, r2: f64, height: f64, origin: [f64; 3], axis: [f64; 3]) -> R {
    if height <= 0.0 || (r1 <= 0.0 && r2 <= 0.0) {
        return fail("invalid cone dimensions");
    }
    Ok(wrap(ffi::make_cone(
        r1, r2, height, origin[0], origin[1], origin[2], axis[0], axis[1], axis[2],
    )?))
}

pub fn sphere(radius: f64, origin: [f64; 3]) -> R {
    if radius <= 0.0 {
        return fail("sphere radius must be positive");
    }
    Ok(wrap(ffi::make_sphere(
        radius, origin[0], origin[1], origin[2],
    )?))
}

pub fn torus(r1: f64, r2: f64, origin: [f64; 3], axis: [f64; 3]) -> R {
    if r1 <= 0.0 || r2 <= 0.0 {
        return fail("torus radii must be positive");
    }
    Ok(wrap(ffi::make_torus(
        r1, r2, origin[0], origin[1], origin[2], axis[0], axis[1], axis[2],
    )?))
}

// ------------------------------------------------------------------- profiles

/// A flat face bounded by straight lines through the points, in order.
pub fn polygon_face(points: &[[f64; 3]]) -> R {
    let flat: Vec<f64> = points.iter().flatten().copied().collect();
    Ok(wrap(ffi::polygon_face(&flat)?))
}

/// A flat face bounded by a polygon with polygonal holes in it. The holes may be
/// given either way round.
pub fn polygon_face_with_holes(outline: &[[f64; 3]], holes: &[&[[f64; 3]]]) -> R {
    let mut flat: Vec<f64> = outline.iter().flatten().copied().collect();
    let mut counts =
        vec![u32::try_from(outline.len()).map_err(|_| KernelError("too many points".to_owned()))?];
    for hole in holes {
        flat.extend(hole.iter().flatten());
        counts.push(
            u32::try_from(hole.len()).map_err(|_| KernelError("too many points".to_owned()))?,
        );
    }
    Ok(wrap(ffi::polygon_face_with_holes(&flat, &counts)?))
}

/// A flat disc.
pub fn circle_face(centre: [f64; 3], normal: [f64; 3], radius: f64) -> R {
    if radius <= 0.0 {
        return fail("circle radius must be positive");
    }
    Ok(wrap(ffi::circle_face(
        centre[0], centre[1], centre[2], normal[0], normal[1], normal[2], radius,
    )?))
}

// ----------------------------------------------------------------- transforms

pub fn translate(shape: &Shape, delta: [f64; 3]) -> R {
    Ok(wrap(ffi::translate(
        shape.raw(),
        delta[0],
        delta[1],
        delta[2],
    )?))
}

pub fn rotate(shape: &Shape, origin: [f64; 3], axis: [f64; 3], angle_deg: f64) -> R {
    Ok(wrap(ffi::rotate(
        shape.raw(),
        origin[0],
        origin[1],
        origin[2],
        axis[0],
        axis[1],
        axis[2],
        angle_deg.to_radians(),
    )?))
}

/// Stand what is drawn about the origin in the frame with this origin, this Z and this X.
pub fn place_frame(shape: &Shape, origin: [f64; 3], z: [f64; 3], x: [f64; 3]) -> R {
    Ok(wrap(ffi::place_frame(
        shape.raw(),
        origin[0],
        origin[1],
        origin[2],
        z[0],
        z[1],
        z[2],
        x[0],
        x[1],
        x[2],
    )?))
}

/// Carry a closed wire along a path wire, its frame corrected so that it stays upright, and
/// close the ends into a solid.
pub fn sweep_pipe(profile_wire: &Shape, path_wire: &Shape) -> R {
    Ok(wrap(ffi::sweep_pipe(profile_wire.raw(), path_wire.raw())?))
}

/// A helix round Z, starting at (radius, 0, 0), rising `pitch` a turn up to `height`.
pub fn helix_wire(radius: f64, pitch: f64, height: f64) -> R {
    Ok(wrap(ffi::helix_wire(radius, pitch, height)?))
}

/// A thread ridge round Z from z = 0: a trapezoid in the plane through the axis, `w_in` wide at
/// radius `r_in` and `w_out` wide at `r_out`, carried round and up `pitch` for each turn, `length`
/// in all. The ends are square to the helix, not to the axis; trim them with a boolean.
pub fn thread_ridge(r_in: f64, r_out: f64, w_in: f64, w_out: f64, pitch: f64, length: f64) -> R {
    Ok(wrap(ffi::thread_ridge(
        r_in, r_out, w_in, w_out, pitch, length,
    )?))
}

/// The wire of a coil.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CoilProfile {
    /// A circle of this radius.
    Round { wire_radius: f64 },
    /// A rectangle `width` across (radially) and `height` along the axis.
    Rectangular { width: f64, height: f64 },
}

/// A coil round the Z axis from the origin: the profile is carried along a helix of centre
/// `radius` and `pitch` for `turns` turns (fractions allowed), starting at (radius, 0, 0) and
/// rising along +Z. The profile stays in the plane through the axis, so the volume is its area
/// times 2 pi `radius` times `turns`. Right-handed (counter-clockwise going up, seen from +Z)
/// unless `left_handed`, which mirrors the coil in the XZ plane (y becomes -y). `flat_ends` cuts
/// the solid between the planes z = 0 and z = pitch * turns, the two ends of the helix, so each
/// end is flat and square to the axis. The wire must be thinner than the pitch.
pub fn coil_solid(
    profile: CoilProfile,
    radius: f64,
    pitch: f64,
    turns: f64,
    left_handed: bool,
    flat_ends: bool,
) -> R {
    let (kind, a, b) = match profile {
        CoilProfile::Round { wire_radius } => (0, wire_radius, 0.0),
        CoilProfile::Rectangular { width, height } => (1, width, height),
    };
    Ok(wrap(ffi::coil_solid(
        kind,
        a,
        b,
        radius,
        pitch,
        turns,
        left_handed,
        flat_ends,
    )?))
}

pub fn scale(shape: &Shape, factor: f64, about: [f64; 3]) -> R {
    Ok(wrap(ffi::scale(
        shape.raw(),
        factor,
        about[0],
        about[1],
        about[2],
    )?))
}

/// Mirror in the plane through `origin` with the given normal. `xdir` fixes the
/// plane's own frame; it does not change the result for a plane mirror.
pub fn mirror(shape: &Shape, origin: [f64; 3], normal: [f64; 3], xdir: [f64; 3]) -> R {
    Ok(wrap(ffi::mirror(
        shape.raw(),
        origin[0],
        origin[1],
        origin[2],
        normal[0],
        normal[1],
        normal[2],
        xdir[0],
        xdir[1],
        xdir[2],
    )?))
}

// ------------------------------------------------------------------ modelling

/// Push a profile along `dir` by `distance` (negative goes the other way).
pub fn extrude(profile: &Shape, dir: [f64; 3], distance: f64) -> R {
    if distance.abs() < 1e-9 {
        return fail("extrude distance is zero");
    }
    Ok(wrap(ffi::extrude(
        profile.raw(),
        dir[0] * distance,
        dir[1] * distance,
        dir[2] * distance,
    )?))
}

/// Push a profile along `dir` by `distance` while the walls lean: the section
/// grows on every side by `distance * tan(taper)` along the travel, so a
/// positive taper opens the shape out and a negative one closes it in. The
/// profile stays where it is. A taper of zero is a plain [`extrude`].
pub fn extrude_tapered(profile: &Shape, dir: [f64; 3], distance: f64, taper_deg: f64) -> R {
    if distance.abs() < 1e-9 {
        return fail("extrude distance is zero");
    }
    if taper_deg.abs() < 1e-9 {
        return extrude(profile, dir, distance);
    }
    if taper_deg.abs() >= 89.0 {
        return fail("the taper must be less than 89 degrees");
    }
    Ok(wrap(ffi::extrude_tapered(
        profile.raw(),
        dir[0] * distance,
        dir[1] * distance,
        dir[2] * distance,
        taper_deg.to_radians(),
    )?))
}

/// Sweep a profile (a face, or a closed wire) along a path wire. Sharp corners
/// in the path are mitered. Falls back to a plain pipe when the shaped sweep
/// does not give a solid.
pub fn sweep(profile: &Shape, path: &Shape) -> R {
    crate::sweeps::refuse_fold(profile, path, 0.0)?;
    let made = wrap(ffi::sweep(profile.raw(), path.raw())?);
    crate::sweeps::swept(profile, made)
}

/// Skin a surface through two or more profiles. `solid` closes the ends;
/// `ruled` joins neighbouring profiles with straight lines instead of a smooth
/// curve. Each profile's first wire is used.
pub fn loft(profiles: &[&Shape], solid: bool, ruled: bool) -> R {
    if profiles.len() < 2 {
        return fail("loft needs at least two profiles");
    }
    let list = list_of(profiles);
    let made = wrap(ffi::loft(
        list.as_ref().expect("list exists"),
        solid,
        ruled,
    )?);
    crate::sweeps::lofted(made, solid)
}

/// A polyline as a wire; closed joins the last point back to the first.
pub fn polyline_wire(points: &[[f64; 3]], closed: bool) -> R {
    let flat: Vec<f64> = points.iter().flatten().copied().collect();
    Ok(wrap(ffi::polyline_wire(&flat, closed)?))
}

/// A circle as a closed wire.
pub fn circle_wire(centre: [f64; 3], normal: [f64; 3], radius: f64) -> R {
    if radius <= 0.0 {
        return fail("circle radius must be positive");
    }
    Ok(wrap(ffi::circle_wire(
        centre[0], centre[1], centre[2], normal[0], normal[1], normal[2], radius,
    )?))
}

/// A straight edge.
pub fn line_edge(from: [f64; 3], to: [f64; 3]) -> R {
    Ok(wrap(ffi::line_edge(
        from[0], from[1], from[2], to[0], to[1], to[2],
    )?))
}

/// An arc of a circle from `from` to `to`, passing through `through`.
pub fn arc_edge(from: [f64; 3], through: [f64; 3], to: [f64; 3]) -> R {
    let flat = [from, through, to].concat();
    Ok(wrap(ffi::arc_edge(&flat)?))
}

/// A single point.
pub fn vertex_at(point: [f64; 3]) -> R {
    Ok(wrap(ffi::vertex_at(point[0], point[1], point[2])?))
}

/// Join edges (or wires), in order, into one wire. They must meet end to end.
pub fn wire_of(edges: &[&Shape]) -> R {
    let list = list_of(edges);
    Ok(wrap(ffi::wire_of(list.as_ref().expect("list exists"))?))
}

/// Sweep a profile round an axis through `angle_deg`.
pub fn revolve(profile: &Shape, origin: [f64; 3], axis: [f64; 3], angle_deg: f64) -> R {
    if angle_deg.abs() < 1e-9 {
        return fail("revolve angle is zero");
    }
    Ok(wrap(ffi::revolve(
        profile.raw(),
        origin[0],
        origin[1],
        origin[2],
        axis[0],
        axis[1],
        axis[2],
        angle_deg.to_radians(),
    )?))
}

/// How two bodies combine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoolOp {
    Join,
    Cut,
    Intersect,
}

impl BoolOp {
    pub fn parse(text: &str) -> Option<BoolOp> {
        match text {
            "join" => Some(BoolOp::Join),
            "cut" => Some(BoolOp::Cut),
            "intersect" => Some(BoolOp::Intersect),
            _ => None,
        }
    }

    fn code(self) -> i32 {
        match self {
            BoolOp::Join => 0,
            BoolOp::Cut => 1,
            BoolOp::Intersect => 2,
        }
    }
}

/// Join, cut or intersect two bodies. With nothing to combine with, the other
/// one is the answer.
pub fn boolean(base: &Shape, tool: &Shape, op: BoolOp) -> R {
    if base.is_null() {
        return Ok(tool.clone());
    }
    if tool.is_null() {
        return Ok(base.clone());
    }
    Ok(wrap(ffi::boolean_op(base.raw(), tool.raw(), op.code())?))
}

/// The smallest distance between two shapes.
pub fn distance_between(a: &Shape, b: &Shape) -> Result<f64, KernelError> {
    Ok(ffi::shape_distance(a.raw(), b.raw())?)
}

/// Whether two shapes meet or overlap, to within `tolerance`.
pub fn shapes_touch(a: &Shape, b: &Shape, tolerance: f64) -> bool {
    distance_between(a, b).is_ok_and(|d| d < tolerance)
}

/// `tool` cut down to the side of `face`'s surface that holds `keep`. The face is taken
/// as the surface it lies on, carried on past its own edges: that is what "extrude up
/// to this face" means. Works for a flat face and a curved one alike.
pub fn limit_to_face(tool: &Shape, face: &Shape, keep: [f64; 3]) -> R {
    let side = wrap(ffi::half_space(face.raw(), keep[0], keep[1], keep[2])?);
    boolean(tool, &side, BoolOp::Intersect)
}

/// The part of `tool` from `profile` up to the first time it meets `face` (carried on as
/// the surface it lies on). Fails when the face does not cut the tool at all, i.e. it
/// is not in the direction of travel.
pub fn first_hit(tool: &Shape, face: &Shape, profile: &Shape, reach: f64) -> R {
    Ok(wrap(ffi::first_hit(
        tool.raw(),
        face.raw(),
        profile.raw(),
        reach,
    )?))
}

/// Merge faces that lie in the same surface and edges in the same curve. A
/// boolean leaves its seams behind; this takes them out. Never fails: a shape
/// that will not unify is returned as it was.
pub fn unify(shape: &Shape) -> Shape {
    wrap(ffi::unify(shape.raw()))
}

/// Repair small inconsistencies, on a copy.
pub fn heal(shape: &Shape) -> Shape {
    wrap(ffi::heal(shape.raw()))
}

/// Validate a result; try to heal it once; otherwise say what failed.
pub fn check(shape: &Shape, what: &str) -> R {
    Ok(wrap(ffi::check(shape.raw(), what)?))
}

pub(crate) fn list_of(shapes: &[&Shape]) -> cxx::UniquePtr<ffi::ShapeList> {
    let mut list = ffi::list_new();
    for s in shapes {
        if let Some(l) = list.as_mut() {
            ffi::list_push(l, s.raw());
        }
    }
    list
}

/// Bundle shapes without combining them.
pub fn compound(shapes: &[&Shape]) -> Shape {
    let list = list_of(shapes);
    wrap(ffi::compound_of(list.as_ref().expect("list exists")))
}

/// Fuse a list into one body, merging whatever touches. Pieces that do not
/// touch stay separate inside the result. `None` when there is nothing to fuse.
pub fn fuse_all(shapes: &[&Shape]) -> Option<Shape> {
    let live: Vec<&Shape> = shapes.iter().copied().filter(|s| !s.is_null()).collect();
    if live.is_empty() {
        return None;
    }
    let list = list_of(&live);
    ffi::fuse_all(list.as_ref().expect("list exists"))
        .ok()
        .map(wrap)
}

/// A body made of at least this many separate solids is combined with a tool
/// one neighbourhood at a time. Below it, splitting costs more than it saves.
const LOCAL_SOLIDS: usize = 8;

fn box_or_zero(shape: &Shape) -> Result<BBox, KernelError> {
    Ok(shape.bounding_box()?.unwrap_or(BBox {
        min: [0.0; 3],
        max: [0.0; 3],
    }))
}

fn boxes_meet(a: &BBox, b: &BBox, margin: f64) -> bool {
    !(a.max[0] + margin < b.min[0]
        || b.max[0] + margin < a.min[0]
        || a.max[1] + margin < b.min[1]
        || b.max[1] + margin < a.min[1]
        || a.max[2] + margin < b.min[2]
        || b.max[2] + margin < a.min[2])
}

/// A boolean and a tidy-up, touching only what the tool can reach.
///
/// An imported model is often one body of hundreds of solids, and a hole
/// drilled through it meets three of them. The solids whose boxes the tool does
/// not reach cannot be changed by it, so they are left exactly as they were and
/// only the neighbourhood goes through the boolean.
pub fn combine(base: &Shape, tool: &Shape, op: BoolOp) -> R {
    if base.is_null() || tool.is_null() {
        return Ok(unify(&boolean(base, tool, op)?));
    }
    let parts = base.solids()?;
    if parts.len() < LOCAL_SOLIDS {
        return Ok(unify(&boolean(base, tool, op)?));
    }

    let reach = box_or_zero(tool)?;
    let size = reach.size().into_iter().fold(0.0_f64, f64::max);
    let margin = (size * 1e-6).max(1e-3);
    let (mut near, mut far) = (Vec::new(), Vec::new());
    for part in parts {
        if boxes_meet(&box_or_zero(&part)?, &reach, margin) {
            near.push(part);
        } else {
            far.push(part);
        }
    }
    if far.is_empty() {
        return Ok(unify(&boolean(base, tool, op)?));
    }
    let far_refs = |extra: &[&Shape]| -> Vec<Shape> {
        far.iter()
            .cloned()
            .chain(extra.iter().map(|s| (*s).clone()))
            .collect()
    };
    let bundle = |shapes: &[Shape]| compound(&shapes.iter().collect::<Vec<_>>());

    if near.is_empty() {
        // the tool meets nothing: a cut changes nothing, a join adds the tool
        // beside the rest, and an intersection leaves nothing at all
        return match op {
            BoolOp::Cut => Ok(base.clone()),
            BoolOp::Join => Ok(bundle(&far_refs(&[tool]))),
            BoolOp::Intersect => fail("intersect removed all material"),
        };
    }

    let neighbourhood = if near.len() == 1 {
        near[0].clone()
    } else {
        bundle(&near)
    };
    let changed = match boolean(&neighbourhood, tool, op) {
        Ok(shape) => unify(&shape),
        Err(e) if op == BoolOp::Cut && e.0.contains("removed all material") => {
            // the cut took the whole neighbourhood away, not the whole body
            return Ok(bundle(&far));
        }
        Err(e) => return Err(e),
    };
    if op == BoolOp::Intersect {
        return Ok(changed);
    }
    let mut all: Vec<Shape> = far.clone();
    all.extend(changed.solids()?);
    Ok(bundle(&all))
}

fn indices(list: &[usize]) -> Result<Vec<i32>, KernelError> {
    list.iter()
        .map(|&i| i32::try_from(i).map_err(|_| KernelError("index out of range".to_owned())))
        .collect()
}

/// Round the edges (by index in `shape.edges()`) with a constant radius.
pub fn fillet(shape: &Shape, edges: &[usize], radius: f64) -> R {
    if radius <= 0.0 {
        return fail("fillet radius must be positive");
    }
    if edges.is_empty() {
        return fail("no edges selected for fillet");
    }
    let size = format!("radius {radius:.3}");
    let made = ffi::fillet(shape.raw(), &indices(edges)?, radius).map(wrap)?;
    blended(shape, edges, made, "fillet", &size)
}

/// Cut the edges (by index in `shape.edges()`) with an equal-distance chamfer.
pub fn chamfer(shape: &Shape, edges: &[usize], distance: f64) -> R {
    if distance <= 0.0 {
        return fail("chamfer distance must be positive");
    }
    if edges.is_empty() {
        return fail("no edges selected for chamfer");
    }
    let size = format!("distance {distance:.3}");
    let made = ffi::chamfer(shape.raw(), &indices(edges)?, distance).map(wrap)?;
    blended(shape, edges, made, "chamfer", &size)
}

/// How a chamfer with unequal sides is given.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChamferSides {
    /// `first` on the reference face of each edge, `second` on the other face.
    TwoDistances { first: f64, second: f64 },
    /// `distance` along the reference face and `angle_deg` between the cut and that face.
    DistanceAngle { distance: f64, angle_deg: f64 },
}

/// Chamfer edges (by index in `shape.edges()`) with unequal sides. The reference face of an
/// edge is, of the two faces that meet there, the one whose outward normal points more
/// upwards (larger z) and, when both are equally upright, the one with the lower index in
/// `shape.faces()`; `flip` takes the other. The result is the same every time it is built.
pub fn chamfer_sides(shape: &Shape, edges: &[usize], sides: ChamferSides, flip: bool) -> R {
    if edges.is_empty() {
        return fail("no edges selected for chamfer");
    }
    let (mode, a, b) = match sides {
        ChamferSides::TwoDistances { first, second } => {
            if first <= 0.0 || second <= 0.0 {
                return fail("chamfer distances must be positive");
            }
            (0, first, second)
        }
        ChamferSides::DistanceAngle {
            distance,
            angle_deg,
        } => {
            if distance <= 0.0 {
                return fail("chamfer distance must be positive");
            }
            if !(angle_deg > 0.0 && angle_deg < 90.0) {
                return fail("chamfer angle must be between 0 and 90 degrees");
            }
            (1, distance, angle_deg.to_radians())
        }
    };
    let size = if mode == 0 {
        format!("distances {a:.3} and {b:.3}")
    } else {
        format!("distance {a:.3} at this angle")
    };
    let made = ffi::chamfer_by(shape.raw(), &indices(edges)?, mode, a, b, flip).map(wrap)?;
    blended(shape, edges, made, "chamfer", &size)
}

/// Round edges with a radius that grows in a straight line along each edge, from `start` to
/// `end`. The start of an edge is its end that comes first when compared by x, then y, then z.
pub fn fillet_variable(shape: &Shape, edges: &[usize], start: f64, end: f64) -> R {
    if start <= 0.0 || end <= 0.0 {
        return fail("fillet radii must be positive");
    }
    if edges.is_empty() {
        return fail("no edges selected for fillet");
    }
    let size = format!("radii {start:.3} and {end:.3}");
    let made = ffi::fillet_variable(shape.raw(), &indices(edges)?, start, end).map(wrap)?;
    blended(shape, edges, made, "fillet", &size)
}

/// A blend the builder calls done is only taken when a body is left and it changed.
fn blended(shape: &Shape, edges: &[usize], made: Shape, what: &str, size: &str) -> R {
    let room = sanity::room_hint(shape, edges);
    sanity::changed_body(
        shape,
        made,
        &format!(
            "{what} failed - {size} is too large for these edges: the blends run into each other and no solid is left{room}"
        ),
        &format!("{what} failed - {size} changes nothing on these edges"),
    )
}

/// Tilt faces (by index in `shape.faces()`) by `angle_deg` about the neutral plane through
/// `neutral_point` with normal `neutral_normal`. Positive makes the body narrower going along
/// `pull`; negative wider. A face perpendicular to the pull direction cannot be tilted.
pub fn draft(
    shape: &Shape,
    faces: &[usize],
    pull: [f64; 3],
    angle_deg: f64,
    neutral_point: [f64; 3],
    neutral_normal: [f64; 3],
) -> R {
    if faces.is_empty() {
        return fail("no faces selected for draft");
    }
    let len = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len(pull) < 1e-9 {
        return fail("the pull direction has no length");
    }
    if len(neutral_normal) < 1e-9 {
        return fail("the neutral plane has no direction");
    }
    if angle_deg.abs() < 1e-9 || angle_deg.abs() >= 89.0 {
        return fail("draft angle must be between 0 and 89 degrees");
    }
    let made = wrap(ffi::draft_faces(
        shape.raw(),
        &indices(faces)?,
        pull[0],
        pull[1],
        pull[2],
        angle_deg.to_radians(),
        neutral_point[0],
        neutral_point[1],
        neutral_point[2],
        neutral_normal[0],
        neutral_normal[1],
        neutral_normal[2],
    )?);
    sanity::changed_body(
        shape,
        made,
        &format!("draft failed - {angle_deg} degrees is too large for this body: no solid is left"),
        &format!(
            "draft failed - {angle_deg} degrees changes nothing: the angle is too small for the kernel to tilt the face (try 0.01 degrees or more), or the face already has this angle"
        ),
    )
}

/// The direction a face of a solid points out of the material, in the middle of the face.
pub fn face_outward_normal(face: &Shape) -> Result<[f64; 3], KernelError> {
    let n = ffi::face_outward_normal(face.raw())?;
    Ok([n.x, n.y, n.z])
}

/// Hollow a solid out, leaving the listed faces (by index in `shape.faces()`)
/// open. With no face open the wall goes all round a closed hollow. Several builder settings are
/// tried before it gives up.
pub fn shell(shape: &Shape, open_faces: &[usize], thickness: f64) -> R {
    if thickness.abs() < 1e-9 {
        return fail("shell thickness is zero");
    }
    let thickness = thickness.abs();
    if open_faces.is_empty() {
        return closed_shell(shape, thickness, ShellSide::Inward, &[], thickness);
    }
    let made = ffi::shell(shape.raw(), &indices(open_faces)?, thickness).map(wrap)?;
    let wall = sanity::Wall {
        body: shape,
        open: open_faces,
        thickness,
    };
    open_shell(&wall, made, true)
}

/// An open shell as the builder made it: a wall with a volume, less than the body it was taken
/// from when it grew inwards, and nowhere thinner than asked.
fn open_shell(wall: &sanity::Wall<'_>, made: Shape, inward: bool) -> R {
    let before = wall.body.properties()?;
    let after = made.properties().map_err(|_| too_thick(wall))?;
    let less = !inward || after.volume < before.volume * (1.0 - 1e-9);
    if before.solids > 0
        && (after.solids == 0
            || after.volume <= 0.0
            || !less
            || !sanity::walls_are_thick_enough(&made, wall)?)
    {
        return Err(too_thick(wall));
    }
    // the builder can hand the body back as it was, without a word
    let same = |a: f64, b: f64| (a - b).abs() <= 1e-9 * a.abs().max(1.0);
    if before.solids > 0
        && same(before.volume, after.volume)
        && same(before.area, after.area)
        && (0..3).all(|k| same(before.centre[k], after.centre[k]))
    {
        return fail(
            "shell failed - the body came back unchanged: the walls cannot end at the open faces. \
             A face that runs smoothly into its neighbours is often such a face; leave another one open",
        );
    }
    Ok(made)
}

fn too_thick(wall: &sanity::Wall<'_>) -> KernelError {
    sanity::too_thick(wall.body, wall.thickness)
}

/// One offset of the whole body, inwards or outwards: the other skin of a closed shell.
fn offset_body(
    shape: &Shape,
    thickness: f64,
    inward: bool,
    own: &[usize],
    own_thickness: f64,
) -> R {
    let smallest = if own.is_empty() {
        thickness
    } else {
        thickness.min(own_thickness)
    };
    let wall = sanity::Wall {
        body: shape,
        open: &[],
        thickness: smallest,
    };
    let sign = if inward { -1.0 } else { 1.0 };
    let offsets = vec![sign * own_thickness; own.len()];
    let made = wrap(ffi::offset_solid(
        shape.raw(),
        sign * thickness,
        &indices(own)?,
        &offsets,
    )?);
    let before = shape.properties()?.volume;
    let after = made.properties().map_err(|_| too_thick(&wall))?;
    let right_way = if inward {
        after.volume < before
    } else {
        after.volume > before
    };
    if after.solids == 0
        || after.volume <= 0.0
        || !right_way
        || !sanity::walls_are_thick_enough(&made, &wall)?
    {
        return Err(too_thick(&wall));
    }
    Ok(made)
}

/// A shell with no face open: the body less its inward offset (or the outward offset less the
/// body, or one offset less the other).
fn closed_shell(
    shape: &Shape,
    thickness: f64,
    side: ShellSide,
    own: &[usize],
    own_thickness: f64,
) -> R {
    let (outer, inner) = match side {
        ShellSide::Inward => (
            shape.clone(),
            offset_body(shape, thickness, true, own, own_thickness)?,
        ),
        ShellSide::Outward => (
            offset_body(shape, thickness, false, own, own_thickness)?,
            shape.clone(),
        ),
        ShellSide::Both => (
            offset_body(shape, thickness / 2.0, false, &[], 0.0)?,
            offset_body(shape, thickness / 2.0, true, &[], 0.0)?,
        ),
    };
    let made = boolean(&outer, &inner, BoolOp::Cut)?;
    let made = check(&made, "Shell")?;
    let after = made.properties()?;
    if after.solids == 0 || after.volume <= 0.0 {
        return Err(sanity::too_thick(shape, thickness));
    }
    Ok(made)
}

/// Which side of the surface a shell's wall grows on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellSide {
    /// Into the body: the outside of the part stays where it is.
    Inward,
    /// Out of the body: the inside of the part stays where it is.
    Outward,
    /// Half the thickness each way: the original surface is the middle of the wall.
    Both,
}

/// Hollow a solid out with a wall on the chosen side. The faces in `open_faces` are left
/// open; the faces in `own` (by index in `shape.faces()`) get a wall of thickness `own_thickness`
/// instead of `thickness` (not with [`ShellSide::Both`]).
pub fn shell_sided(
    shape: &Shape,
    open_faces: &[usize],
    thickness: f64,
    side: ShellSide,
    own: &[usize],
    own_thickness: f64,
) -> R {
    if thickness.abs() < 1e-9 {
        return fail("shell thickness is zero");
    }
    if thickness < 0.0 || (!own.is_empty() && own_thickness <= 0.0) {
        return fail("shell thickness must be positive");
    }
    if side == ShellSide::Both && !own.is_empty() {
        return fail("a wall centred on the surface cannot have faces of their own thickness");
    }
    if open_faces.is_empty() {
        return closed_shell(shape, thickness, side, own, own_thickness);
    }
    let open = indices(open_faces)?;
    let own_ix = indices(own)?;
    let one = |t: f64, special: f64, sign: f64| -> R {
        let offsets = vec![sign * special; own_ix.len()];
        let made = wrap(ffi::shell_signed(
            shape.raw(),
            &open,
            sign * t,
            &own_ix,
            &offsets,
        )?);
        let smallest = if own_ix.is_empty() { t } else { t.min(special) };
        let wall = sanity::Wall {
            body: shape,
            open: open_faces,
            thickness: smallest,
        };
        open_shell(&wall, made, sign < 0.0)
    };
    match side {
        // the plain case keeps the builder settings it has always had
        ShellSide::Inward if own.is_empty() => shell(shape, open_faces, thickness),
        ShellSide::Inward => one(thickness, own_thickness, -1.0),
        ShellSide::Outward => one(thickness, own_thickness, 1.0),
        ShellSide::Both => {
            let inner = one(thickness / 2.0, 0.0, -1.0)?;
            let outer = one(thickness / 2.0, 0.0, 1.0)?;
            combine(&inner, &outer, BoolOp::Join)
        }
    }
}

// ----------------------------------------------- edges and faces for sketches

/// A full circle as an edge. `xdir` is where the angle starts, so the circle's
/// own frame is fixed, not just its plane.
pub fn circle_edge(centre: [f64; 3], normal: [f64; 3], xdir: [f64; 3], radius: f64) -> R {
    if radius <= 0.0 {
        return fail("circle radius must be positive");
    }
    Ok(wrap(ffi::circle_edge(
        centre[0], centre[1], centre[2], normal[0], normal[1], normal[2], xdir[0], xdir[1],
        xdir[2], radius,
    )?))
}

/// An arc of a circle from angle `a0` to `a1` (radians, counter-clockwise from `xdir`).
pub fn arc_edge_angles(
    centre: [f64; 3],
    normal: [f64; 3],
    xdir: [f64; 3],
    radius: f64,
    a0: f64,
    a1: f64,
) -> R {
    if radius <= 0.0 {
        return fail("circle radius must be positive");
    }
    Ok(wrap(ffi::arc_edge_angles(
        centre[0], centre[1], centre[2], normal[0], normal[1], normal[2], xdir[0], xdir[1],
        xdir[2], radius, a0, a1,
    )?))
}

/// An ellipse as an edge, its major axis along `xdir`. With `arc` set, only the part between the
/// parametric angles `a0` and `a1` (radians, counter-clockwise from `xdir`). `major` must be at
/// least `minor`.
pub fn ellipse_edge(
    centre: [f64; 3],
    normal: [f64; 3],
    xdir: [f64; 3],
    major: f64,
    minor: f64,
    arc: Option<(f64, f64)>,
) -> R {
    if minor <= 0.0 || major < minor {
        return fail("an ellipse needs 0 < minor radius <= major radius");
    }
    let (a0, a1) = arc.unwrap_or((0.0, 0.0));
    Ok(wrap(ffi::ellipse_edge(
        centre[0],
        centre[1],
        centre[2],
        normal[0],
        normal[1],
        normal[2],
        xdir[0],
        xdir[1],
        xdir[2],
        major,
        minor,
        a0,
        a1,
        arc.is_none(),
    )?))
}

/// A rational Bezier curve by its poles and their weights (one weight a pole, all positive). A
/// quadratic one is an exact piece of a conic: weights 1 give a parabola, a middle weight above 1
/// a hyperbola.
pub fn rational_bezier_edge(poles: &[[f64; 3]], weights: &[f64]) -> R {
    let flat: Vec<f64> = poles.iter().flatten().copied().collect();
    Ok(wrap(ffi::rational_bezier_edge(&flat, weights)?))
}

/// A smooth curve through the points, as an edge.
pub fn spline_edge(points: &[[f64; 3]]) -> R {
    let flat: Vec<f64> = points.iter().flatten().copied().collect();
    Ok(wrap(ffi::spline_edge(&flat)?))
}

/// The shape moved so that the plane through `origin` with this `normal` becomes the world XY
/// plane. Lines stay lines and circles stay circles.
pub fn to_xy(shape: &Shape, origin: [f64; 3], normal: [f64; 3]) -> R {
    Ok(wrap(ffi::to_xy(
        shape.raw(),
        origin[0],
        origin[1],
        origin[2],
        normal[0],
        normal[1],
        normal[2],
    )?))
}

/// The outline of a face, as opposed to its holes.
pub fn outer_wire(face: &Shape) -> R {
    Ok(wrap(ffi::outer_wire(face.raw())?))
}

/// How much area two flat faces have in common (the faces of what is left when one is cut by
/// the other, added up). Zero when there is nothing in common or the operation fails.
pub fn shared_area(a: &Shape, b: &Shape) -> f64 {
    ffi::shared_area(a.raw(), b.raw()).unwrap_or(0.0)
}

/// A closed flat wire offset by `distance` (positive or negative: which way each goes is for the
/// caller to find out), with round corners. What comes back may be a wire or several, or a
/// face; look inside with `subs(Kind::Wire)`.
pub fn offset_wire(wire: &Shape, distance: f64) -> R {
    Ok(wrap(ffi::offset_wire(wire.raw(), distance)?))
}

/// The edges of a wire in the order it is walked, each with the orientation it has in the wire.
pub fn wire_edges(wire: &Shape) -> Vec<Shape> {
    let list = ffi::wire_edges(wire.raw());
    let Some(list) = list.as_ref() else {
        return vec![];
    };
    (0..ffi::list_len(list))
        .filter_map(|i| ffi::list_get(list, i).ok())
        .map(Shape::from_ptr)
        .collect()
}

/// Where an edge begins when it is walked the way it lies in its wire, and which way it points
/// there: `(point, direction)`, the direction turned round for a reversed edge. `None` for
/// anything but an edge.
pub fn edge_start(edge: &Shape) -> Option<([f64; 3], [f64; 3])> {
    let s = ffi::edge_start(edge.raw()).ok()?;
    if !s.found {
        return None;
    }
    let turn = if edge.is_reversed() { -1.0 } else { 1.0 };
    Some((
        [s.point.x, s.point.y, s.point.z],
        [s.tangent.x * turn, s.tangent.y * turn, s.tangent.z * turn],
    ))
}

/// A flat face bounded by a wire, in whatever plane the wire lies in.
pub fn face_of_wire(wire: &Shape) -> R {
    Ok(wrap(ffi::face_of_wire(wire.raw())?))
}

/// A flat face in the plane through `origin` with this `normal`, bounded by a
/// wire, with the other wires cut out as holes.
pub fn planar_face(origin: [f64; 3], normal: [f64; 3], outline: &Shape, holes: &[&Shape]) -> R {
    let list = list_of(holes);
    Ok(wrap(ffi::planar_face(
        origin[0],
        origin[1],
        origin[2],
        normal[0],
        normal[1],
        normal[2],
        outline.raw(),
        list.as_ref().expect("list exists"),
    )?))
}

/// A face cut into pieces along curves that lie in it. The pieces come back as
/// one shape; its faces are the regions.
pub fn split_face(host: &Shape, curves: &[&Shape]) -> R {
    let list = list_of(curves);
    Ok(wrap(ffi::split_face(
        host.raw(),
        list.as_ref().expect("list exists"),
    )?))
}
