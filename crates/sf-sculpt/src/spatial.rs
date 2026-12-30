//! A bounding volume hierarchy over boxes: the triangles or the points of a skin, found by where
//! they are instead of by walking them all.
//!
//! [`Bvh`] keeps one box per item (a triangle, a point) and a binary tree of boxes over them,
//! cut at the median of the longest side, a few items per leaf. Items whose box is empty (a
//! point whose place has gone) are left out of the tree and never found. The boxes of items can
//! be changed (`set`) and the tree brought up to date for them (`refit`): only the leaves of the
//! changed items and the nodes above them are worked out again, so a stroke that moves a few
//! hundred points of a skin of a million costs a few hundred small steps.
//!
//! Every query visits at least the items a test over all of them would pass, and in the order
//! of the item numbers where the order matters (`within`, `overlapping` return sorted numbers;
//! `nearest` and `ray` take the lowest number of the ones that tie), so a caller that makes the
//! same exact test on what comes back gets the same answer as the walk over everything did.

use crate::V3;

/// An axis-aligned box. Empty when `lo` is above `hi` on some axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub lo: V3,
    pub hi: V3,
}

impl Aabb {
    pub const EMPTY: Aabb = Aabb {
        lo: [f64::INFINITY; 3],
        hi: [f64::NEG_INFINITY; 3],
    };

    pub fn point(p: V3) -> Aabb {
        Aabb { lo: p, hi: p }
    }

    /// The box of a triangle, the same numbers as a min and max over its corners.
    pub fn triangle(t: [V3; 3]) -> Aabb {
        let mut b = Aabb::point(t[0]);
        for p in &t[1..] {
            for k in 0..3 {
                b.lo[k] = b.lo[k].min(p[k]);
                b.hi[k] = b.hi[k].max(p[k]);
            }
        }
        b
    }

    pub fn is_empty(&self) -> bool {
        // (a NaN corner counts as empty)
        !(0..3).all(|k| self.lo[k] <= self.hi[k])
    }

    pub fn union(&self, o: &Aabb) -> Aabb {
        let mut b = *self;
        for k in 0..3 {
            b.lo[k] = b.lo[k].min(o.lo[k]);
            b.hi[k] = b.hi[k].max(o.hi[k]);
        }
        b
    }

    /// Whether the two boxes meet (touching counts).
    pub fn meets(&self, o: &Aabb) -> bool {
        (0..3).all(|k| self.lo[k] <= o.hi[k] && o.lo[k] <= self.hi[k])
    }

    /// The square of the distance from `p` to the box (0 inside). For a box of one point it is
    /// the same number as the square of the distance between the points worked out as
    /// `dx * dx + dy * dy + dz * dz`, and for a box round a point never more than that.
    pub fn distance2(&self, p: V3) -> f64 {
        let mut d2 = 0.0;
        for k in 0..3 {
            let g = if p[k] < self.lo[k] {
                self.lo[k] - p[k]
            } else if p[k] > self.hi[k] {
                p[k] - self.hi[k]
            } else {
                0.0
            };
            d2 += g * g;
        }
        d2
    }

    /// The box made larger by `m` on every side.
    pub fn grown(&self, m: f64) -> Aabb {
        Aabb {
            lo: self.lo.map(|c| c - m),
            hi: self.hi.map(|c| c + m),
        }
    }

    fn centre(&self) -> V3 {
        [0, 1, 2].map(|k| 0.5 * (self.lo[k] + self.hi[k]))
    }

    /// Where the ray `o + t d` (t in `0..=far`) enters the box, if it meets it.
    fn entry(&self, o: V3, d: V3, far: f64) -> Option<f64> {
        let (mut near, mut far) = (0.0f64, far);
        for k in 0..3 {
            if d[k] == 0.0 {
                if o[k] < self.lo[k] || o[k] > self.hi[k] {
                    return None;
                }
                continue;
            }
            let inv = 1.0 / d[k];
            let (a, b) = ((self.lo[k] - o[k]) * inv, (self.hi[k] - o[k]) * inv);
            let (a, b) = if a <= b { (a, b) } else { (b, a) };
            near = near.max(a);
            far = far.min(b);
            // (a NaN counts as a miss)
            if near.partial_cmp(&far).is_none_or(|o| o.is_gt()) {
                return None;
            }
        }
        Some(near)
    }
}

