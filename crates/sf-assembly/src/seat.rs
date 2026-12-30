//! Which way round an insert goes. The axis a circular edge carries says nothing about it: it is
//! whatever the feature that made the circle left there, so a screw picked under its head went in
//! head first as often as not. What a person means is in the material: the side of the circle the
//! part is open on.
//!
//! At each circle the two faces that meet there are followed a little way, and what is solid and
//! what is open round the edge is read from them, above and below, inside and outside the circle:
//!
//! | circle | outside | inside | open side |
//! |---|---|---|---|
//! | rim of a hole | solid below, open above | open both ways | above |
//! | under a head (seat) | solid below, open above | the shank rises | where the shank goes |
//! | end of a pin, top of a countersunk head | open both ways | solid below | above |
//! | floor of a counterbore, at its wall | solid both ways | solid below | above |
//!
//! Put together, the open sides face each other: the head lies on the face of the hole with the
//! shank in it. The one exception is an end that fits in the hole it is put to and has nothing
//! standing on it (a pin, a set screw, a bearing in its bore, a countersunk head): face to face it would stand
//! outside the hole, so it is turned to lie in it, flush.
//!
//! What was decided is kept with the constraint, as a sign for each side's own direction
//! (`seats`), so nothing is decided again later and a constraint from an older file, which has
//! none, stands as it always did.

use serde_json::{Value, json};
use sf_kernel::Shape;
use sf_part::commands::PartShape;

use crate::commands::Built;
use crate::model::{Attachment, CIRCLE, Constraint, INSERT};
use crate::placement::V3;

/// The key of the signs in a constraint's extra fields.
pub(crate) const KEY: &str = "seats";

/// How much wider than the hole an end may be and still go in it: a press fit, not a head.
const FITS: f64 = 1.02;

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn along(o: V3, u: V3, t: f64) -> V3 {
    [0, 1, 2].map(|i| o[i] + u[i] * t)
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}

/// What a circle is the edge of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sort {
    /// The opening of a hole.
    Hole,
    /// The end of something round: nothing outside the circle.
    End,
    /// Under a head, a shoulder, the floor of a counterbore, a line on a face.
    Seat,
}

/// A circle, and which side of it is open.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rim {
    pub sort: Sort,
    /// 1 when the open side is where the circle's own axis points, -1 when it is the other.
    pub out: f64,
    pub radius: f64,
    /// Whether the part goes on past the circle on the open side, inside its radius (the shank
    /// under a head).
    pub stands: bool,
}

/// One face leaving the edge, seen in the plane through the axis: `[radial, axial]`.
struct Leaves {
    /// Where the face goes.
    way: [f64; 2],
    /// Which way is out of the material.
    out: [f64; 2],
}

fn leave(face: &Shape, p: V3, radial: V3, axis: V3, step: f64) -> Option<Leaves> {
    let flat = |v: V3| [dot(v, radial), dot(v, axis)];
    let at = face.face_project(p).ok()?;
    let normal = face.face_eval(at.u, at.v).ok()?.normal;
    let t = cross(normal, cross(axis, radial));
    if norm(t) < 1e-9 {
        return None;
    }
    let mut h = step;
    for _ in 0..8 {
        // on the side the face is on, the nearest place of it is a step away; on the other it is
        // the edge itself
        let best = [1.0, -1.0]
            .into_iter()
            .filter_map(|s| face.face_project(along(p, t, s * h)).ok())
            .map(|q| sub(q.point, p))
            .max_by(|a, b| norm(*a).total_cmp(&norm(*b)))?;
        if norm(best) > 0.5 * h {
            return Some(Leaves {
                way: flat(best),
                out: flat(normal),
            });
        }
        h *= 0.5;
    }
    None
}

/// The solid round an edge between two faces, as a test of directions `[radial, axial]`.
fn wedge(a: &Leaves, b: &Leaves) -> impl Fn([f64; 2]) -> bool + use<> {
    let angle = |v: [f64; 2]| v[1].atan2(v[0]);
    let start = angle(a.way);
    // the solid lies against the first face on the side its normal does not point to
    let turn = if a.way[0] * a.out[1] - a.way[1] * a.out[0] > 0.0 {
        -1.0
    } else {
        1.0
    };
    let sweep = move |x: f64| ((x - start) * turn).rem_euclid(std::f64::consts::TAU);
    let end = sweep(angle(b.way));
    move |v| sweep(angle(v)) < end
}

/// Read one place of the edge: the sort of circle and the open side, or `None` when the faces run
/// on into each other there.
fn read(solid: &impl Fn([f64; 2]) -> bool) -> Option<(Sort, f64)> {
    // close beside the axis' direction, then close beside the radius (a steep cone, a flat one)
    let pair = |r: f64, z: f64| (solid([r, z]), solid([r, -z]));
    let outside = pair(0.05, 1.0);
    let inside = pair(-0.05, 1.0);
    let open = |p: (bool, bool)| match p {
        (false, true) => Some(1.0),
        (true, false) => Some(-1.0),
        _ => None,
    };
    if let Some(s) = open(outside) {
        let hollow = !inside.0 && !inside.1;
        return Some((if hollow { Sort::Hole } else { Sort::Seat }, s));
    }
    let sort = if outside.0 { Sort::Seat } else { Sort::End };
    if let Some(s) = open(inside) {
        return Some((sort, s));
    }
    if let Some(s) = open(pair(-1.0, 0.1)) {
        return Some((sort, s));
    }
    open(pair(1.0, 0.1)).map(|s| {
        let hollow = !inside.0 && !inside.1;
        (if hollow { Sort::Hole } else { Sort::Seat }, s)
    })
}

