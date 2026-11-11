//! A mould parted at a surface instead of a plane, and the runner from the sprue to the gate.
//!
//! **Parting surface.** `parting` is `plane` (the old way: the plane, moved by the offset),
//! `surface` (the faces of a surface body, `surface_body`, or one face picked on the model,
//! `parting_face`), or `sketch` (a stepped or curved parting line: an open chain drawn in a sketch
//! whose plane holds the pull direction, carried straight across the block along the sketch's
//! normal). The pull is always the normal of `plane`. The region on the cavity side is the surface
//! pushed along the pull far past the block (a prism of the surface); the cavity half is the
//! hollowed block inside it, the core half the rest. So the surface must be a height field seen
//! along the pull (every line along the pull meets it once), and it must cover the whole block:
//! a single face is grown first (its own surface extended past its edges) and the ends of a
//! sketched line are carried on straight; if it still does not cover the block, or the two halves
//! do not add up to the hollow block, it is refused with the reason.
//!
//! **Runner.** A channel along the path of a sketch (`runner_sketch`), drawn from the sprue to the
//! gate on the parting face: `runner_shape` round (a circle of `runner_size` across, centred on the
//! path, so on a flat parting face half of it is in each half) or trapezoid (`runner_size` wide at
//! the path, `runner_depth` deep, the walls leaning in by `runner_angle` from the pull, cut into
//! `runner_side`, the core by default). It is the section swept along the path, cut from both
//! halves; the part's impression is not touched.

use serde_json::{Value, json};
use sf_kernel::{BoolOp, Shape};

use super::v3::{V3, add, cross, dot, len, mul, sub, unit, volume};
use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, int, text};

/// The parting surface and the region on the cavity side of it.
pub(super) struct Parting {
    pub surface: Shape,
    /// The cavity side: the surface pushed along the pull, past the block.
    pub above: Shape,
    pub kind: String,
}

fn kernel(name: &str) -> impl Fn(sf_kernel::KernelError) -> FeatureError + '_ {
    move |e| FeatureError(format!("{name}: {e}"))
}

/// The parting surface for `parting` surface or sketch; `None` for a plane.
pub(super) fn parting(
    head: &super::Header,
    f: &Fields,
    ctx: &mut BuildContext,
    pull: V3,
    block: &Shape,
    size: f64,
) -> Built<Option<Parting>> {
    let name = head.name;
    let kind = text(f, "parting", "plane");
    let big = 4.0 * size + 100.0;
    let surface = match kind.as_str() {
        "plane" => return Ok(None),
        "surface" => {
            let wanted = text(f, "surface_body", "");
            let face = if f.get("parting_face_ref").is_some_and(|v| !v.is_null()) {
                Some(super::extrude::face_of(
                    head,
                    f,
                    ctx,
                    "parting_face_ref",
                    "parting face",
                )?)
            } else {
                None
            };
            match (face, wanted.is_empty()) {
                (Some(face), _) => grow(&face, big),
                (None, false) => {
                    let at = ctx.body_named(&wanted).ok_or_else(|| {
                        FeatureError(format!("{name}: there is no body called `{wanted}`"))
                    })?;
                    let s = ctx.bodies[at].shape.clone();
                    let faces = s.faces()?;
                    if faces.is_empty() {
                        return fail(format!(
                            "{name}: the body `{wanted}` has no faces to part the mould at"
                        ));
                    }
                    if faces.len() == 1 {
                        grow(&faces[0], big)
                    } else {
                        s
                    }
                }
                (None, true) => {
                    return fail(format!(
                        "{name}: pick the parting surface: a surface body (`surface_body`) or a face (`parting_face`)"
                    ));
                }
            }
        }
        "sketch" => sketched(name, f, ctx, pull, big)?,
        other => {
            return fail(format!(
                "{name}: unknown parting `{other}`; use plane, surface or sketch"
            ));
        }
    };
    // the cavity side: the surface pushed along the pull, from below the block to far above it
    let start = sf_kernel::translate(&surface, mul(pull, -big))?;
    let above = sf_kernel::extrude(&start, pull, big).map_err(|e| {
        FeatureError(format!(
            "{name}: the parting surface cannot be pushed along the pull ({e}); it must be one sheet that every line along the pull crosses once"
        ))
    })?;
    let above = sf_kernel::translate(&above, mul(pull, big))?;
    // a face that runs along the pull (the riser of a step) pushes out to a solid with no
    // volume, which would spoil the halves: only the solids with volume are kept
    let solids = above.solids()?;
    let above = if solids.len() > 1 {
        let kept: Vec<&Shape> = solids
            .iter()
            .filter(|s| volume(s).abs() > 1e-9 * big.powi(3))
            .collect();
        sf_kernel::compound(&kept)
    } else {
        above
    };
    // every line along the pull through the block must cross the surface: the block moved up past
    // the top of the surface must lie wholly on the cavity side
    let top = |sh: &Shape| -> Built<(f64, f64)> {
        let bb = sh
            .bounding_box()?
            .ok_or_else(|| FeatureError(format!("{name}: the parting surface is empty")))?;
        let mut lo = f64::MAX;
        let mut hi = f64::MIN;
        for x in [bb.min[0], bb.max[0]] {
            for y in [bb.min[1], bb.max[1]] {
                for z in [bb.min[2], bb.max[2]] {
                    lo = lo.min(dot([x, y, z], pull));
                    hi = hi.max(dot([x, y, z], pull));
                }
            }
        }
        Ok((lo, hi))
    };
    let (block_lo, _) = top(block)?;
    let (_, surface_hi) = top(&surface)?;
    let lifted = sf_kernel::translate(block, mul(pull, surface_hi - block_lo + 1.0))?;
    let inside = sf_kernel::combine(&lifted, &above, BoolOp::Intersect)
        .map(|s| volume(&s))
        .unwrap_or(0.0);
    let all = volume(&lifted);
    if (inside - all).abs() > 1e-6 * all.max(1.0) {
        return fail(format!(
            "{name}: the parting surface does not reach across the whole mould block (it must run past the part by the margin on every side, seen along the pull); make it larger"
        ));
    }
    Ok(Some(Parting {
        surface,
        above,
        kind,
    }))
}

