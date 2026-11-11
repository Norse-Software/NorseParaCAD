//! Edges and wires from the curves of a sketch.

use sf_kernel::{KernelError, Shape};
use sf_sketch::Sketch;

/// One sketch curve as an edge in space, or `None` when it has no length (a line
/// from a point to itself, a circle with no radius, an arc that goes nowhere, a
/// spline with fewer than two points) or refers to points that are not there.
pub fn sketch_edge(sketch: &Sketch, id: u64) -> Option<Shape> {
    let e = sketch.entities.get(&id)?;
    let plane = &sketch.plane;
    let point = |i: usize| sketch.points.get(e.points.get(i)?);
    match e.kind.as_str() {
        "line" => {
            let (a, b) = (point(0)?, point(1)?);
            if (b.x - a.x).hypot(b.y - a.y) < 1e-9 {
                return None;
            }
            sf_kernel::line_edge(plane.to_3d(a.x, a.y), plane.to_3d(b.x, b.y)).ok()
        }
        "circle" | "arc" => {
            if e.radius < 1e-9 {
                return None;
            }
            let c = point(0)?;
            let centre = plane.to_3d(c.x, c.y);
            if e.kind == "circle" {
                sf_kernel::circle_edge(centre, plane.normal, plane.xdir, e.radius).ok()
            } else {
                let (a0, a1) = sketch.arc_angles(id)?;
                if (a1 - a0).abs() < 1e-9 {
                    return None;
                }
                sf_kernel::arc_edge_angles(centre, plane.normal, plane.xdir, e.radius, a0, a1).ok()
            }
        }
        "ellipse" | "elliptic_arc" => {
            let (c, a, b, rot) = sketch.ellipse_frame(id)?;
            if a < 1e-9 || b < 1e-9 {
                return None;
            }
            let arc = if e.kind == "elliptic_arc" {
                let (t0, t1) = sketch.elliptic_angles(id)?;
                if (t1 - t0).abs() < 1e-9 {
                    return None;
                }
                Some((t0, t1))
            } else {
                None
            };
            // the kernel wants the major axis first: when the stored "minor"
            // one is the longer, turn the frame a quarter and shift the angles
            let (xdir, major, minor, arc) = if b > a {
                let q = std::f64::consts::FRAC_PI_2;
                let xd = [-rot.sin(), rot.cos()];
                let ax = plane.xdir;
                let ay = plane.ydir();
                (
                    [
                        ax[0] * xd[0] + ay[0] * xd[1],
                        ax[1] * xd[0] + ay[1] * xd[1],
                        ax[2] * xd[0] + ay[2] * xd[1],
                    ],
                    b,
                    a,
                    arc.map(|(t0, t1)| (t0 - q, t1 - q)),
                )
            } else {
                let (ax, ay) = (plane.xdir, plane.ydir());
                (
                    [
                        ax[0] * rot.cos() + ay[0] * rot.sin(),
                        ax[1] * rot.cos() + ay[1] * rot.sin(),
                        ax[2] * rot.cos() + ay[2] * rot.sin(),
                    ],
                    a,
                    b,
                    arc,
                )
            };
            sf_kernel::ellipse_edge(
                plane.to_3d(c[0], c[1]),
                plane.normal,
                xdir,
                major,
                minor,
                arc,
            )
            .ok()
        }
        "parabola" | "hyperbola" => {
            // exact: a piece of a conic is a quadratic rational Bezier curve
            let (frame, (v0, v1)) = (sketch.conic_frame(id)?, sketch.conic_range(id)?);
            if (v1 - v0).abs() < 1e-9 {
                return None;
            }
            let (poles, w) = frame.bezier(v0, v1);
            let poles: Vec<[f64; 3]> = poles.iter().map(|p| plane.to_3d(p[0], p[1])).collect();
            sf_kernel::rational_bezier_edge(&poles, &[1.0, w, 1.0]).ok()
        }
        "spline" => {
            let pts: Vec<[f64; 3]> = e
                .points
                .iter()
                .map(|p| sketch.points.get(p).map(|p| plane.to_3d(p.x, p.y)))
                .collect::<Option<_>>()?;
            if pts.len() < 2 {
                return None;
            }
            sf_kernel::spline_edge(&pts).ok()
        }
        _ => None,
    }
}

/// The edges of a chain of entities, or `None` if any of them has none.
fn chain_wire(sketch: &Sketch, chain: &[u64]) -> Option<Shape> {
    let edges: Vec<Shape> = chain
        .iter()
        .map(|&id| sketch_edge(sketch, id))
        .collect::<Option<_>>()?;
    let refs: Vec<&Shape> = edges.iter().collect();
    sf_kernel::wire_of(&refs).ok()
}

/// Closed wires built from the drawn (not construction) geometry.
pub fn sketch_wires(sketch: &Sketch) -> Vec<Shape> {
    sketch
        .chains()
        .0
        .iter()
        .filter_map(|l| chain_wire(sketch, l))
        .collect()
}

/// The longest chain of curves in a sketch as a wire: a sweep path. A closed
/// loop is accepted too, so a sweep can follow a whole profile.
pub fn sketch_path_wire(sketch: &Sketch) -> Result<Shape, KernelError> {
    let (loops, open) = sketch.chains();
    let mut candidates: Vec<Vec<u64>> = open.into_iter().chain(loops).collect();
    // the longest first; equal lengths keep their order
    candidates.sort_by_key(|c| std::cmp::Reverse(c.len()));
    candidates
        .iter()
        .find_map(|chain| chain_wire(sketch, chain))
        .ok_or_else(|| KernelError(format!("sketch '{}' has no usable path curve", sketch.name)))
}

/// The longest chain of curves of a sketch in space as a wire: the path of a sweep. Lines are
/// straight edges, arcs are arcs of circles through their three points, splines smooth curves.
pub fn space_path_wire(sketch: &sf_sketch::SpaceSketch) -> Result<Shape, KernelError> {
    let none = || {
        KernelError(format!(
            "3D sketch '{}' has no curve to follow",
            sketch.name
        ))
    };
    let chain = sketch.chains().into_iter().next().ok_or_else(none)?;
    let mut edges = Vec::new();
    for (id, _) in &chain {
        let e = &sketch.entities[id];
        let pts: Vec<[f64; 3]> = e.points.iter().filter_map(|p| sketch.at(*p)).collect();
        let edge = match (e.kind.as_str(), pts.as_slice()) {
            ("line", [a, b]) => sf_kernel::line_edge(*a, *b)?,
            ("arc", [a, m, b]) if sf_sketch::space::circle_through(*a, *m, *b).is_some() => {
                sf_kernel::arc_edge(*a, *m, *b)?
            }
            ("arc", [a, _, b]) => sf_kernel::line_edge(*a, *b)?,
            ("spline", p) if p.len() >= 2 => sf_kernel::spline_edge(p)?,
            _ => continue,
        };
        edges.push(edge);
    }
    if edges.is_empty() {
        return Err(none());
    }
    let refs: Vec<&Shape> = edges.iter().collect();
    sf_kernel::wire_of(&refs)
}
