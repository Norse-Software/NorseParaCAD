//! Voxel remesh: a new, even, closed surface over the volume a skin encloses, made from a grid of
//! voxels, so that parts of the skin that overlap or were pushed into each other become one
//! volume with no walls inside it.
//!
//! * **Inside or outside.** Every grid point gets its winding number: along every grid line in x
//!   the crossings with the triangles are counted with their direction (out of the volume +1, into
//!   it -1), summed from the far end. A point is inside when the number is above zero, so where
//!   two closed parts overlap (number 2) the point is inside once: the union. The grid is set off
//!   by a small odd fraction of a voxel, so a grid line does not run through the corners and edges
//!   of a skin made on round numbers.
//! * **Distance.** At the corners of the voxels the surface passes through, the distance to the
//!   nearest triangle (through the tree of `spatial::Bvh`) gives the place of the surface along
//!   the edges, with the sign of inside (negative) or outside.
//! * **Surface.** Marching tetrahedra: every voxel is cut into six tetrahedra round its long
//!   diagonal, the same way in every voxel, and each tetrahedron with corners on both sides
//!   gives a triangle or two. A point on an edge of the grid is one point for every tetrahedron
//!   that has the edge, so the surface is closed and every edge is used by two triangles, once
//!   each way. Each triangle is turned so that it faces from the inside corners to the outside
//!   ones (outwards).
//! * **Even.** A place on an edge is kept a twentieth of the edge away from its ends (no
//!   triangles of no size), and then the points are slid along the surface towards the middle of
//!   their neighbours a few times (the part of the move along the normal is left out, and a move
//!   that would turn a triangle over is not made).

use crate::V3;
use crate::export::cross;
use crate::frame::{add, dot, norm, scale, sub};
use crate::spatial::{Aabb, Bvh};
use std::collections::HashMap;

/// The most voxels along the longest side of the box of the skin.
pub const MAX_CELLS: u32 = 192;

/// A surface made by [`voxel_surface`].
#[derive(Debug, Clone)]
pub struct VoxelSurface {
    pub points: Vec<V3>,
    /// Wound outwards.
    pub triangles: Vec<[u32; 3]>,
    /// The size of a voxel.
    pub voxel: f64,
}

/// How far a crossing is kept from the ends of its edge, as a share of the edge.
const END_GAP: f64 = 0.05;
/// How often the points are slid towards the middle of their neighbours.
const RELAX_ROUNDS: usize = 4;

/// The six tetrahedra of a voxel round the diagonal from corner 0 to corner 7 (corner `c` is at
/// `(c & 1, c >> 1 & 1, c >> 2 & 1)`).
const TETS: [[usize; 4]; 6] = [
    [0, 1, 3, 7],
    [0, 3, 2, 7],
    [0, 2, 6, 7],
    [0, 6, 4, 7],
    [0, 4, 5, 7],
    [0, 5, 1, 7],
];

struct Grid {
    origin: V3,
    h: f64,
    n: [usize; 3],
}

impl Grid {
    fn index(&self, i: usize, j: usize, k: usize) -> usize {
        i + self.n[0] * (j + self.n[1] * k)
    }

    fn point(&self, i: usize, j: usize, k: usize) -> V3 {
        [
            self.origin[0] + i as f64 * self.h,
            self.origin[1] + j as f64 * self.h,
            self.origin[2] + k as f64 * self.h,
        ]
    }

    fn coords(&self, at: usize) -> [usize; 3] {
        let i = at % self.n[0];
        let j = (at / self.n[0]) % self.n[1];
        let k = at / (self.n[0] * self.n[1]);
        [i, j, k]
    }
}