/// A face grown past its edges along its own surface; the face itself if it cannot be.
fn grow(face: &Shape, by: f64) -> Shape {
    sf_kernel::surface::extend(face, by).unwrap_or_else(|_| face.clone())
}

/// The parting surface of a sketched line: the chain carried on straight at both ends, then
/// pushed along the sketch's normal across the block both ways.
fn sketched(name: &str, f: &Fields, ctx: &mut BuildContext, pull: V3, big: f64) -> Built<Shape> {
    let id = int(f, "parting_sketch", 0);
    let Some(sketch) = ctx.sketches.get(&id) else {
        return fail(format!(
            "{name}: pick the sketch with the parting line (`parting_sketch`)"
        ));
    };
    let normal = unit(sketch.plane.normal)
        .ok_or_else(|| FeatureError(format!("{name}: the sketch plane has no direction")))?;
    if dot(normal, pull).abs() > 1e-6 {
        return fail(format!(
            "{name}: draw the parting line in a plane that holds the pull direction (for a mould that opens along Z: on XZ, YZ or a plane square to XY)"
        ));
    }
    let wire = ctx.path_wire(id, name)?;
    let edges = sf_kernel::wire_edges(&wire);
    let (Some(first), Some(last)) = (edges.first(), edges.last()) else {
        return fail(format!("{name}: the parting line has no curves"));
    };
    // the start as walked and the way in; the end as walked and the way out
    let (p0, t0) = sf_kernel::edge_start(first)
        .ok_or_else(|| FeatureError(format!("{name}: the parting line has no start")))?;
    let (p1, t1) = walk_end(last)
        .ok_or_else(|| FeatureError(format!("{name}: the parting line has no end")))?;
    if len(sub(p0, p1)) < 1e-9 {
        return fail(format!(
            "{name}: the parting line is a closed loop; draw an open line from one side of the part to the other"
        ));
    }
    let mut all: Vec<Shape> = Vec::new();
    all.push(sf_kernel::line_edge(sub(p0, mul(t0, big)), p0)?);
    all.extend(edges.iter().cloned());
    all.push(sf_kernel::line_edge(p1, add(p1, mul(t1, big)))?);
    let refs: Vec<&Shape> = all.iter().collect();
    let line = sf_kernel::wire_of(&refs).map_err(kernel(name))?;
    let back = sf_kernel::translate(&line, mul(normal, -big))?;
    sf_kernel::extrude(&back, normal, 2.0 * big).map_err(kernel(name))
}

/// Where an edge ends when walked the way it lies in its wire, and the way it points there.
fn walk_end(edge: &Shape) -> Option<(V3, V3)> {
    let rev = edge.is_reversed();
    let (p, t) = sf_kernel::sweeps::edge_point_at(edge, if rev { 0.0 } else { 1.0 })?;
    Some((p, if rev { mul(t, -1.0) } else { t }))
}

/// Which side of the parting surface a face of the part is on: parting (it lies on the surface),
/// cavity, core or crosses. Places spread over the face are moved a little out of the part, into
/// the mould, and looked up in the two halves.
pub(super) fn face_side(
    face: &Shape,
    p: &Parting,
    cavity: &Shape,
    core: &Shape,
    size: f64,
) -> &'static str {
    let eps = 1e-6 * size.max(1.0);
    if let Ok(Some(q)) = face.interior_point()
        && p.surface.distance_to(q).is_ok_and(|d| d <= eps)
    {
        // the middle of the face on the surface, and every corner too
        let corners_on = face.vertices().unwrap_or_default().iter().all(|v| {
            v.centre()
                .is_ok_and(|c| p.surface.distance_to(c).is_ok_and(|d| d <= eps))
        });
        if corners_on {
            return "parting";
        }
    }
    let (cavity, core) = (
        cavity.solids().unwrap_or_default(),
        core.solids().unwrap_or_default(),
    );
    let Ok([u0, u1, v0, v1]) = face.face_uv_bounds() else {
        return "crosses";
    };
    let step = 1e-3 * size.max(1.0);
    let (mut up, mut down) = (0, 0);
    let n = 6;
    for i in 0..=n {
        for j in 0..=n {
            // a little inside the bounds, so the places are not on the face's edges
            let fu = 0.02 + 0.96 * i as f64 / n as f64;
            let fv = 0.02 + 0.96 * j as f64 / n as f64;
            let Ok(e) = face.face_eval(u0 + (u1 - u0) * fu, v0 + (v1 - v0) * fv) else {
                continue;
            };
            // a place of the surface outside the trimmed face does not count
            if !face.distance_to(e.point).is_ok_and(|d| d <= eps) {
                continue;
            }
            let out = add(e.point, mul(e.normal, step));
            // inside a solid is no distance from it (each solid on its own: the kernel does not
            // look inside the solids of a compound)
            let near = |s: &[Shape]| s.iter().any(|s| s.distance_to(out).is_ok_and(|d| d <= eps));
            if near(&cavity) {
                up += 1;
            } else if near(&core) {
                down += 1;
            }
        }
    }
    match (up, down) {
        (0, 0) => "parting",
        (_, 0) => "cavity",
        (0, _) => "core",
        _ => "crosses",
    }
}

