//! Contoured blocks (the support comb, the tunnel / bridge block): a block made of upright
//! columns on a grid in a frame on the plate, each column as high as the model over it allows
//! with the gap, so the block's top follows the model's underside in steps.
//!
//! * [`Columns`]: the grid (lines along `u`, the frame's direction on the plate, and along `v`,
//!   square to it on its left) and per cell the solid stretches of height (a column from the
//!   plate, with holes cut through it where a grip hole, a label or a crush channel goes);
//! * [`Columns::mesh`]: one closed, outward mesh of the block: a top and a bottom face per
//!   stretch, and upright walls on every grid edge where one side is solid and the other not,
//!   split at every height where a neighbouring stretch starts or ends (no T-joints), so every
//!   edge has exactly two faces;
//! * [`Columns::fix_diagonals`]: two cells that meet only at a corner (a checkerboard of high
//!   and low columns) would share an edge with four faces; the higher of the two is lowered to
//!   its neighbours, which only ever takes material away (the gap is kept);
//! * [`column_top`]: the highest top of one column that keeps `gap` from the model and `side`
//!   beside it (the column grown by `side - gap` keeps `gap`).

use std::collections::BTreeMap;

use sf_sculpt::export::Mesh;

use super::build::search;
use super::clearance::Model;
use super::geom::{self, V2};
use super::mesh;
use crate::model::V3;

/// Faces lower than this rest on the plate.
pub const BED: f64 = 1e-3;
/// A contoured block has at most this many columns (each is searched against the model; the
/// mesh has up to about 12 triangles a column).
pub const MAX_COLUMNS: usize = 20_000;

/// The refusal of a block with more columns than [`MAX_COLUMNS`], if it has.
pub fn too_many(id: u32, at: V2, n: usize) -> Option<super::build::Built> {
    (n > MAX_COLUMNS).then(|| {
        super::build::Built::empty(
            id,
            at,
            super::build::Status::TooManyTriangles,
            format!(
                "the block would have {n} columns, more than {MAX_COLUMNS}: make `cell` larger or the block smaller"
            ),
        )
    })
}

/// A block of upright columns.
#[derive(Debug, Clone)]
pub struct Columns {
    pub origin: V2,
    /// The frame's direction on the plate (unit); `v` is on its left.
    pub along: V2,
    /// The grid lines along `u` and along `v`, increasing.
    pub us: Vec<f64>,
    pub vs: Vec<f64>,
    /// Per cell (`i` along `u`, `j` along `v`, at `j * nu + i`): the solid stretches of height,
    /// from the bottom up, apart from each other.
    pub cells: Vec<Vec<(f64, f64)>>,
}

impl Columns {
    pub fn new(origin: V2, along: V2, us: Vec<f64>, vs: Vec<f64>) -> Columns {
        let n = (us.len().max(1) - 1) * (vs.len().max(1) - 1);
        Columns {
            origin,
            along,
            us,
            vs,
            cells: vec![Vec::new(); n],
        }
    }

    pub fn nu(&self) -> usize {
        self.us.len().max(1) - 1
    }

    pub fn nv(&self) -> usize {
        self.vs.len().max(1) - 1
    }

    pub fn at(&self, i: usize, j: usize) -> usize {
        j * self.nu() + i
    }

    fn left(&self) -> V2 {
        [-self.along[1], self.along[0]]
    }

    /// A point of the frame on the plate.
    pub fn xy(&self, u: f64, v: f64) -> V2 {
        geom::add(
            self.origin,
            geom::add(geom::scale(self.along, u), geom::scale(self.left(), v)),
        )
    }

    /// The cell's area on the plate grown by `grow` on every side, counter-clockwise.
    pub fn rect(&self, i: usize, j: usize, grow: f64) -> Vec<V2> {
        let (u0, u1) = (self.us[i] - grow, self.us[i + 1] + grow);
        let (v0, v1) = (self.vs[j] - grow, self.vs[j + 1] + grow);
        vec![
            self.xy(u0, v0),
            self.xy(u1, v0),
            self.xy(u1, v1),
            self.xy(u0, v1),
        ]
    }

