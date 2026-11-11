//! Ray casting against a triangle soup, for the wall thickness: a bounding volume hierarchy so
//! that a body of tens of thousands of triangles costs a few milliseconds per thousand rays, and
//! the ray-triangle test (Moeller-Trumbore). Pure: no kernel in here.

use super::{V3, cross, dot, sub};

#[derive(Clone, Copy)]
struct Node {
    lo: V3,
    hi: V3,
    /// Leaf: the first triangle (in `order`); inner node: the left child (the right is next).
    first: u32,
    /// Leaf: the number of triangles; inner node: 0.
    count: u32,
}

pub struct Bvh<'a> {
    tris: &'a [[V3; 3]],
    nodes: Vec<Node>,
    order: Vec<u32>,
}

const LEAF: usize = 4;

fn bounds(tris: &[[V3; 3]], ids: &[u32]) -> (V3, V3) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for &i in ids {
        for p in &tris[i as usize] {
            for a in 0..3 {
                lo[a] = lo[a].min(p[a]);
                hi[a] = hi[a].max(p[a]);
            }
        }
    }
    (lo, hi)
}

impl<'a> Bvh<'a> {
    pub fn new(tris: &'a [[V3; 3]]) -> Bvh<'a> {
        let mut b = Bvh {
            tris,
            nodes: Vec::new(),
            order: (0..tris.len() as u32).collect(),
        };
        if !tris.is_empty() {
            let mut order = std::mem::take(&mut b.order);
            b.build(&mut order, 0);
            b.order = order;
        }
        b
    }

    /// Build the node for `order[..]` (a window of the whole list starting at `offset`).
    fn build(&mut self, window: &mut [u32], offset: usize) -> usize {
        let (lo, hi) = bounds(self.tris, window);
        let me = self.nodes.len();
        self.nodes.push(Node {
            lo,
            hi,
            first: offset as u32,
            count: window.len() as u32,
        });
        if window.len() <= LEAF {
            return me;
        }
        let ext = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] {
            0
        } else if ext[1] >= ext[2] {
            1
        } else {
            2
        };
        let tris = self.tris;
        let centre = |i: &u32| {
            let t = &tris[*i as usize];
            t[0][axis] + t[1][axis] + t[2][axis]
        };
        window.sort_unstable_by(|a, b| centre(a).total_cmp(&centre(b)));
        let half = window.len() / 2;
        let (left, right) = window.split_at_mut(half);
        let l = self.build(left, offset);
        debug_assert_eq!(l, me + 1);
        let r = self.build(right, offset + half);
        self.nodes[me].first = r as u32;
        self.nodes[me].count = 0;
        me
    }

    /// The nearest hit of the ray `o + t d` (t between `t_min` and infinity), skipping triangle
    /// `skip`. Gives t and the triangle number.
    pub fn nearest(&self, o: V3, d: V3, t_min: f64, skip: Option<usize>) -> Option<(f64, usize)> {
        if self.nodes.is_empty() {
            return None;
        }
        let inv = [1.0 / d[0], 1.0 / d[1], 1.0 / d[2]];
        let mut best: Option<(f64, usize)> = None;
        let mut stack = vec![0usize];
        while let Some(n) = stack.pop() {
            let node = &self.nodes[n];
            let reach = best.map_or(f64::INFINITY, |b| b.0);
            if !slab(node, o, inv, reach) {
                continue;
            }
            if node.count == 0 {
                stack.push(node.first as usize);
                stack.push(n + 1);
                continue;
            }
            for k in 0..node.count {
                let i = self.order[(node.first + k) as usize] as usize;
                if Some(i) == skip {
                    continue;
                }
                if let Some(t) = hit_triangle(o, d, &self.tris[i])
                    && t > t_min
                    && best.is_none_or(|b| t < b.0)
                {
                    best = Some((t, i));
                }
            }
        }
        best
    }
}

fn slab(n: &Node, o: V3, inv: V3, reach: f64) -> bool {
    let (mut t0, mut t1) = (0.0f64, reach);
    for a in 0..3 {
        let (mut a0, mut a1) = ((n.lo[a] - o[a]) * inv[a], (n.hi[a] - o[a]) * inv[a]);
        if a0.is_nan() || a1.is_nan() {
            // the ray is parallel to this slab: inside it or never in it
            if o[a] < n.lo[a] || o[a] > n.hi[a] {
                return false;
            }
            continue;
        }
        if a0 > a1 {
            std::mem::swap(&mut a0, &mut a1);
        }
        t0 = t0.max(a0);
        t1 = t1.min(a1);
        if t0 > t1 {
            return false;
        }
    }
    true
}

/// Where the ray `o + t d` meets the triangle: t, if it does (in front or behind the origin).
pub fn hit_triangle(o: V3, d: V3, tri: &[V3; 3]) -> Option<f64> {
    const EPS: f64 = 1e-12;
    let e1 = sub(tri[1], tri[0]);
    let e2 = sub(tri[2], tri[0]);
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < EPS * (dot(e1, e1) * dot(e2, e2)).sqrt().max(1e-300) {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(o, tri[0]);
    let u = dot(s, p) * inv;
    // a hair of tolerance so a ray through a shared edge hits one of the two triangles
    let tol = 1e-9;
    if !(-tol..=1.0 + tol).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < -tol || u + v > 1.0 + tol {
        return None;
    }
    Some(dot(e2, q) * inv)
}

/// The unit normal of a triangle from its winding (counter-clockwise seen from outside), or None
/// for one without area.
pub fn triangle_normal(t: &[V3; 3]) -> Option<V3> {
    super::unit(cross(sub(t[1], t[0]), sub(t[2], t[0])))
}

pub fn triangle_area(t: &[V3; 3]) -> f64 {
    0.5 * super::len(cross(sub(t[1], t[0]), sub(t[2], t[0])))
}

/// Centres of the 4^levels sub-triangles a triangle splits into (level 0: its own centre).
pub fn sample_points(t: &[V3; 3], levels: u32) -> Vec<V3> {
    let n = 1usize << levels;
    let at = |i: f64, j: f64| -> V3 {
        // barycentric: weight of corner 1 is i / n, of corner 2 is j / n
        let (a, b) = (i / n as f64, j / n as f64);
        let c = 1.0 - a - b;
        [
            t[0][0] * c + t[1][0] * a + t[2][0] * b,
            t[0][1] * c + t[1][1] * a + t[2][1] * b,
            t[0][2] * c + t[1][2] * a + t[2][2] * b,
        ]
    };
    let mut out = Vec::with_capacity(n * n);
    for i in 0..n {
        for j in 0..(n - i) {
            // the upright sub-triangle at (i, j) ...
            let (fi, fj) = (i as f64, j as f64);
            let c = [
                (fi + 1.0 / 3.0, fj + 1.0 / 3.0),
                // ... and the inverted one beside it
                (fi + 2.0 / 3.0, fj + 2.0 / 3.0),
            ];
            out.push(at(c[0].0, c[0].1));
            if i + j + 1 < n {
                out.push(at(c[1].0, c[1].1));
            }
        }
    }
    out
}