/// The runner as tools to cut: the main channel and its branches, each the section swept along
/// its path.
pub(super) struct Runner {
    /// The main channel first, then the branches in order.
    pub tools: Vec<Shape>,
    /// The section area of the main channel and of a branch (the same when `branch_size` is left
    /// out).
    pub area: f64,
    pub branch_area: f64,
    /// The length of the centre line of the main channel, and of each branch.
    pub length: f64,
    pub branch_lengths: Vec<f64>,
    /// Where each branch stops, and the way it points there: the gates go there. The end of the
    /// main channel stands in when there are no branches.
    pub gate_points: Vec<(V3, V3)>,
    /// What each gate point is the end of: `the runner` or `branch 2`, for the messages.
    pub gate_from: Vec<String>,
}

impl Runner {
    /// The volume of the channels if they did not meet or leave the block.
    pub fn nominal_volume(&self) -> f64 {
        self.area * self.length + self.branch_area * self.branch_lengths.iter().sum::<f64>()
    }
}

/// The section of a channel of width `size` at the start of `path`, and its area.
fn section(
    name: &str,
    f: &Fields,
    ctx: &BuildContext,
    pull: V3,
    path: &Shape,
    size: f64,
    what: &str,
) -> Built<(Shape, f64)> {
    let edges = sf_kernel::wire_edges(path);
    let first = edges
        .first()
        .ok_or_else(|| FeatureError(format!("{name}: the {what} path has no curves")))?;
    let (p, t) = sf_kernel::edge_start(first)
        .ok_or_else(|| FeatureError(format!("{name}: the {what} path has no start")))?;
    let t =
        unit(t).ok_or_else(|| FeatureError(format!("{name}: the {what} path has no direction")))?;
    match text(f, "runner_shape", "round").as_str() {
        "round" => Ok((
            sf_kernel::circle_face(p, t, size / 2.0)?,
            std::f64::consts::PI * size * size / 4.0,
        )),
        "trapezoid" => {
            let depth = ctx.evaluate(
                &text(f, "runner_depth", "4"),
                &format!("{name} runner depth"),
            )?;
            let angle = ctx.evaluate(
                &text(f, "runner_angle", "10"),
                &format!("{name} runner wall angle"),
            )?;
            if depth.is_nan() || depth <= 0.0 {
                return fail(format!("{name}: the runner depth must be above zero"));
            }
            if !(0.0..60.0).contains(&angle) {
                return fail(format!(
                    "{name}: the runner walls lean in by 0 to 60 degrees from the pull"
                ));
            }
            let side = match text(f, "runner_side", "core").as_str() {
                "core" => -1.0,
                "cavity" => 1.0,
                other => {
                    return fail(format!(
                        "{name}: unknown runner side `{other}`; use core or cavity"
                    ));
                }
            };
            let wide = size / 2.0;
            let narrow = wide - depth * angle.to_radians().tan();
            if narrow <= 1e-6 {
                return fail(format!(
                    "{name}: a {what} {size} wide cannot be {depth} deep with walls leaning {angle} degrees: the walls meet; make it wider, shallower or the walls steeper"
                ));
            }
            let across = unit(cross(t, pull)).ok_or_else(|| {
                FeatureError(format!(
                    "{name}: the {what} path must not start along the pull; draw it on the parting face"
                ))
            })?;
            let down = mul(pull, side);
            let into = unit(sub(down, mul(t, dot(t, down)))).ok_or_else(|| {
                FeatureError(format!("{name}: the {what} path runs along the pull"))
            })?;
            let pts = [
                add(p, mul(across, -wide)),
                add(p, mul(across, wide)),
                add(add(p, mul(across, narrow)), mul(into, depth)),
                add(add(p, mul(across, -narrow)), mul(into, depth)),
            ];
            Ok((sf_kernel::polygon_face(&pts)?, depth * (wide + narrow)))
        }
        other => fail(format!(
            "{name}: unknown runner shape `{other}`; use round or trapezoid"
        )),
    }
}

fn sweep_path(name: &str, section: &Shape, path: &Shape, what: &str) -> Built<Shape> {
    let tool = sf_kernel::sweep(section, path).map_err(|e| {
        FeatureError(format!(
            "{name}: the {what} could not be swept along its path ({e})"
        ))
    })?;
    if volume(&tool).abs() < 1e-9 {
        return fail(format!("{name}: the {what} came out empty"));
    }
    Ok(tool)
}

