//! Plane geometry for the supports: polygons in the plate's XY plane (area, convex hull, a hull
//! grown by a radius with round corners, clipping of convex polygons) and the triangulation of
//! a polygon with holes (ear clipping, holes bridged into the outline). Pure and deterministic.

pub type V2 = [f64; 2];

pub fn sub(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn add(a: V2, b: V2) -> V2 {
    [a[0] + b[0], a[1] + b[1]]
}

pub fn scale(a: V2, k: f64) -> V2 {
    [a[0] * k, a[1] * k]
}

pub fn dot(a: V2, b: V2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub fn cross(a: V2, b: V2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

pub fn len(a: V2) -> f64 {
    dot(a, a).sqrt()
}

pub fn dist(a: V2, b: V2) -> f64 {
    len(sub(a, b))
}

/// Twice the signed area of the triangle a b c (positive when counter-clockwise).
pub fn orient(a: V2, b: V2, c: V2) -> f64 {
    cross(sub(b, a), sub(c, a))
}

/// The signed area of a polygon (positive when counter-clockwise).
pub fn area(p: &[V2]) -> f64 {
    let n = p.len();
    (0..n).map(|i| cross(p[i], p[(i + 1) % n])).sum::<f64>() * 0.5
}

/// The unit vector at `rad` radians from +X.
pub fn dir(rad: f64) -> V2 {
    let (s, c) = rad.sin_cos();
    [c, s]
}

/// The convex hull, counter-clockwise, without collinear points (Andrew's monotone chain).
/// One point gives one point, two give two.
pub fn convex_hull(points: &[V2]) -> Vec<V2> {
    let mut p: Vec<V2> = points
        .iter()
        .copied()
        .filter(|q| q[0].is_finite() && q[1].is_finite())
        .collect();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup_by(|a, b| dist(*a, *b) < 1e-12);
    if p.len() < 3 {
        return p;
    }
    let mut lower: Vec<V2> = Vec::new();
    for &q in &p {
        while lower.len() >= 2 && orient(lower[lower.len() - 2], lower[lower.len() - 1], q) <= 1e-12
        {
            lower.pop();
        }
        lower.push(q);
    }
    let mut upper: Vec<V2> = Vec::new();
    for &q in p.iter().rev() {
        while upper.len() >= 2 && orient(upper[upper.len() - 2], upper[upper.len() - 1], q) <= 1e-12
        {
            upper.pop();
        }
        upper.push(q);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// The convex hull of `points` grown by `radius` (round corners), counter-clockwise: per hull
/// corner, the points of its arc. The arcs use `per_turn` segments for a full turn; the arc of
/// a corner turning by `a` radians gets `ceil(a / (2 pi / per_turn))` segments. With
/// `radius` 0 every arc is its corner. Every arc is the same set of angles whatever the
/// radius, so two calls with different radii line up point by point.
pub fn rounded_hull_arcs(points: &[V2], radius: f64, per_turn: usize) -> Vec<Vec<V2>> {
    arcs(points, radius, per_turn, false)
}

/// [`rounded_hull`], but with every arc's points so far out that the polygon's edges touch the
/// circle of `radius` (never come inside it): every point of the polygon's outline is at least
/// `radius` from the hull.
pub fn rounded_hull_outside(points: &[V2], radius: f64, per_turn: usize) -> Vec<V2> {
    join(arcs(points, radius, per_turn, true))
}

fn arcs(points: &[V2], radius: f64, per_turn: usize, outside: bool) -> Vec<Vec<V2>> {
    let hull = convex_hull(points);
    let n = hull.len();
    let step = std::f64::consts::TAU / per_turn.max(3) as f64;
    match n {
        0 => Vec::new(),
        1 => {
            let k = per_turn.max(3);
            let r = if outside {
                radius / (0.5 * step).cos()
            } else {
                radius
            };
            vec![
                (0..k)
                    .map(|j| add(hull[0], scale(dir(j as f64 * step), r)))
                    .collect(),
            ]
        }
        _ => {
            // the outward normal of the edge i -> i+1 (right of it, the hull being CCW)
            let normal = |i: usize| -> V2 {
                let d = sub(hull[(i + 1) % n], hull[i]);
                let l = len(d);
                [d[1] / l, -d[0] / l]
            };
            (0..n)
                .map(|i| {
                    let a0 = {
                        let m = normal((i + n - 1) % n);
                        m[1].atan2(m[0])
                    };
                    let a1 = {
                        let m = normal(i);
                        m[1].atan2(m[0])
                    };
                    let mut span = (a1 - a0).rem_euclid(std::f64::consts::TAU);
                    if span < 1e-12 {
                        span = 0.0;
                    }
                    let segs = (span / step).ceil().max(1.0) as usize;
                    let r = if outside {
                        radius / (0.5 * span / segs as f64).cos()
                    } else {
                        radius
                    };
                    (0..=segs)
                        .map(|j| {
                            let a = a0 + span * j as f64 / segs as f64;
                            add(hull[i], scale(dir(a), r))
                        })
                        .collect()
                })
                .collect()
        }
    }
}

/// [`rounded_hull_arcs`] as one polygon (corners that do not turn give one point).
pub fn rounded_hull(points: &[V2], radius: f64, per_turn: usize) -> Vec<V2> {
    join(rounded_hull_arcs(points, radius, per_turn))
}

fn join(arcs: Vec<Vec<V2>>) -> Vec<V2> {
    let mut out: Vec<V2> = Vec::new();
    for arc in arcs {
        for q in arc {
            if out.last().is_none_or(|l| dist(*l, q) > 1e-9) {
                out.push(q);
            }
        }
    }
    while out.len() > 1 && dist(out[0], out[out.len() - 1]) <= 1e-9 {
        out.pop();
    }
    out
}

/// A regular polygon (circle) of `n` points, counter-clockwise, the first at angle `start`.
pub fn circle(centre: V2, r: f64, n: usize, start: f64) -> Vec<V2> {
    (0..n)
        .map(|j| {
            add(
                centre,
                scale(dir(start + std::f64::consts::TAU * j as f64 / n as f64), r),
            )
        })
        .collect()
}

/// The part of the convex polygon `subject` inside the convex counter-clockwise polygon
/// `clip` (Sutherland-Hodgman). A degenerate subject (a segment) works too.
pub fn clip_convex(subject: &[V2], clip: &[V2]) -> Vec<V2> {
    let mut out: Vec<V2> = subject.to_vec();
    let m = clip.len();
    for i in 0..m {
        if out.is_empty() {
            break;
        }
        let (a, b) = (clip[i], clip[(i + 1) % m]);
        let inside = |p: V2| orient(a, b, p) >= -1e-12;
        let input = std::mem::take(&mut out);
        let k = input.len();
        for j in 0..k {
            let p = input[j];
            let q = input[(j + 1) % k];
            let (ip, iq) = (inside(p), inside(q));
            if ip {
                out.push(p);
            }
            if ip != iq {
                let dp = orient(a, b, p);
                let dq = orient(a, b, q);
                let t = dp / (dp - dq);
                out.push(add(p, scale(sub(q, p), t)));
            }
        }
    }
    out
}

/// The polygon made counter-clockwise.
pub fn ccw(mut p: Vec<V2>) -> Vec<V2> {
    if area(&p) < 0.0 {
        p.reverse();
    }
    p
}

/// Whether `p` is inside or on the convex counter-clockwise polygon `poly`.
pub fn in_convex(p: V2, poly: &[V2], tol: f64) -> bool {
    let n = poly.len();
    (0..n).all(|i| {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let l = dist(a, b).max(1e-300);
        orient(a, b, p) / l >= -tol
    })
}

/// The shortest distance between the segments a b and c d.
pub fn segment_distance(a: V2, b: V2, c: V2, d: V2) -> f64 {
    if proper_cross(a, b, c, d) {
        return 0.0;
    }
    [
        point_segment(a, c, d),
        point_segment(b, c, d),
        point_segment(c, a, b),
        point_segment(d, a, b),
    ]
    .into_iter()
    .fold(f64::INFINITY, f64::min)
}

pub fn point_segment(p: V2, a: V2, b: V2) -> f64 {
    let ab = sub(b, a);
    let l2 = dot(ab, ab);
    let t = if l2 > 0.0 {
        (dot(sub(p, a), ab) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    dist(p, add(a, scale(ab, t)))
}

/// The segments a b and c d cross at a point inside both.
fn proper_cross(a: V2, b: V2, c: V2, d: V2) -> bool {
    let o1 = orient(a, b, c);
    let o2 = orient(a, b, d);
    let o3 = orient(c, d, a);
    let o4 = orient(c, d, b);
    ((o1 > 0.0 && o2 < 0.0) || (o1 < 0.0 && o2 > 0.0))
        && ((o3 > 0.0 && o4 < 0.0) || (o3 < 0.0 && o4 > 0.0))
}

// ---------------------------------------------------------------------------------------
// Triangulation
// ---------------------------------------------------------------------------------------

/// Triangles covering the counter-clockwise polygon `outer` minus the `holes` (each
/// clockwise, inside `outer`, apart from each other). The indices count through `outer` first
/// and then each hole in turn. Every triangle is counter-clockwise.
pub fn triangulate(outer: &[V2], holes: &[Vec<V2>]) -> Vec<[usize; 3]> {
    let mut pts: Vec<V2> = outer.to_vec();
    let mut hole_rings: Vec<Vec<usize>> = Vec::new();
    for h in holes {
        let base = pts.len();
        pts.extend_from_slice(h);
        hole_rings.push((base..base + h.len()).collect());
    }
    let mut ring: Vec<usize> = (0..outer.len()).collect();
    // bridge the holes in, the one reaching furthest right first
    let mut order: Vec<usize> = (0..hole_rings.len()).collect();
    let right = |h: &Vec<usize>| -> (usize, f64) {
        let mut best = (0, f64::NEG_INFINITY);
        for (k, &i) in h.iter().enumerate() {
            if pts[i][0] > best.1 {
                best = (k, pts[i][0]);
            }
        }
        best
    };
    order.sort_by(|&a, &b| right(&hole_rings[b]).1.total_cmp(&right(&hole_rings[a]).1));
    for (done, &hi) in order.iter().enumerate() {
        let hole = &hole_rings[hi];
        let (mk, _) = right(hole);
        let m = hole[mk];
        let pending: Vec<&Vec<usize>> = order[done + 1..].iter().map(|&o| &hole_rings[o]).collect();
        let Some(pos) = bridge(&pts, &ring, m, hole, &pending) else {
            continue;
        };
        let mut merged: Vec<usize> = Vec::with_capacity(ring.len() + hole.len() + 2);
        merged.extend_from_slice(&ring[..=pos]);
        for k in 0..=hole.len() {
            merged.push(hole[(mk + k) % hole.len()]);
        }
        merged.push(ring[pos]);
        merged.extend_from_slice(&ring[pos + 1..]);
        ring = merged;
    }
    ear_clip(&pts, ring)
}

/// Where in the ring the hole point `m` is joined: the nearest ring point that sees it.
fn bridge(
    pts: &[V2],
    ring: &[usize],
    m: usize,
    own: &[usize],
    pending: &[&Vec<usize>],
) -> Option<usize> {
    let pm = pts[m];
    let n = ring.len();
    let mut cands: Vec<(f64, usize)> = (0..n).map(|k| (dist(pts[ring[k]], pm), k)).collect();
    cands.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    'cand: for (_, k) in cands {
        let p = pts[ring[k]];
        let prev = pts[ring[(k + n - 1) % n]];
        let next = pts[ring[(k + 1) % n]];
        // the bridge leaves the ring point into the inside
        let convex = orient(prev, p, next) >= 0.0;
        let inside = if convex {
            orient(prev, p, pm) > 0.0 && orient(p, next, pm) > 0.0
        } else {
            orient(prev, p, pm) > 0.0 || orient(p, next, pm) > 0.0
        };
        if !inside {
            continue;
        }
        // and crosses no edge of the ring or of a hole still to come
        for e in 0..n {
            let (a, b) = (pts[ring[e]], pts[ring[(e + 1) % n]]);
            if touches_end(a, b, p, pm) {
                continue;
            }
            if proper_cross(a, b, p, pm) {
                continue 'cand;
            }
        }
        for h in pending
            .iter()
            .copied()
            .chain(std::iter::once(&own.to_vec()))
        {
            let l = h.len();
            for e in 0..l {
                let (a, b) = (pts[h[e]], pts[h[(e + 1) % l]]);
                if touches_end(a, b, p, pm) {
                    continue;
                }
                if proper_cross(a, b, p, pm) {
                    continue 'cand;
                }
            }
        }
        // and does not run into its own hole: not at the hole's point (the hole turned
        // counter-clockwise, its inside is on the left), nor anywhere along the way (it may pass
        // through a corner of the hole, which no crossing test sees)
        if let Some(j) = own.iter().position(|&i| i == m) {
            let l = own.len();
            let (before, after) = (pts[own[(j + 1) % l]], pts[own[(j + l - 1) % l]]);
            let convex = orient(before, pm, after) >= 0.0;
            let into = if convex {
                orient(before, pm, p) > 0.0 && orient(pm, after, p) > 0.0
            } else {
                orient(before, pm, p) > 0.0 || orient(pm, after, p) > 0.0
            };
            if into {
                continue;
            }
        }
        let own_poly: Vec<V2> = own.iter().map(|&i| pts[i]).collect();
        if (1..32).any(|t| in_polygon(add(pm, scale(sub(p, pm), t as f64 / 32.0)), &own_poly)) {
            continue;
        }
        return Some(k);
    }
    None
}

/// Whether `p` is inside the polygon (either turn), by the crossings of a ray to +X.
pub fn in_polygon(p: V2, poly: &[V2]) -> bool {
    let n = poly.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if p[0] < x {
                inside = !inside;
            }
        }
    }
    inside
}

fn touches_end(a: V2, b: V2, p: V2, q: V2) -> bool {
    let same = |x: V2, y: V2| dist(x, y) < 1e-12;
    same(a, p) || same(a, q) || same(b, p) || same(b, q)
}

fn point_in_triangle(p: V2, a: V2, b: V2, c: V2) -> bool {
    orient(a, b, p) >= 0.0 && orient(b, c, p) >= 0.0 && orient(c, a, p) >= 0.0
}

fn ear_clip(pts: &[V2], mut ring: Vec<usize>) -> Vec<[usize; 3]> {
    let mut out: Vec<[usize; 3]> = Vec::new();
    let mut guard = 0usize;
    while ring.len() > 3 {
        let n = ring.len();
        let mut found: Option<usize> = None;
        for i in 0..n {
            let (ia, ib, ic) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            if orient(a, b, c) <= 1e-14 {
                continue;
            }
            let blocked = ring.iter().any(|&j| {
                let p = pts[j];
                let same = |q: V2| dist(p, q) < 1e-12;
                !(same(a) || same(b) || same(c)) && point_in_triangle(p, a, b, c)
            });
            if !blocked {
                found = Some(i);
                break;
            }
        }
        let i = match found {
            Some(i) => i,
            None => {
                // round-off left no clean ear: take the flattest corner (a sliver) so the
                // surface stays closed
                (0..n)
                    .min_by(|&x, &y| {
                        let f = |i: usize| {
                            orient(
                                pts[ring[(i + n - 1) % n]],
                                pts[ring[i]],
                                pts[ring[(i + 1) % n]],
                            )
                            .abs()
                        };
                        f(x).total_cmp(&f(y))
                    })
                    .unwrap_or(0)
            }
        };
        out.push([ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]]);
        ring.remove(i);
        guard += 1;
        if guard > 1_000_000 {
            break;
        }
    }
    if ring.len() == 3 {
        out.push([ring[0], ring[1], ring[2]]);
    }
    out
}
