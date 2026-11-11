//! Plane geometry for milling: lines and arcs, closed loops of them, and the offset the centre of
//! a cutter follows (tool radius compensation done in the program, not by the controller).
//!
//! The offset is exact: a line stays a line, an arc stays an arc (its radius grows or shrinks by
//! the distance), and a corner the tool goes round becomes an arc about the corner. It is worked
//! out the way robust offsetters do it:
//!
//! 1. every piece of every loop is moved sideways by the distance (to its left: loops are kept
//!    with the region to be machined on their left), corners that open a gap are closed with an
//!    arc about the corner, corners that overlap are joined *through the corner itself*;
//! 2. all those raw pieces are cut where they cross;
//! 3. a piece is kept only when its middle is exactly the distance away from the original loops
//!    (and inside the region): the bits joined through a corner, and every bit of one loop's offset
//!    that runs into another loop, are nearer than that and drop out;
//! 4. what is left is joined end to end into closed loops.
//!
//! Every loop of the region (the outline and its islands) is offset together, so the islands'
//! offsets merge with the outline's the way the material really does.

use std::f64::consts::{PI, TAU};

pub type P2 = [f64; 2];

/// Two points closer than this are the same point (mm).
pub const SAME: f64 = 1e-6;

/// A straight line or a circular arc.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg {
    Line {
        a: P2,
        b: P2,
    },
    /// Centre, radius, start angle (radians) and signed sweep (positive counter-clockwise).
    Arc {
        c: P2,
        r: f64,
        start: f64,
        sweep: f64,
    },
}

pub fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn add(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}

pub fn scale(a: P2, k: f64) -> P2 {
    [a[0] * k, a[1] * k]
}