/// The runner: the section swept along the path of `runner_sketch`, and one more channel along
/// the path of each of `runner_branches` (sketches that start on the main channel or on an
/// earlier branch, of width `branch_size`, the main width when left out). `None` when there is no
/// runner.
pub(super) fn runner(
    name: &str,
    f: &Fields,
    ctx: &mut BuildContext,
    pull: V3,
) -> Built<Option<Runner>> {
    let id = int(f, "runner_sketch", 0);
    if id == 0 {
        return Ok(None);
    }
    let size = ctx.evaluate(&text(f, "runner_size", "6"), &format!("{name} runner size"))?;
    if size.is_nan() || size <= 0.0 {
        return fail(format!("{name}: the runner size must be above zero"));
    }
    let branch_size = match f.get("branch_size") {
        Some(v) if !v.is_null() && !sf_core::params::py_str(v).trim().is_empty() => {
            let b = ctx.evaluate(&sf_core::params::py_str(v), &format!("{name} branch size"))?;
            if b.is_nan() || b <= 0.0 {
                return fail(format!("{name}: the branch size must be above zero"));
            }
            b
        }
        _ => size,
    };
    let path = ctx.path_wire(id, name)?;
    let (sect, area) = section(name, f, ctx, pull, &path, size, "runner")?;
    let mut runner = Runner {
        tools: vec![sweep_path(name, &sect, &path, "runner")?],
        area,
        branch_area: area,
        length: path.length()?,
        branch_lengths: Vec::new(),
        gate_points: Vec::new(),
        gate_from: Vec::new(),
    };
    let mut ends = Vec::new();
    let end_of = |wire: &Shape, what: &str| -> Built<(V3, V3)> {
        let edges = sf_kernel::wire_edges(wire);
        edges
            .last()
            .and_then(walk_end)
            .ok_or_else(|| FeatureError(format!("{name}: the {what} path has no end")))
    };
    ends.push(end_of(&path, "runner")?);
    // the branches
    let mut paths = vec![path];
    let ids: Vec<i64> = f
        .get("runner_branches")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default();
    let mut branch_ends = Vec::new();
    for (k, &bid) in ids.iter().enumerate() {
        let what = format!("branch {}", k + 1);
        let bp = ctx.path_wire(bid, name)?;
        let edges = sf_kernel::wire_edges(&bp);
        let (start, _) = edges
            .first()
            .and_then(sf_kernel::edge_start)
            .ok_or_else(|| FeatureError(format!("{name}: the {what} path has no curves")))?;
        let near = paths
            .iter()
            .filter_map(|w| w.distance_to(start).ok())
            .fold(f64::MAX, f64::min);
        if near > 0.5 * size + 1e-6 {
            return fail(format!(
                "{name}: {what} (sketch {bid}) starts {near:.3} mm from the runner; start it on the main runner or on an earlier branch"
            ));
        }
        let (sect, a) = section(name, f, ctx, pull, &bp, branch_size, &what)?;
        runner.branch_area = a;
        runner.tools.push(sweep_path(name, &sect, &bp, &what)?);
        runner.branch_lengths.push(bp.length()?);
        branch_ends.push(end_of(&bp, &what)?);
        paths.push(bp);
    }
    runner.gate_from = if branch_ends.is_empty() {
        vec!["the runner".to_owned()]
    } else {
        (1..=branch_ends.len())
            .map(|k| format!("branch {k}"))
            .collect()
    };
    runner.gate_points = if branch_ends.is_empty() {
        ends
    } else {
        branch_ends
    };
    Ok(Some(runner))
}

/// A gate: the small cut where a runner meets the cavity.
pub(super) struct Gate {
    pub tool: Shape,
    /// The volume of the cut if it lies wholly in the block and clear of the other cuts.
    pub nominal_volume: f64,
    /// The length the gate was cut with: the one given, or the one found to the part.
    pub length: f64,
    /// For a length found to the part: how far along its axis the gate first touches the
    /// part (its full length is where the whole end of the gate has reached it).
    pub touch_length: Option<f64>,
}

/// The gate length asked for: `None` when it is to be found (0, empty or `auto`).
fn gate_length(name: &str, f: &Fields, ctx: &BuildContext) -> Built<Option<f64>> {
    let raw = text(f, "gate_length", "0");
    let raw = raw.trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("auto") {
        return Ok(None);
    }
    let v = ctx.evaluate(raw, &format!("{name} gate length"))?;
    if v.is_nan() || v < 0.0 {
        return fail(format!(
            "{name}: the gate length must be above zero, or 0 to run the gate to the part"
        ));
    }
    Ok((v > 0.0).then_some(v))
}

/// How far a ray from `from` along `dir` (a unit vector) goes before it meets one of `solids`,
/// found by stepping the distance to them each time (a step never passes a surface). `None` when
/// it goes `reach` without meeting one.
fn ray_hit(solids: &[Shape], from: V3, dir: V3, reach: f64, tol: f64) -> Option<f64> {
    let mut t = 0.0;
    for _ in 0..4000 {
        let q = add(from, mul(dir, t));
        let d = solids
            .iter()
            .filter_map(|s| s.distance_to(q).ok())
            .fold(f64::MAX, f64::min);
        if d == f64::MAX {
            return None;
        }
        if d <= tol {
            return Some(t);
        }
        t += d;
        if t > reach {
            return None;
        }
    }
    None
}