/// The closed surface of the volume the triangles enclose (their union where closed parts
/// overlap), with `cells` voxels along the longest side of their box (at most [`MAX_CELLS`]).
/// None when there is nothing to enclose (no triangles, a flat box, nothing inside).
pub fn voxel_surface(points: &[V3], triangles: &[[u32; 3]], cells: u32) -> Option<VoxelSurface> {
    if triangles.is_empty() || points.is_empty() {
        return None;
    }
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for t in triangles {
        for &i in t {
            let p = *points.get(i as usize)?;
            if p.iter().any(|c| !c.is_finite()) {
                return None;
            }
            for d in 0..3 {
                lo[d] = lo[d].min(p[d]);
                hi[d] = hi[d].max(p[d]);
            }
        }
    }
    let longest = (0..3).map(|d| hi[d] - lo[d]).fold(0.0, f64::max);
    if longest <= 0.0 {
        return None;
    }
    let cells = cells.clamp(2, MAX_CELLS);
    let h = longest / f64::from(cells);
    // a margin of two voxels, set off by odd fractions so no grid line meets a round number
    let jitter = [0.127_349_1, 0.231_756_3, 0.318_093_7];
    let origin: V3 = std::array::from_fn(|d| lo[d] - (2.0 - jitter[d]) * h);
    let n: [usize; 3] = std::array::from_fn(|d| ((hi[d] - origin[d]) / h).ceil() as usize + 3);
    let grid = Grid { origin, h, n };
    let inside = winding_inside(points, triangles, &grid);
    if !inside.iter().any(|&b| b) {
        return None;
    }
    let field = signed_distance(points, triangles, &grid, &inside);
    let (mut out_points, out_tris) = march(&grid, &inside, &field);
    relax(&mut out_points, &out_tris);
    Some(VoxelSurface {
        points: out_points,
        triangles: out_tris,
        voxel: h,
    })
}

/// Inside or outside for every grid point, by the winding number along grid lines in x.
fn winding_inside(points: &[V3], triangles: &[[u32; 3]], g: &Grid) -> Vec<bool> {
    let [nx, ny, nz] = g.n;
    // the crossings of every line (j, k): where in x, and +1 out / -1 in
    let mut lines: Vec<Vec<(f64, i32)>> = vec![Vec::new(); ny * nz];
    for t in triangles {
        let [a, b, c] = t.map(|i| points[i as usize]);
        let nrm = cross(sub(b, a), sub(c, a));
        if nrm[0] == 0.0 {
            // edge on to the lines: a line through it crosses the neighbours instead
            continue;
        }
        let sign = if nrm[0] > 0.0 { 1 } else { -1 };
        let (ylo, yhi) = (a[1].min(b[1]).min(c[1]), a[1].max(b[1]).max(c[1]));
        let (zlo, zhi) = (a[2].min(b[2]).min(c[2]), a[2].max(b[2]).max(c[2]));
        let j0 = ((ylo - g.origin[1]) / g.h).ceil().max(0.0) as usize;
        let j1 = (((yhi - g.origin[1]) / g.h).floor().max(-1.0) + 1.0) as usize;
        let k0 = ((zlo - g.origin[2]) / g.h).ceil().max(0.0) as usize;
        let k1 = (((zhi - g.origin[2]) / g.h).floor().max(-1.0) + 1.0) as usize;
        for k in k0..k1.min(nz) {
            let z = g.origin[2] + k as f64 * g.h;
            for j in j0..j1.min(ny) {
                let y = g.origin[1] + j as f64 * g.h;
                // the point (y, z) in the triangle seen along x: the signed areas of the three
                // edges all have one sign (a point on an edge counts on one side only)
                let side = |p: V3, q: V3| (q[1] - p[1]) * (z - p[2]) - (q[2] - p[2]) * (y - p[1]);
                let (s0, s1, s2) = (side(a, b), side(b, c), side(c, a));
                let all_pos = s0 > 0.0 && s1 > 0.0 && s2 > 0.0;
                let all_neg = s0 < 0.0 && s1 < 0.0 && s2 < 0.0;
                if !(all_pos || all_neg) {
                    continue;
                }
                // x of the plane of the triangle at (y, z)
                let x = a[0] - (nrm[1] * (y - a[1]) + nrm[2] * (z - a[2])) / nrm[0];
                lines[j + ny * k].push((x, sign));
            }
        }
    }
    let mut inside = vec![false; nx * ny * nz];
    for k in 0..nz {
        for j in 0..ny {
            let line = &mut lines[j + ny * k];
            if line.is_empty() {
                continue;
            }
            line.sort_by(|p, q| p.0.total_cmp(&q.0));
            // the winding number at x is the sum of the crossings beyond x
            let mut beyond: i32 = line.iter().map(|c| c.1).sum();
            let mut at = 0;
            for i in 0..nx {
                let x = g.origin[0] + i as f64 * g.h;
                while at < line.len() && line[at].0 <= x {
                    beyond -= line[at].1;
                    at += 1;
                }
                inside[g.index(i, j, k)] = beyond > 0;
            }
        }
    }
    inside
}

