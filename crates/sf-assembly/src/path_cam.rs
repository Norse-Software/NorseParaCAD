//! The path and cam constraints (F13.8c).
//!
//! * `path`: a point of the second component (a vertex, the centre of a circular edge, or a point
//!   of an axis) is held on an edge of the first, at the place `offset` along it: 0 at its start,
//!   1 at its end, measured along its length. Driving the offset from 0 to 1 (assembly.drive)
//!   carries the point along the edge.
//! * `cam`: a planar cam. The first side is the cam's profile (an edge in a plane square to the
//!   axis the cam turns about: a circle or any curve), the second the follower (the centre of a
//!   roller, a tip, or an axis square to the cam's plane). The follower is held at `offset` (the
//!   roller's radius, 0 for a knife edge) from the profile, measured in the cam's plane, so as the
//!   cam turns (by its other constraints or its placement) the follower is pushed along whatever
//!   guides it. This is the geometric solve of the touch between roller and profile; the profile
//!   is followed exactly for a circle and as a fine polyline for any other curve.
//!
//! The edge's shape is kept with the constraint's first frame in the part's own coordinates
//! (`curve`): a line, an arc of a circle, or a polyline, made again from the edge whenever the part
//! is rebuilt.

use std::collections::HashMap;

use serde_json::{Value, json};
use sf_kernel::{EdgeKind, Shape};

use crate::model::{Frame, POINT};
use crate::placement::{M3, V3};
use crate::solver::ResolvedConstraint;

pub const PATH: &str = "path";
pub const CAM: &str = "cam";
/// The kind of the frame an edge followed as a curve gives.
pub const CURVE: &str = "curve";

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V3, k: f64) -> V3 {
    a.map(|c| c * k)
}
fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: V3) -> V3 {
    let n = norm(a);
    if n < 1e-15 { a } else { scale(a, 1.0 / n) }
}
fn apply(m: &M3, v: V3) -> V3 {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}
fn vec_of(v: &Value) -> Option<V3> {
    let a = v.as_array()?;
    Some([
        a.first()?.as_f64()?,
        a.get(1)?.as_f64()?,
        a.get(2)?.as_f64()?,
    ])
}

/// The shape of an edge, in the part's own coordinates.
#[derive(Debug, Clone, PartialEq)]
pub enum Curve {
    Line(V3, V3),
    /// Centre, unit normal, unit vector to the start, radius, the angle swept (radians, the way
    /// of the normal).
    Arc(V3, V3, V3, f64, f64),
    /// Points in order, and the normal of the plane they lie in (zero when they do not).
    Poly(Vec<V3>, V3),
}

impl Curve {
    /// The curve of an edge.
    pub fn of_edge(edge: &Shape) -> Option<Curve> {
        let g = edge.edge_geometry_within(0.002).ok()?;
        match g.kind {
            EdgeKind::Line => Some(Curve::Line(g.first, g.last)),
            EdgeKind::Circle if g.radius > 1e-9 => {
                let mut n = unit(g.axis);
                let u = unit(sub(g.first, g.centre));
                // which way the edge runs, from its own points
                if let Some(next) = g.samples.get(1) {
                    let v = cross(n, u);
                    if dot(sub(*next, g.first), v) < 0.0 {
                        n = scale(n, -1.0);
                    }
                }
                let mut sweep = (g.last_parameter - g.first_parameter).abs();
                if sweep < 1e-9 || sweep > std::f64::consts::TAU {
                    sweep = std::f64::consts::TAU;
                }
                Some(Curve::Arc(g.centre, n, u, g.radius, sweep))
            }
            _ if g.samples.len() >= 2 => {
                let pts = g.samples.clone();
                // Newell's normal of the polygon
                let mut n = [0.0; 3];
                for k in 0..pts.len() {
                    let (p, q) = (pts[k], pts[(k + 1) % pts.len()]);
                    n[0] += (p[1] - q[1]) * (p[2] + q[2]);
                    n[1] += (p[2] - q[2]) * (p[0] + q[0]);
                    n[2] += (p[0] - q[0]) * (p[1] + q[1]);
                }
                Some(Curve::Poly(pts, unit(n)))
            }
            _ => None,
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Curve::Line(a, b) => json!({"kind": "line", "a": a, "b": b}),
            Curve::Arc(c, n, u, r, s) => {
                json!({"kind": "arc", "centre": c, "normal": n, "u": u, "radius": r, "sweep": s})
            }
            Curve::Poly(p, n) => json!({"kind": "poly", "points": p, "normal": n}),
        }
    }

    pub fn from_json(v: &Value) -> Option<Curve> {
        Some(match v["kind"].as_str()? {
            "line" => Curve::Line(vec_of(&v["a"])?, vec_of(&v["b"])?),
            "arc" => Curve::Arc(
                vec_of(&v["centre"])?,
                vec_of(&v["normal"])?,
                vec_of(&v["u"])?,
                v["radius"].as_f64()?,
                v["sweep"].as_f64()?,
            ),
            "poly" => Curve::Poly(
                v["points"]
                    .as_array()?
                    .iter()
                    .map(vec_of)
                    .collect::<Option<Vec<_>>>()?,
                vec_of(&v["normal"]).unwrap_or([0.0; 3]),
            ),
            _ => return None,
        })
    }