/// The length of a gate found to the part. Rays run along the gate's axis from the middle of its
/// start and from places round the edge of its section (`ring`, offsets from `start`): the gate
/// must meet the part along the middle one, and it is made long enough for every ray that meets
/// the part near there to reach it, so the whole end of the gate opens into the cavity (on a
/// flat face square to the axis that is the distance to the face; on a curved face it is a
/// little more than where the middle first touches). Returns the length and where the gate first
/// touches.
#[allow(clippy::too_many_arguments)]
fn length_to_part(
    name: &str,
    k: usize,
    from: &str,
    solids: &[Shape],
    centre: V3,
    ring: &[V3],
    dir: V3,
    width: f64,
    reach: f64,
    tol: f64,
) -> Built<(f64, f64)> {
    let fmt = |v: V3| format!("({:.3}, {:.3}, {:.3})", v[0], v[1], v[2]);
    let Some(mid) = ray_hit(solids, centre, dir, reach, tol) else {
        return fail(format!(
            "{name}: gate {k} (at the end of {from}) meets no surface of the part along its axis, from {} towards {}; point {from} at the part, or give the gate length",
            fmt(centre),
            fmt(dir)
        ));
    };
    if mid <= tol {
        return fail(format!(
            "{name}: gate {k} (at the end of {from}) starts on the part already, at {}; end {from} short of the part, or give the gate length",
            fmt(centre)
        ));
    }
    // a ray that meets the part much further on has gone past an edge of it: left out
    let near = mid + 10.0 * width;
    let mut full = mid;
    let mut touch = mid;
    for &o in ring {
        if let Some(t) = ray_hit(solids, add(centre, o), dir, near, tol) {
            full = full.max(t);
            touch = touch.min(t);
        }
    }
    Ok((full, touch))
}

/// The gates at the ends of the runner's branches (or of the runner): `gate_style` edge (a flat
/// slot `gate_width` across and `gate_depth` deep, `gate_length` long, along the way the runner
/// points), pin (a round hole `gate_width` across and `gate_length` long along the pull) or
/// submarine (a round tunnel `gate_width` across and `gate_length` long, leaning `gate_angle`
/// degrees from the parting face), all cut on the `gate_side` of the parting face from the end of
/// the runner. A `gate_length` of 0 (or empty) runs each gate from the end of its runner to the
/// impression (`impression`), see `length_to_part`. Empty when `gate_style` is none.
#[allow(clippy::too_many_arguments)]
pub(super) fn gates(
    name: &str,
    f: &Fields,
    ctx: &BuildContext,
    pull: V3,
    points: &[(V3, V3)],
    from: &[String],
    impression: &Shape,
    reach: f64,
    size: f64,
) -> Built<Vec<Gate>> {
    let style = text(f, "gate_style", "none");
    if style == "none" {
        return Ok(Vec::new());
    }
    let num = |key: &str, default: &str, what: &str| -> Built<f64> {
        let v = ctx.evaluate(&text(f, key, default), &format!("{name} {what}"))?;
        if v.is_nan() || v <= 0.0 {
            return fail(format!("{name}: the {what} must be above zero"));
        }
        Ok(v)
    };
    let width = num("gate_width", "2", "gate width")?;
    let given = gate_length(name, f, ctx)?;
    let side = match text(f, "gate_side", "cavity").as_str() {
        "cavity" => 1.0,
        "core" => -1.0,
        other => {
            return fail(format!(
                "{name}: unknown gate side `{other}`; use core or cavity"
            ));
        }
    };
    if !["edge", "pin", "submarine"].contains(&style.as_str()) {
        return fail(format!(
            "{name}: unknown gate style `{style}`; use none, edge, pin or submarine"
        ));
    }
    let depth = if style == "edge" {
        num("gate_depth", "1", "gate depth")?
    } else {
        0.0
    };
    let lean = if style == "submarine" {
        let angle = ctx.evaluate(&text(f, "gate_angle", "30"), &format!("{name} gate angle"))?;
        if !(angle > 0.0 && angle < 90.0) {
            return fail(format!(
                "{name}: the submarine gate leans from the parting face by more than 0 and less than 90 degrees"
            ));
        }
        angle.to_radians()
    } else {
        0.0
    };
    let solids = impression.solids().unwrap_or_default();
    let solids = if solids.is_empty() {
        vec![impression.clone()]
    } else {
        solids
    };
    let tol = 1e-9 * size.max(1.0);
    let up = mul(pull, side);
    let mut out = Vec::new();
    for (k, &(p, t)) in points.iter().enumerate() {
        let what = from.get(k).map_or("the runner", String::as_str);
        // the way the runner points, flat along the parting face
        let flat = unit(sub(t, mul(pull, dot(t, pull)))).ok_or_else(|| {
            FeatureError(format!(
                "{name}: gate {} would point along the pull; end the runner flat on the parting face",
                k + 1
            ))
        })?;
        let across = unit(cross(flat, pull))
            .ok_or_else(|| FeatureError(format!("{name}: the gate has no width direction")))?;
        let w = width / 2.0;
        // the axis, the middle of the start of the gate and places round the edge of its section
        let (dir, centre, ring): (V3, V3, Vec<V3>) = match style.as_str() {
            "edge" => {
                let mut ring = Vec::new();
                for s in [-1.0, -0.5, 0.0, 0.5, 1.0] {
                    for u in [-0.5, 0.0, 0.5] {
                        ring.push(add(mul(across, s * w), mul(up, u * depth)));
                    }
                }
                (flat, add(p, mul(up, depth / 2.0)), ring)
            }
            _ => {
                let dir = if style == "pin" {
                    up
                } else {
                    add(mul(flat, lean.cos()), mul(up, lean.sin()))
                };
                let e1 = unit(cross(across, dir)).unwrap_or(flat);
                let ring = (0..8)
                    .map(|i| {
                        let a = f64::from(i) * std::f64::consts::FRAC_PI_4;
                        add(mul(e1, w * a.cos()), mul(across, w * a.sin()))
                    })
                    .collect();
                (dir, p, ring)
            }
        };
        let (length, touch) = match given {
            Some(l) => (l, None),
            None => {
                let (full, touch) = length_to_part(
                    name,
                    k + 1,
                    what,
                    &solids,
                    centre,
                    &ring,
                    dir,
                    width,
                    reach,
                    tol,
                )?;
                (full, Some(touch))
            }
        };
        let (tool, nominal) = match style.as_str() {
            "edge" => {
                let pts = [
                    add(p, mul(across, -w)),
                    add(p, mul(across, w)),
                    add(add(p, mul(across, w)), mul(up, depth)),
                    add(add(p, mul(across, -w)), mul(up, depth)),
                ];
                let face = sf_kernel::polygon_face(&pts)?;
                (
                    sf_kernel::extrude(&face, flat, length)?,
                    width * depth * length,
                )
            }
            _ => (
                sf_kernel::cylinder(w, length, p, dir)?,
                std::f64::consts::PI * width * width / 4.0 * length,
            ),
        };
        out.push(Gate {
            tool,
            nominal_volume: nominal,
            length,
            touch_length: touch,
        });
    }
    Ok(out)
}

