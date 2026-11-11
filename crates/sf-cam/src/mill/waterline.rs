//! Waterline (Z-level) finishing: at each height the tool goes round the part where its tip
//! would just touch it, so steep walls are finished in level rings.
//!
//! How the rings are found:
//!
//! 1. the height the tip can come down to (the "cutter location", CL) is worked out on a grid
//!    over the stock, from the part's height map made so that it never lies below the true
//!    surface ([`HeightMap::add_triangles_safe`], [`HeightMap::drop_cutter_safe`]);
//! 2. at a height z the places where the CL is above z are where the tool may not go: their
//!    edge is traced through the grid (marching squares), and where it crosses a line of the
//!    grid the crossing is found by halving the line, keeping the point on the free side;
//! 3. the pieces join into closed rings with the part on the right (climb milling with the
//!    spindle turning clockwise).
//!
//! Between two crossings the ring is straight. Where the edge curves the straight piece can cut
//! the corner by its sagitta: with the grid's step g and the curve's radius at least the tool's r
//! (the edge of the CL round a part is never sharper than the tool), that is at most
//! (g sqrt 2)^2 / (8 r) = g^2 / (4 r): 0.005 mm for g 0.25 and r 3. The planner says it.
//!
//! The scallop a ball end mill of radius r leaves between passes s apart along a surface is
//! h = r - sqrt(r^2 - s^2 / 4); on a wall sloping at angle t from the horizontal, rings dz apart
//! are dz / sin t apart along it, so the scallops grow as the wall gets flatter. A flat end mill
//! leaves steps: dz cos t across the wall.

use std::collections::HashMap;

use super::geom::P2;
use super::sim::HeightMap;
use super::tools::Tool;

/// The tip's lowest height on a grid of points (`NEG_INFINITY` where nothing is under the tool).
#[derive(Debug, Clone)]
pub struct ClGrid {
    pub x0: f64,
    pub y0: f64,
    pub step: f64,
    /// Points along x and y.
    pub nx: usize,
    pub ny: usize,
    pub v: Vec<f64>,
}

impl ClGrid {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        hm: &HeightMap,
        tool: &Tool,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        step: f64,
    ) -> ClGrid {
        let nx = ((x1 - x0) / step).ceil().max(1.0) as usize + 1;
        let ny = ((y1 - y0) / step).ceil().max(1.0) as usize + 1;
        let mut v = Vec::with_capacity(nx * ny);
        for j in 0..ny {
            for i in 0..nx {
                v.push(hm.drop_cutter_safe(tool, x0 + i as f64 * step, y0 + j as f64 * step));
            }
        }
        ClGrid {
            x0,
            y0,
            step,
            nx,
            ny,
            v,
        }
    }

    pub fn at(&self, i: usize, j: usize) -> f64 {
        self.v[j * self.nx + i]
    }

    pub fn point(&self, i: usize, j: usize) -> P2 {
        [
            self.x0 + i as f64 * self.step,
            self.y0 + j as f64 * self.step,
        ]
    }

    /// The highest and lowest heights that are there.
    pub fn range(&self) -> Option<(f64, f64)> {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for v in self.v.iter().filter(|v| v.is_finite()) {
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
        (lo <= hi).then_some((lo, hi))
    }
}

/// How much above a level counts as above it (mm): a flat face exactly at the level is free.
const ABOVE: f64 = 1e-6;