/// The circle `edge` (its number) of a part, read from the material round it. `None` when it is
/// not the edge of two faces, or they do not say which side is open.
pub(crate) fn rim(part: &PartShape, edge: usize) -> Option<Rim> {
    let g = part.edge_pool.get(edge)?.edge_geometry().ok()?;
    let n = norm(g.axis);
    if g.radius <= 0.0 || n < 1e-12 {
        return None;
    }
    let axis = g.axis.map(|c| c / n);
    let faces = part.edge_faces.get(edge)?;
    let [fa, fb] = faces.as_slice() else {
        return None;
    };
    let (fa, fb) = (part.face_pool.get(*fa)?, part.face_pool.get(*fb)?);
    // places spread along the edge, not at its ends: a notch may spoil one of them
    let mut places: Vec<V3> = [1, 3, 5, 7, 9]
        .iter()
        .filter_map(|k| g.samples.get(g.samples.len() * k / 10).copied())
        .collect();
    places.dedup();
    // a small step first; a longer one gets past a fillet that starts along the other face
    for share in [0.02, 0.08, 0.3] {
        let mut votes: Vec<(Sort, f64)> = Vec::new();
        for p in &places {
            let d = sub(*p, g.centre);
            let radial = d.map(|c| c / g.radius);
            let step = share * g.radius;
            if let (Some(a), Some(b)) = (
                leave(fa, *p, radial, axis, step),
                leave(fb, *p, radial, axis, step),
            ) {
                votes.extend(read(&wedge(&a, &b)));
            }
        }
        let best = votes
            .iter()
            .max_by_key(|v| votes.iter().filter(|w| w == v).count())
            .copied();
        if let Some((sort, out)) = best
            && votes.iter().filter(|v| **v == (sort, out)).count() * 2 > places.len()
        {
            return Some(Rim {
                sort,
                out,
                radius: g.radius,
                stands: stands(part, g.centre, axis.map(|c| c * out), g.radius),
            });
        }
    }
    None
}

/// Whether some edge of the part lies past the plane of a circle on its open side, inside its
/// radius.
fn stands(part: &PartShape, centre: V3, out: V3, radius: f64) -> bool {
    let beyond = 1e-3 * radius.max(1.0);
    part.edge_pool.iter().any(|e| {
        e.edge_geometry().is_ok_and(|g| {
            g.samples.iter().chain([&g.first, &g.last]).any(|p| {
                let d = sub(*p, centre);
                let t = dot(d, out);
                t > beyond && norm(sub(d, out.map(|c| c * t))) < radius * (1.0 - 1e-6)
            })
        })
    })
}

/// The signs of the two sides' own directions that make the insert go together as [`Rim`]s say:
/// with them the two directions are opposed, and the offset runs along the first one.
pub(crate) fn signs(a: &Rim, b: &Rim) -> [f64; 2] {
    // a set screw or a threaded rod is wider than its tapped hole, by a thread
    let screws_in = |end: &Rim, hole: &Rim| {
        sf_standards::Thread::all().iter().any(|t| {
            crate::interference::threaded(t, 2.0 * end.radius)
                && crate::interference::tapped(t, 2.0 * hole.radius)
        })
    };
    let goes_in = |end: &Rim, hole: &Rim| {
        end.sort == Sort::End
            && hole.sort == Sort::Hole
            && !end.stands
            && (end.radius <= hole.radius * FITS || screws_in(end, hole))
    };
    // (the sign that is turned is the second one's, so that the offset always runs out of the
    // first piece)
    let turn = if goes_in(a, b) || goes_in(b, a) {
        -1.0
    } else {
        1.0
    };
    [a.out, b.out * turn]
}

/// Decide a new insert from the material round its two circles. False when that says nothing (a
/// round face or an axis was picked, which has no side), and the axes decide as they always did.
pub(crate) fn decide(now: &Built, c: &mut Constraint) -> bool {
    c.extra.remove(KEY);
    if c.kind != INSERT {
        return true;
    }
    let of = |att: &Attachment| -> Option<Rim> {
        if att.kind != "edge" || att.frame.kind != CIRCLE {
            return None;
        }
        let shape = now.rebuild.state(att.occurrence)?.shape.clone()?;
        let part = PartShape::from_shape(shape).ok()?;
        rim(&part, att.reference.as_ref()?.index)
    };
    let (Some(a), Some(b)) = (of(&c.a), of(&c.b)) else {
        return false;
    };
    c.extra.insert(KEY.into(), json!(signs(&a, &b)));
    true
}

/// The signs a constraint keeps, 1 and 1 when it has none.
pub(crate) fn kept(c: &Constraint) -> [f64; 2] {
    let list = c
        .extra
        .get(KEY)
        .filter(|_| c.kind == INSERT)
        .and_then(Value::as_array);
    [0, 1].map(|k| {
        let v = list.and_then(|l| l.get(k)).and_then(Value::as_f64);
        if v.is_some_and(|x| x < 0.0) {
            -1.0
        } else {
            1.0
        }
    })
}

/// The offset and the flip the solver is given: it works with the pieces' own directions, so what
/// was decided of them is put in here.
pub(crate) fn solved_as(c: &Constraint, offset: f64) -> (f64, bool) {
    let [a, b] = kept(c);
    (offset * a, c.flip != (a * b < 0.0))
}

/// What is said when an insert's way round was not found in the material.
pub(crate) const UNDECIDED: &str = "Which way round was taken from the axes of the two pieces, because at least one of them is not a circular edge with a clear open side. Look at it, and use `flip` if it is the wrong way; or pick the circle under the head and the circle at the mouth of the hole.";
