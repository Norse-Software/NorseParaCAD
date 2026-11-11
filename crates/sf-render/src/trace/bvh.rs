//! A bounding volume hierarchy over triangles, built once by the surface area heuristic over
//! binned centroids, and walked nearest child first.

use crate::scene::V3;

/// Where a ray meets a triangle: the distance along the ray, which triangle, and the
/// barycentric coordinates of the hit (weight of corner 1 and of corner 2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RayHit {
    pub t: f64,
    pub triangle: u32,
    pub u: f64,
    pub v: f64,
}

/// A triangle prepared for intersection: a corner and the two edges from it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Prepared {
    a: V3,
    e1: V3,
    e2: V3,
}

impl Prepared {
    pub(crate) fn new(p: &[V3; 3]) -> Prepared {
        Prepared {
            a: p[0],
            e1: sub(p[1], p[0]),
            e2: sub(p[2], p[0]),
        }
    }
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Moller-Trumbore: the hit in (`t_min`, `t_max`), if any.
pub(crate) fn ray_triangle(
    o: V3,
    d: V3,
    tri: &Prepared,
    t_min: f64,
    t_max: f64,
) -> Option<(f64, f64, f64)> {
    let h = cross(d, tri.e2);
    let det = dot(tri.e1, h);
    if det.abs() < 1e-18 {
        return None;
    }
    let f = 1.0 / det;
    let s = sub(o, tri.a);
    let u = f * dot(s, h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(s, tri.e1);
    let v = f * dot(d, q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = f * dot(tri.e2, q);
    (t > t_min && t < t_max).then_some((t, u, v))
}

#[derive(Debug, Clone, Copy)]
struct Aabb {
    lo: V3,
    hi: V3,
}

impl Aabb {
    const EMPTY: Aabb = Aabb {
        lo: [f64::INFINITY; 3],
        hi: [f64::NEG_INFINITY; 3],
    };

    fn grow(&mut self, p: V3) {
        for (k, v) in p.iter().enumerate() {
            self.lo[k] = self.lo[k].min(*v);
            self.hi[k] = self.hi[k].max(*v);
        }
    }

    fn merge(&mut self, b: &Aabb) {
        self.grow(b.lo);
        self.grow(b.hi);
    }

    fn area(&self) -> f64 {
        let e = sub(self.hi, self.lo);
        if e.iter().any(|v| *v < 0.0) {
            return 0.0;
        }
        2.0 * (e[0] * e[1] + e[1] * e[2] + e[2] * e[0])
    }

    /// The entry distance of the ray (with the inverse of its direction), if it meets the box
    /// before `t_max`.
    fn enter(&self, o: V3, inv: V3, t_max: f64) -> Option<f64> {
        let (mut t0, mut t1) = (0.0_f64, t_max);
        for k in 0..3 {
            if inv[k].is_infinite() {
                // parallel to these faces: inside the slab or never
                if o[k] < self.lo[k] || o[k] > self.hi[k] {
                    return None;
                }
                continue;
            }
            let a = (self.lo[k] - o[k]) * inv[k];
            let b = (self.hi[k] - o[k]) * inv[k];
            let (near, far) = if a < b { (a, b) } else { (b, a) };
            t0 = t0.max(near);
            t1 = t1.min(far);
            if t0 > t1 {
                return None;
            }
        }
        Some(t0)
    }
}

#[derive(Debug, Clone, Copy)]
struct Node {
    bounds: Aabb,
    /// A leaf: the first of its triangles in `order`. Inside: the left child (the right is next to
    /// it).
    first: u32,
    /// A leaf: how many triangles; inside: 0.
    count: u32,
}

/// The tree. Triangles are given by number; the tree keeps its own copy of them prepared.
#[derive(Debug, Clone)]
pub struct Bvh {
    nodes: Vec<Node>,
    order: Vec<u32>,
    tris: Vec<Prepared>,
}

const BINS: usize = 12;
const LEAF: usize = 4;

impl Bvh {
    /// Build over triangles given by their corners.
    pub fn build(triangles: &[[V3; 3]]) -> Bvh {
        let tris: Vec<Prepared> = triangles.iter().map(Prepared::new).collect();
        let boxes: Vec<Aabb> = triangles
            .iter()
            .map(|t| {
                let mut b = Aabb::EMPTY;
                t.iter().for_each(|p| b.grow(*p));
                b
            })
            .collect();
        let centres: Vec<V3> = boxes
            .iter()
            .map(|b| [0, 1, 2].map(|k| (b.lo[k] + b.hi[k]) * 0.5))
            .collect();
        let mut order: Vec<u32> = (0..triangles.len() as u32).collect();
        let mut nodes = Vec::with_capacity(triangles.len().max(1) * 2);
        nodes.push(Node {
            bounds: Aabb::EMPTY,
            first: 0,
            count: triangles.len() as u32,
        });
        let mut stack = vec![0usize];
        while let Some(at) = stack.pop() {
            let (first, count) = (nodes[at].first as usize, nodes[at].count as usize);
            let mut bounds = Aabb::EMPTY;
            let mut cbounds = Aabb::EMPTY;
            for &i in &order[first..first + count] {
                bounds.merge(&boxes[i as usize]);
                cbounds.grow(centres[i as usize]);
            }
            nodes[at].bounds = bounds;
            if count <= LEAF {
                continue;
            }
            let Some(split) = best_split(&order[first..first + count], &boxes, &centres, &cbounds)
            else {
                continue;
            };
            // a split no better than a leaf, unless the leaf would be large
            if split.cost >= count as f64 * bounds.area() && count <= 16 {
                continue;
            }
            let (axis, lo, extent) = (split.axis, cbounds.lo[split.axis], split.extent);
            let bin_of = |c: V3| (((c[axis] - lo) / extent * BINS as f64) as usize).min(BINS - 1);
            let slice = &mut order[first..first + count];
            let mut left = 0;
            for j in 0..slice.len() {
                if bin_of(centres[slice[j] as usize]) <= split.bin {
                    slice.swap(left, j);
                    left += 1;
                }
            }
            if left == 0 || left == count {
                continue;
            }
            let l = nodes.len();
            nodes.push(Node {
                bounds: Aabb::EMPTY,
                first: first as u32,
                count: left as u32,
            });
            nodes.push(Node {
                bounds: Aabb::EMPTY,
                first: (first + left) as u32,
                count: (count - left) as u32,
            });
            nodes[at].first = l as u32;
            nodes[at].count = 0;
            stack.push(l + 1);
            stack.push(l);
        }
        Bvh { nodes, order, tris }
    }

    /// How many nodes the tree has.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn triangle_count(&self) -> usize {
        self.tris.len()
    }

    /// The nearest hit with `t_min < t < t_max`.
    pub fn intersect(&self, o: V3, d: V3, t_min: f64, t_max: f64) -> Option<RayHit> {
        let mut best: Option<RayHit> = None;
        let mut limit = t_max;
        self.walk(o, d, t_max, |tri| {
            if let Some((t, u, v)) = ray_triangle(o, d, &self.tris[tri as usize], t_min, limit) {
                limit = t;
                best = Some(RayHit {
                    t,
                    triangle: tri,
                    u,
                    v,
                });
            }
            (false, limit)
        });
        best
    }

    /// Every hit with `t_min < t < t_max`, in no particular order, until `visit` says stop.
    pub fn each_hit(
        &self,
        o: V3,
        d: V3,
        t_min: f64,
        t_max: f64,
        mut visit: impl FnMut(RayHit) -> bool,
    ) {
        self.walk(o, d, t_max, |tri| {
            if let Some((t, u, v)) = ray_triangle(o, d, &self.tris[tri as usize], t_min, t_max) {
                let stop = visit(RayHit {
                    t,
                    triangle: tri,
                    u,
                    v,
                });
                return (stop, t_max);
            }
            (false, t_max)
        });
    }

    /// The same nearest hit found by trying every triangle: the reference for the tree.
    pub fn intersect_brute(&self, o: V3, d: V3, t_min: f64, t_max: f64) -> Option<RayHit> {
        let mut best: Option<RayHit> = None;
        let mut limit = t_max;
        for (i, tri) in self.tris.iter().enumerate() {
            if let Some((t, u, v)) = ray_triangle(o, d, tri, t_min, limit) {
                limit = t;
                best = Some(RayHit {
                    t,
                    triangle: i as u32,
                    u,
                    v,
                });
            }
        }
        best
    }

    /// Walk the leaves the ray passes through, nearest child first. `leaf` is given each
    /// triangle and answers whether to stop and how far the ray now reaches.
    fn walk(&self, o: V3, d: V3, t_max: f64, mut leaf: impl FnMut(u32) -> (bool, f64)) {
        if self.tris.is_empty() {
            return;
        }
        let inv = d.map(|c| 1.0 / c);
        let mut limit = t_max;
        let mut stack: Vec<(usize, f64)> = Vec::with_capacity(64);
        if let Some(t) = self.nodes[0].bounds.enter(o, inv, limit) {
            stack.push((0, t));
        }
        while let Some((at, entry)) = stack.pop() {
            if entry > limit {
                continue;
            }
            let node = &self.nodes[at];
            if node.count > 0 {
                let first = node.first as usize;
                for &tri in &self.order[first..first + node.count as usize] {
                    let (stop, reach) = leaf(tri);
                    if stop {
                        return;
                    }
                    limit = reach;
                }
                continue;
            }
            let (l, r) = (node.first as usize, node.first as usize + 1);
            let tl = self.nodes[l].bounds.enter(o, inv, limit);
            let tr = self.nodes[r].bounds.enter(o, inv, limit);
            match (tl, tr) {
                (Some(a), Some(b)) => {
                    // the nearer is walked first, so it goes on the stack last
                    if a <= b {
                        stack.push((r, b));
                        stack.push((l, a));
                    } else {
                        stack.push((l, a));
                        stack.push((r, b));
                    }
                }
                (Some(a), None) => stack.push((l, a)),
                (None, Some(b)) => stack.push((r, b)),
                (None, None) => {}
            }
        }
    }
}

struct Split {
    axis: usize,
    bin: usize,
    extent: f64,
    cost: f64,
}

#[allow(clippy::needless_range_loop)] // the axis indexes several arrays
fn best_split(items: &[u32], boxes: &[Aabb], centres: &[V3], cb: &Aabb) -> Option<Split> {
    let mut best: Option<Split> = None;
    for axis in 0..3 {
        let extent = cb.hi[axis] - cb.lo[axis];
        if extent <= 1e-12 * (1.0 + cb.hi[axis].abs()) {
            continue;
        }
        let mut bins = [(Aabb::EMPTY, 0usize); BINS];
        for &i in items {
            let c = centres[i as usize][axis];
            let b = (((c - cb.lo[axis]) / extent * BINS as f64) as usize).min(BINS - 1);
            bins[b].0.merge(&boxes[i as usize]);
            bins[b].1 += 1;
        }
        // areas and counts to the left of each plane, then to the right
        let mut left = [(0.0, 0usize); BINS - 1];
        let (mut acc, mut n) = (Aabb::EMPTY, 0);
        for k in 0..BINS - 1 {
            acc.merge(&bins[k].0);
            n += bins[k].1;
            left[k] = (acc.area(), n);
        }
        let (mut acc, mut n) = (Aabb::EMPTY, 0);
        for k in (1..BINS).rev() {
            acc.merge(&bins[k].0);
            n += bins[k].1;
            let (la, ln) = left[k - 1];
            if ln == 0 || n == 0 {
                continue;
            }
            let cost = la * ln as f64 + acc.area() * n as f64;
            if best.as_ref().is_none_or(|b| cost < b.cost) {
                best = Some(Split {
                    axis,
                    bin: k - 1,
                    extent,
                    cost,
                });
            }
        }
    }
    best
}