/// The signed distance to the surface (negative inside) at the corners of the voxels that have
/// corners on both sides; elsewhere a voxel's size with the sign, which is never used for a
/// place on an edge.
fn signed_distance(points: &[V3], triangles: &[[u32; 3]], g: &Grid, inside: &[bool]) -> Vec<f32> {
    let [nx, ny, nz] = g.n;
    let mut near = vec![false; inside.len()];
    for k in 0..nz - 1 {
        for j in 0..ny - 1 {
            for i in 0..nx - 1 {
                let first = inside[g.index(i, j, k)];
                let corners = corner_indices(g, i, j, k);
                if corners.iter().any(|&c| inside[c] != first) {
                    for c in corners {
                        near[c] = true;
                    }
                }
            }
        }
    }
    let tris: Vec<[V3; 3]> = triangles
        .iter()
        .map(|t| t.map(|i| points[i as usize]))
        .collect();
    let tree = Bvh::new_fine(tris.iter().map(|t| Aabb::triangle(*t)).collect());
    let slack = 1e-9 * (1.0 + g.h * (g.n[0] + g.n[1] + g.n[2]) as f64);
    let tiny = 1e-6 * g.h;
    (0..inside.len())
        .map(|at| {
            let s = if inside[at] { -1.0 } else { 1.0 };
            if !near[at] {
                return (s * g.h) as f32;
            }
            let [i, j, k] = g.coords(at);
            let p = g.point(i, j, k);
            let d = tree
                .nearest(p, f64::INFINITY, slack, |t| {
                    let [a, b, c] = tris[t as usize];
                    point_triangle_distance(p, a, b, c)
                })
                .map_or(g.h, |(_, d)| d);
            (s * d.max(tiny)) as f32
        })
        .collect()
}

fn corner_indices(g: &Grid, i: usize, j: usize, k: usize) -> [usize; 8] {
    std::array::from_fn(|c| g.index(i + (c & 1), j + (c >> 1 & 1), k + (c >> 2 & 1)))
}

/// The distance from `p` to the triangle (a, b, c).
pub fn point_triangle_distance(p: V3, a: V3, b: V3, c: V3) -> f64 {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return norm(ap);
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return norm(bp);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return norm(sub(p, add(a, scale(ab, v))));
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return norm(cp);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return norm(sub(p, add(a, scale(ac, w))));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return norm(sub(p, add(b, scale(sub(c, b), w))));
    }
    let denom = va + vb + vc;
    if denom.abs() < 1e-300 {
        // no area: the nearest of its edges
        let seg = |s: V3, e: V3| {
            let d = sub(e, s);
            let t = (dot(sub(p, s), d) / dot(d, d).max(1e-300)).clamp(0.0, 1.0);
            norm(sub(p, add(s, scale(d, t))))
        };
        return seg(a, b).min(seg(b, c)).min(seg(c, a));
    }
    let (v, w) = (vb / denom, vc / denom);
    norm(sub(p, add(a, add(scale(ab, v), scale(ac, w)))))
}

