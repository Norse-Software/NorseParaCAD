//! Plane geometry the flat pattern needs: areas, clipping, tidying a polygon. No kernel.

pub type P2 = [f64; 2];

/// The signed area of a polygon, positive when it runs counter-clockwise.
pub fn signed_area(p: &[P2]) -> f64 {
    let n = p.len();
    let mut s = 0.0;
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        s += a[0] * b[1] - b[0] * a[1];
    }
    s / 2.0
}

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn cross(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

pub fn dist(a: P2, b: P2) -> f64 {
    let d = sub(a, b);
    d[0].hypot(d[1])
}

/// The polygon with repeated points and straight-through points taken out.
pub fn tidy(points: &[P2]) -> Vec<P2> {
    let mut v: Vec<P2> = Vec::with_capacity(points.len());
    for &p in points {
        if v.last().is_none_or(|&l| dist(l, p) > 1e-9) {
            v.push(p);
        }
    }
    while v.len() > 1 && dist(v[0], v[v.len() - 1]) <= 1e-9 {
        v.pop();
    }
    loop {
        let n = v.len();
        if n < 4 {
            return v;
        }
        let mut removed = false;
        for i in 0..n {
            let (a, b, c) = (v[(i + n - 1) % n], v[i], v[(i + 1) % n]);
            let (ab, bc) = (sub(b, a), sub(c, b));
            let scale = (ab[0].hypot(ab[1]) * bc[0].hypot(bc[1])).max(1e-300);
            if cross(ab, bc).abs() <= 1e-9 * scale && ab[0] * bc[0] + ab[1] * bc[1] > 0.0 {
                v.remove(i);
                removed = true;
                break;
            }
        }
        if !removed {
            return v;
        }
    }
}

/// The polygon as a counter-clockwise one.
pub fn ccw(points: &[P2]) -> Vec<P2> {
    let mut v = points.to_vec();
    if signed_area(&v) < 0.0 {
        v.reverse();
    }
    v
}

/// The part of `subject` inside the convex counter-clockwise polygon `clip` (Sutherland-Hodgman).
/// The area of the answer is right also when `subject` is not convex.
pub fn clip_convex(subject: &[P2], clip: &[P2]) -> Vec<P2> {
    let mut out: Vec<P2> = subject.to_vec();
    let m = clip.len();
    for i in 0..m {
        if out.is_empty() {
            break;
        }
        let (a, b) = (clip[i], clip[(i + 1) % m]);
        let inside = |p: P2| cross(sub(b, a), sub(p, a)) >= 0.0;
        let input = std::mem::take(&mut out);
        let n = input.len();
        for j in 0..n {
            let (cur, prev) = (input[j], input[(j + n - 1) % n]);
            let (ci, pi) = (inside(cur), inside(prev));
            if ci != pi {
                // the crossing of the segment prev-cur with the line a-b
                let d1 = cross(sub(b, a), sub(prev, a));
                let d2 = cross(sub(b, a), sub(cur, a));
                let t = d1 / (d1 - d2);
                out.push([
                    prev[0] + t * (cur[0] - prev[0]),
                    prev[1] + t * (cur[1] - prev[1]),
                ]);
            }
            if ci {
                out.push(cur);
            }
        }
    }
    out
}

/// The area two polygons have in common; `clip` must be convex.
pub fn overlap_area(subject: &[P2], clip: &[P2]) -> f64 {
    let c = ccw(clip);
    signed_area(&clip_convex(subject, &c)).abs()
}

/// Whether the closed polygon crosses itself (two edges that are not neighbours meet).
pub fn self_intersects(p: &[P2]) -> bool {
    let n = p.len();
    for i in 0..n {
        for j in (i + 1)..n {
            if j == i + 1 || (i == 0 && j == n - 1) {
                continue;
            }
            if segments_meet(p[i], p[(i + 1) % n], p[j], p[(j + 1) % n]) {
                return true;
            }
        }
    }
    false
}

fn on_segment(a: P2, b: P2, p: P2) -> bool {
    p[0] >= a[0].min(b[0]) - 1e-12
        && p[0] <= a[0].max(b[0]) + 1e-12
        && p[1] >= a[1].min(b[1]) - 1e-12
        && p[1] <= a[1].max(b[1]) + 1e-12
}

fn segments_meet(a: P2, b: P2, c: P2, d: P2) -> bool {
    let d1 = cross(sub(b, a), sub(c, a));
    let d2 = cross(sub(b, a), sub(d, a));
    let d3 = cross(sub(d, c), sub(a, c));
    let d4 = cross(sub(d, c), sub(b, c));
    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    {
        return true;
    }
    (d1 == 0.0 && on_segment(a, b, c))
        || (d2 == 0.0 && on_segment(a, b, d))
        || (d3 == 0.0 && on_segment(c, d, a))
        || (d4 == 0.0 && on_segment(c, d, b))
}

/// The distance from a point to a segment.
pub fn point_segment(p: P2, a: P2, b: P2) -> f64 {
    let ab = sub(b, a);
    let len2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / len2).clamp(0.0, 1.0)
    };
    dist(p, [a[0] + t * ab[0], a[1] + t * ab[1]])
}