/// One straight cooling channel as placed.
pub(super) struct Channel {
    /// `cavity` or `core`.
    pub half: &'static str,
    /// Counted from 1 in its half, across the width.
    pub number: usize,
    /// The centre across the channels (along the world axis `across`), and where it was meant to
    /// be before it was moved clear of another cut.
    pub at: f64,
    pub planned: f64,
    /// The level of its axis along the pull, as a world coordinate.
    pub level: f64,
    /// Which of the tools is this channel.
    pub tool: usize,
}

/// The cooling channels to cut.
pub(super) struct Cooling {
    pub tools: Vec<Shape>,
    /// What each tool is, for the messages: `cooling channel 2 in the cavity half` or `the cross
    /// drill between cooling channels 1 and 2 in the core half`.
    pub labels: Vec<String>,
    /// The volume the tools would take if they did not meet each other or leave the block.
    pub nominal: f64,
    pub channels: Vec<Channel>,
    /// The channels moved clear of the sprue, the runner or a gate, as the report gives them.
    pub moved: Vec<Value>,
    pub diameter: f64,
    /// The world axes the channels run along and are spread across (0 = X).
    pub axis: usize,
    pub across: usize,
}

const AXES: [&str; 3] = ["X", "Y", "Z"];

/// The wall-thickness rule of the cooling channels, as the report and the messages say it.
pub(super) const COOLING_WALL_RULE: &str = "at least one channel diameter of steel between a cooling channel and the cavity, the sprue, the runner, a gate or another channel, and one and a half diameters from its axis to the side of the block";

/// Where across the channels another cut is, near the level of one half's channels: the span it
/// takes across (the box round the part of it within one radius and one diameter of the level).
fn span_across(
    shape: &Shape,
    block: &sf_kernel::BBox,
    pk: usize,
    wk: usize,
    lo: f64,
    hi: f64,
) -> Option<(f64, f64)> {
    let bb = shape.bounding_box().ok()??;
    if bb.max[pk] < lo || bb.min[pk] > hi {
        return None;
    }
    let mut min = block.min;
    let mut max = block.max;
    // a little wider than the block, so a cut that leaves it is still seen whole
    for k in 0..3 {
        let grow = 1.0 + 0.01 * (block.max[k] - block.min[k]);
        min[k] -= grow;
        max[k] += grow;
    }
    min[pk] = lo;
    max[pk] = hi;
    let slab = sf_kernel::box_shape(
        max[0] - min[0],
        max[1] - min[1],
        max[2] - min[2],
        min,
        false,
    )
    .ok()?;
    match sf_kernel::combine(shape, &slab, BoolOp::Intersect) {
        Ok(cut) => {
            if volume(&cut).abs() < 1e-12 {
                return None;
            }
            let b = cut.bounding_box().ok()??;
            Some((b.min[wk], b.max[wk]))
        }
        // the kernel could not tell: the whole cut, to be safe
        Err(_) => Some((bb.min[wk], bb.max[wk])),
    }
}

