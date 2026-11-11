//! Height maps: the part seen from above (the highest point of it over each cell of a grid), and
//! the stock as it is cut (a column of material per cell, a "dexel", lowered wherever the tool
//! passes). The simulation runs the program's moves over the stock and reports what it removed,
//! where it went below the part (a gouge), where the holder ran into material, and where a rapid
//! move went through material.
//!
//! A cell is cut when its centre is within the tool's radius of the tool's axis; how deep follows
//! the tool's shape (flat, ball, cone). A height map sees only what is visible from above: an
//! undercut is not a gouge here, and walls are as fine as the cells.

use super::geom::{Seg, dist};
use super::program::{Motion, Step};
use super::tools::Tool;

/// Heights over a grid of square cells; `f64::NEG_INFINITY` where there is nothing.
#[derive(Debug, Clone, PartialEq)]
pub struct HeightMap {
    pub x0: f64,
    pub y0: f64,
    pub cell: f64,
    pub nx: usize,
    pub ny: usize,
    pub h: Vec<f64>,
}

impl HeightMap {
    pub fn new(x0: f64, y0: f64, x1: f64, y1: f64, cell: f64, fill: f64) -> HeightMap {
        let nx = (((x1 - x0) / cell).ceil() as usize).max(1);
        let ny = (((y1 - y0) / cell).ceil() as usize).max(1);
        HeightMap {
            x0,
            y0,
            cell,
            nx,
            ny,
            h: vec![fill; nx * ny],
        }
    }

    /// The middle of a cell.
    pub fn centre(&self, i: usize, j: usize) -> [f64; 2] {
        [
            self.x0 + (i as f64 + 0.5) * self.cell,
            self.y0 + (j as f64 + 0.5) * self.cell,
        ]
    }

