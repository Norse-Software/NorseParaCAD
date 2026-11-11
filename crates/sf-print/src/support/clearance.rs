//! How far a support stays from the model, exactly, on the triangle meshes:
//!
//! * [`Model`]: the placed model mesh with a box per triangle, so a question only looks at the
//!   triangles near the support;
//! * [`Model::distance`]: the shortest distance between a support mesh and the model's surface
//!   (triangle to triangle: corners against triangles, edges against edges, an edge through a
//!   triangle is 0), cut off at a limit, and whether the support is inside the model (winding
//!   number);
//! * [`Model::underside_over`] and [`Model::topside_below`]: the lowest downward face over an
//!   area of the plate and the highest upward face under a height (exact on the planes of the
//!   triangles, not sampled), where a support starts its search;
//! * [`Model::slab`] and [`flat_clearance`]: the model within a thin layer above the plate,
//!   seen from above, for the supports that lie on the plate (mouse ears, brim, feet).

use sf_sculpt::export::Mesh;

use super::geom::{self, V2};
use crate::model::{V3, cross, dot, norm};

fn sub3(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add3(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn mul3(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

/// The placed model, ready for questions.
pub struct Model<'a> {
    pub mesh: &'a Mesh,
    boxes: Vec<(V3, V3)>,
    normals: Vec<V3>,
}

pub type Tri = [V3; 3];

impl<'a> Model<'a> {
    pub fn new(mesh: &'a Mesh) -> Self {
        let mut boxes = Vec::with_capacity(mesh.triangles.len());
        let mut normals = Vec::with_capacity(mesh.triangles.len());
        for t in 0..mesh.triangles.len() {
            let c = mesh.corners(t);
            let mut lo = c[0];
            let mut hi = c[0];
            for p in &c[1..] {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            boxes.push((lo, hi));
            normals.push(mesh.raw_normal(t));
        }
        Model {
            mesh,
            boxes,
            normals,
        }
    }

    /// The triangles whose boxes come within `margin` of the box lo..hi.
    fn near(&self, lo: V3, hi: V3, margin: f64) -> impl Iterator<Item = usize> + '_ {
        self.boxes
            .iter()
            .enumerate()
            .filter(move |(_, (a, b))| {
                (0..3).all(|k| a[k] <= hi[k] + margin && b[k] >= lo[k] - margin)
            })
            .map(|(t, _)| t)
    }

    /// The shortest distance from `support` to the model's surface, or `limit` when it is
    /// at least that, and 0 when the support is inside the model.
    pub fn distance(&self, support: &Mesh, limit: f64) -> f64 {
        let Some((lo, hi)) = support.bounding_box() else {
            return limit;
        };
        let near: Vec<usize> = self.near(lo, hi, limit).collect();
        let mut best = limit;
        for s in 0..support.triangles.len() {
            let a = support.corners(s);
            let (alo, ahi) = tri_box(&a);
            for &t in &near {
                let (blo, bhi) = self.boxes[t];
                // the boxes alone are already as far apart as the best so far
                let gap = (0..3)
                    .map(|k| (blo[k] - ahi[k]).max(alo[k] - bhi[k]).max(0.0))
                    .map(|g| g * g)
                    .sum::<f64>()
                    .sqrt();
                if gap >= best {
                    continue;
                }
                let d = tri_tri(&a, &self.mesh.corners(t));
                if d < best {
                    best = d;
                    if best <= 0.0 {
                        return 0.0;
                    }
                }
            }
        }
        if best > 0.0
            && let Some(p) = support.points.first()
            && self.inside(*p)
        {
            return 0.0;
        }
        best
    }

    /// Whether `support` keeps at least `gap` from the model (within a nanometre of round-off)
    /// and is not inside it.
    pub fn clear(&self, support: &Mesh, gap: f64) -> bool {
        self.distance(support, gap) >= gap - 1e-9
    }

    /// Whether `p` is inside the model: the number of its faces straight above `p` is odd (the
    /// point is moved by a ten-millionth of a millimetre in an odd direction first, so the line
    /// up does not run along an edge; a point that near the surface is not asked about).
    pub fn inside(&self, p: V3) -> bool {
        let q = [p[0] + 0.618_033_988_7e-7, p[1] + 0.414_213_562_3e-7, p[2]];
        let mut count = 0usize;
        for (t, (lo, hi)) in self.boxes.iter().enumerate() {
            if hi[2] < q[2] || lo[0] > q[0] || hi[0] < q[0] || lo[1] > q[1] || hi[1] < q[1] {
                continue;
            }
            let c = self.mesh.corners(t);
            let (a, b, d) = ([c[0][0], c[0][1]], [c[1][0], c[1][1]], [c[2][0], c[2][1]]);
            let x = [q[0], q[1]];
            let o1 = geom::orient(a, b, x);
            let o2 = geom::orient(b, d, x);
            let o3 = geom::orient(d, a, x);
            let all_pos = o1 > 0.0 && o2 > 0.0 && o3 > 0.0;
            let all_neg = o1 < 0.0 && o2 < 0.0 && o3 < 0.0;
            if !(all_pos || all_neg) {
                continue;
            }
            let n = self.normals[t];
            if n[2] == 0.0 {
                continue;
            }
            let z = c[0][2] - (n[0] * (q[0] - c[0][0]) + n[1] * (q[1] - c[0][1])) / n[2];
            if z > q[2] {
                count += 1;
            }
        }
        count % 2 == 1
    }

    /// The winding number of the model round `p` (1 inside a closed outward mesh, 0 outside),
    /// from the solid angles of its triangles.
    pub fn winding(&self, p: V3) -> f64 {
        let mut total = 0.0;
        for t in 0..self.mesh.triangles.len() {
            let c = self.mesh.corners(t);
            let a = sub3(c[0], p);
            let b = sub3(c[1], p);
            let d = sub3(c[2], p);
            let (la, lb, ld) = (norm(a), norm(b), norm(d));
            let num = dot(a, cross(b, d));
            let den = la * lb * ld + dot(a, b) * ld + dot(a, d) * lb + dot(b, d) * la;
            total += 2.0 * num.atan2(den);
        }
        total / (4.0 * std::f64::consts::PI)
    }

    /// The lowest point of the model's downward faces over the convex counter-clockwise
    /// area `region` of the plate, above the height `above`; None when nothing of the model is
    /// over it.
    pub fn underside_over(&self, region: &[V2], above: f64) -> Option<f64> {
        self.faces_over(region, true)
            .into_iter()
            .filter(|z| *z > above)
            .reduce(f64::min)
    }

    /// The highest point of the model's upward faces over `region` below the height `below`.
    pub fn topside_below(&self, region: &[V2], below: f64) -> Option<f64> {
        self.faces_over(region, false)
            .into_iter()
            .filter(|z| *z < below)
            .reduce(f64::max)
    }

    /// Per triangle facing down (or up) whose shadow meets `region`: its lowest (highest)
    /// height over the region, on the triangle's plane at the corners of the overlap.
    fn faces_over(&self, region: &[V2], down: bool) -> Vec<f64> {
        let (lo, hi) = bounds2(region);
        let mut out = Vec::new();
        for (t, (blo, bhi)) in self.boxes.iter().enumerate() {
            if blo[0] > hi[0] || bhi[0] < lo[0] || blo[1] > hi[1] || bhi[1] < lo[1] {
                continue;
            }
            let n = self.normals[t];
            let l = norm(n);
            if l <= 0.0 {
                continue;
            }
            let nz = n[2] / l;
            if (down && nz >= -1e-9) || (!down && nz <= 1e-9) {
                continue;
            }
            let c = self.mesh.corners(t);
            let shadow = geom::ccw(c.iter().map(|p| [p[0], p[1]]).collect());
            let overlap = geom::clip_convex(&shadow, region);
            if overlap.is_empty() {
                continue;
            }
            let z_at = |q: V2| c[0][2] - (n[0] * (q[0] - c[0][0]) + n[1] * (q[1] - c[0][1])) / n[2];
            let zs = overlap.iter().map(|&q| z_at(q));
            let v = if down {
                zs.reduce(f64::min)
            } else {
                zs.reduce(f64::max)
            };
            if let Some(v) = v {
                out.push(v);
            }
        }
        out
    }

    /// The model within the layer `0 ..= height` seen from above: every triangle that reaches
    /// into the layer, cut at its top and flattened (vertical faces become segments), near
    /// the box lo..hi of the plate (with `margin`).
    pub fn slab(&self, height: f64, lo: V2, hi: V2, margin: f64) -> Vec<Vec<V2>> {
        let mut out = Vec::new();
        for (t, (blo, bhi)) in self.boxes.iter().enumerate() {
            if blo[2] > height
                || blo[0] > hi[0] + margin
                || bhi[0] < lo[0] - margin
                || blo[1] > hi[1] + margin
                || bhi[1] < lo[1] - margin
            {
                continue;
            }
            let c = self.mesh.corners(t);
            let cut = clip_below(&c, height);
            if cut.is_empty() {
                continue;
            }
            out.push(cut.iter().map(|p| [p[0], p[1]]).collect());
        }
        out
    }

    /// Every point of the slab (for a hull round it).
    pub fn slab_points(&self, height: f64) -> Vec<V2> {
        let inf = 1e300;
        self.slab(height, [-inf, -inf], [inf, inf], 0.0)
            .into_iter()
            .flatten()
            .collect()
    }
}

fn bounds2(p: &[V2]) -> (V2, V2) {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for q in p {
        for k in 0..2 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    (lo, hi)
}

fn tri_box(t: &Tri) -> (V3, V3) {
    let mut lo = t[0];
    let mut hi = t[0];
    for p in &t[1..] {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

/// The triangle cut to `z <= h` (empty when it is all above).
fn clip_below(t: &Tri, h: f64) -> Vec<V3> {
    let mut out = Vec::new();
    for i in 0..3 {
        let p = t[i];
        let q = t[(i + 1) % 3];
        let (ip, iq) = (p[2] <= h, q[2] <= h);
        if ip {
            out.push(p);
        }
        if ip != iq {
            let s = (h - p[2]) / (q[2] - p[2]);
            out.push(add3(p, mul3(sub3(q, p), s)));
        }
    }
    out
}

/// The shortest distance between two triangles: 0 when they cross or touch, else the least of
/// corner-to-triangle and edge-to-edge distances.
pub fn tri_tri(a: &Tri, b: &Tri) -> f64 {
    for i in 0..3 {
        if segment_hits(a[i], a[(i + 1) % 3], b) || segment_hits(b[i], b[(i + 1) % 3], a) {
            return 0.0;
        }
    }
    let mut best = f64::INFINITY;
    for i in 0..3 {
        best = best.min(point_tri(a[i], b)).min(point_tri(b[i], a));
        for j in 0..3 {
            best = best.min(seg_seg(a[i], a[(i + 1) % 3], b[j], b[(j + 1) % 3]));
        }
    }
    best
}

/// The segment p q goes through the triangle (its inside or edge), not lying in its plane.
fn segment_hits(p: V3, q: V3, t: &Tri) -> bool {
    let e1 = sub3(t[1], t[0]);
    let e2 = sub3(t[2], t[0]);
    let d = sub3(q, p);
    let h = cross(d, e2);
    let a = dot(e1, h);
    let scale = norm(e1) * norm(e2) * norm(d);
    if a.abs() <= 1e-12 * scale.max(1e-300) {
        return false;
    }
    let f = 1.0 / a;
    let s = sub3(p, t[0]);
    let u = f * dot(s, h);
    if !(0.0..=1.0).contains(&u) {
        return false;
    }
    let qv = cross(s, e1);
    let v = f * dot(d, qv);
    if v < 0.0 || u + v > 1.0 {
        return false;
    }
    let w = f * dot(e2, qv);
    (0.0..=1.0).contains(&w)
}

/// The distance from p to the triangle (closest point by regions, after Ericson).
pub fn point_tri(p: V3, t: &Tri) -> f64 {
    let (a, b, c) = (t[0], t[1], t[2]);
    let ab = sub3(b, a);
    let ac = sub3(c, a);
    let ap = sub3(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return norm(ap);
    }
    let bp = sub3(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return norm(bp);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return norm(sub3(p, add3(a, mul3(ab, v))));
    }
    let cp = sub3(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return norm(cp);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return norm(sub3(p, add3(a, mul3(ac, w))));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return norm(sub3(p, add3(b, mul3(sub3(c, b), w))));
    }
    let den = 1.0 / (va + vb + vc);
    let v = vb * den;
    let w = vc * den;
    norm(sub3(p, add3(a, add3(mul3(ab, v), mul3(ac, w)))))
}

/// The shortest distance between the segments p1 q1 and p2 q2 (after Ericson).
pub fn seg_seg(p1: V3, q1: V3, p2: V3, q2: V3) -> f64 {
    let d1 = sub3(q1, p1);
    let d2 = sub3(q2, p2);
    let r = sub3(p1, p2);
    let a = dot(d1, d1);
    let e = dot(d2, d2);
    let f = dot(d2, r);
    let eps = 1e-18;
    let (s, t);
    if a <= eps && e <= eps {
        return norm(r);
    }
    if a <= eps {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = dot(d1, r);
        if e <= eps {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = dot(d1, d2);
            let den = a * e - b * b;
            let mut s0 = if den > eps * a * e {
                ((b * f - c * e) / den).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut t0 = (b * s0 + f) / e;
            if t0 < 0.0 {
                t0 = 0.0;
                s0 = (-c / a).clamp(0.0, 1.0);
            } else if t0 > 1.0 {
                t0 = 1.0;
                s0 = ((b - c) / a).clamp(0.0, 1.0);
            }
            s = s0;
            t = t0;
        }
    }
    let c1 = add3(p1, mul3(d1, s));
    let c2 = add3(p2, mul3(d2, t));
    norm(sub3(c1, c2))
}

/// How far the flat pieces `polys` (counter-clockwise polygons on the plate, the support seen
/// from above) are from the model's `slab` (seen from above): 0 when they overlap by more
/// than a sliver of area (`area_tol` mm2), else the shortest distance in the plane (a lower
/// bound for the distance in space), cut off at `limit`.
pub fn flat_clearance(polys: &[Vec<V2>], slab: &[Vec<V2>], limit: f64, area_tol: f64) -> f64 {
    let mut best = limit;
    for p in polys {
        let (plo, phi) = bounds2(p);
        for q in slab {
            let (qlo, qhi) = bounds2(q);
            let gap = (0..2)
                .map(|k| (qlo[k] - phi[k]).max(plo[k] - qhi[k]).max(0.0))
                .map(|g| g * g)
                .sum::<f64>()
                .sqrt();
            if gap >= best {
                continue;
            }
            // overlap of area
            if q.len() >= 3 {
                let qc = geom::ccw(q.clone());
                if geom::area(&qc).abs() > 1e-12 {
                    let inter = geom::clip_convex(p, &qc);
                    if inter.len() >= 3 && geom::area(&inter).abs() > area_tol {
                        return 0.0;
                    }
                }
            }
            for i in 0..p.len() {
                let (a, b) = (p[i], p[(i + 1) % p.len()]);
                for j in 0..q.len() {
                    let (c, d) = (q[j], q[(j + 1) % q.len()]);
                    best = best.min(geom::segment_distance(a, b, c, d));
                }
            }
            // a piece of the model wholly inside the support's piece
            if q.iter().all(|&x| geom::in_convex(x, p, -1e-9)) {
                return 0.0;
            }
        }
    }
    best
}