/// Marching tetrahedra over the grid: the points and the triangles, wound outwards.
fn march(g: &Grid, inside: &[bool], field: &[f32]) -> (Vec<V3>, Vec<[u32; 3]>) {
    let [nx, ny, nz] = g.n;
    let mut points: Vec<V3> = Vec::new();
    let mut on_edge: HashMap<(usize, usize), u32> = HashMap::new();
    let mut tris: Vec<[u32; 3]> = Vec::new();
    let mut vertex = |a: usize, b: usize, points: &mut Vec<V3>| -> u32 {
        let key = (a.min(b), a.max(b));
        if let Some(&v) = on_edge.get(&key) {
            return v;
        }
        let (fa, fb) = (f64::from(field[key.0]), f64::from(field[key.1]));
        let t = if (fa - fb).abs() > 0.0 {
            (fa / (fa - fb)).clamp(END_GAP, 1.0 - END_GAP)
        } else {
            0.5
        };
        let [ia, ja, ka] = g.coords(key.0);
        let [ib, jb, kb] = g.coords(key.1);
        let (pa, pb) = (g.point(ia, ja, ka), g.point(ib, jb, kb));
        points.push(add(pa, scale(sub(pb, pa), t)));
        let v = (points.len() - 1) as u32;
        on_edge.insert(key, v);
        v
    };
    for k in 0..nz - 1 {
        for j in 0..ny - 1 {
            for i in 0..nx - 1 {
                let c = corner_indices(g, i, j, k);
                let first = inside[c[0]];
                if c.iter().all(|&x| inside[x] == first) {
                    continue;
                }
                for tet in TETS {
                    let v = tet.map(|q| c[q]);
                    let ins: Vec<usize> = v.iter().copied().filter(|&x| inside[x]).collect();
                    let outs: Vec<usize> = v.iter().copied().filter(|&x| !inside[x]).collect();
                    if ins.is_empty() || outs.is_empty() {
                        continue;
                    }
                    let mut faces: Vec<[u32; 3]> = Vec::new();
                    match ins.len() {
                        1 => faces.push([
                            vertex(ins[0], outs[0], &mut points),
                            vertex(ins[0], outs[1], &mut points),
                            vertex(ins[0], outs[2], &mut points),
                        ]),
                        3 => faces.push([
                            vertex(outs[0], ins[0], &mut points),
                            vertex(outs[0], ins[1], &mut points),
                            vertex(outs[0], ins[2], &mut points),
                        ]),
                        _ => {
                            let (a, b) = (ins[0], ins[1]);
                            let (c2, d) = (outs[0], outs[1]);
                            let ac = vertex(a, c2, &mut points);
                            let ad = vertex(a, d, &mut points);
                            let bd = vertex(b, d, &mut points);
                            let bc = vertex(b, c2, &mut points);
                            faces.push([ac, ad, bd]);
                            faces.push([ac, bd, bc]);
                        }
                    }
                    // outwards: from the inside corners towards the outside ones
                    let centre = |list: &[usize]| {
                        let mut s = [0.0; 3];
                        for &x in list {
                            let [a, b, c] = g.coords(x);
                            s = add(s, g.point(a, b, c));
                        }
                        scale(s, 1.0 / list.len() as f64)
                    };
                    let out_dir = sub(centre(&outs), centre(&ins));
                    for mut f in faces {
                        let [p, q, r] = f.map(|x| points[x as usize]);
                        if dot(cross(sub(q, p), sub(r, p)), out_dir) < 0.0 {
                            f.swap(1, 2);
                        }
                        tris.push(f);
                    }
                }
            }
        }
    }
    (points, tris)
}

