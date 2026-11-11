//! Rib: a web of material made from an open profile. The profile is drawn in a sketch (a line or
//! a chain of curves, not closed); it is given a thickness at right angles to the sketch plane and
//! its ends are carried on, in the plane, until they meet the body.

use sf_kernel::{BoolOp, Shape};

use super::Header;
use crate::context::{BuildContext, Operation};
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, int, text};

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let n = dot(v, v).sqrt();
    (n > 1e-9).then(|| v.map(|c| c / n))
}

/// The two ends of an open chain of edges: the points met by one edge only.
fn chain_ends(edges: &[Shape]) -> Option<([f64; 3], [f64; 3])> {
    let mut seen: Vec<([f64; 3], usize)> = Vec::new();
    for e in edges {
        for v in e.vertices().ok()? {
            let p = v.centre().ok()?;
            match seen
                .iter_mut()
                .find(|(q, _)| (0..3).all(|k| (q[k] - p[k]).abs() < 1e-6))
            {
                Some(entry) => entry.1 += 1,
                None => seen.push((p, 1)),
            }
        }
    }
    let ends: Vec<[f64; 3]> = seen
        .into_iter()
        .filter(|(_, n)| *n == 1)
        .map(|(p, _)| p)
        .collect();
    (ends.len() == 2).then(|| (ends[0], ends[1]))
}

/// The farthest a shape reaches along a direction, from its box.
fn reach_along(s: &Shape, dir: [f64; 3]) -> f64 {
    let Ok(Some(b)) = s.bounding_box() else {
        return 0.0;
    };
    let mut far = f64::NEG_INFINITY;
    for x in [b.min[0], b.max[0]] {
        for y in [b.min[1], b.max[1]] {
            for z in [b.min[2], b.max[2]] {
                far = far.max(dot([x, y, z], dir));
            }
        }
    }
    far
}

/// The slab: the curtain the profile sweeps when carried `reach` along `dir`, given its thickness
/// from `lo` to `hi` along the sketch normal.
fn slab(
    name: &str,
    edges: &[Shape],
    dir: [f64; 3],
    reach: f64,
    normal: [f64; 3],
    lo: f64,
    hi: f64,
) -> Built<Shape> {
    let mut solids = Vec::new();
    for e in edges {
        let curtain = sf_kernel::extrude(e, dir, reach)?;
        let low = sf_kernel::translate(&curtain, normal.map(|c| c * lo))?;
        solids.push(sf_kernel::extrude(&low, normal, hi - lo)?);
    }
    let refs: Vec<&Shape> = solids.iter().collect();
    sf_kernel::fuse_all(&refs)
        .ok_or_else(|| FeatureError(format!("{name}: the profile made nothing")))
}