/// The closed rings round the places where the tip must stay above `z`, each with those places on
/// its right, and how many runs did not close (they reach the edge of the grid).
pub fn contours(g: &ClGrid, hm: &HeightMap, tool: &Tool, z: f64) -> (Vec<Vec<P2>>, usize) {
    let inside = |v: f64| v > z + ABOVE;
    // the crossing on a line of the grid, by halving from the free end towards the other
    let mut cache: HashMap<(u8, usize, usize), P2> = HashMap::new();
    let mut crossing = |key: (u8, usize, usize)| -> P2 {
        if let Some(p) = cache.get(&key) {
            return *p;
        }
        let (kind, i, j) = key;
        let (a, b) = if kind == 0 {
            ((i, j), (i + 1, j))
        } else {
            ((i, j), (i, j + 1))
        };
        let (free, held) = if inside(g.at(a.0, a.1)) {
            (g.point(b.0, b.1), g.point(a.0, a.1))
        } else {
            (g.point(a.0, a.1), g.point(b.0, b.1))
        };
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..14 {
            let t = 0.5 * (lo + hi);
            let p = [
                free[0] + (held[0] - free[0]) * t,
                free[1] + (held[1] - free[1]) * t,
            ];
            if inside(hm.drop_cutter_safe(tool, p[0], p[1])) {
                hi = t;
            } else {
                lo = t;
            }
        }
        let p = [
            free[0] + (held[0] - free[0]) * lo,
            free[1] + (held[1] - free[1]) * lo,
        ];
        cache.insert(key, p);
        p
    };
    // pieces: from the line where going round a cell anticlockwise comes into the held place,
    // to the line where it leaves it, so the held place is on the right
    let mut next: HashMap<(u8, usize, usize), (u8, usize, usize)> = HashMap::new();
    for j in 0..g.ny.saturating_sub(1) {
        for i in 0..g.nx.saturating_sub(1) {
            let corners = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
            let held: Vec<bool> = corners.iter().map(|c| inside(g.at(c.0, c.1))).collect();
            if held.iter().all(|h| *h) || held.iter().all(|h| !*h) {
                continue;
            }
            let keys = [(0, i, j), (1, i + 1, j), (0, i, j + 1), (1, i, j)];
            // (which side, enters) for each side that is crossed, anticlockwise
            let mut cuts: Vec<(usize, bool)> = Vec::new();
            for k in 0..4 {
                let (p, q) = (held[k], held[(k + 1) % 4]);
                if p != q {
                    cuts.push((k, q));
                }
            }
            if cuts.len() == 2 {
                let (enter, leave) = if cuts[0].1 {
                    (cuts[0].0, cuts[1].0)
                } else {
                    (cuts[1].0, cuts[0].0)
                };
                next.insert(keys[enter], keys[leave]);
            } else {
                // a saddle: the middle of the cell decides which corners are joined
                let c = [
                    g.x0 + (i as f64 + 0.5) * g.step,
                    g.y0 + (j as f64 + 0.5) * g.step,
                ];
                let middle_held = inside(hm.drop_cutter_safe(tool, c[0], c[1]));
                for (n, (k, enters)) in cuts.iter().enumerate() {
                    if !enters {
                        continue;
                    }
                    let other = if middle_held {
                        cuts[(n + 3) % 4].0
                    } else {
                        cuts[(n + 1) % 4].0
                    };
                    next.insert(keys[*k], keys[other]);
                }
            }
        }
    }
    let mut starts: Vec<(u8, usize, usize)> = next.keys().copied().collect();
    starts.sort_unstable();
    let mut used = std::collections::HashSet::new();
    let mut rings = Vec::new();
    let mut open = 0;
    for s in starts {
        if used.contains(&s) {
            continue;
        }
        let mut run = vec![s];
        used.insert(s);
        let mut at = s;
        let closed = loop {
            match next.get(&at) {
                Some(n) if *n == s => break true,
                Some(n) if !used.contains(n) => {
                    used.insert(*n);
                    run.push(*n);
                    at = *n;
                }
                _ => break false,
            }
        };
        if !closed {
            open += 1;
            continue;
        }
        let mut pts: Vec<P2> = Vec::with_capacity(run.len());
        for k in run {
            let p = crossing(k);
            if pts
                .last()
                .is_none_or(|q: &P2| (q[0] - p[0]).hypot(q[1] - p[1]) > 1e-9)
            {
                pts.push(p);
            }
        }
        let pts = straighten(&pts);
        if pts.len() >= 3 {
            rings.push(pts);
        }
    }
    (rings, open)
}

/// A closed ring without the points that lie on the straight line between their neighbours
/// (within 1e-6 mm).
fn straighten(pts: &[P2]) -> Vec<P2> {
    let n = pts.len();
    if n < 4 {
        return pts.to_vec();
    }
    let mut out: Vec<P2> = Vec::with_capacity(n);
    for k in 0..n {
        let a = out.last().copied().unwrap_or(pts[(k + n - 1) % n]);
        let (b, c) = (pts[k], pts[(k + 1) % n]);
        let ac = [c[0] - a[0], c[1] - a[1]];
        let l = ac[0].hypot(ac[1]);
        let off = if l < 1e-12 {
            (b[0] - a[0]).hypot(b[1] - a[1])
        } else {
            ((b[0] - a[0]) * ac[1] - (b[1] - a[1]) * ac[0]).abs() / l
        };
        if off > 1e-6 {
            out.push(b);
        }
    }
    out
}

/// The scallop a ball end mill of radius `r` leaves between two passes `s` apart along a surface.
pub fn scallop_ball(r: f64, s: f64) -> f64 {
    let half = 0.5 * s;
    if half >= r {
        return r;
    }
    r - (r * r - half * half).sqrt()
}

/// How far apart along a surface passes of a ball end mill of radius `r` may be for a scallop
/// no taller than `h`.
pub fn spacing_for_scallop(r: f64, h: f64) -> f64 {
    let h = h.min(r);
    2.0 * (2.0 * r * h - h * h).max(0.0).sqrt()
}