/// The most items in a leaf.
const LEAF: usize = 8;
/// The cells of the Morton code along each axis (21 bits).
const MORTON_CELLS: f64 = (1u64 << 21) as f64;

/// Order `items[start..end]` so that halving the list again and again cuts every part at the
/// median of the middles along its longest side (the order `Bvh::split` then makes nodes of).
fn split_median(items: &mut [u32], centres: &[V3], start: usize, end: usize) {
    let count = end - start;
    if count <= LEAF {
        return;
    }
    let mut spread = Aabb::EMPTY;
    for &i in &items[start..end] {
        spread = spread.union(&Aabb::point(centres[i as usize]));
    }
    let ext = [0, 1, 2].map(|k| spread.hi[k] - spread.lo[k]);
    let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] {
        0
    } else if ext[1] >= ext[2] {
        1
    } else {
        2
    };
    let mid = start + count / 2;
    items[start..end].select_nth_unstable_by(mid - start, |&a, &b| {
        centres[a as usize][axis]
            .total_cmp(&centres[b as usize][axis])
            .then(a.cmp(&b))
    });
    split_median(items, centres, start, mid);
    split_median(items, centres, mid, end);
}

/// The low 21 bits of `x`, two zero bits put between every two.
fn spread_bits(x: u64) -> u64 {
    let mut x = x & 0x1f_ffff;
    x = (x | x << 32) & 0x1f_0000_0000_ffff;
    x = (x | x << 16) & 0x1f_0000_ff00_00ff;
    x = (x | x << 8) & 0x100f_00f0_0f00_f00f;
    x = (x | x << 4) & 0x10c3_0c30_c30c_30c3;
    x = (x | x << 2) & 0x1249_2492_4924_9249;
    x
}
const NONE: u32 = u32::MAX;

#[derive(Clone, Debug)]
struct Node {
    bounds: Aabb,
    parent: u32,
    /// A leaf: `count` items from `first` in `items`. A node: its children `first` and `second`.
    first: u32,
    second: u32,
    count: u32,
}

/// A tree of boxes over numbered items (see the module text).
#[derive(Clone, Debug, Default)]
pub struct Bvh {
    boxes: Vec<Aabb>,
    nodes: Vec<Node>,
    items: Vec<u32>,
    /// The leaf of every item (`NONE` for an item left out).
    leaf: Vec<u32>,
    /// Leaves whose items have changed since the last `refit`.
    dirty: Vec<u32>,
}

impl Bvh {
    /// A tree over `boxes` (item `i` has box `boxes[i]`); empty boxes are left out. The items
    /// are put in the order of the Morton code of the middle of their box (a curve through
    /// space that keeps near things near, the number breaking ties) and the tree halves that
    /// order: a sort and a pass, so it is quick to make.
    pub fn new(boxes: Vec<Aabb>) -> Bvh {
        let items: Vec<u32> = (0..boxes.len() as u32)
            .filter(|&i| !boxes[i as usize].is_empty())
            .collect();
        let mut spread = Aabb::EMPTY;
        for &i in &items {
            spread = spread.union(&Aabb::point(boxes[i as usize].centre()));
        }
        let scale = [0, 1, 2].map(|k| {
            let e = spread.hi[k] - spread.lo[k];
            if e > 0.0 && e.is_finite() {
                MORTON_CELLS / e
            } else {
                0.0
            }
        });
        let mut keyed: Vec<(u64, u32)> = items
            .iter()
            .map(|&i| {
                let c = boxes[i as usize].centre();
                let q = [0, 1, 2].map(|k| {
                    let x = (c[k] - spread.lo[k]) * scale[k];
                    // (a NaN or an infinite middle goes to an end)
                    if x >= 0.0 {
                        x.min(MORTON_CELLS - 1.0) as u64
                    } else {
                        0
                    }
                });
                (
                    spread_bits(q[0]) | spread_bits(q[1]) << 1 | spread_bits(q[2]) << 2,
                    i,
                )
            })
            .collect();
        keyed.sort_unstable();
        let mut t = Bvh {
            leaf: vec![NONE; boxes.len()],
            nodes: Vec::with_capacity(2 * items.len() / LEAF + 2),
            boxes,
            items: keyed.into_iter().map(|(_, i)| i).collect(),
            dirty: Vec::new(),
        };
        if !t.items.is_empty() {
            t.split(0, t.items.len(), NONE);
        }
        t
    }