/// The part of the slab that fills the gap between the profile and the body: the pieces of the
/// slab left outside the body that touch both the profile and the body and stop against the body
/// instead of running on into the air. The slab is first cut to the box of the body, grown by
/// `margin` so that a web which stands a little out of the body keeps its whole thickness.
/// `None` when this direction does not work.
fn filling(
    slab: &Shape,
    body: &Shape,
    wire: &Shape,
    dir: [f64; 3],
    margin: f64,
) -> Option<Vec<Shape>> {
    let bb = body.bounding_box().ok()??;
    let grown = [0, 1, 2].map(|k| bb.max[k] - bb.min[k] + 2.0 * margin);
    let origin = bb.min.map(|c| c - margin);
    let window = sf_kernel::box_shape(grown[0], grown[1], grown[2], origin, false).ok()?;
    let inside = sf_kernel::combine(slab, &window, BoolOp::Intersect).ok()?;
    let outside = sf_kernel::combine(&inside, body, BoolOp::Cut).ok()?;
    let body_end = reach_along(body, dir);
    let mut keep = Vec::new();
    for piece in outside.solids().ok()? {
        if piece.properties().ok()?.volume < 1e-9 {
            continue;
        }
        if !sf_kernel::shapes_touch(&piece, wire, 1e-6) {
            continue;
        }
        if reach_along(&piece, dir) > body_end + 0.5 * margin {
            // runs on into the air past the body without meeting it
            return None;
        }
        keep.push(piece);
    }
    if keep.is_empty() || !keep.iter().all(|p| sf_kernel::shapes_touch(p, body, 1e-6)) {
        return None;
    }
    Some(keep)
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let id = int(f, "sketch_id", 0);
    let Some(sketch) = ctx.sketches.get(&id) else {
        return fail(format!(
            "{name}: its profile sketch is missing - pick an open profile"
        ));
    };
    let plane = sketch.plane.clone();
    let wire =
        sf_profile::sketch_path_wire(sketch).map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let edges = sf_kernel::wire_edges(&wire);
    let Some((a, b)) = chain_ends(&edges) else {
        return fail(format!(
            "{name}: the profile must be an open chain of curves (a line, or lines and arcs that join end to end) - a closed loop has no ends to carry on"
        ));
    };
    let normal = unit(plane.normal)
        .ok_or_else(|| FeatureError(format!("{name}: the sketch plane has no direction")))?;
    let chord = unit([b[0] - a[0], b[1] - a[1], b[2] - a[2]]).ok_or_else(|| {
        FeatureError(format!(
            "{name}: the two ends of the profile are at one point"
        ))
    })?;
    // in the sketch plane, at right angles to the line between the ends
    let side = cross(normal, chord);

    let thickness = ctx.evaluate(&text(f, "thickness", "2"), &format!("{name} thickness"))?;
    if thickness <= 0.0 {
        return fail(format!("{name}: the thickness must be positive"));
    }
    let (lo, hi) = match text(f, "placement", "symmetric").as_str() {
        "symmetric" => (-thickness / 2.0, thickness / 2.0),
        "normal" => (0.0, thickness),
        "reverse" => (-thickness, 0.0),
        other => {
            return fail(format!(
                "{name}: unknown placement `{other}`; use symmetric, normal or reverse"
            ));
        }
    };
    let direction = text(f, "direction", "auto");
    let dirs: Vec<f64> = match direction.as_str() {
        "auto" => vec![1.0, -1.0],
        "forward" => vec![1.0],
        "backward" => vec![-1.0],
        other => {
            return fail(format!(
                "{name}: unknown direction `{other}`; use auto, forward or backward"
            ));
        }
    };
    let extent = text(f, "extent", "to_body");
    let body = ctx.shape();

    let tool = match extent.as_str() {
        "distance" => {
            let d = ctx.evaluate(&text(f, "distance", "10"), &format!("{name} distance"))?;
            if d <= 0.0 {
                return fail(format!("{name}: the distance must be positive"));
            }
            let s = dirs[0];
            slab(name, &edges, side.map(|c| c * s), d, normal, lo, hi)?
        }
        "to_body" => {
            let Some(body) = body else {
                return fail(format!("{name}: a rib needs a body to grow from"));
            };
            let diag = body.bounding_box()?.map_or(10.0, |bb| {
                (0..3)
                    .map(|k| (bb.max[k] - bb.min[k]).powi(2))
                    .sum::<f64>()
                    .sqrt()
            });
            let reach = 2.0 * diag + 20.0 + dot(sub(a, plane.origin), side).abs();
            // an end drawn on the body is carried on into it, so the web meets a curved face
            // across its whole thickness (see `end_extensions`)
            let mut swept = edges.clone();
            swept.extend(end_extensions(&edges, &body, [a, b], thickness, diag)?);
            let mut best: Option<(f64, Shape)> = None;
            for s in dirs {
                let d = side.map(|c| c * s);
                let candidate = slab(name, &swept, d, reach, normal, lo, hi)?;
                if let Some(parts) = filling(&candidate, &body, &wire, d, thickness + 1.0) {
                    let refs: Vec<&Shape> = parts.iter().collect();
                    if let Some(fused) = sf_kernel::fuse_all(&refs) {
                        let v = fused.properties()?.volume;
                        if best.as_ref().is_none_or(|(bv, _)| v < *bv) {
                            best = Some((v, fused));
                        }
                    }
                }
            }
            match best {
                Some((_, t)) => t,
                None => {
                    return fail(format!(
                        "{name}: the ends of the profile do not meet the body in that direction - draw the profile so both ends lie over the body and the web does not stand out past its edge, or try the other direction or a distance"
                    ));
                }
            }
        }
        other => {
            return fail(format!(
                "{name}: unknown extent `{other}`; use to_body or distance"
            ));
        }
    };
    ctx.apply(tool, Operation::Join, head.id, "", "")
}