    /// The cells whose middles are in a box, as index ranges.
    fn range(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> (usize, usize, usize, usize) {
        let lo = |v: f64, o: f64, n: usize| {
            (((v - o) / self.cell - 0.5).ceil().max(0.0) as usize).min(n)
        };
        let hi = |v: f64, o: f64, n: usize| {
            let k = ((v - o) / self.cell - 0.5).floor();
            if k < 0.0 {
                0
            } else {
                ((k as usize) + 1).min(n)
            }
        };
        (
            lo(x0, self.x0, self.nx),
            hi(x1, self.x0, self.nx),
            lo(y0, self.y0, self.ny),
            hi(y1, self.y0, self.ny),
        )
    }

    pub fn at(&self, i: usize, j: usize) -> f64 {
        self.h[j * self.nx + i]
    }

    /// The height at a place (the cell it is in).
    pub fn sample(&self, x: f64, y: f64) -> f64 {
        let i = ((x - self.x0) / self.cell).floor();
        let j = ((y - self.y0) / self.cell).floor();
        if i < 0.0 || j < 0.0 || i as usize >= self.nx || j as usize >= self.ny {
            return f64::NEG_INFINITY;
        }
        self.at(i as usize, j as usize)
    }

    /// Lay triangles in: each cell takes the highest of them over its middle.
    pub fn add_triangles(&mut self, tris: &[[[f64; 3]; 3]]) {
        for t in tris {
            let (a, b, c) = (t[0], t[1], t[2]);
            let den = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1]);
            if den.abs() < 1e-14 {
                continue; // seen edge on
            }
            let (i0, i1, j0, j1) = self.range(
                a[0].min(b[0]).min(c[0]),
                a[1].min(b[1]).min(c[1]),
                a[0].max(b[0]).max(c[0]),
                a[1].max(b[1]).max(c[1]),
            );
            for j in j0..j1 {
                for i in i0..i1 {
                    let p = self.centre(i, j);
                    let w0 = ((b[1] - c[1]) * (p[0] - c[0]) + (c[0] - b[0]) * (p[1] - c[1])) / den;
                    let w1 = ((c[1] - a[1]) * (p[0] - c[0]) + (a[0] - c[0]) * (p[1] - c[1])) / den;
                    let w2 = 1.0 - w0 - w1;
                    let e = -1e-9;
                    if w0 >= e && w1 >= e && w2 >= e {
                        let z = w0 * a[2] + w1 * b[2] + w2 * c[2];
                        let k = j * self.nx + i;
                        if z > self.h[k] {
                            self.h[k] = z;
                        }
                    }
                }
            }
        }
    }

    /// Lay triangles in so that each cell takes the highest point of them anywhere over it, not
    /// only over its middle (each triangle is clipped to the cell's column and the highest corner
    /// of what is left is kept; upright triangles count too). With [`HeightMap::drop_cutter_safe`]
    /// the tool is then never let lower than the surface, however large the cells are: the
    /// price is up to a cell's width more material left beside a wall.
    pub fn add_triangles_safe(&mut self, tris: &[[[f64; 3]; 3]]) {
        let idx = |v: f64, o: f64, n: usize| -> usize {
            (((v - o) / self.cell).floor().max(0.0) as usize).min(n.saturating_sub(1))
        };
        for t in tris {
            let lo = [
                t[0][0].min(t[1][0]).min(t[2][0]),
                t[0][1].min(t[1][1]).min(t[2][1]),
            ];
            let hi = [
                t[0][0].max(t[1][0]).max(t[2][0]),
                t[0][1].max(t[1][1]).max(t[2][1]),
            ];
            if hi[0] < self.x0 || hi[1] < self.y0 {
                continue;
            }
            let (i0, i1) = (idx(lo[0], self.x0, self.nx), idx(hi[0], self.x0, self.nx));
            let (j0, j1) = (idx(lo[1], self.y0, self.ny), idx(hi[1], self.y0, self.ny));
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let cx0 = self.x0 + i as f64 * self.cell;
                    let cy0 = self.y0 + j as f64 * self.cell;
                    let poly = clip_to_column(t, cx0, cy0, cx0 + self.cell, cy0 + self.cell);
                    if let Some(z) = poly.iter().map(|p| p[2]).reduce(f64::max) {
                        let k = j * self.nx + i;
                        if z > self.h[k] {
                            self.h[k] = z;
                        }
                    }
                }
            }
        }
    }

    /// The lowest the tip of a tool can come down at a place on a map made by
    /// [`HeightMap::add_triangles_safe`]: every cell counts from its point nearest the tool's axis,
    /// so the answer is never below what the true surface allows.
    pub fn drop_cutter_safe(&self, tool: &Tool, x: f64, y: f64) -> f64 {
        let r = tool.radius();
        let idx = |v: f64, o: f64, n: usize| -> isize {
            (((v - o) / self.cell).floor() as isize).clamp(-1, n as isize)
        };
        let (i0, i1) = (idx(x - r, self.x0, self.nx), idx(x + r, self.x0, self.nx));
        let (j0, j1) = (idx(y - r, self.y0, self.ny), idx(y + r, self.y0, self.ny));
        let mut z = f64::NEG_INFINITY;
        for j in j0.max(0)..=j1.min(self.ny as isize - 1) {
            for i in i0.max(0)..=i1.min(self.nx as isize - 1) {
                let (i, j) = (i as usize, j as usize);
                let h = self.at(i, j);
                // (the tool's shape only lowers what a cell asks for)
                if h == f64::NEG_INFINITY || h <= z {
                    continue;
                }
                let cx0 = self.x0 + i as f64 * self.cell;
                let cy0 = self.y0 + j as f64 * self.cell;
                let dx = (cx0 - x).max(x - (cx0 + self.cell)).max(0.0);
                let dy = (cy0 - y).max(y - (cy0 + self.cell)).max(0.0);
                if let Some(p) = tool.profile(dx.hypot(dy)) {
                    z = z.max(h - p);
                }
            }
        }
        z
    }

    /// The lowest the tip of a tool can come down at a place without going into the surface.
    pub fn drop_cutter(&self, tool: &Tool, x: f64, y: f64) -> f64 {
        let r = tool.radius();
        let (i0, i1, j0, j1) = self.range(x - r, y - r, x + r, y + r);
        let mut z = f64::NEG_INFINITY;
        for j in j0..j1 {
            for i in i0..i1 {
                let h = self.at(i, j);
                if h == f64::NEG_INFINITY {
                    continue;
                }
                let d = dist(self.centre(i, j), [x, y]);
                if let Some(p) = tool.profile(d) {
                    z = z.max(h - p);
                }
            }
        }
        z
    }
}

/// What of a triangle lies over a box of the plane (`x0..x1`, `y0..y1`): the triangle clipped by
/// the four upright planes of the box's sides, as a polygon in space (empty when it misses).
fn clip_to_column(t: &[[f64; 3]; 3], x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 3]> {
    let mut poly: Vec<[f64; 3]> = t.to_vec();
    // (axis, bound, keep the side above the bound)
    for (axis, bound, above) in [(0, x0, true), (0, x1, false), (1, y0, true), (1, y1, false)] {
        if poly.is_empty() {
            break;
        }
        let inside = |p: &[f64; 3]| {
            if above {
                p[axis] >= bound
            } else {
                p[axis] <= bound
            }
        };
        let mut out = Vec::with_capacity(poly.len() + 2);
        for k in 0..poly.len() {
            let (p, q) = (poly[k], poly[(k + 1) % poly.len()]);
            let (pin, qin) = (inside(&p), inside(&q));
            if pin {
                out.push(p);
            }
            if pin != qin {
                let t = (bound - p[axis]) / (q[axis] - p[axis]);
                out.push([0, 1, 2].map(|i| p[i] + (q[i] - p[i]) * t));
            }
        }
        poly = out;
    }
    poly
}

/// What a simulation found.
#[derive(Debug, Clone, Default)]
pub struct SimReport {
    pub removed_volume: f64,
    pub gouges: usize,
    pub worst_gouge: f64,
    pub first_gouge: Option<[f64; 2]>,
    pub holder_hits: usize,
    pub rapid_hits: usize,
    pub first_problem: Option<String>,
    pub min_height: f64,
    /// The volume cut deeper than the part model allows (mm3).
    pub gouge_volume: f64,
    /// The volume the tool took from under the highest point of the part, inside the part's own
    /// outline (mm3): what a plain block of the part's size would lose.
    pub cut_below_top: f64,
}