    /// The highest point of a cell (0 when it is empty).
    pub fn top(&self, i: usize, j: usize) -> f64 {
        self.cells[self.at(i, j)].last().map_or(0.0, |s| s.1)
    }

    /// Make every cell a plain column from the plate to its height (0: empty).
    pub fn set_heights(&mut self, h: &[f64]) {
        for (c, &z) in self.cells.iter_mut().zip(h) {
            *c = if z > 0.0 { vec![(0.0, z)] } else { Vec::new() };
        }
    }

    pub fn heights(&self) -> Vec<f64> {
        self.cells
            .iter()
            .map(|c| c.last().map_or(0.0, |s| s.1))
            .collect()
    }

    /// Lower columns until no two cells meet only at a corner above their neighbours (for
    /// plain columns, before holes are cut). Only ever lowers a column, to the height of one
    /// of its neighbours. The number of columns lowered.
    pub fn fix_diagonals(&mut self) -> usize {
        let (nu, nv) = (self.nu(), self.nv());
        let mut h = self.heights();
        let get = |h: &[f64], i: isize, j: isize| -> f64 {
            if i < 0 || j < 0 || i as usize >= nu || j as usize >= nv {
                0.0
            } else {
                h[j as usize * nu + i as usize]
            }
        };
        let mut lowered = 0;
        for _ in 0..10_000 {
            let mut changed = false;
            for j in 0..=nv as isize {
                for i in 0..=nu as isize {
                    // the four cells round the corner (i, j)
                    let a = (i - 1, j - 1);
                    let b = (i, j - 1);
                    let c = (i - 1, j);
                    let d = (i, j);
                    let (ha, hb, hc, hd) = (
                        get(&h, a.0, a.1),
                        get(&h, b.0, b.1),
                        get(&h, c.0, c.1),
                        get(&h, d.0, d.1),
                    );
                    for (p, q, lo) in [
                        ((a, ha), (d, hd), hb.max(hc)),
                        ((b, hb), (c, hc), ha.max(hd)),
                    ] {
                        if p.1.min(q.1) > lo {
                            // lower the lower of the two high ones to the higher low one
                            let k = if p.1 <= q.1 { p.0 } else { q.0 };
                            h[k.1 as usize * nu + k.0 as usize] = lo;
                            changed = true;
                            lowered += 1;
                            break;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        self.set_heights(&h);
        lowered
    }

    /// Keep only the largest group of cells that share sides (the first on a tie). The number
    /// of cells dropped.
    pub fn keep_largest(&mut self) -> usize {
        let (nu, nv) = (self.nu(), self.nv());
        let mut group = vec![usize::MAX; nu * nv];
        let mut sizes: Vec<usize> = Vec::new();
        for start in 0..nu * nv {
            if self.cells[start].is_empty() || group[start] != usize::MAX {
                continue;
            }
            let g = sizes.len();
            let mut stack = vec![start];
            group[start] = g;
            let mut n = 0;
            while let Some(k) = stack.pop() {
                n += 1;
                let (i, j) = (k % nu, k / nu);
                let mut next = Vec::with_capacity(4);
                if i > 0 {
                    next.push(k - 1);
                }
                if i + 1 < nu {
                    next.push(k + 1);
                }
                if j > 0 {
                    next.push(k - nu);
                }
                if j + 1 < nv {
                    next.push(k + nu);
                }
                for m in next {
                    if !self.cells[m].is_empty() && group[m] == usize::MAX {
                        group[m] = g;
                        stack.push(m);
                    }
                }
            }
            sizes.push(n);
        }
        let Some(best) = (0..sizes.len()).max_by(|&a, &b| sizes[a].cmp(&sizes[b]).then(b.cmp(&a)))
        else {
            return 0;
        };
        let mut dropped = 0;
        for (c, g) in self.cells.iter_mut().zip(&group) {
            if !c.is_empty() && *g != best {
                c.clear();
                dropped += 1;
            }
        }
        dropped
    }

    /// Cut the height range `z0..z1` out of a cell (nothing happens where it is not solid).
    pub fn cut(&mut self, i: usize, j: usize, z0: f64, z1: f64) {
        let k = self.at(i, j);
        let mut out = Vec::new();
        for &(a, b) in &self.cells[k] {
            if b <= z0 || a >= z1 {
                out.push((a, b));
                continue;
            }
            if a < z0 {
                out.push((a, z0));
            }
            if b > z1 {
                out.push((z1, b));
            }
        }
        self.cells[k] = out;
    }

    /// The number of cells that are not empty.
    pub fn filled(&self) -> usize {
        self.cells.iter().filter(|c| !c.is_empty()).count()
    }

    /// The volume of the block, from the cells (for checks).
    pub fn volume(&self) -> f64 {
        let mut v = 0.0;
        for j in 0..self.nv() {
            for i in 0..self.nu() {
                let a = (self.us[i + 1] - self.us[i]) * (self.vs[j + 1] - self.vs[j]);
                v += a * self.cells[self.at(i, j)]
                    .iter()
                    .map(|s| s.1 - s.0)
                    .sum::<f64>();
            }
        }
        v
    }

    /// One closed, outward mesh of the block.
    pub fn mesh(&self) -> Mesh {
        let (nu, nv) = (self.nu(), self.nv());
        let empty: Vec<(f64, f64)> = Vec::new();
        let cell = |i: isize, j: isize| -> &Vec<(f64, f64)> {
            if i < 0 || j < 0 || i as usize >= nu || j as usize >= nv {
                &empty
            } else {
                &self.cells[j as usize * nu + i as usize]
            }
        };
        // the heights where something starts or ends at each corner of the grid
        let mut breaks: Vec<Vec<f64>> = Vec::with_capacity((nu + 1) * (nv + 1));
        for j in 0..=nv as isize {
            for i in 0..=nu as isize {
                let mut z: Vec<f64> = Vec::new();
                for (a, b) in [(i - 1, j - 1), (i, j - 1), (i - 1, j), (i, j)] {
                    for s in cell(a, b) {
                        z.push(s.0);
                        z.push(s.1);
                    }
                }
                z.sort_by(f64::total_cmp);
                z.dedup();
                breaks.push(z);
            }
        }
        let mut points: Vec<V3> = Vec::new();
        let mut index: BTreeMap<(usize, usize, u64), u32> = BTreeMap::new();
        let mut tris: Vec<[u32; 3]> = Vec::new();
        let mut vertex = |i: usize, j: usize, z: f64| -> u32 {
            *index.entry((i, j, z.to_bits())).or_insert_with(|| {
                let q = self.xy(self.us[i], self.vs[j]);
                points.push([q[0], q[1], z]);
                (points.len() - 1) as u32
            })
        };
        // tops and bottoms
        for j in 0..nv {
            for i in 0..nu {
                for &(z0, z1) in &self.cells[j * nu + i] {
                    let t = [
                        vertex(i, j, z1),
                        vertex(i + 1, j, z1),
                        vertex(i + 1, j + 1, z1),
                        vertex(i, j + 1, z1),
                    ];
                    tris.push([t[0], t[1], t[2]]);
                    tris.push([t[0], t[2], t[3]]);
                    let b = [
                        vertex(i, j, z0),
                        vertex(i + 1, j, z0),
                        vertex(i + 1, j + 1, z0),
                        vertex(i, j + 1, z0),
                    ];
                    tris.push([b[0], b[2], b[1]]);
                    tris.push([b[0], b[3], b[2]]);
                }
            }
        }
        // walls: an edge from corner p to corner q, with the cell on its right (`r`) and on
        // its left (`l`) seen from above walking from p to q. Walking p -> q, a wall whose
        // corners go p-bottom, q-bottom, q-top, p-top faces right.
        let mut wall =
            |p: (usize, usize), q: (usize, usize), r: &[(f64, f64)], l: &[(f64, f64)]| {
                for (z0, z1, right_solid) in difference(l, r) {
                    let chain = |c: (usize, usize)| -> Vec<f64> {
                        breaks[c.1 * (nu + 1) + c.0]
                            .iter()
                            .copied()
                            .filter(|&z| z >= z0 && z <= z1)
                            .collect()
                    };
                    let (lp, lq) = (chain(p), chain(q));
                    let pv: Vec<u32> = lp.iter().map(|&z| vertex(p.0, p.1, z)).collect();
                    let qv: Vec<u32> = lq.iter().map(|&z| vertex(q.0, q.1, z)).collect();
                    // faces right when the left cell is solid
                    let face_right = !right_solid;
                    let (mut a, mut b) = (0usize, 0usize);
                    while a + 1 < pv.len() || b + 1 < qv.len() {
                        let up_q = a + 1 >= pv.len() || (b + 1 < qv.len() && lq[b + 1] < lp[a + 1]);
                        let t = if up_q {
                            b += 1;
                            [pv[a], qv[b - 1], qv[b]]
                        } else {
                            a += 1;
                            [pv[a - 1], qv[b], pv[a]]
                        };
                        tris.push(if face_right { t } else { [t[0], t[2], t[1]] });
                    }
                }
            };
        // edges along u at v = vs[j]: walking +u, the cell below in v (j - 1) is on the right
        for j in 0..=nv {
            for i in 0..nu {
                wall(
                    (i, j),
                    (i + 1, j),
                    cell(i as isize, j as isize - 1),
                    cell(i as isize, j as isize),
                );
            }
        }
        // edges along v at u = us[i]: walking +v, the cell at larger u (i) is on the right
        for i in 0..=nu {
            for j in 0..nv {
                wall(
                    (i, j),
                    (i, j + 1),
                    cell(i as isize, j as isize),
                    cell(i as isize - 1, j as isize),
                );
            }
        }
        Mesh::new(points, tris)
    }
}

/// Whether `z` is inside one of the stretches.
fn solid(s: &[(f64, f64)], z: f64) -> bool {
    s.iter().any(|&(a, b)| z > a && z < b)
}

/// The heights where exactly one of `l`, `r` is solid, merged into runs: (from, to, whether
/// it is `r` that is solid).
fn difference(l: &[(f64, f64)], r: &[(f64, f64)]) -> Vec<(f64, f64, bool)> {
    let mut z: Vec<f64> = l.iter().chain(r).flat_map(|s| [s.0, s.1]).collect();
    z.sort_by(f64::total_cmp);
    z.dedup();
    let mut out: Vec<(f64, f64, bool)> = Vec::new();
    for w in z.windows(2) {
        let m = 0.5 * (w[0] + w[1]);
        let (sl, sr) = (solid(l, m), solid(r, m));
        if sl == sr {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.1 == w[0] && last.2 == sr => last.1 = w[1],
            _ => out.push((w[0], w[1], sr)),
        }
    }
    out
}

/// The part of the model near an area of the plate (triangles whose shadow's box comes within
/// `margin` of the box of `area`), for many questions about one place.
pub fn local(model: &Model, area: &[V2], margin: f64) -> Mesh {
    let m = model.mesh;
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for q in area {
        for k in 0..2 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    let mut points = Vec::new();
    let mut tris = Vec::new();
    for t in 0..m.triangles.len() {
        let c = m.corners(t);
        let (mut a, mut b) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in &c {
            for k in 0..2 {
                a[k] = a[k].min(p[k]);
                b[k] = b[k].max(p[k]);
            }
        }
        if (0..2).all(|k| a[k] <= hi[k] + margin && b[k] >= lo[k] - margin) {
            let base = points.len() as u32;
            points.extend(c);
            tris.push([base, base + 1, base + 2]);
        }
    }
    Mesh::new(points, tris)
}

/// Why a column has no top.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoTop {
    /// Nothing of the model is over it.
    Nothing,
    /// The model is too low over it, or closer beside it than the gap.
    Blocked,
}

/// The highest top, from `lo` up, of an upright column over the counter-clockwise area `rect`
/// standing on the plate that keeps `gap` from the model (in space) and `side` beside it: the
/// column grown sideways by `side - gap` keeps `gap` (so beside it the air is at least `side`,
/// over it at least `gap`). It starts at the model's lowest face over the grown area less the
/// gap and is lowered by halving the step. With the model near the place only (`local`), the
/// many questions are quick.
pub fn column_top(model: &Model, rect: &[V2], gap: f64, side: f64, lo: f64) -> Result<f64, NoTop> {
    let grow = (side - gap).max(0.0);
    let grown = grow_convex(rect, grow);
    let near = local(model, &grown, gap + side + 1.0);
    let m = Model::new(&near);
    // something of the model must be over the column itself, not only touch its edge
    let n = rect.len() as f64;
    let mid = [
        rect.iter().map(|q| q[0]).sum::<f64>() / n,
        rect.iter().map(|q| q[1]).sum::<f64>() / n,
    ];
    let inner: Vec<V2> = rect
        .iter()
        .map(|&q| geom::add(q, geom::scale(geom::sub(mid, q), 0.01)))
        .collect();
    if m.underside_over(&inner, BED).is_none() {
        return Err(NoTop::Nothing);
    }
    let Some(under) = m.underside_over(&grown, BED) else {
        return Err(NoTop::Nothing);
    };
    search(lo, under - gap, |t| {
        m.clear(&mesh::prism(&grown, 0.0, t), gap)
    })
    .ok_or(NoTop::Blocked)
}

/// A convex counter-clockwise polygon whose edges are moved out by `d` (corners where the
/// moved edges meet; for a rectangle, a larger rectangle).
pub fn grow_convex(p: &[V2], d: f64) -> Vec<V2> {
    if d <= 0.0 {
        return p.to_vec();
    }
    let n = p.len();
    let normal = |i: usize| -> V2 {
        let e = geom::sub(p[(i + 1) % n], p[i]);
        let l = geom::len(e).max(1e-300);
        [e[1] / l, -e[0] / l]
    };
    (0..n)
        .map(|i| {
            let (a, b) = (normal((i + n - 1) % n), normal(i));
            let m = geom::add(a, b);
            let k = d / (1.0 + geom::dot(a, b)).max(1e-9);
            geom::add(p[i], geom::scale(m, k))
        })
        .collect()
}

/// Grid lines from `a` to `b` no further apart than `step`, through every one of `must` (each
/// kept exactly; other lines closer than `min` to them are left out).
pub fn lines(a: f64, b: f64, step: f64, must: &[f64], min: f64) -> Vec<f64> {
    let mut keep: Vec<f64> = vec![a, b];
    keep.extend(must.iter().copied().filter(|&x| x > a && x < b));
    keep.sort_by(f64::total_cmp);
    keep.dedup_by(|x, y| (*x - *y).abs() < 1e-9);
    let mut out: Vec<f64> = Vec::new();
    for w in keep.windows(2) {
        let n = ((w[1] - w[0]) / step - 1e-9).ceil().max(1.0) as usize;
        for k in 0..n {
            let x = w[0] + (w[1] - w[0]) * k as f64 / n as f64;
            if k == 0 || (x - w[0] >= min && w[1] - x >= min) {
                out.push(x);
            }
        }
    }
    out.push(b);
    out
}