/// Straight pieces that carry the profile on past each end that lies on the body and runs into
/// it, `thickness` long, along the profile's direction at that end.
///
/// An end is drawn on the body in the sketch plane only. When the face it meets curves away from
/// the plane across the web's thickness (a hub: a cylinder the web stands against side on), the
/// end alone leaves a gap between the web's end and the face that is zero wide in the plane and
/// grows towards the web's sides: a sliver face with a point of zero width, which no mesh can
/// fill with well-shaped elements. Carried on into the body, the web meets the face along a clean
/// curve; the part of the piece inside the body is taken off with the rest of the slab. An end
/// in the air, or one that would run out of the body (an end on an edge, the profile leaving
/// over it), is not carried on.
fn end_extensions(
    edges: &[Shape],
    body: &Shape,
    ends: [[f64; 3]; 2],
    thickness: f64,
    diag: f64,
) -> Result<Vec<Shape>, FeatureError> {
    let tol = 1e-6 * diag.max(1.0);
    let mut out = Vec::new();
    for end in ends {
        if body.distance_to(end).map_or(true, |d| d > tol) {
            continue;
        }
        let Some(dir) = end_direction(edges, end) else {
            continue;
        };
        // a point a little beyond the end must be inside the body
        let probe = [0, 1, 2].map(|k| end[k] + dir[k] * 0.1 * thickness);
        if !inside(body, probe, tol) {
            continue;
        }
        let to = [0, 1, 2].map(|k| end[k] + dir[k] * thickness);
        out.push(sf_kernel::line_edge(end, to)?);
    }
    Ok(out)
}

/// Whether `p` is inside the solid `body` (not within `tol` of its boundary): a small cube around
/// it, half as wide as its distance to the boundary, is kept by the intersection with the body.
fn inside(body: &Shape, p: [f64; 3], tol: f64) -> bool {
    let Ok(d) = body.distance_to(p) else {
        return false;
    };
    if d <= tol {
        return false;
    }
    let side = 0.5 * d;
    let corner = p.map(|c| c - 0.5 * side);
    let Ok(cube) = sf_kernel::box_shape(side, side, side, corner, false) else {
        return false;
    };
    sf_kernel::combine(&cube, body, BoolOp::Intersect)
        .and_then(|s| s.properties())
        .is_ok_and(|q| q.volume > 0.5 * side * side * side)
}

/// The direction the profile leaves along at `end` (outwards), from the samples of the edge that
/// ends there.
fn end_direction(edges: &[Shape], end: [f64; 3]) -> Option<[f64; 3]> {
    let close = |p: [f64; 3]| (0..3).all(|k| (p[k] - end[k]).abs() < 1e-6);
    for e in edges {
        let g = e.edge_geometry_within(1e-3).ok()?;
        // a straight edge may come without samples: its two ends are enough
        let s = if g.samples.len() >= 2 {
            g.samples
        } else {
            vec![g.first, g.last]
        };
        let inner = if close(s[s.len() - 1]) {
            s[s.len() - 2]
        } else if close(s[0]) {
            s[1]
        } else {
            continue;
        };
        return unit(sub(end, inner));
    }
    None
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