pub fn cross(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

pub fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub fn dist(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn unit(v: P2) -> P2 {
    let l = v[0].hypot(v[1]);
    if l < 1e-15 {
        [0.0, 0.0]
    } else {
        [v[0] / l, v[1] / l]
    }
}

/// The left normal of a direction.
fn left(v: P2) -> P2 {
    [-v[1], v[0]]
}

fn polar(c: P2, r: f64, a: f64) -> P2 {
    [c[0] + r * a.cos(), c[1] + r * a.sin()]
}

impl Seg {
    pub fn line(a: P2, b: P2) -> Seg {
        Seg::Line { a, b }
    }

    /// The arc about `c` from `from` to `to`, counter-clockwise or not; the same point for both
    /// ends gives the full circle.
    pub fn arc_through(c: P2, from: P2, to: P2, ccw: bool) -> Seg {
        let r = dist(c, from);
        let a0 = (from[1] - c[1]).atan2(from[0] - c[0]);
        let a1 = (to[1] - c[1]).atan2(to[0] - c[0]);
        let mut sweep = if ccw {
            (a1 - a0).rem_euclid(TAU)
        } else {
            -(a0 - a1).rem_euclid(TAU)
        };
        if sweep.abs() < 1e-12 && dist(from, to) < SAME {
            sweep = if ccw { TAU } else { -TAU };
        }
        Seg::Arc {
            c,
            r,
            start: a0,
            sweep,
        }
    }

    pub fn circle(c: P2, r: f64) -> Seg {
        Seg::Arc {
            c,
            r,
            start: 0.0,
            sweep: TAU,
        }
    }

    pub fn start(&self) -> P2 {
        match *self {
            Seg::Line { a, .. } => a,
            Seg::Arc { c, r, start, .. } => polar(c, r, start),
        }
    }

    pub fn end(&self) -> P2 {
        match *self {
            Seg::Line { b, .. } => b,
            Seg::Arc {
                c, r, start, sweep, ..
            } => polar(c, r, start + sweep),
        }
    }

    pub fn length(&self) -> f64 {
        match *self {
            Seg::Line { a, b } => dist(a, b),
            Seg::Arc { r, sweep, .. } => r * sweep.abs(),
        }
    }

    /// The point a fraction `t` of the way along.
    pub fn at(&self, t: f64) -> P2 {
        match *self {
            Seg::Line { a, b } => add(a, scale(sub(b, a), t)),
            Seg::Arc {
                c, r, start, sweep, ..
            } => polar(c, r, start + sweep * t),
        }
    }

    /// The direction of travel a fraction `t` of the way along (a unit vector).
    pub fn tangent(&self, t: f64) -> P2 {
        match *self {
            Seg::Line { a, b } => unit(sub(b, a)),
            Seg::Arc { start, sweep, .. } => {
                let a = start + sweep * t;
                let d = [-a.sin(), a.cos()];
                if sweep >= 0.0 { d } else { scale(d, -1.0) }
            }
        }
    }

    pub fn reversed(&self) -> Seg {
        match *self {
            Seg::Line { a, b } => Seg::Line { a: b, b: a },
            Seg::Arc {
                c, r, start, sweep, ..
            } => Seg::Arc {
                c,
                r,
                start: start + sweep,
                sweep: -sweep,
            },
        }
    }

    /// The piece between fractions `t0` and `t1`.
    pub fn piece(&self, t0: f64, t1: f64) -> Seg {
        match *self {
            Seg::Line { .. } => Seg::Line {
                a: self.at(t0),
                b: self.at(t1),
            },
            Seg::Arc {
                c, r, start, sweep, ..
            } => Seg::Arc {
                c,
                r,
                start: start + sweep * t0,
                sweep: sweep * (t1 - t0),
            },
        }
    }

    /// Moved sideways by `d` to the left of the direction of travel; `None` when an arc shrinks to
    /// nothing.
    pub fn offset_left(&self, d: f64) -> Option<Seg> {
        match *self {
            Seg::Line { a, b } => {
                let n = scale(left(unit(sub(b, a))), d);
                Some(Seg::Line {
                    a: add(a, n),
                    b: add(b, n),
                })
            }
            Seg::Arc {
                c, r, start, sweep, ..
            } => {
                // counter-clockwise the left is towards the centre
                let nr = if sweep >= 0.0 { r - d } else { r + d };
                (nr > 1e-9).then_some(Seg::Arc {
                    c,
                    r: nr,
                    start,
                    sweep,
                })
            }
        }
    }

    /// The shortest distance from a point to this piece.
    pub fn distance(&self, p: P2) -> f64 {
        match *self {
            Seg::Line { a, b } => {
                let ab = sub(b, a);
                let l2 = dot(ab, ab);
                let t = if l2 < 1e-30 {
                    0.0
                } else {
                    (dot(sub(p, a), ab) / l2).clamp(0.0, 1.0)
                };
                dist(p, add(a, scale(ab, t)))
            }
            Seg::Arc { c, r, .. } => {
                let a = (p[1] - c[1]).atan2(p[0] - c[0]);
                if self.param_of_angle(a).is_some() {
                    (dist(p, c) - r).abs()
                } else {
                    dist(p, self.start()).min(dist(p, self.end()))
                }
            }
        }
    }

    /// Where on an arc an angle falls, as a fraction of the way along, if it is on it.
    fn param_of_angle(&self, a: f64) -> Option<f64> {
        let Seg::Arc { start, sweep, .. } = *self else {
            return None;
        };
        let mut u = if sweep >= 0.0 {
            (a - start).rem_euclid(TAU)
        } else {
            (start - a).rem_euclid(TAU)
        };
        let s = sweep.abs();
        // the start, seen from just below a whole turn
        if u > TAU - 1e-9 {
            u = 0.0;
        }
        if u <= s + 1e-9 {
            Some((u / s).min(1.0))
        } else {
            None
        }
    }

    /// The fraction of the way along at a point known to lie on the piece.
    fn param_of(&self, p: P2) -> Option<f64> {
        match *self {
            Seg::Line { a, b } => {
                let ab = sub(b, a);
                let l2 = dot(ab, ab);
                if l2 < 1e-30 {
                    return None;
                }
                let t = dot(sub(p, a), ab) / l2;
                (-1e-9..=1.0 + 1e-9)
                    .contains(&t)
                    .then_some(t.clamp(0.0, 1.0))
            }
            Seg::Arc { c, .. } => self.param_of_angle((p[1] - c[1]).atan2(p[0] - c[0])),
        }
    }

    /// The bounding box `(x0, y0, x1, y1)`.
    pub fn bbox(&self) -> [f64; 4] {
        match *self {
            Seg::Line { a, b } => [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[0].max(b[0]),
                a[1].max(b[1]),
            ],
            Seg::Arc { c, r, .. } => {
                let (s, e) = (self.start(), self.end());
                let mut bb = [
                    s[0].min(e[0]),
                    s[1].min(e[1]),
                    s[0].max(e[0]),
                    s[1].max(e[1]),
                ];
                for (k, a) in [0.0, PI / 2.0, PI, 1.5 * PI].iter().enumerate() {
                    if self.param_of_angle(*a).is_some() {
                        match k {
                            0 => bb[2] = c[0] + r,
                            1 => bb[3] = c[1] + r,
                            2 => bb[0] = c[0] - r,
                            _ => bb[1] = c[1] - r,
                        }
                    }
                }
                bb
            }
        }
    }

    /// Points along it, no more than `step` radians of arc apart (lines: the two ends).
    pub fn sample(&self, step: f64) -> Vec<P2> {
        match *self {
            Seg::Line { a, b } => vec![a, b],
            Seg::Arc { sweep, .. } => {
                let n = ((sweep.abs() / step.max(1e-3)).ceil() as usize).max(1);
                (0..=n).map(|k| self.at(k as f64 / n as f64)).collect()
            }
        }
    }
}

/// Where two pieces cross: pairs of fractions along each.
pub fn crossings(p: &Seg, q: &Seg) -> Vec<(f64, f64)> {
    let mut points: Vec<P2> = Vec::new();
    match (*p, *q) {
        (Seg::Line { a, b }, Seg::Line { a: c, b: d }) => {
            let (r, s) = (sub(b, a), sub(d, c));
            let den = cross(r, s);
            if den.abs() < 1e-14 * (dot(r, r) * dot(s, s)).sqrt().max(1e-30) {
                return vec![];
            }
            let t = cross(sub(c, a), s) / den;
            let u = cross(sub(c, a), r) / den;
            if (-1e-9..=1.0 + 1e-9).contains(&t) && (-1e-9..=1.0 + 1e-9).contains(&u) {
                return vec![(t.clamp(0.0, 1.0), u.clamp(0.0, 1.0))];
            }
            return vec![];
        }
        (Seg::Line { a, b }, Seg::Arc { c, r, .. })
        | (Seg::Arc { c, r, .. }, Seg::Line { a, b }) => {
            let ab = sub(b, a);
            let ac = sub(a, c);
            let qa = dot(ab, ab);
            let qb = 2.0 * dot(ab, ac);
            let qc = dot(ac, ac) - r * r;
            let disc = qb * qb - 4.0 * qa * qc;
            if qa < 1e-30 || disc < -1e-12 * qa * r * r.max(1.0) {
                return vec![];
            }
            let root = disc.max(0.0).sqrt();
            for t in [(-qb - root) / (2.0 * qa), (-qb + root) / (2.0 * qa)] {
                if (-1e-9..=1.0 + 1e-9).contains(&t) {
                    points.push(add(a, scale(ab, t.clamp(0.0, 1.0))));
                }
            }
        }
        (Seg::Arc { c: c1, r: r1, .. }, Seg::Arc { c: c2, r: r2, .. }) => {
            let d = dist(c1, c2);
            if d < 1e-12 || d > r1 + r2 + 1e-9 || d < (r1 - r2).abs() - 1e-9 {
                return vec![];
            }
            let a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
            let h = (r1 * r1 - a * a).max(0.0).sqrt();
            let dir = scale(sub(c2, c1), 1.0 / d);
            let m = add(c1, scale(dir, a));
            points.push(add(m, scale(left(dir), h)));
            if h > 1e-12 {
                points.push(sub(m, scale(left(dir), h)));
            }
        }
    }
    let mut out = Vec::new();
    for x in points {
        if let (Some(t), Some(u)) = (p.param_of(x), q.param_of(x)) {
            out.push((t, u));
        }
    }
    out
}

// ------------------------------------------------------------------ loops

/// A closed run of pieces, each starting where the one before it ended.
pub type Loop = Vec<Seg>;

/// The area a loop encloses: positive counter-clockwise. The chords by the shoelace formula, each
/// arc adding the segment between it and its chord, r^2/2 (sweep - sin sweep).
pub fn area(l: &[Seg]) -> f64 {
    let mut a = 0.0;
    for s in l {
        let (p, q) = (s.start(), s.end());
        a += 0.5 * cross(p, q);
        if let Seg::Arc { r, sweep, .. } = *s {
            a += 0.5 * r * r * (sweep - sweep.sin());
        }
    }
    a
}

pub fn length(l: &[Seg]) -> f64 {
    l.iter().map(Seg::length).sum()
}

pub fn reverse(l: &[Seg]) -> Loop {
    l.iter().rev().map(Seg::reversed).collect()
}

/// Counter-clockwise (or clockwise) whichever way it was drawn.
pub fn oriented(l: &[Seg], ccw: bool) -> Loop {
    if (area(l) > 0.0) == ccw {
        l.to_vec()
    } else {
        reverse(l)
    }
}

pub fn bbox(l: &[Seg]) -> [f64; 4] {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for s in l {
        let q = s.bbox();
        b = [
            b[0].min(q[0]),
            b[1].min(q[1]),
            b[2].max(q[2]),
            b[3].max(q[3]),
        ];
    }
    b
}

/// The loop as points (arcs in steps of at most 5 degrees), first point repeated at the end.
pub fn polyline(l: &[Seg]) -> Vec<P2> {
    let mut out: Vec<P2> = Vec::new();
    for s in l {
        let pts = s.sample(5f64.to_radians());
        let skip = usize::from(!out.is_empty());
        out.extend(pts.into_iter().skip(skip));
    }
    out
}

/// How many times a loop goes round a point (counter-clockwise positive).
pub fn winding(l: &[Seg], p: P2) -> i32 {
    let pts = polyline(l);
    let mut w = 0;
    for k in 0..pts.len().saturating_sub(1) {
        let (a, b) = (pts[k], pts[k + 1]);
        if a[1] <= p[1] {
            if b[1] > p[1] && cross(sub(b, a), sub(p, a)) > 0.0 {
                w += 1;
            }
        } else if b[1] <= p[1] && cross(sub(b, a), sub(p, a)) < 0.0 {
            w -= 1;
        }
    }
    w
}

/// The shortest distance from a point to any of the loops.
pub fn distance_to(loops: &[Loop], p: P2) -> f64 {
    loops
        .iter()
        .flatten()
        .map(|s| s.distance(p))
        .fold(f64::MAX, f64::min)
}

/// Whether a point is in the region the loops bound: with `bounded` the region is inside an
/// outline (counter-clockwise) and outside its islands (clockwise); without, it is outside
/// clockwise loops (the outside of a part, for a profile cut round it).
pub fn in_region(loops: &[Loop], p: P2, bounded: bool) -> bool {
    let w: i32 = loops.iter().map(|l| winding(l, p)).sum();
    if bounded { w >= 1 } else { w >= 0 }
}

/// The raw offset of one loop to its left: every piece moved, gaps at corners closed with arcs,
/// overlaps joined through the corner.
fn raw_offset(l: &[Seg], d: f64) -> Vec<Seg> {
    let n = l.len();
    let offs: Vec<Option<Seg>> = l.iter().map(|s| s.offset_left(d)).collect();
    let mut raw = Vec::new();
    let push_line = |raw: &mut Vec<Seg>, a: P2, b: P2| {
        if dist(a, b) > 1e-12 {
            raw.push(Seg::line(a, b));
        }
    };
    for i in 0..n {
        let j = (i + 1) % n;
        match offs[i] {
            Some(o) => raw.push(o),
            // an arc that shrank to nothing: its chord, which is too near the loop to survive,
            // keeps the raw loop closed
            None => push_line(&mut raw, l[i].start(), l[i].end()),
        }
        let from = offs[i].map_or(l[i].end(), |o| o.end());
        let to = offs[j].map_or(l[j].start(), |o| o.start());
        if dist(from, to) < 1e-12 {
            continue;
        }
        let v = l[i].end();
        let turn = cross(l[i].tangent(1.0), l[j].tangent(0.0));
        let gap = offs[i].is_some()
            && offs[j].is_some()
            && turn < -1e-12
            && (dist(from, v) - d).abs() < 1e-6
            && (dist(to, v) - d).abs() < 1e-6;
        if gap {
            raw.push(Seg::arc_through(v, from, to, false));
        } else {
            push_line(&mut raw, from, v);
            push_line(&mut raw, v, to);
        }
    }
    raw
}

/// Join pieces end to end into closed loops; pieces that close nothing are dropped.
fn stitch(mut pieces: Vec<Seg>) -> Vec<Loop> {
    let tol = 1e-5;
    let mut loops = Vec::new();
    while let Some(first) = pieces.pop() {
        let mut lp = vec![first];
        let start = first.start();
        let mut end = first.end();
        let mut closed = dist(start, end) < tol;
        while !closed {
            let next = pieces
                .iter()
                .enumerate()
                .filter(|(_, s)| dist(s.start(), end) < tol)
                .min_by(|a, b| {
                    dist(a.1.start(), end)
                        .partial_cmp(&dist(b.1.start(), end))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|(k, _)| k);
            let Some(k) = next else { break };
            let s = pieces.swap_remove(k);
            end = s.end();
            lp.push(s);
            closed = dist(start, end) < tol;
        }
        if closed {
            loops.push(tidy(lp));
        }
    }
    loops
}

/// Pieces that run on in the same line or round the same arc become one; tiny ones go.
pub fn tidy(l: Loop) -> Loop {
    let mut out: Loop = Vec::new();
    for s in l {
        if s.length() < 1e-9 {
            continue;
        }
        if let Some(last) = out.last_mut() {
            match (*last, s) {
                (Seg::Line { a, b }, Seg::Line { a: _, b: c }) => {
                    let (u, v) = (unit(sub(b, a)), unit(sub(c, b)));
                    if cross(u, v).abs() < 1e-9 && dot(u, v) > 0.0 {
                        *last = Seg::line(a, c);
                        continue;
                    }
                }
                (
                    Seg::Arc {
                        c, r, start, sweep, ..
                    },
                    Seg::Arc {
                        c: c2,
                        r: r2,
                        sweep: sweep2,
                        ..
                    },
                ) if dist(c, c2) < 1e-9
                    && (r - r2).abs() < 1e-9
                    && sweep * sweep2 > 0.0
                    && (sweep + sweep2).abs() <= TAU + 1e-9 =>
                {
                    *last = Seg::Arc {
                        c,
                        r,
                        start,
                        sweep: sweep + sweep2,
                    };
                    continue;
                }
                _ => {}
            }
        }
        out.push(s);
    }
    // the last piece may run on into the first
    if out.len() > 1
        && let (Seg::Line { a, b }, Seg::Line { a: _, b: c }) = (out[out.len() - 1], out[0])
    {
        let (u, v) = (unit(sub(b, a)), unit(sub(c, b)));
        if cross(u, v).abs() < 1e-9 && dot(u, v) > 0.0 {
            out.pop();
            out[0] = Seg::line(a, c);
        }
    }
    out
}

/// The loops a tool centre follows `d` away from the boundary, inside the region. The loops must
/// have the region on their left (outline counter-clockwise, islands clockwise; for the outside
/// of a part one clockwise loop with `bounded` false). The result has the region on its left too:
/// travelling along it the material that is left stands on the right, which with a spindle turning
/// clockwise (M3) is climb milling.
pub fn offset(loops: &[Loop], d: f64, bounded: bool) -> Vec<Loop> {
    if d <= 1e-12 {
        return loops.to_vec();
    }
    let raw: Vec<Seg> = loops.iter().flat_map(|l| raw_offset(l, d)).collect();
    // where the raw pieces cross, as fractions along each
    let mut cuts: Vec<Vec<f64>> = vec![vec![0.0, 1.0]; raw.len()];
    let boxes: Vec<[f64; 4]> = raw.iter().map(Seg::bbox).collect();
    for i in 0..raw.len() {
        for j in i + 1..raw.len() {
            let (a, b) = (boxes[i], boxes[j]);
            if a[2] < b[0] - 1e-9 || b[2] < a[0] - 1e-9 || a[3] < b[1] - 1e-9 || b[3] < a[1] - 1e-9
            {
                continue;
            }
            for (t, u) in crossings(&raw[i], &raw[j]) {
                cuts[i].push(t);
                cuts[j].push(u);
            }
        }
    }
    let tol = 1e-6 * (1.0 + d);
    let mut kept = Vec::new();
    for (s, ts) in raw.iter().zip(cuts.iter_mut()) {
        ts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        ts.dedup_by(|a, b| (*a - *b).abs() < 1e-10);
        for w in ts.windows(2) {
            let piece = s.piece(w[0], w[1]);
            if piece.length() < 1e-9 {
                continue;
            }
            let m = piece.at(0.5);
            if distance_to(loops, m) >= d - tol && in_region(loops, m, bounded) {
                kept.push(piece);
            }
        }
    }
    stitch(kept)
        .into_iter()
        .filter(|l| area(l).abs() > 1e-6)
        .collect()
}

/// Loops of a drawing, sorted out: which are outlines and which are islands inside them. Each
/// outline comes back counter-clockwise with its islands clockwise; an island in an island starts
/// a region of its own (it is material standing on the floor of the island's pocket: not cut).
pub fn regions(loops: &[Loop]) -> Vec<Vec<Loop>> {
    // how many other loops each loop lies inside
    let depth: Vec<usize> = loops
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let p = l[0].at(0.5);
            loops
                .iter()
                .enumerate()
                .filter(|(j, o)| *j != i && winding(o, p) != 0 && area(o).abs() > area(l).abs())
                .count()
        })
        .collect();
    let mut out = Vec::new();
    for (i, l) in loops.iter().enumerate() {
        if !depth[i].is_multiple_of(2) {
            continue;
        }
        let mut region = vec![oriented(l, true)];
        for (j, o) in loops.iter().enumerate() {
            if depth[j] == depth[i] + 1 && winding(l, o[0].at(0.5)) != 0 {
                region.push(oriented(o, false));
            }
        }
        out.push(region);
    }
    out
}

/// The point of a loop where it is a fraction `f` of the way round, and the piece it is on.
pub fn point_along(l: &[Seg], f: f64) -> (usize, f64) {
    let total = length(l);
    let mut want = f.rem_euclid(1.0) * total;
    for (k, s) in l.iter().enumerate() {
        let len = s.length();
        if want <= len || k == l.len() - 1 {
            return (
                k,
                if len > 0.0 {
                    (want / len).min(1.0)
                } else {
                    0.0
                },
            );
        }
        want -= len;
    }
    (0, 0.0)
}

/// The loop started at another place: a fraction `f` of the way round.
pub fn start_at(l: &[Seg], f: f64) -> Loop {
    if l.is_empty() {
        return vec![];
    }
    let (k, t) = point_along(l, f);
    let mut out = Vec::new();
    if t < 1.0 - 1e-9 {
        out.push(l[k].piece(t, 1.0));
    }
    out.extend(l[k + 1..].iter().copied());
    out.extend(l[..k].iter().copied());
    if t > 1e-9 {
        out.push(l[k].piece(0.0, t));
    }
    out
}

/// Cut a run of pieces at lengths along it (sorted), giving the runs between the cuts.
pub fn split_at_lengths(l: &[Seg], at: &[f64]) -> Vec<Vec<Seg>> {
    let mut out: Vec<Vec<Seg>> = vec![vec![]];
    let mut walked = 0.0;
    let mut next = at.iter().copied().peekable();
    for s in l {
        let len = s.length();
        let mut t0 = 0.0;
        while let Some(&c) = next.peek() {
            if c > walked + len - 1e-12 {
                break;
            }
            next.next();
            let t = ((c - walked) / len).clamp(0.0, 1.0);
            if t > t0 + 1e-12 {
                out.last_mut().expect("a run").push(s.piece(t0, t));
            }
            out.push(vec![]);
            t0 = t;
        }
        if t0 < 1.0 - 1e-12 {
            out.last_mut().expect("a run").push(s.piece(t0, 1.0));
        }
        walked += len;
    }
    out
}

/// The shortest distance between the straight line from `a` to `b` and a piece, worked out
/// exactly: zero where they cross, else the least of the ends of each to the other and, for an
/// arc, the place on the line nearest its centre (where the line runs past the circle).
pub fn line_distance(a: P2, b: P2, s: &Seg) -> f64 {
    let line = Seg::line(a, b);
    if dist(a, b) < 1e-12 {
        return s.distance(a);
    }
    if !crossings(&line, s).is_empty() {
        return 0.0;
    }
    let mut d = s
        .distance(a)
        .min(s.distance(b))
        .min(line.distance(s.start()))
        .min(line.distance(s.end()));
    if let Seg::Arc { c, r, .. } = *s {
        let ab = sub(b, a);
        let t = dot(sub(c, a), ab) / dot(ab, ab);
        if (0.0..=1.0).contains(&t) {
            let f = add(a, scale(ab, t));
            let ang = (f[1] - c[1]).atan2(f[0] - c[0]);
            if dist(f, c) > 1e-12 && s.param_of_angle(ang).is_some() {
                d = d.min((dist(f, c) - r).abs());
            }
        }
    }
    d
}

/// Whether the tool's centre may go straight from `a` to `b`: the whole line keeps at least `d`
/// from every loop and stays in the region (checked exactly, not by samples).
pub fn line_clear(loops: &[Loop], a: P2, b: P2, d: f64, bounded: bool) -> bool {
    let near = loops
        .iter()
        .flatten()
        .map(|s| line_distance(a, b, s))
        .fold(f64::MAX, f64::min);
    near >= d - 1e-6 && near > 1e-9 && in_region(loops, scale(add(a, b), 0.5), bounded)
}

/// The fraction of the way round a loop of the point of it nearest `p`.
pub fn nearest_fraction(l: &[Seg], p: P2) -> f64 {
    let total = length(l).max(1e-12);
    let mut walked = 0.0;
    let mut best = (f64::MAX, 0.0);
    for s in l {
        let t = match *s {
            Seg::Line { a, b } => {
                let ab = sub(b, a);
                let l2 = dot(ab, ab);
                if l2 < 1e-30 {
                    0.0
                } else {
                    (dot(sub(p, a), ab) / l2).clamp(0.0, 1.0)
                }
            }
            Seg::Arc { c, .. } => {
                let ang = (p[1] - c[1]).atan2(p[0] - c[0]);
                s.param_of_angle(ang).unwrap_or_else(|| {
                    if dist(p, s.start()) <= dist(p, s.end()) {
                        0.0
                    } else {
                        1.0
                    }
                })
            }
        };
        let d = dist(p, s.at(t));
        if d < best.0 - 1e-12 {
            best = (d, (walked + t * s.length()) / total);
        }
        walked += s.length();
    }
    best.1
}

/// The pieces a point runs along when it goes `len` round a closed loop from its start, round
/// and round again when the loop is shorter.
pub fn walk(l: &[Seg], len: f64) -> Vec<Seg> {
    let total = length(l);
    if total < 1e-12 || len <= 0.0 {
        return vec![];
    }
    let mut out = Vec::new();
    let mut left = len;
    'outer: loop {
        for s in l {
            let sl = s.length();
            if sl < 1e-15 {
                continue;
            }
            if left <= sl + 1e-12 {
                out.push(s.piece(0.0, (left / sl).min(1.0)));
                break 'outer;
            }
            out.push(*s);
            left -= sl;
        }
    }
    out
}