/// Where the tool's axis is nearest to a cell along a move, and how high the tip is there.
fn nearest(step: &Step, p: [f64; 2]) -> (f64, f64) {
    let (a, b) = (step.from, step.mv.to);
    match step.arc() {
        Some(s) => {
            let d = s.distance(p);
            // the height where the cell is nearest (heights run evenly round the arc)
            let Seg::Arc {
                c, start, sweep, ..
            } = s
            else {
                return (d, a[2].min(b[2]));
            };
            let ang = (p[1] - c[1]).atan2(p[0] - c[0]);
            let mut u = if sweep >= 0.0 {
                (ang - start).rem_euclid(std::f64::consts::TAU)
            } else {
                (start - ang).rem_euclid(std::f64::consts::TAU)
            };
            if u > sweep.abs() {
                u = if dist(p, s.start()) < dist(p, s.end()) {
                    0.0
                } else {
                    sweep.abs()
                };
            }
            let t = u / sweep.abs().max(1e-12);
            (d, a[2] + (b[2] - a[2]) * t)
        }
        None => {
            let ab = [b[0] - a[0], b[1] - a[1]];
            let l2 = ab[0] * ab[0] + ab[1] * ab[1];
            if l2 < 1e-18 {
                return (dist(p, [a[0], a[1]]), a[2].min(b[2]));
            }
            let t = (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0);
            let q = [a[0] + ab[0] * t, a[1] + ab[1] * t];
            (dist(p, q), a[2] + (b[2] - a[2]) * t)
        }
    }
}

/// Run moves over the stock. `part` (the same grid) says where the part is; `tolerance` how far
/// below it counts as a gouge.
pub fn simulate(
    stock: &mut HeightMap,
    part: Option<&HeightMap>,
    steps: &[(Step, &Tool)],
    tolerance: f64,
) -> SimReport {
    let mut rep = SimReport::default();
    let before: f64 = stock.h.iter().filter(|h| h.is_finite()).sum();
    for (step, tool) in steps {
        let r = tool.radius();
        let reach = r.max(tool.holder_diameter * 0.5);
        let (a, b) = (step.from, step.mv.to);
        let bb = match step.arc() {
            Some(s) => s.bbox(),
            None => [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[0].max(b[0]),
                a[1].max(b[1]),
            ],
        };
        let (i0, i1, j0, j1) =
            stock.range(bb[0] - reach, bb[1] - reach, bb[2] + reach, bb[3] + reach);
        let holder_low = tool.stickout;
        for j in j0..j1 {
            for i in i0..i1 {
                let p = stock.centre(i, j);
                let (d, z) = nearest(step, p);
                let k = j * stock.nx + i;
                let h = stock.h[k];
                if !h.is_finite() {
                    continue;
                }
                // the holder: everything above the stickout, as wide as the holder
                if tool.holder_diameter > 0.0
                    && d <= tool.holder_diameter * 0.5
                    && h > z + holder_low + 1e-6
                    && step.mv.motion == Motion::Feed
                {
                    rep.holder_hits += 1;
                    rep.first_problem.get_or_insert_with(|| {
                        format!(
                            "the holder of T{} runs into the stock near x {:.2} y {:.2}",
                            tool.number, p[0], p[1]
                        )
                    });
                }
                let Some(lift) = tool.profile(d) else {
                    continue;
                };
                let cut = z + lift;
                if cut < h - 1e-6 {
                    if step.mv.motion == Motion::Rapid && h - cut > 1e-3 {
                        rep.rapid_hits += 1;
                        rep.first_problem.get_or_insert_with(|| {
                            format!(
                                "a rapid move goes through material near x {:.2} y {:.2}",
                                p[0], p[1]
                            )
                        });
                    }
                    stock.h[k] = cut;
                }
            }
        }
    }
    let after: f64 = stock.h.iter().filter(|h| h.is_finite()).sum();
    rep.removed_volume = (before - after) * stock.cell * stock.cell;
    rep.min_height = stock
        .h
        .iter()
        .copied()
        .filter(|h| h.is_finite())
        .fold(f64::MAX, f64::min);
    if let Some(part) = part {
        let top = part
            .h
            .iter()
            .copied()
            .filter(|q| q.is_finite())
            .fold(f64::NEG_INFINITY, f64::max);
        let area = stock.cell * stock.cell;
        for j in 0..stock.ny.min(part.ny) {
            for i in 0..stock.nx.min(part.nx) {
                let (s, q) = (stock.at(i, j), part.at(i, j));
                if q.is_finite() && s.is_finite() && s < top {
                    rep.cut_below_top += (top - s) * area;
                }
                if q.is_finite() && s < q - tolerance {
                    rep.gouges += 1;
                    rep.gouge_volume += (q - s) * area;
                    if q - s > rep.worst_gouge {
                        rep.worst_gouge = q - s;
                    }
                    rep.first_gouge.get_or_insert(stock.centre(i, j));
                }
            }
        }
    }
    rep
}