/// Slide the points along the surface towards the middle of their neighbours (see the module
/// text). A move that turns a triangle over is taken back.
fn relax(points: &mut [V3], tris: &[[u32; 3]]) {
    let n = points.len();
    let mut nb: Vec<Vec<u32>> = vec![Vec::new(); n];
    let mut at: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (k, t) in tris.iter().enumerate() {
        for m in 0..3 {
            let (a, b) = (t[m], t[(m + 1) % 3]);
            nb[a as usize].push(b);
            nb[b as usize].push(a);
            at[a as usize].push(k as u32);
        }
    }
    for l in &mut nb {
        l.sort_unstable();
        l.dedup();
    }
    let face = |p: &[V3], t: [u32; 3]| {
        let [a, b, c] = t.map(|i| p[i as usize]);
        cross(sub(b, a), sub(c, a))
    };
    for _ in 0..RELAX_ROUNDS {
        let before = points.to_vec();
        for i in 0..n {
            if nb[i].is_empty() {
                continue;
            }
            let mut mid = [0.0; 3];
            for &j in &nb[i] {
                mid = add(mid, before[j as usize]);
            }
            mid = scale(mid, 1.0 / nb[i].len() as f64);
            let mut normal = [0.0; 3];
            for &k in &at[i] {
                normal = add(normal, face(&before, tris[k as usize]));
            }
            let l = norm(normal);
            let mut step = scale(sub(mid, before[i]), 0.5);
            if l > 0.0 {
                let u = scale(normal, 1.0 / l);
                step = sub(step, scale(u, dot(step, u)));
            }
            points[i] = add(before[i], step);
        }
        // take back the moves round a triangle that turned over (twice: a point taken back can
        // turn a neighbour's triangle)
        for _ in 0..3 {
            let mut back = false;
            for t in tris {
                let (was, now) = (face(&before, *t), face(points, *t));
                if dot(was, now) <= 0.0 && norm(was) > 0.0 {
                    for &i in t {
                        if points[i as usize] != before[i as usize] {
                            points[i as usize] = before[i as usize];
                            back = true;
                        }
                    }
                }
            }
            if !back {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A closed box from `lo` to `hi`, wound outwards (two triangles a side).
    fn cube(lo: V3, hi: V3, base: u32) -> (Vec<V3>, Vec<[u32; 3]>) {
        let p: Vec<V3> = (0..8)
            .map(|c| {
                [
                    if c & 1 == 0 { lo[0] } else { hi[0] },
                    if c & 2 == 0 { lo[1] } else { hi[1] },
                    if c & 4 == 0 { lo[2] } else { hi[2] },
                ]
            })
            .collect();
        let quads = [
            [0, 2, 3, 1], // z low, normal -z
            [4, 5, 7, 6], // z high
            [0, 1, 5, 4], // y low
            [2, 6, 7, 3], // y high
            [0, 4, 6, 2], // x low
            [1, 3, 7, 5], // x high
        ];
        let mut t = Vec::new();
        for q in quads {
            t.push([q[0] + base, q[1] + base, q[2] + base]);
            t.push([q[0] + base, q[2] + base, q[3] + base]);
        }
        (p, t)
    }

    #[test]
    fn the_cube_of_the_tests_is_wound_outwards() {
        let (p, t) = cube([0.0; 3], [1.0; 3], 0);
        let mut v = 0.0;
        for tr in &t {
            let [a, b, c] = tr.map(|i| p[i as usize]);
            v += dot(a, cross(b, c)) / 6.0;
        }
        assert!((v - 1.0).abs() < 1e-12, "{v}");
    }

    #[test]
    fn a_point_is_inside_a_box_exactly_when_it_is_between_its_sides() {
        let (p, t) = cube([0.0; 3], [10.0, 6.0, 4.0], 0);
        let g = Grid {
            origin: [-2.13, -2.27, -1.91],
            h: 0.5,
            n: [30, 22, 18],
        };
        let inside = winding_inside(&p, &t, &g);
        for (at, &is) in inside.iter().enumerate() {
            let [i, j, k] = g.coords(at);
            let q = g.point(i, j, k);
            let want = (0..3).all(|d| q[d] > 0.0 && q[d] < [10.0, 6.0, 4.0][d]);
            assert_eq!(is, want, "{q:?}");
        }
    }
}