    /// Moved by a map of points (a turn and a shift, or a flip).
    pub fn mapped(&self, point: &dyn Fn(V3) -> V3, dir: &dyn Fn(V3) -> V3) -> Curve {
        match self {
            Curve::Line(a, b) => Curve::Line(point(*a), point(*b)),
            Curve::Arc(c, n, u, r, s) => {
                // a flip turns the way round: keep the start and the way the points go
                let (n2, u2) = (dir(*n), dir(*u));
                Curve::Arc(point(*c), n2, u2, *r, *s)
            }
            Curve::Poly(p, n) => Curve::Poly(p.iter().map(|x| point(*x)).collect(), dir(*n)),
        }
    }

    /// The place at `t` of its length (0 the start, 1 the end).
    pub fn at(&self, t: f64) -> V3 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Curve::Line(a, b) => add(*a, scale(sub(*b, *a), t)),
            Curve::Arc(c, n, u, r, s) => {
                let v = cross(*n, *u);
                let phi = t * s;
                add(*c, add(scale(*u, r * phi.cos()), scale(v, r * phi.sin())))
            }
            Curve::Poly(p, _) => {
                let lens: Vec<f64> = p.windows(2).map(|w| norm(sub(w[1], w[0]))).collect();
                let total: f64 = lens.iter().sum();
                let mut want = t * total;
                for (k, l) in lens.iter().enumerate() {
                    if want <= *l || k + 1 == lens.len() {
                        let f = if *l > 1e-15 { (want / l).min(1.0) } else { 0.0 };
                        return add(p[k], scale(sub(p[k + 1], p[k]), f));
                    }
                    want -= l;
                }
                p[0]
            }
        }
    }

    /// The normal of the plane it lies in, when it has one (a line has none).
    pub fn normal(&self) -> Option<V3> {
        match self {
            Curve::Line(..) => None,
            Curve::Arc(_, n, ..) => Some(*n),
            Curve::Poly(_, n) => (norm(*n) > 0.5).then_some(*n),
        }
    }

    /// How far `p` is from the curve in the plane square to `n`, counted below zero inside it
    /// when the curve is closed (a full circle, or a polyline that ends where it starts).
    pub fn signed_in_plane(&self, p: V3, n: V3) -> f64 {
        let d = self.distance_in_plane(p, n);
        let flat = |q: V3| sub(q, scale(n, dot(q, n)));
        match self {
            Curve::Arc(c, _, _, r, s) if *s >= std::f64::consts::TAU - 1e-9 => {
                norm(sub(flat(p), flat(*c))) - r
            }
            Curve::Poly(q, _) if q.len() > 3 && norm(sub(q[0], q[q.len() - 1])) < 1e-6 => {
                // the winding of the polygon round the point, in the plane
                let x = unit(sub(flat(q[1]), flat(q[0])));
                let y = cross(n, x);
                let pt = |v: V3| (dot(flat(v), x), dot(flat(v), y));
                let (px, py) = pt(p);
                let mut inside = false;
                let m = q.len();
                for k in 0..m {
                    let (ax, ay) = pt(q[k]);
                    let (bx, by) = pt(q[(k + 1) % m]);
                    if (ay > py) != (by > py) && px < ax + (py - ay) * (bx - ax) / (by - ay) {
                        inside = !inside;
                    }
                }
                if inside { -d } else { d }
            }
            _ => d,
        }
    }

    /// How far `p` is from the curve, both seen in the plane square to `n` through the curve.
    pub fn distance_in_plane(&self, p: V3, n: V3) -> f64 {
        let flat = |q: V3| sub(q, scale(n, dot(q, n)));
        let p = flat(p);
        match self {
            Curve::Arc(c, _, u, r, s) if *s >= std::f64::consts::TAU - 1e-9 => {
                let _ = u;
                (norm(sub(p, flat(*c))) - r).abs()
            }
            _ => {
                let pts: Vec<V3> = match self {
                    Curve::Poly(q, _) => q.iter().map(|x| flat(*x)).collect(),
                    _ => (0..=720)
                        .map(|k| flat(self.at(f64::from(k) / 720.0)))
                        .collect(),
                };
                pts.windows(2)
                    .map(|w| {
                        let d = sub(w[1], w[0]);
                        let l = dot(d, d);
                        let f = if l > 1e-18 {
                            (dot(sub(p, w[0]), d) / l).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        norm(sub(p, add(w[0], scale(d, f))))
                    })
                    .fold(f64::INFINITY, f64::min)
            }
        }
    }
}