    /// As [`Bvh::new`], cut at the median of the longest side of every node instead: a few
    /// times slower to make and better to search (fewer boxes overlap), for a tree that answers
    /// many queries once (a remesh asks it for every new anchor).
    pub fn new_fine(boxes: Vec<Aabb>) -> Bvh {
        let mut items: Vec<u32> = (0..boxes.len() as u32)
            .filter(|&i| !boxes[i as usize].is_empty())
            .collect();
        let centres: Vec<V3> = boxes.iter().map(Aabb::centre).collect();
        let mut t = Bvh {
            leaf: vec![NONE; boxes.len()],
            nodes: Vec::with_capacity(2 * items.len() / LEAF + 2),
            boxes,
            items: Vec::new(),
            dirty: Vec::new(),
        };
        if !items.is_empty() {
            let n = items.len();
            split_median(&mut items, &centres, 0, n);
            t.items = items;
            t.split(0, n, NONE);
        }
        t
    }

    /// A tree over points: point `i` is in it when `keep(i)`.
    pub fn of_points(points: &[V3], keep: impl Fn(usize) -> bool) -> Bvh {
        Bvh::new(
            points
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    if keep(i) {
                        Aabb::point(*p)
                    } else {
                        Aabb::EMPTY
                    }
                })
                .collect(),
        )
    }

    /// Make the node over `items[start..end]` and those below it; its number.
    fn split(&mut self, start: usize, end: usize, parent: u32) -> u32 {
        let at = self.nodes.len() as u32;
        let count = end - start;
        if count <= LEAF {
            let mut bounds = Aabb::EMPTY;
            for &i in &self.items[start..end] {
                bounds = bounds.union(&self.boxes[i as usize]);
                self.leaf[i as usize] = at;
            }
            self.nodes.push(Node {
                bounds,
                parent,
                first: start as u32,
                second: NONE,
                count: count as u32,
            });
            return at;
        }
        self.nodes.push(Node {
            bounds: Aabb::EMPTY,
            parent,
            first: NONE,
            second: NONE,
            count: 0,
        });
        let mid = start + count / 2;
        let first = self.split(start, mid, at);
        let second = self.split(mid, end, at);
        let bounds = self.nodes[first as usize]
            .bounds
            .union(&self.nodes[second as usize].bounds);
        let n = &mut self.nodes[at as usize];
        n.first = first;
        n.second = second;
        n.bounds = bounds;
        at
    }

    /// The number of items (also those left out of the tree).
    pub fn len(&self) -> usize {
        self.boxes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.boxes.is_empty()
    }

    /// The box of item `i`.
    pub fn bounds(&self, i: u32) -> Aabb {
        self.boxes[i as usize]
    }

    /// The box round everything in the tree (empty for an empty tree).
    pub fn root(&self) -> Aabb {
        self.nodes.first().map_or(Aabb::EMPTY, |n| n.bounds)
    }

    /// Give item `i` a new box; the tree follows at the next `refit`. An item that was left out
    /// of the tree stays out.
    pub fn set(&mut self, i: u32, b: Aabb) {
        self.boxes[i as usize] = b;
        let l = self.leaf[i as usize];
        if l != NONE {
            self.dirty.push(l);
        }
    }

    /// Bring the boxes of the tree up to date with the items changed by `set` since the last
    /// time: their leaves and the nodes above them.
    pub fn refit(&mut self) {
        let mut dirty = std::mem::take(&mut self.dirty);
        dirty.sort_unstable();
        dirty.dedup();
        for &l in &dirty {
            let n = &self.nodes[l as usize];
            let mut b = Aabb::EMPTY;
            for &i in &self.items[n.first as usize..(n.first + n.count) as usize] {
                b = b.union(&self.boxes[i as usize]);
            }
            self.nodes[l as usize].bounds = b;
            let mut up = self.nodes[l as usize].parent;
            while up != NONE {
                let n = &self.nodes[up as usize];
                let b = self.nodes[n.first as usize]
                    .bounds
                    .union(&self.nodes[n.second as usize].bounds);
                if b == n.bounds {
                    // nothing above changes for this leaf (another dirty leaf walks its own way)
                    break;
                }
                self.nodes[up as usize].bounds = b;
                up = self.nodes[up as usize].parent;
            }
        }
        dirty.clear();
        self.dirty = dirty;
    }

    /// Give every item a new box at once (the tree keeps its shape, every node is worked out
    /// again). For the boxes of a whole mesh that has moved.
    pub fn refit_all(&mut self, boxes: impl Fn(u32) -> Aabb) {
        for (i, b) in self.boxes.iter_mut().enumerate() {
            if self.leaf[i] != NONE {
                *b = boxes(i as u32);
            }
        }
        // a child comes after its parent in `nodes`, so from the back every child is done first
        for k in (0..self.nodes.len()).rev() {
            let n = &self.nodes[k];
            let b = if n.count > 0 {
                let mut b = Aabb::EMPTY;
                for &i in &self.items[n.first as usize..(n.first + n.count) as usize] {
                    b = b.union(&self.boxes[i as usize]);
                }
                b
            } else {
                self.nodes[n.first as usize]
                    .bounds
                    .union(&self.nodes[n.second as usize].bounds)
            };
            self.nodes[k].bounds = b;
        }
        self.dirty.clear();
    }

    /// Walk the tree, going into the nodes `enter` lets in, and give `found` every item of the
    /// leaves reached.
    fn walk(&self, enter: impl Fn(&Aabb) -> bool, mut found: impl FnMut(u32)) {
        if self.nodes.is_empty() {
            return;
        }
        let mut stack = vec![0u32];
        while let Some(k) = stack.pop() {
            let n = &self.nodes[k as usize];
            if !enter(&n.bounds) {
                continue;
            }
            if n.count > 0 {
                for &i in &self.items[n.first as usize..(n.first + n.count) as usize] {
                    found(i);
                }
            } else {
                stack.push(n.second);
                stack.push(n.first);
            }
        }
    }

    /// The items whose box meets `q` (touching counts), in ascending order.
    pub fn overlapping(&self, q: &Aabb) -> Vec<u32> {
        let mut out = Vec::new();
        self.walk(
            |b| b.meets(q),
            |i| {
                if self.boxes[i as usize].meets(q) {
                    out.push(i)
                }
            },
        );
        out.sort_unstable();
        out
    }

    /// The items whose box comes within `r` of `p`, in ascending order: at least every item
    /// whose box is nearer than `r` worked out as `sqrt(distance2)` (a little more, so a caller's
    /// own test of `distance < r` never misses one).
    pub fn within(&self, p: V3, r: f64) -> Vec<u32> {
        let r2 = r * r * (1.0 + 1e-9) + f64::MIN_POSITIVE;
        let mut out = Vec::new();
        self.walk(
            |b| b.distance2(p) <= r2,
            |i| {
                if self.boxes[i as usize].distance2(p) <= r2 {
                    out.push(i)
                }
            },
        );
        out.sort_unstable();
        out
    }

    /// The item nearest to `p` by `dist` (the caller's exact distance to an item), the lowest
    /// number among items as near, with its distance; only items within `limit` are looked at
    /// (`f64::INFINITY` for all). `slack` is how far the caller's distance may come out below
    /// the distance to the item's box (rounding); a node is passed over only when its box is
    /// further than the best so far by more than that. A distance that is NaN never wins.
    pub fn nearest(
        &self,
        p: V3,
        limit: f64,
        slack: f64,
        mut dist: impl FnMut(u32) -> f64,
    ) -> Option<(u32, f64)> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut best: Option<(u32, f64)> = None;
        let bound = |best: &Option<(u32, f64)>| best.map_or(limit, |(_, d)| d.min(limit)) + slack;
        let mut stack: Vec<(u32, f64)> = vec![(0, self.nodes[0].bounds.distance2(p).sqrt())];
        while let Some((k, d)) = stack.pop() {
            if d > bound(&best) {
                continue;
            }
            let n = &self.nodes[k as usize];
            if n.count > 0 {
                for &i in &self.items[n.first as usize..(n.first + n.count) as usize] {
                    if self.boxes[i as usize].distance2(p).sqrt() > bound(&best) {
                        continue;
                    }
                    let di = dist(i);
                    let better = match best {
                        None => di <= limit,
                        Some((bi, bd)) => di < bd || (di == bd && i < bi),
                    };
                    if better {
                        best = Some((i, di));
                    }
                }
            } else {
                let (a, b) = (n.first, n.second);
                let (da, db) = (
                    self.nodes[a as usize].bounds.distance2(p).sqrt(),
                    self.nodes[b as usize].bounds.distance2(p).sqrt(),
                );
                // the nearer is looked at first
                if da <= db {
                    stack.push((b, db));
                    stack.push((a, da));
                } else {
                    stack.push((a, da));
                    stack.push((b, db));
                }
            }
        }
        best
    }

    /// The first hit of the ray `o + t d` (t >= 0) by `hit` (the caller's exact test of an item,
    /// giving its `t`), the lowest number among hits as near. `slack` is how much the caller's
    /// `t` may come out before the ray enters the item's box (rounding): boxes are met grown by
    /// it, and passed over only when they start further than the best hit by more than it.
    pub fn ray(
        &self,
        o: V3,
        d: V3,
        slack: f64,
        mut hit: impl FnMut(u32) -> Option<f64>,
    ) -> Option<(u32, f64)> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut best: Option<(u32, f64)> = None;
        let far = |best: &Option<(u32, f64)>| best.map_or(f64::INFINITY, |(_, t)| t + slack);
        let enter = |b: &Aabb, far: f64| b.grown(slack).entry(o, d, far);
        let t0 = enter(&self.nodes[0].bounds, f64::INFINITY)?;
        let mut stack: Vec<(u32, f64)> = vec![(0, t0)];
        while let Some((k, t)) = stack.pop() {
            if t > far(&best) {
                continue;
            }
            let n = &self.nodes[k as usize];
            if n.count > 0 {
                for &i in &self.items[n.first as usize..(n.first + n.count) as usize] {
                    if enter(&self.boxes[i as usize], far(&best)).is_none() {
                        continue;
                    }
                    let Some(ti) = hit(i) else { continue };
                    let better = match best {
                        None => true,
                        Some((bi, bt)) => ti < bt || (ti == bt && i < bi),
                    };
                    if better {
                        best = Some((i, ti));
                    }
                }
            } else {
                let f = far(&best);
                let (a, b) = (n.first, n.second);
                let (ta, tb) = (
                    enter(&self.nodes[a as usize].bounds, f),
                    enter(&self.nodes[b as usize].bounds, f),
                );
                match (ta, tb) {
                    (Some(ta), Some(tb)) if ta <= tb => {
                        stack.push((b, tb));
                        stack.push((a, ta));
                    }
                    (Some(ta), Some(tb)) => {
                        stack.push((a, ta));
                        stack.push((b, tb));
                    }
                    (Some(ta), None) => stack.push((a, ta)),
                    (None, Some(tb)) => stack.push((b, tb)),
                    (None, None) => {}
                }
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small fixed pseudo-random sequence (the tests must not depend on a crate).
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
        }

        fn point(&mut self, size: f64) -> V3 {
            [0, 1, 2].map(|_| (self.next() - 0.5) * size)
        }
    }

    fn boxes(rng: &mut Rng, n: usize) -> Vec<Aabb> {
        (0..n)
            .map(|k| {
                if k % 17 == 5 {
                    return Aabb::EMPTY;
                }
                let c = rng.point(100.0);
                let s = rng.point(6.0);
                Aabb::triangle([
                    c,
                    [c[0] + s[0], c[1], c[2] + s[2]],
                    [c[0], c[1] + s[1], c[2]],
                ])
            })
            .collect()
    }

    fn brute_overlapping(b: &[Aabb], q: &Aabb) -> Vec<u32> {
        (0..b.len() as u32)
            .filter(|&i| !b[i as usize].is_empty() && b[i as usize].meets(q))
            .collect()
    }

    #[test]
    fn overlapping_and_within_find_what_a_walk_finds() {
        let mut rng = Rng(1);
        for n in [0, 1, 7, 8, 9, 100, 3000] {
            let b = boxes(&mut rng, n);
            for t in [Bvh::new(b.clone()), Bvh::new_fine(b.clone())] {
                for _ in 0..50 {
                    let c = rng.point(120.0);
                    let q = Aabb::point(c).grown(rng.next() * 20.0);
                    assert_eq!(t.overlapping(&q), brute_overlapping(&b, &q));
                    let r = rng.next() * 25.0;
                    let want: Vec<u32> = (0..n as u32)
                        .filter(|&i| {
                            !b[i as usize].is_empty() && b[i as usize].distance2(c).sqrt() < r
                        })
                        .collect();
                    let got: Vec<u32> = t
                        .within(c, r)
                        .into_iter()
                        .filter(|&i| b[i as usize].distance2(c).sqrt() < r)
                        .collect();
                    assert_eq!(got, want);
                }
            }
        }
    }

    #[test]
    fn points_within_a_radius() {
        let mut rng = Rng(2);
        let pts: Vec<V3> = (0..5000).map(|_| rng.point(50.0)).collect();
        let t = Bvh::of_points(&pts, |i| i % 3 != 0);
        for _ in 0..100 {
            let c = rng.point(60.0);
            let r = rng.next() * 12.0;
            let d = |p: V3| {
                ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)).sqrt()
            };
            let want: Vec<u32> = (0..pts.len() as u32)
                .filter(|&i| i % 3 != 0 && d(pts[i as usize]) < r)
                .collect();
            let got: Vec<u32> = t
                .within(c, r)
                .into_iter()
                .filter(|&i| d(pts[i as usize]) < r)
                .collect();
            assert_eq!(got, want);
            // also points exactly on the radius come back, so a test with `<=` finds them too
            if let Some(&i) = want.last() {
                let ri = d(pts[i as usize]);
                assert!(t.within(c, ri).contains(&i));
            }
        }
    }

    #[test]
    fn refit_follows_moved_items() {
        let mut rng = Rng(3);
        let mut b = boxes(&mut rng, 2000);
        let mut t = Bvh::new(b.clone());
        for round in 0..30 {
            // move a handful, some far
            for _ in 0..(1 + round % 7) {
                let i = (rng.next() * b.len() as f64) as usize;
                let nb = Aabb::point(rng.point(if round % 3 == 0 { 400.0 } else { 100.0 }))
                    .grown(rng.next());
                if !b[i].is_empty() {
                    b[i] = nb;
                }
                t.set(i as u32, b[i]);
            }
            t.refit();
            for _ in 0..20 {
                let q = Aabb::point(rng.point(300.0)).grown(rng.next() * 30.0);
                assert_eq!(t.overlapping(&q), brute_overlapping(&b, &q));
            }
            // the tree is the same as one made anew from the boxes as they are
            let fresh = Bvh::new(b.clone());
            assert_eq!(t.root(), fresh.root());
        }
        // all at once
        let shift: Vec<Aabb> = b
            .iter()
            .map(|x| if x.is_empty() { *x } else { x.grown(0.5) })
            .collect();
        t.refit_all(|i| shift[i as usize]);
        for _ in 0..20 {
            let q = Aabb::point(rng.point(300.0)).grown(rng.next() * 30.0);
            assert_eq!(t.overlapping(&q), brute_overlapping(&shift, &q));
        }
    }

    #[test]
    fn nearest_is_the_first_of_the_nearest() {
        let mut rng = Rng(4);
        // points on a coarse grid, so many tie
        let pts: Vec<V3> = (0..3000)
            .map(|_| rng.point(40.0).map(|c| (c / 4.0).round() * 4.0))
            .collect();
        let t = Bvh::new_fine(pts.iter().map(|p| Aabb::point(*p)).collect());
        let d = |p: V3, q: V3| {
            ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
        };
        for _ in 0..300 {
            let q = rng.point(50.0).map(|c| (c / 2.0).round() * 2.0);
            let mut want: Option<(u32, f64)> = None;
            for (i, p) in pts.iter().enumerate() {
                let di = d(q, *p);
                if want.is_none_or(|(_, b)| di < b) {
                    want = Some((i as u32, di));
                }
            }
            let got = t.nearest(q, f64::INFINITY, 1e-9, |i| d(q, pts[i as usize]));
            assert_eq!(got, want);
            // with a limit
            let lim = rng.next() * 6.0;
            let want_lim = want.filter(|(_, b)| *b <= lim);
            assert_eq!(t.nearest(q, lim, 1e-9, |i| d(q, pts[i as usize])), want_lim);
        }
    }

    #[test]
    fn ray_finds_the_nearest_hit() {
        let mut rng = Rng(5);
        // small spheres as items: a hit is where the ray enters one
        let centres: Vec<V3> = (0..2000).map(|_| rng.point(100.0)).collect();
        let r = 1.5;
        let b: Vec<Aabb> = centres.iter().map(|c| Aabb::point(*c).grown(r)).collect();
        let t = Bvh::new(b);
        let hit = |o: V3, d: V3, c: V3| {
            let oc = [0, 1, 2].map(|k| o[k] - c[k]);
            let bq = oc[0] * d[0] + oc[1] * d[1] + oc[2] * d[2];
            let cq = oc[0] * oc[0] + oc[1] * oc[1] + oc[2] * oc[2] - r * r;
            let disc = bq * bq - cq;
            if disc < 0.0 {
                return None;
            }
            let t = -bq - disc.sqrt();
            (t >= 0.0).then_some(t)
        };
        for k in 0..300 {
            let o = rng.point(300.0);
            let mut d = [0, 1, 2].map(|j| rng.point(100.0)[j] - o[j]);
            if k % 10 == 0 {
                d[k % 3] = 0.0;
            }
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let d = d.map(|c| c / l);
            let mut want: Option<(u32, f64)> = None;
            for (i, c) in centres.iter().enumerate() {
                if let Some(ti) = hit(o, d, *c)
                    && want.is_none_or(|(_, b)| ti < b)
                {
                    want = Some((i as u32, ti));
                }
            }
            assert_eq!(t.ray(o, d, 1e-9, |i| hit(o, d, centres[i as usize])), want);
        }
    }

    #[test]
    fn an_empty_tree_finds_nothing() {
        let t = Bvh::new(vec![Aabb::EMPTY; 5]);
        assert!(t.overlapping(&Aabb::point([0.0; 3]).grown(1e9)).is_empty());
        assert!(t.within([0.0; 3], 1e9).is_empty());
        assert_eq!(t.nearest([0.0; 3], f64::INFINITY, 0.0, |_| 0.0), None);
        assert_eq!(t.ray([0.0; 3], [1.0, 0.0, 0.0], 0.0, |_| Some(0.0)), None);
        assert_eq!(Bvh::new(Vec::new()).root(), Aabb::EMPTY);
    }
}