/// Cooling channels: straight drilled channels through the block, `cooling_count` in each half,
/// level with the impression and `cooling_offset` clear of it (the wall of the channel that far
/// from the highest and lowest point of the impression along the pull), `cooling_diameter` across,
/// running along the world axis `cooling_axis` and spread over the width of the impression across
/// it. With `cooling_link` they are joined in a serpentine: each channel stops short of the face by
/// one and a half diameters and is linked to the next across the width with a cross drill, the
/// first and last open to the faces. A channel that would come closer than one diameter to one of
/// the other cuts (`avoid`: the sprue, the runner and its branches, the gates) is moved sideways to
/// the nearest place clear of it, keeping one and a half diameters from its axis to the side of
/// the block and two diameters between the axes of neighbours; if there is no such place it is
/// refused with how far it would have to move. Needs the pull along a world axis.
#[allow(clippy::too_many_arguments)]
pub(super) fn cooling(
    name: &str,
    f: &Fields,
    ctx: &BuildContext,
    pull: V3,
    block: &sf_kernel::BBox,
    imp: &sf_kernel::BBox,
    plane_level: f64,
    avoid: &[(String, Shape)],
) -> Built<Option<Cooling>> {
    let d = ctx.evaluate(
        &text(f, "cooling_diameter", "0"),
        &format!("{name} cooling diameter"),
    )?;
    if d.is_nan() || d < 0.0 {
        return fail(format!("{name}: the cooling diameter cannot be negative"));
    }
    if d == 0.0 {
        return Ok(None);
    }
    let r = d / 2.0;
    let offset = ctx.evaluate(
        &text(f, "cooling_offset", "8"),
        &format!("{name} cooling offset"),
    )?;
    if offset.is_nan() || offset <= 0.0 {
        return fail(format!(
            "{name}: the cooling offset (the wall of a channel from the cavity) must be above zero"
        ));
    }
    let count = ctx
        .evaluate(
            &text(f, "cooling_count", "2"),
            &format!("{name} cooling count"),
        )?
        .round();
    if !(1.0..=24.0).contains(&count) {
        return fail(format!("{name}: the number of cooling channels is 1 to 24"));
    }
    let pk = (0..3)
        .find(|&k| pull[k].abs() > 1.0 - 1e-9)
        .ok_or_else(|| {
            FeatureError(format!(
                "{name}: cooling channels need a parting plane square to X, Y or Z"
            ))
        })?;
    let axis_name = text(f, "cooling_axis", "");
    let ak = if axis_name.is_empty() || axis_name == "auto" {
        (pk + 1) % 3
    } else {
        match axis_name.as_str() {
            "x" => 0,
            "y" => 1,
            "z" => 2,
            other => {
                return fail(format!(
                    "{name}: unknown cooling axis `{other}`; use x, y or z"
                ));
            }
        }
    };
    if ak == pk {
        return fail(format!(
            "{name}: the cooling channels cannot run along the pull; choose one of the two other axes"
        ));
    }
    let wk = 3 - pk - ak; // across the channels
    let sign = pull[pk].signum();
    let sides = text(f, "cooling_sides", "both");
    // the extent of the impression and of the block along the pull, measured with the pull as +
    let along = |b: &sf_kernel::BBox| -> (f64, f64) {
        let (a, c) = (b.min[pk] * sign, b.max[pk] * sign);
        (a.min(c), a.max(c))
    };
    let (imp_lo, imp_hi) = along(imp);
    let (blk_lo, blk_hi) = along(block);
    let plane = plane_level * sign;
    let mut heights = Vec::new();
    if sides != "core" {
        heights.push(("cavity", imp_hi.max(plane) + offset + r));
    }
    if sides != "cavity" {
        heights.push(("core", imp_lo.min(plane) - offset - r));
    }
    if !["both", "cavity", "core"].contains(&sides.as_str()) {
        return fail(format!(
            "{name}: unknown cooling sides `{sides}`; use both, cavity or core"
        ));
    }
    for &(_, h) in &heights {
        if h + r > blk_hi - 1e-6 || h - r < blk_lo + 1e-6 {
            return fail(format!(
                "{name}: a cooling channel {d} across, {offset} from the cavity, does not fit in the block; make the margin at least {:.3} or the offset smaller",
                offset + d + 1.0
            ));
        }
    }
    let (w_lo, w_hi) = (imp.min[wk], imp.max[wk]);
    let spacing = (w_hi - w_lo) / count;
    if count > 1.0 && spacing < 2.0 * d + 1e-6 {
        return fail(format!(
            "{name}: {count} cooling channels {d} across do not fit the {:.3} wide impression with a wall between; use fewer or a smaller diameter",
            w_hi - w_lo
        ));
    }
    let (a_lo, a_hi) = (block.min[ak], block.max[ak]);
    let unit_axis = |k: usize, s: f64| -> V3 {
        let mut v = [0.0; 3];
        v[k] = s;
        v
    };
    let point = |a: f64, w: f64, h: f64| -> V3 {
        let mut v = [0.0; 3];
        v[ak] = a;
        v[wk] = w;
        v[pk] = h * sign;
        v
    };
    let link = crate::fields::flag(f, "cooling_link", false);
    let inset = 1.5 * d;
    let mut out = Cooling {
        tools: Vec::new(),
        labels: Vec::new(),
        nominal: 0.0,
        channels: Vec::new(),
        moved: Vec::new(),
        diameter: d,
        axis: ak,
        across: wk,
    };
    let area = std::f64::consts::PI * r * r;
    let cyl = |from: V3, k: usize, len: f64| -> Built<Shape> {
        Ok(sf_kernel::cylinder(r, len, from, unit_axis(k, 1.0))?)
    };
    let tol = 1e-9 * (block.max[wk] - block.min[wk]).max(1.0);
    let (band_lo, band_hi) = (block.min[wk] + inset, block.max[wk] - inset);
    let axis_name = AXES[wk];
    for &(half, h) in &heights {
        let planned: Vec<f64> = (0..count as usize)
            .map(|i| w_lo + spacing * (i as f64 + 0.5))
            .collect();
        // the spans across that each other cut takes near this level, grown by a radius and a
        // wall: a channel's axis must not be inside one
        let (lv0, lv1) = ((h - r - d) * sign, (h + r + d) * sign);
        let (lv0, lv1) = (lv0.min(lv1), lv0.max(lv1));
        let keep_out: Vec<(f64, f64, &str)> = avoid
            .iter()
            .filter_map(|(what, s)| {
                span_across(s, block, pk, wk, lv0, lv1)
                    .map(|(a, b)| (a - r - d, b + r + d, what.as_str()))
            })
            .collect();
        let inside = |c: f64| -> Vec<&str> {
            keep_out
                .iter()
                .filter(|(a, b, _)| c > a + tol && c < b - tol)
                .map(|(_, _, w)| *w)
                .collect()
        };
        let mut centres = planned.clone();
        for i in 0..centres.len() {
            let c = centres[i];
            let hit = inside(c);
            if hit.is_empty() {
                continue;
            }
            // the nearest place clear of every cut, inside the block and clear of the neighbours
            let lo = if i > 0 {
                band_lo.max(centres[i - 1] + 2.0 * d)
            } else {
                band_lo
            };
            let hi = if i + 1 < centres.len() {
                band_hi.min(planned[i + 1] - 2.0 * d)
            } else {
                band_hi
            };
            let mut places = vec![lo, hi];
            for &(a, b, _) in &keep_out {
                places.push(a);
                places.push(b);
            }
            let best = places
                .into_iter()
                .filter(|&p| p >= lo - tol && p <= hi + tol && inside(p).is_empty())
                .min_by(|a, b| (a - c).abs().total_cmp(&(b - c).abs()).then(a.total_cmp(b)));
            let mut names: Vec<&str> = hit.clone();
            names.dedup();
            let what = names.join(", ");
            let Some(best) = best else {
                // how far it would have to go either way, past every cut it runs into
                let (mut down, mut up) = (c, c);
                loop {
                    let (d0, u0) = (down, up);
                    for &(a, b, _) in &keep_out {
                        if a < up + tol && b > down - tol {
                            down = down.min(a);
                            up = up.max(b);
                        }
                    }
                    if d0 == down && u0 == up {
                        break;
                    }
                }
                return fail(format!(
                    "{name}: cooling channel {} in the {half} half would cut into {what} (one channel diameter of steel, {d} mm, is kept round them): it must move {:.3} mm in -{axis_name} (to {:.3}) or {:.3} mm in +{axis_name} (to {:.3}), but there is room only from {:.3} to {:.3} (one and a half diameters from the side of the block, two diameters between channels); use fewer or smaller channels, more margin, or move the cut",
                    i + 1,
                    c - down,
                    down,
                    up - c,
                    up,
                    lo,
                    hi
                ));
            };
            centres[i] = best;
            out.moved.push(json!({
                "half": half, "channel": i + 1, "axis": axis_name,
                "from": c, "to": best, "by": best - c, "avoids": names,
            }));
        }
        let channel = |out: &mut Cooling, i: usize, w: f64| {
            out.channels.push(Channel {
                half,
                number: i + 1,
                at: w,
                planned: planned[i],
                level: h * sign,
                tool: out.tools.len(),
            });
            out.labels
                .push(format!("cooling channel {} in the {half} half", i + 1));
        };
        if !link {
            for (i, &w) in centres.iter().enumerate() {
                let len = a_hi - a_lo;
                channel(&mut out, i, w);
                out.tools.push(cyl(point(a_lo, w, h), ak, len)?);
                out.nominal += area * len;
            }
            continue;
        }
        if a_hi - a_lo < 2.0 * inset + d {
            return fail(format!(
                "{name}: the block is too short along {} for linked cooling channels",
                AXES[ak]
            ));
        }
        let (lo_link, hi_link) = (a_lo + inset, a_hi - inset);
        let mut start = vec![a_lo; centres.len()];
        let mut end = vec![a_hi; centres.len()];
        for j in 0..centres.len() - 1 {
            let at = if j % 2 == 0 { hi_link } else { lo_link };
            // a cross drill between the axes of the two channels, ending on them
            let gap = centres[j + 1] - centres[j];
            out.tools.push(cyl(point(at, centres[j], h), wk, gap)?);
            out.labels.push(format!(
                "the cross drill between cooling channels {} and {} in the {half} half",
                j + 1,
                j + 2
            ));
            // two quarters of the crossing of two equal cylinders are in both
            out.nominal += area * gap - 2.0 * 4.0 / 3.0 * r.powi(3);
            if j % 2 == 0 {
                end[j] = hi_link;
                end[j + 1] = hi_link;
            } else {
                start[j] = lo_link;
                start[j + 1] = lo_link;
            }
        }
        for (i, &w) in centres.iter().enumerate() {
            let len = end[i] - start[i];
            channel(&mut out, i, w);
            out.tools.push(cyl(point(start[i], w, h), ak, len)?);
            out.nominal += area * len;
        }
    }
    // a last check with the real distances (a cross drill is not moved, and the spans above are
    // boxes): every drill one diameter clear of every other cut
    for (tool, label) in out.tools.iter().zip(&out.labels) {
        for (what, s) in avoid {
            if let Ok(gap) = sf_kernel::distance_between(tool, s)
                && gap < d - 1e-6 * d.max(1.0)
            {
                return fail(format!(
                    "{name}: {label} comes {gap:.3} mm from {what}, less than one channel diameter ({d} mm) of steel; move the cut, or change the cooling channels"
                ));
            }
        }
    }
    Ok(Some(out))
}

/// The point of a pick list of three numbers.
pub(super) fn point3(f: &Fields, key: &str, ctx: &BuildContext, what: &str) -> Built<Option<V3>> {
    match f.get(key).and_then(Value::as_array) {
        Some(a) if a.len() == 3 => {
            let mut v = [0.0; 3];
            for (k, item) in a.iter().enumerate() {
                v[k] = ctx.evaluate(&sf_core::params::py_str(item), what)?;
            }
            Ok(Some(v))
        }
        _ => Ok(None),
    }
}