/// The frame of an edge followed as a curve: its start, the way it starts, and the curve itself.
pub fn curve_frame(edge: &Shape) -> Option<Frame> {
    let c = Curve::of_edge(edge)?;
    let start = c.at(0.0);
    let ahead = sub(c.at(1e-3), start);
    let mut f = Frame {
        kind: CURVE.to_owned(),
        origin: start,
        direction: unit(ahead),
        radius: match &c {
            Curve::Arc(_, _, _, r, _) => *r,
            _ => 0.0,
        },
        label: "edge followed as a curve".to_owned(),
        ..Frame::default()
    };
    f.extra.insert("curve".into(), c.to_json());
    Some(f)
}

/// Whether a kind holds on to an edge as a curve by its first side.
pub fn follows(kind: &str) -> bool {
    kind == PATH || kind == CAM
}

/// The curve frame of an attachment found again on the body as it is now; the stored frame when
/// the edge is not found (and true then, as for any geometry lost).
pub fn curve_lookup(att: &mut crate::model::Attachment, shape: &Shape) -> (Option<Frame>, bool) {
    let cached = att.frame.clone();
    let Some(reference) = att.reference.as_mut() else {
        return (Some(cached), false);
    };
    let Some(found) = reference.resolve(shape).ok().flatten() else {
        return (Some(cached), true);
    };
    match curve_frame(&found) {
        Some(f) => {
            att.frame = f.clone();
            (Some(f), false)
        }
        None => (Some(cached), true),
    }
}

/// A curve frame of a mirrored copy: its curve flipped along the axes, an arc kept running the
/// same way along its points.
pub fn flip_frame(f: &mut Frame, flips: [bool; 3]) {
    if flips == [false; 3] {
        return;
    }
    let Some(c) = f.extra.get("curve").and_then(Curve::from_json) else {
        return;
    };
    let fl = |v: V3| crate::pattern::flipped(v, flips);
    let mut m = c.mapped(&fl, &fl);
    if flips.iter().filter(|x| **x).count() % 2 == 1
        && let Curve::Arc(_, n, ..) = &mut m
    {
        *n = scale(*n, -1.0);
    }
    f.extra.insert("curve".into(), m.to_json());
}

/// Which side of a cam's profile the follower is on where the components stand: 1 outside (or by
/// an open profile), -1 inside.
pub fn cam_side(curve: &Frame, pa: &Pose, ob: V3) -> f64 {
    let Some(c) = curve.extra.get("curve").and_then(Curve::from_json) else {
        return 1.0;
    };
    let world = c.mapped(&|p| add(apply(&pa.1, p), pa.0), &|d| apply(&pa.1, d));
    let Some(n) = world.normal() else {
        return 1.0;
    };
    if world.signed_in_plane(ob, unit(n)) < 0.0 {
        -1.0
    } else {
        1.0
    }
}

pub fn label(kind: &str) -> Option<&'static str> {
    Some(match kind {
        PATH => "Path",
        CAM => "Cam",
        _ => return None,
    })
}

/// Whether the pairing is one these kinds drive; `None` for the other kinds.
pub fn compatible(a: &Frame, b: &Frame, kind: &str) -> Option<bool> {
    if kind != PATH && kind != CAM {
        return None;
    }
    let follows = b.kind == POINT || b.axial();
    Some(a.kind == CURVE && follows)
}

pub fn describe(kind: &str) -> Option<String> {
    Some(match kind {
        PATH => "The point follows the edge, at the offset along it (0 to 1).".to_owned(),
        CAM => "The follower is held on the cam's profile (the offset is the roller's radius)."
            .to_owned(),
        _ => return None,
    })
}

pub type Pose = (V3, M3);

/// The residuals of a path or cam constraint where the components stand; `None` for the others.
pub fn world_rows(c: &ResolvedConstraint, current: &HashMap<i64, Pose>) -> Option<Vec<f64>> {
    if c.kind != PATH && c.kind != CAM {
        return None;
    }
    let (pa, pb) = (current.get(&c.occ_a)?, current.get(&c.occ_b)?);
    let curve = Curve::from_json(c.frame_a.extra.get("curve")?)?;
    let world = curve.mapped(&|p| add(apply(&pa.1, p), pa.0), &|d| apply(&pa.1, d));
    let ob = add(apply(&pb.1, c.frame_b.origin), pb.0);
    let db = unit(apply(&pb.1, c.frame_b.direction));
    let axis_b = c.frame_b.axial() && c.frame_b.kind != crate::model::CIRCLE;
    let mut out = Vec::new();
    if c.kind == PATH {
        let p = world.at(c.offset);
        let gap = sub(p, ob);
        if axis_b {
            // the axis runs through the place: what is across the axis must be nothing
            out.extend(sub(gap, scale(db, dot(gap, db))));
        } else {
            out.extend(gap);
        }
    } else {
        // on the side of the profile the follower started on (out, or in a groove)
        let n = unit(world.normal()?);
        let side = c
            .frame_a
            .extra
            .get("cam_side")
            .and_then(Value::as_f64)
            .unwrap_or(1.0);
        out.push(side * world.signed_in_plane(ob, n) - c.offset);
    }
    Some(out)
}
