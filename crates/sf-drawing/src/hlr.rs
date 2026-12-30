//! Turning a solid into the lines a drawing is made of.
//!
//! One job: look at a shape from a direction and come back with 2D polylines, each labelled with
//! what sort of edge it came from. Nothing here knows about sheets, scales or paper: a
//! projection is in model millimetres, centred on the geometry, and whoever places it decides
//! where on the page it lands.

use sf_kernel::{LineKind, Shape};

use crate::projection::{CUT, HIDDEN, OUTLINE, Polyline, Projection, SMOOTH, VISIBLE};

/// The standard views, as the direction you look *along* and which way is up on the paper.
/// Front looks down -Y with Z up, which is the convention every drawing in an office uses.
pub const ORIENTATIONS: [(&str, [f64; 3], [f64; 3]); 7] = [
    ("front", [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
    ("back", [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]),
    ("left", [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
    ("right", [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
    ("top", [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
    ("bottom", [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
    ("iso", [-1.0, 1.0, -1.0], [0.0, 0.0, 1.0]),
];

/// The direction and up of a standard view, by name.
pub fn orientation(name: &str) -> Option<([f64; 3], [f64; 3])> {
    ORIENTATIONS
        .iter()
        .find(|(n, _, _)| *n == name)
        .map(|(_, d, u)| (*d, *u))
}

pub type V3 = [f64; 3];

pub fn unit(v: V3) -> V3 {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if n < 1e-12 {
        return [0.0, 0.0, 1.0];
    }
    [v[0] / n, v[1] / n, v[2] / n]
}

pub(crate) fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The frame a projection is taken in: `out` points out of the paper towards the viewer, `x`
/// across the page to the right and `y` up it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub out: V3,
    pub x: V3,
    pub y: V3,
    /// The right-hand side direction as asked for, before it was made square to `out`.
    pub(crate) side: V3,
}

/// `direction` is the way the *viewer* faces, so a front view looks along +Y at a model whose
/// front is -Y. An up vector parallel to the view direction says nothing; something that is not
/// takes its place, so the frame is still well defined.
pub fn camera(direction: V3, up: V3) -> Camera {
    let look = unit(direction);
    let out = [-look[0], -look[1], -look[2]];
    let mut upward = unit(up);
    if dot(out, upward).abs() > 0.999 {
        upward = if out[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [0.0, 1.0, 0.0]
        };
    }
    let side = unit(cross(upward, out));
    // the frame the kernel builds from them: x made square to out, y = out x x
    let d = dot(side, out);
    let x = unit([
        side[0] - d * out[0],
        side[1] - d * out[1],
        side[2] - d * out[2],
    ]);
    Camera {
        out,
        x,
        y: cross(out, x),
        side,
    }
}

/// Where a model point lands on the paper, in the same space a projection's lines are in:
/// `centre` is what the projection was centred by.
pub fn to_paper(point: V3, frame: &Camera, centre: (f64, f64)) -> (f64, f64) {
    (
        dot(point, frame.x) - centre.0,
        dot(point, frame.y) - centre.1,
    )
}

/// The faces of a cut solid that lie in the cutting plane: the faces the knife made, which a
/// section hatches.
pub fn cut_faces(shape: &Shape, point: V3, normal: V3, tolerance: f64) -> Vec<Shape> {
    let n = unit(normal);
    let Ok(faces) = shape.faces() else {
        return vec![];
    };
    faces
        .into_iter()
        .filter(|face| {
            let Ok(Some(plane)) = face.face_plane() else {
                return false;
            };
            if (dot(plane.normal, n).abs() - 1.0).abs() > 1e-3 {
                return false;
            }
            let Ok(centre) = face.centre() else {
                return false;
            };
            let offset = dot(
                [
                    centre[0] - point[0],
                    centre[1] - point[1],
                    centre[2] - point[2],
                ],
                n,
            );
            offset.abs() <= tolerance.max(1e-4)
        })
        .collect()
}

/// The part of `shape` behind the plane through `point`. `None` when the plane misses it.
pub fn cut_behind(shape: &Shape, point: V3, normal: V3) -> Option<Shape> {
    let b = shape.bounding_box().ok()??;
    let span = (b.max[0] - b.min[0])
        .max(b.max[1] - b.min[1])
        .max(b.max[2] - b.min[2])
        .max(1.0);
    sf_kernel::behind_plane(shape, point, unit(normal), span * 3.0).ok()
}

fn loops_of(face: &Shape, frame: &Camera, refine: bool) -> Vec<Vec<(f64, f64)>> {
    let Ok(wires) = sf_kernel::wire_loops(face, refine) else {
        return vec![];
    };
    wires
        .into_iter()
        .filter_map(|wire| {
            let mut points: Vec<(f64, f64)> = Vec::new();
            for p in wire {
                let here = to_paper(p, frame, (0.0, 0.0));
                if points
                    .last()
                    .is_none_or(|l| (l.0 - here.0).hypot(l.1 - here.1) > 1e-9)
                {
                    points.push(here);
                }
            }
            (points.len() >= 3).then_some(points)
        })
        .collect()
}

/// Flatten a shape into drawing lines, seen from `direction`. The result is centred on the
/// projected geometry rather than on the model's origin, so a view lands where it is put.
/// `hatch` is the faces a section cut through: their outlines come with it as `cut` lines.
pub fn project(
    shape: Option<&Shape>,
    direction: V3,
    up: V3,
    hidden: bool,
    tangents: bool,
    hatch: &[Shape],
) -> Projection {
    project_with(shape, direction, up, hidden, tangents, hatch, true)
}

/// As `project`, with a choice about smooth splines: the old program drew one as a straight
/// chord between its ends (`refine` off); here it keeps its shape (`refine` on).
pub fn project_with(
    shape: Option<&Shape>,
    direction: V3,
    up: V3,
    hidden: bool,
    tangents: bool,
    hatch: &[Shape],
    refine: bool,
) -> Projection {
    let faces: Vec<(usize, &Shape)> = hatch.iter().map(|f| (0, f)).collect();
    let mut p = projected(shape, direction, up, hidden, tangents, &faces, refine);
    // (one body: there is nobody to tell the cut lines apart for)
    p.cut_of.clear();
    p
}

/// As `project`, with each cut face told which part it belongs to: the number comes back in
/// `cut_of`, one for each `cut` line.
pub fn project_parts(
    shape: &Shape,
    direction: V3,
    up: V3,
    hidden: bool,
    tangents: bool,
    hatch: &[(usize, Shape)],
) -> Projection {
    let faces: Vec<(usize, &Shape)> = hatch.iter().map(|(n, f)| (*n, f)).collect();
    projected(Some(shape), direction, up, hidden, tangents, &faces, true)
}

fn projected(
    shape: Option<&Shape>,
    direction: V3,
    up: V3,
    hidden: bool,
    tangents: bool,
    hatch: &[(usize, &Shape)],
    refine: bool,
) -> Projection {
    let fail = |m: &str| Projection {
        error: m.to_owned(),
        ..Projection::default()
    };
    let Some(shape) = shape else {
        return fail("there is no geometry to draw");
    };
    let frame = camera(direction, up);
    let found =
        match sf_kernel::project_lines(shape, frame.out, frame.side, hidden, tangents, refine) {
            Ok(l) => l,
            Err(e) => return fail(&format!("could not project this shape: {e}")),
        };
    let mut lines: Vec<Polyline> = found
        .into_iter()
        .filter(|l| l.points.len() >= 2)
        .map(|l| Polyline {
            points: l.points.iter().map(|p| (p[0], p[1])).collect(),
            kind: match l.kind {
                LineKind::Visible => VISIBLE,
                LineKind::Outline => OUTLINE,
                LineKind::Smooth => SMOOTH,
                LineKind::Hidden => HIDDEN,
            }
            .to_owned(),
        })
        .collect();
    let mut cut_of = Vec::new();
    for (owner, face) in hatch {
        for wire in loops_of(face, &frame, refine) {
            cut_of.push(*owner);
            lines.push(Polyline {
                points: wire,
                kind: CUT.to_owned(),
            });
        }
    }
    if lines.is_empty() {
        return fail("nothing is visible from this direction");
    }
    let (mut x0, mut y0, mut x1, mut y1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for p in lines.iter().flat_map(|l| l.points.iter()) {
        x0 = x0.min(p.0);
        x1 = x1.max(p.0);
        y0 = y0.min(p.1);
        y1 = y1.max(p.1);
    }
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    for l in &mut lines {
        for p in &mut l.points {
            *p = (p.0 - cx, p.1 - cy);
        }
    }
    let (hw, hh) = ((x1 - x0) / 2.0, (y1 - y0) / 2.0);
    Projection {
        lines,
        bounds: (-hw, -hh, hw, hh),
        hatch: String::new(),
        centre: (cx, cy),
        error: String::new(),
        cut_of,
        ..Projection::default()
    }
}
