//! The wall thickness of a closed surface, measured by rays, and the thinnest wall.
//!
//! The surface is cut into pieces of about equal area (every triangle into a regular grid of
//! smaller triangles, as many as its area asks for, at least one), so the number of rays follows
//! the area and a budget, not the number of triangles the surface came in. From the centre of
//! each piece a ray goes straight into the body (against the outward normal); the first face it
//! leaves through gives the thickness there. A ray that leaves at a grazing angle (through a face
//! nearly along it, as at a corner) measures no wall and is not counted. A tree of boxes around
//! the triangles keeps each ray to the few triangles near it. Everything is in a fixed order, so
//! the same surface always gives the same answer.
//!
//! The thinnest wall is the smallest thickness that holds over an area at least as large as a
//! square of that thickness (pieces within `THIN_SPREAD` of it): a single short ray at a corner is
//! not a wall.

use crate::surface::SurfaceMesh;

type P = [f64; 3];

/// The most pieces (and rays) of one measurement.
pub const WALL_SAMPLES: usize = 40_000;

/// A ray counts only when the face it leaves through faces back against it at least this much
/// (the cosine between the face's normal and the ray: 0.5 is 60 degrees).
pub const MIN_EXIT_COS: f64 = 0.5;

/// The thinnest wall must hold, within this factor, over an area of at least its thickness
/// squared.
pub const THIN_SPREAD: f64 = 1.25;

/// One piece of the surface and what its ray found.
#[derive(Clone, Debug, PartialEq)]
pub struct WallSample {
    /// The piece (a small triangle on the surface).
    pub tri: [P; 3],
    /// Its area.
    pub area: f64,
    /// Where the ray starts (the piece's centre).
    pub from: P,
    /// Where it leaves the body.
    pub to: P,
    /// The distance between them.
    pub thickness: f64,
}

/// The thinnest wall: its thickness and where it was measured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThinWall {
    /// Thickness.
    pub thickness: f64,
    /// The ray across it: from this point on the surface ...
    pub from: P,
    /// ... to this one on the other side.
    pub to: P,
}

impl ThinWall {
    /// The middle of the wall.
    pub fn middle(&self) -> P {
        [0, 1, 2].map(|k| 0.5 * (self.from[k] + self.to[k]))
    }
}

/// What `wall_thickness` measured.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WallThickness {
    /// The pieces whose ray found a wall, in a fixed order.
    pub samples: Vec<WallSample>,
    /// Rays shot (counted or not).
    pub rays: usize,
    /// The thinnest wall, when any was found.
    pub thinnest: Option<ThinWall>,
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: P, b: P) -> P {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// A tree of boxes around triangles: every node holds the box of its triangles and either two
/// children or (a leaf) a run of `order`.
struct Tree {
    tris: Vec<[P; 3]>,
    order: Vec<usize>,
    nodes: Vec<Node>,
}

struct Node {
    lo: P,
    hi: P,
    /// Leaf: `start..end` of `order`; inner: `left` and `right` node numbers.
    start: usize,
    end: usize,
    left: usize,
    right: usize,
}

const LEAF: usize = 8;

impl Tree {
    fn new(tris: Vec<[P; 3]>) -> Tree {
        let mut t = Tree {
            order: (0..tris.len()).collect(),
            tris,
            nodes: Vec::new(),
        };
        if !t.tris.is_empty() {
            t.build(0, t.order.len());
        }
        t
    }

    fn centre(&self, i: usize) -> P {
        let t = &self.tris[i];
        [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0)
    }

    fn build(&mut self, start: usize, end: usize) -> usize {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for &i in &self.order[start..end] {
            for p in &self.tris[i] {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
        }
        let id = self.nodes.len();
        self.nodes.push(Node {
            lo,
            hi,
            start,
            end,
            left: usize::MAX,
            right: usize::MAX,
        });
        if end - start > LEAF {
            // split at the median of the centres along the longest side
            let axis = (0..3)
                .max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b])))
                .unwrap_or(0);
            let mid = (start + end) / 2;
            let mut part: Vec<usize> = self.order[start..end].to_vec();
            part.sort_by(|&a, &b| {
                self.centre(a)[axis]
                    .total_cmp(&self.centre(b)[axis])
                    .then(a.cmp(&b))
            });
            self.order[start..end].copy_from_slice(&part);
            let left = self.build(start, mid);
            let right = self.build(mid, end);
            self.nodes[id].left = left;
            self.nodes[id].right = right;
        }
        id
    }

    /// The nearest triangle the ray `o + s d` (s > `min_s`) crosses, as (s, triangle).
    fn nearest(&self, o: P, d: P, min_s: f64) -> Option<(f64, usize)> {
        if self.nodes.is_empty() {
            return None;
        }
        let inv = d.map(|c| 1.0 / c);
        let mut best: Option<(f64, usize)> = None;
        let mut stack = vec![0usize];
        while let Some(n) = stack.pop() {
            let node = &self.nodes[n];
            let far = best.map_or(f64::INFINITY, |b| b.0);
            if !slab_hit(node.lo, node.hi, o, inv, far) {
                continue;
            }
            if node.left == usize::MAX {
                for &i in &self.order[node.start..node.end] {
                    if let Some(s) = ray_triangle(o, d, &self.tris[i])
                        && s > min_s
                        && best.is_none_or(|b| s < b.0 || (s == b.0 && i < b.1))
                    {
                        best = Some((s, i));
                    }
                }
            } else {
                stack.push(node.right);
                stack.push(node.left);
            }
        }
        best
    }
}

/// Whether the ray crosses the box before `far`.
fn slab_hit(lo: P, hi: P, o: P, inv: P, far: f64) -> bool {
    let mut t0 = 0.0f64;
    let mut t1 = far;
    for k in 0..3 {
        let a = (lo[k] - o[k]) * inv[k];
        let b = (hi[k] - o[k]) * inv[k];
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        // NaN (a ray along a box face) keeps the interval as it is
        if a > t0 {
            t0 = a;
        }
        if b < t1 {
            t1 = b;
        }
        if t0 > t1 {
            return false;
        }
    }
    true
}

/// The ray parameter where `o + s d` crosses triangle `t` (both sides), if it does.
fn ray_triangle(o: P, d: P, t: &[P; 3]) -> Option<f64> {
    let e1 = sub(t[1], t[0]);
    let e2 = sub(t[2], t[0]);
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-300 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(o, t[0]);
    let u = dot(s, p) * inv;
    const EPS: f64 = 1e-9;
    if !(-EPS..=1.0 + EPS).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < -EPS || u + v > 1.0 + EPS {
        return None;
    }
    Some(dot(e2, q) * inv)
}

fn unit_normal(t: &[P; 3]) -> Option<P> {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let l = dot(n, n).sqrt();
    (l > 0.0 && l.is_finite()).then(|| n.map(|c| c / l))
}

fn area(t: &[P; 3]) -> f64 {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    0.5 * dot(n, n).sqrt()
}

/// Triangle `t` cut into `m * m` equal smaller triangles (the same orientation).
fn pieces(t: &[P; 3], m: usize) -> Vec<[P; 3]> {
    let at = |i: usize, j: usize| -> P {
        let a = i as f64 / m as f64;
        let b = j as f64 / m as f64;
        let c = 1.0 - a - b;
        [0, 1, 2].map(|k| c * t[0][k] + a * t[1][k] + b * t[2][k])
    };
    let mut out = Vec::with_capacity(m * m);
    for i in 0..m {
        for j in 0..(m - i) {
            out.push([at(i, j), at(i + 1, j), at(i, j + 1)]);
            if i + j + 1 < m {
                out.push([at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
            }
        }
    }
    out
}

/// Measure the wall thickness of a closed surface with about `budget` rays (at least one per
/// triangle). The surface is oriented outwards first (`SurfaceMesh::prepared`); a surface that
/// cannot be prepared gives an empty measurement.
pub fn wall_thickness(surface: &SurfaceMesh, budget: usize) -> WallThickness {
    let Ok((s, _)) = surface.prepared() else {
        return WallThickness::default();
    };
    let tris: Vec<[P; 3]> = s
        .tris
        .iter()
        .map(|t| t.map(|i| s.verts[i as usize]))
        .collect();
    let total: f64 = tris.iter().map(area).sum();
    if tris.is_empty() || total.is_nan() || total <= 0.0 {
        return WallThickness::default();
    }
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in tris.iter().flatten() {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let diag = dot(sub(hi, lo), sub(hi, lo)).sqrt();
    let cell = total / budget.max(1) as f64;
    let tree = Tree::new(tris.clone());
    let start = 1e-7 * diag.max(1.0);
    let mut out = WallThickness::default();
    for t in &tris {
        let m = ((area(t) / cell).sqrt().round() as usize).clamp(1, 256);
        for piece in pieces(t, m) {
            let Some(n) = unit_normal(&piece) else {
                continue;
            };
            out.rays += 1;
            let from = [0, 1, 2].map(|k| (piece[0][k] + piece[1][k] + piece[2][k]) / 3.0);
            let d = n.map(|c| -c);
            let Some((s, hit)) = tree.nearest(from, d, start) else {
                continue;
            };
            let Some(hn) = unit_normal(&tree.tris[hit]) else {
                continue;
            };
            if dot(hn, d) < MIN_EXIT_COS {
                continue;
            }
            out.samples.push(WallSample {
                tri: piece,
                area: area(&piece),
                from,
                to: [0, 1, 2].map(|k| from[k] + d[k] * s),
                thickness: s,
            });
        }
    }
    out.thinnest = thinnest(&out.samples);
    out
}

/// The smallest thickness `t` that holds (within `THIN_SPREAD`) over an area of at least `t^2`.
pub fn thinnest(samples: &[WallSample]) -> Option<ThinWall> {
    let mut order: Vec<usize> = (0..samples.len()).collect();
    order.sort_by(|&a, &b| {
        samples[a]
            .thickness
            .total_cmp(&samples[b].thickness)
            .then(a.cmp(&b))
    });
    // the area of the pieces up to each place in `order`
    let mut sum = Vec::with_capacity(order.len());
    let mut acc = 0.0;
    for &i in &order {
        acc += samples[i].area;
        sum.push(acc);
    }
    for &i in &order {
        let t = samples[i].thickness;
        let upto = order.partition_point(|&j| samples[j].thickness <= THIN_SPREAD * t);
        let held = if upto > 0 { sum[upto - 1] } else { 0.0 };
        if held >= t * t {
            return Some(ThinWall {
                thickness: t,
                from: samples[i].from,
                to: samples[i].to,
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_cover_the_triangle_with_equal_areas() {
        let t = [[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [0.0, 3.0, 0.0]];
        for m in 1..6 {
            let p = pieces(&t, m);
            assert_eq!(p.len(), m * m);
            let a: f64 = p.iter().map(area).sum();
            assert!((a - 4.5).abs() < 1e-12);
            for q in &p {
                assert!((area(q) - 4.5 / (m * m) as f64).abs() < 1e-12);
                assert!(unit_normal(q).unwrap()[2] > 0.999);
            }
        }
    }
}
