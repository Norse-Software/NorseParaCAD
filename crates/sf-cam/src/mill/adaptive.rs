//! Adaptive clearing of a pocket: the tool follows the edge of what it has already cleared, a
//! little further out at each turn, so the amount of material it meets stays the same all the way
//! round (never a full-width cut, never a corner that takes twice the usual bite).
//!
//! **What is kept constant.** The *engagement* of the tool at a place is the sideways width of the
//! stock it is cutting there: the area it removes per millimetre of travel. It is worked out from
//! the front half of the tool's edge: every point of the edge that lies in stock not yet cleared,
//! weighted by how squarely it faces the way the tool goes, `r * integral of cos(a - heading) da`
//! over the part of the front edge in stock. For a straight wall at the side of the cut that is
//! exactly the depth of the cut (the stepover); for a full-width slot it is the tool's diameter.
//! A move is only planned when its engagement (taken in the middle of the move) is at most the
//! stepover.
//!
//! **How the path is found.** The tool's centre may go anywhere at least `r + leave` from the
//! walls and the islands. The cleared area is kept as a field of distances to the path so far
//! (a point is cleared when it is within `r` of the path), looked up by bilinear interpolation, so
//! the edge of the cleared area is found to a small part of a cell. At each step of `ds` the
//! planner tries a handful of headings turned by at most `ds / turn_radius` (so no corner is
//! sharper than the turn radius), keeps those that stay clear of the walls, and takes the one whose
//! engagement is nearest the aim (90 % of the stepover), refined by one secant step. When no
//! stock is met at all the tool turns towards the stock as hard as the turn radius allows, and when
//! it still finds none the run ends. The next run starts at the cleared place nearest the stock
//! that is left, entered along its edge; it is reached by a straight move at depth when the whole
//! way there is cleared, else by lifting out and coming down in the cleared area.
//!
//! The paths of a pocket are the same at every level, so this module only plans the plane.

use std::f64::consts::{FRAC_PI_2, PI};

use super::geom::{self, Loop, P2};

/// The most a bite into a sharp inside corner may take, as a multiple of the stepover.
pub const CORNER_LIMIT: f64 = 3.0;
/// A link between two runs is a rapid move at depth only where the ground is cleared this far
/// beyond the tool's edge (mm), to the sides and ahead of it all along.
pub const FAST_MARGIN: f64 = 0.15;
/// How much a millimetre of travel to the start of the next run counts against it, against a
/// millimetre out from the middle of the opening, when the spiral picks its next run. Without it
/// the spiral went back and forth between two far-apart stretches (a wall and an island) and the
/// tool spent more of its path on links than on cutting.
pub const LINK_WEIGHT: f64 = 0.5;
/// Samples across the front half of the tool's edge (5 degrees apart).
const HALF: usize = 36;
/// Headings tried at each step.
const TURNS: usize = 9;
/// Most grid points kept for the cleared field.
const MAX_NODES: usize = 4_000_000;
/// Most steps a clearing may take.
const MAX_STEPS: usize = 1_500_000;

/// The shape of the opening the first run starts from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Want {
    /// A circle of this radius about the pocket's roomiest place (a helix, or a plunge and a round).
    Circle(f64),
    /// A straight slot of at most this length from the pocket's roomiest place (a ramp).
    Slot(f64),
}

/// What the tool opens the pocket with at each level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Opening {
    /// Round a circle of radius `rh` about `c`; the first run starts on it, at angle 0.
    Circle { c: P2, rh: f64 },
    /// Along the straight slot from `a` to `b`; the first run starts at `b`.
    Slot { a: P2, b: P2 },
}

#[derive(Debug, Clone)]
pub struct Config {
    /// The tool's radius.
    pub r: f64,
    /// Stock left on the walls (the tool's centre keeps `r + leave` from them).
    pub leave: f64,
    /// The most engagement allowed anywhere on the cut, mm.
    pub stepover: f64,
    /// Climb milling (the stock on the right of the way the tool goes).
    pub climb: bool,
    /// The sharpest turn the path makes, as a radius, mm.
    pub turn_radius: f64,
    pub opening: Want,
    /// Take the last bite of an inside corner too, though a round tool cannot cut that within the
    /// stepover (it is limited to `CORNER_LIMIT` times it and counted apart).
    pub corners: bool,
    /// The size of a cell of the field (mm); none picks one from the tool and the stepover.
    pub cell: Option<f64>,
}

/// One run: the tool's centre from point to point at the cutting depth. The first point is where
/// the run starts (the opening's end for the first run); `lift` says the tool reaches it by lifting
/// out and coming down there, not by a straight move at depth.
#[derive(Debug, Clone)]
pub struct Run {
    pub pts: Vec<P2>,
    pub lift: bool,
    /// A run that takes the last of the inside corners, above the stepover.
    pub corner: bool,
    /// A second opening: the run begins at the end of a new way in (helix, ramp or plunge) in
    /// stock that is still there, so a pocket whose stock is cut off from the first spiral by a
    /// neck (the far side of an island) is cleared by a spiral of its own.
    pub open: Option<Opening>,
    /// How far the run is reached on the levels below the first: the straight move from the end
    /// of the run before to the start of this one (or to its opening) lies where the tool has
    /// already cleared everything, so a deeper level may travel there just above the floor of the
    /// level above instead of lifting out to the safe height.
    pub low: bool,
    /// The stretch of the straight link into this run (it is not lifted) that goes through ground
    /// cleared by more than `FAST_MARGIN` all round the tool: it may be a rapid move at depth, and
    /// only what is before and after it is fed (the link starts and ends at the edge of stock).
    pub fast: Option<(P2, P2)>,
}

#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub steps: usize,
    pub runs: usize,
    pub direct_links: usize,
    pub lifted_links: usize,
    /// The most engagement of any move (planner's own measure), mm.
    pub max_engagement: f64,
    /// The most engagement of a bite into an inside corner (0 when there is none), mm.
    pub corner_engagement: f64,
    pub corner_runs: usize,
    /// Number of openings (the first one and the second spirals begun in cut-off stock).
    pub openings: usize,
    /// Length-weighted mean engagement, mm.
    pub mean_engagement: f64,
    pub cut_length: f64,
    /// Area of stock reachable by the tool that is left (more than the tolerance), mm^2.
    pub uncut_area: f64,
    pub cell: f64,
    /// Length of every step, mm.
    pub step: f64,
    pub turn_radius: f64,
}

#[derive(Debug, Clone)]
pub struct Clearing {
    pub opening: Opening,
    pub runs: Vec<Run>,
    pub stats: Stats,
    pub warnings: Vec<String>,
    /// Some of the places where stock the tool could reach was left (at most a few hundred).
    pub left: Vec<P2>,
    /// The straight move from the end of the last run to the start of the first opening lies in
    /// cleared ground (so the next level may go there just above the floor of the level above).
    pub wrap_low: bool,
}

// ------------------------------------------------------------------ the grid

#[derive(Debug, Clone, Copy)]
struct Grid {
    x0: f64,
    y0: f64,
    h: f64,
    nx: usize,
    ny: usize,
}

impl Grid {
    fn at(&self, i: usize, j: usize) -> P2 {
        [self.x0 + i as f64 * self.h, self.y0 + j as f64 * self.h]
    }

    /// The node below and left of a point and the fractions across the cell, or none outside.
    fn locate(&self, q: P2) -> Option<(usize, usize, f64, f64)> {
        let fx = (q[0] - self.x0) / self.h;
        let fy = (q[1] - self.y0) / self.h;
        if fx < 0.0 || fy < 0.0 {
            return None;
        }
        let (i, j) = (fx as usize, fy as usize);
        if i + 1 >= self.nx || j + 1 >= self.ny {
            return None;
        }
        Some((i, j, fx - i as f64, fy - j as f64))
    }

    fn bilinear(&self, v: &[f32], q: P2) -> Option<f64> {
        let (i, j, tx, ty) = self.locate(q)?;
        let k = j * self.nx + i;
        let a = f64::from(v[k]);
        let b = f64::from(v[k + 1]);
        let c = f64::from(v[k + self.nx]);
        let d = f64::from(v[k + self.nx + 1]);
        Some((a * (1.0 - tx) + b * tx) * (1.0 - ty) + (c * (1.0 - tx) + d * tx) * ty)
    }
}

fn seg_distance(a: P2, b: P2, p: P2) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let l2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if l2 < 1e-30 {
        0.0
    } else {
        (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0)
    };
    (p[0] - a[0] - ab[0] * t).hypot(p[1] - a[1] - ab[1] * t)
}

/// Whether a point is inside the region (even-odd over the polylines of its loops).
fn inside(polys: &[Vec<P2>], p: P2) -> bool {
    let mut odd = false;
    for poly in polys {
        let n = poly.len();
        for k in 0..n {
            let (a, b) = (poly[k], poly[(k + 1) % n]);
            if (a[1] > p[1]) != (b[1] > p[1]) {
                let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                if p[0] < x {
                    odd = !odd;
                }
            }
        }
    }
    odd
}

// ------------------------------------------------------------------ the room the tool has

/// The place the tool's centre may be: at least `first` from the walls and the islands.
struct Space<'a> {
    region: &'a [Loop],
    polys: Vec<Vec<P2>>,
    first: f64,
    g: Grid,
    /// Signed distance to the walls at each node (positive inside the pocket).
    sd: Vec<f32>,
}

impl Space<'_> {
    fn exact(&self, p: P2) -> bool {
        geom::distance_to(self.region, p) >= self.first - 1e-9 && inside(&self.polys, p)
    }

    /// Whether the tool's centre may be here. The interpolated distance decides where it is clear
    /// of the limit by more than the error the interpolation can make (a distance changes by no
    /// more than the distance moved); near the limit the walls are measured exactly.
    fn feasible(&self, p: P2) -> bool {
        match self.g.bilinear(&self.sd, p) {
            None => false,
            Some(v) => {
                let m = 0.75 * self.g.h;
                if v >= self.first + m {
                    true
                } else if v <= self.first - m {
                    false
                } else {
                    self.exact(p)
                }
            }
        }
    }
}

/// The largest cell count, so the field stays small: a coarser cell when the pocket is large.
fn grid_for(bb: [f64; 4], pad: f64, want: f64) -> Grid {
    let (w, hh) = (bb[2] - bb[0] + 2.0 * pad, bb[3] - bb[1] + 2.0 * pad);
    let mut h = want;
    while ((w / h) as usize + 2) * ((hh / h) as usize + 2) > MAX_NODES {
        h *= 1.25;
    }
    Grid {
        x0: bb[0] - pad,
        y0: bb[1] - pad,
        h,
        nx: (w / h) as usize + 2,
        ny: (hh / h) as usize + 2,
    }
}

// ------------------------------------------------------------------ the cleared field

struct Field {
    g: Grid,
    /// Distance to the path so far, capped.
    d: Vec<f32>,
    cap: f64,
    /// While a run is tried: the nodes it changed and what they held, so it can be taken back.
    log: Option<Vec<(usize, f32)>>,
}

impl Field {
    fn add(&mut self, a: P2, b: P2) {
        let g = self.g;
        let m = self.cap;
        let (x0, x1) = (a[0].min(b[0]) - m, a[0].max(b[0]) + m);
        let (y0, y1) = (a[1].min(b[1]) - m, a[1].max(b[1]) + m);
        let i0 = (((x0 - g.x0) / g.h).floor().max(0.0)) as usize;
        let j0 = (((y0 - g.y0) / g.h).floor().max(0.0)) as usize;
        let i1 = ((((x1 - g.x0) / g.h).ceil()) as usize).min(g.nx - 1);
        let j1 = ((((y1 - g.y0) / g.h).ceil()) as usize).min(g.ny - 1);
        for j in j0..=j1 {
            for i in i0..=i1 {
                let dd = seg_distance(a, b, g.at(i, j));
                let k = j * g.nx + i;
                if dd < f64::from(self.d[k]) {
                    if let Some(log) = self.log.as_mut() {
                        log.push((k, self.d[k]));
                    }
                    self.d[k] = dd as f32;
                }
            }
        }
    }

    fn lookup(&self, q: P2) -> f64 {
        self.g.bilinear(&self.d, q).unwrap_or(self.cap)
    }

    /// Start keeping what changes, so that what is added can be taken back.
    fn try_begin(&mut self) {
        self.log = Some(Vec::new());
    }

    /// Keep what was added since `try_begin`.
    fn try_keep(&mut self) {
        self.log = None;
    }

    /// Take back what was added since `try_begin`.
    fn try_undo(&mut self) {
        if let Some(log) = self.log.take() {
            for (k, v) in log.into_iter().rev() {
                self.d[k] = v;
            }
        }
    }
}

// ------------------------------------------------------------------ the walker

struct Walker<'a> {
    sp: &'a Space<'a>,
    field: Field,
    r: f64,
    /// A point is cleared when it is within this of the path (the radius and a small tolerance).
    thr: f64,
    ds: f64,
    /// The sharpest turn the path makes (radius, mm).
    turn_radius: f64,
    /// While the first run winds out of the opening, the turn may be as tight as the opening is
    /// (a run cannot follow a circle with a turn wider than the circle).
    opening_at: Option<P2>,
    aim: f64,
    cap: f64,
    /// +1 when the stock is on the right of the way the tool goes (climb).
    side: f64,
    /// Where the path has been (for choosing where to go next).
    verts: Vec<P2>,
    /// Nodes the tool can reach stock at, and nodes given up on.
    reach: Vec<bool>,
    skip: Vec<bool>,
    uncut_tol: f64,
    /// The middle of the opening.
    core: P2,
    /// The loops the tool's centre can follow at the walls (the walls offset by `r + leave`, the
    /// region on their left).
    wall_loops: Vec<Loop>,
    /// `-cos(k pi / HALF)`: the integral of the weight up to the k-th sample.
    weight: [f64; HALF + 1],
    steps: usize,
}

/// A run along the walls: its points, the engagement of each step, whether it is reached by
/// lifting, and the stretch of the link into it that may be a rapid move at depth.
type WallRun = (Vec<P2>, Vec<f64>, bool, Option<(P2, P2)>);

struct Pick {
    a: f64,
    q: P2,
    /// The most engagement met along the move: what is kept under the limit.
    e: f64,
    /// The average engagement over the move.
    avg: f64,
    lost: bool,
}

impl Walker<'_> {
    /// The engagement of the tool at `p` going in direction `a`: the sideways width of the stock
    /// under the front half of its edge.
    fn engagement(&self, p: P2, a: f64) -> f64 {
        let dpsi = PI / HALF as f64;
        let psi0 = a - FRAC_PI_2;
        let (mut cx, mut cy) = (psi0.cos(), psi0.sin());
        let (dc, dsn) = (dpsi.cos(), dpsi.sin());
        let at = |cx: f64, cy: f64| {
            self.field.lookup([p[0] + self.r * cx, p[1] + self.r * cy]) - self.thr
        };
        let mut prev = at(cx, cy);
        let mut sum = 0.0;
        for k in 1..=HALF {
            let (nx, ny) = (cx * dc - cy * dsn, cx * dsn + cy * dc);
            cx = nx;
            cy = ny;
            let cur = at(cx, cy);
            let (wa, wb) = (self.weight[k - 1], self.weight[k]);
            if prev > 0.0 && cur > 0.0 {
                sum += wb - wa;
            } else if prev > 0.0 || cur > 0.0 {
                let t = prev / (prev - cur);
                let kc = (k - 1) as f64 + t;
                let wc = -(kc * dpsi).cos();
                if prev > 0.0 {
                    sum += wc - wa;
                } else {
                    sum += wb - wc;
                }
            }
            prev = cur;
        }
        self.r * sum
    }

    /// The engagement over a move: the mean of its values a sixth, a half and five sixths of the
    /// way along (the midpoint rule on three parts), and the most met in the middle, at five
    /// sixths and at the end. The start is not measured: the path so far ends there, so the tool's
    /// own disc at the start has cleared everything under its edge already. A point along the
    /// move is never in front of the discs the move has already cut: every point of the front half
    /// of the edge is farther than the radius from the places before it.
    fn move_engagement(&self, p: P2, q: P2, a: f64) -> (f64, f64) {
        let at = |t: f64| [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t];
        let e1 = self.engagement(at(1.0 / 6.0), a);
        let e2 = self.engagement(at(0.5), a);
        let e3 = self.engagement(at(5.0 / 6.0), a);
        let end = self.engagement(q, a);
        ((e1 + e2 + e3) / 3.0, e2.max(e3).max(end))
    }

    /// The place nearest `q` where the tool's centre may be, found by moving it along the slope of
    /// the distance to the walls (a tool that has come to a wall slides along it).
    fn pushed_in(&self, q: P2) -> Option<P2> {
        let mut q = q;
        let d = 0.5 * self.sp.g.h;
        for _ in 0..3 {
            let f = |x: P2| self.sp.g.bilinear(&self.sp.sd, x);
            let v = f(q)?;
            if v >= self.sp.first + 1e-6 {
                break;
            }
            let gx = f([q[0] + d, q[1]])? - f([q[0] - d, q[1]])?;
            let gy = f([q[0], q[1] + d])? - f([q[0], q[1] - d])?;
            let gl = gx.hypot(gy);
            if gl < 1e-9 {
                return None;
            }
            let push = self.sp.first - v + 1e-4;
            q = [q[0] + gx / gl * push, q[1] + gy / gl * push];
        }
        self.sp.feasible(q).then_some(q)
    }

    /// The most the heading may change in one step at `p`.
    fn max_turn_at(&self, p: P2) -> f64 {
        let rho = match self.opening_at {
            Some(c) => self
                .turn_radius
                .min((0.5 * geom::dist(p, c)).max(0.5 * self.ds)),
            None => self.turn_radius,
        };
        (self.ds / rho).min(0.8)
    }

    fn try_turn(&self, p: P2, alpha: f64, t: f64) -> Option<Pick> {
        let max_turn = self.max_turn_at(p);
        let mut a = alpha - self.side * t * max_turn;
        let mut q = [p[0] + self.ds * a.cos(), p[1] + self.ds * a.sin()];
        if !self.sp.feasible(q) {
            // slide along the wall instead, as long as that is not a sharper turn than a few steps'
            q = self.pushed_in(q)?;
            let v = [q[0] - p[0], q[1] - p[1]];
            if v[0].hypot(v[1]) < 0.5 * self.ds {
                return None;
            }
            a = v[1].atan2(v[0]);
            let mut turn = (a - alpha).rem_euclid(2.0 * PI);
            if turn > PI {
                turn -= 2.0 * PI;
            }
            if turn.abs() > 1.6 {
                return None;
            }
        }
        let m = [0.5 * (p[0] + q[0]), 0.5 * (p[1] + q[1])];
        if !self.sp.feasible(m) {
            return None;
        }
        let (avg, e) = self.move_engagement(p, q, a);
        // a move is only worth making when the next one can still bring the engagement down to
        // the limit by turning away as hard as allowed
        if e <= 1.3 * self.cap
            && self.engagement(q, a + self.side * self.max_turn_at(q)) > 1.3 * self.cap
        {
            return None;
        }
        Some(Pick {
            a,
            q,
            e,
            avg,
            lost: false,
        })
    }

    /// The next step from `p` going `alpha`, or none when the run is over.
    fn choose(&self, p: P2, alpha: f64) -> Option<Pick> {
        let mut cands: Vec<(f64, Option<Pick>)> = (0..TURNS)
            .map(|i| {
                let t = -1.0 + 2.0 * i as f64 / (TURNS - 1) as f64;
                (t, self.try_turn(p, alpha, t))
            })
            .collect();
        let valid = |c: &Option<Pick>| {
            c.as_ref()
                .is_some_and(|p| p.avg <= self.cap && p.e <= 1.3 * self.cap)
        };
        let avg_of = |i: usize| cands[i].1.as_ref().map_or(f64::NAN, |p| p.avg);
        let emax = (0..TURNS)
            .filter(|i| valid(&cands[*i].1))
            .map(avg_of)
            .fold(f64::NEG_INFINITY, f64::max);
        if emax == f64::NEG_INFINITY {
            return None;
        }
        if emax < 0.2 * self.aim {
            // no stock under the front of the tool: turn towards it as hard as allowed
            let i = (0..TURNS).rev().find(|i| valid(&cands[*i].1))?;
            let mut p = cands[i].1.take()?;
            p.lost = true;
            return Some(p);
        }
        let cost = |i: usize| (avg_of(i) - self.aim).abs() + 0.01 * self.aim * cands[i].0.abs();
        let best = (0..TURNS).filter(|i| valid(&cands[*i].1)).min_by(|a, b| {
            cost(*a)
                .partial_cmp(&cost(*b))
                .unwrap_or(std::cmp::Ordering::Equal)
        })?;
        let (tb, eb) = (cands[best].0, avg_of(best));
        // one secant step towards the aim, on the side where the engagement would cross it
        let j = if eb < self.aim {
            best + 1
        } else {
            best.wrapping_sub(1)
        };
        if j < TURNS && cands[j].1.is_some() {
            let ej = avg_of(j);
            if (ej - self.aim) * (eb - self.aim) < 0.0 {
                let tj = cands[j].0;
                let tt = tb + (tj - tb) * (self.aim - eb) / (ej - eb);
                if let Some(extra) = self.try_turn(p, alpha, tt)
                    && extra.avg <= self.cap
                    && extra.e <= 1.3 * self.cap
                    && (extra.avg - self.aim).abs() < (eb - self.aim).abs()
                {
                    return Some(extra);
                }
            }
        }
        cands[best].1.take()
    }

    /// Whether the tool may move straight from `a` to `b` without cutting anything: the tool is
    /// clear of the walls all along and everything under its edge is already cleared.
    fn link_clear(&self, a: P2, b: P2) -> bool {
        let len = geom::dist(a, b);
        let n = ((len / (0.5 * self.sp.g.h)).ceil() as usize).max(1);
        for k in 0..=n {
            let t = k as f64 / n as f64;
            let q = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            if !self.sp.feasible(q) {
                return false;
            }
            for m in 0..48 {
                let ang = m as f64 * PI / 24.0;
                let x = [q[0] + self.r * ang.cos(), q[1] + self.r * ang.sin()];
                if self.field.lookup(x) > self.thr {
                    return false;
                }
            }
        }
        true
    }

    /// One run from `start` going `heading`. Returns the points (the start first), the engagement
    /// of each step, and why it ended is not needed: the next run is looked for from its end.
    fn run(&mut self, start: P2, heading: f64) -> (Vec<P2>, Vec<f64>) {
        let mut pts = vec![start];
        let mut es: Vec<f64> = Vec::new();
        let (mut p, mut alpha) = (start, heading);
        let verts_before = self.verts.len();
        let lost_limit = ((2.0 * PI * self.turn_radius / self.ds * 1.3) as usize).max(8) + 4;
        let mut lost = 0usize;
        while self.steps < MAX_STEPS {
            let Some(pick) = self.choose(p, alpha) else {
                break;
            };
            if pick.lost {
                lost += 1;
                if lost > lost_limit {
                    break;
                }
            } else {
                lost = 0;
            }
            self.field.add(p, pick.q);
            self.verts.push(pick.q);
            pts.push(pick.q);
            es.push(pick.avg.max(0.0));
            p = pick.q;
            alpha = pick.a;
            self.steps += 1;
        }
        // steps that cut nothing at the end are wandering about in cleared ground: leave them out
        while let Some(&e) = es.last() {
            if e > 1e-9 || pts.len() <= 1 {
                break;
            }
            es.pop();
            pts.pop();
        }
        self.verts.truncate(verts_before + pts.len() - 1);
        (pts, es)
    }

    /// Whether node `(i, j)` has stock the tool can reach, at least `depth` deep, not given up on.
    fn uncut_node(&self, i: usize, j: usize, depth: f64) -> bool {
        let k = j * self.sp.g.nx + i;
        self.reach[k] && !self.skip[k] && f64::from(self.field.d[k]) > self.thr + depth
    }

    /// Whether the stock at node `(i, j)` is the first of its stretch along the edge of the cleared
    /// ground (going the way the tool goes): the node just before it on the edge has none.
    fn starts_stretch(&self, i: usize, j: usize, depth: f64) -> bool {
        let g = self.sp.g;
        if i == 0 || j == 0 || i + 1 >= g.nx || j + 1 >= g.ny {
            return true;
        }
        let k = j * g.nx + i;
        let d = &self.field.d;
        let gx = f64::from(d[k + 1]) - f64::from(d[k - 1]);
        let gy = f64::from(d[k + g.nx]) - f64::from(d[k - g.nx]);
        let gl = gx.hypot(gy);
        if gl < 0.5 {
            return true;
        }
        let n = [gx / gl, gy / gl];
        let tau = if self.side > 0.0 {
            [-n[1], n[0]]
        } else {
            [n[1], -n[0]]
        };
        // two cells back along the edge (and one in towards the cleared ground, which is where an
        // edge that curves away from a straight line is)
        let back = [
            i as f64 - 2.0 * tau[0] - 0.5 * n[0],
            j as f64 - 2.0 * tau[1] - 0.5 * n[1],
        ];
        let (bi, bj) = (back[0].round(), back[1].round());
        if bi < 0.0 || bj < 0.0 || bi as usize >= g.nx || bj as usize >= g.ny {
            return true;
        }
        !self.uncut_node(bi as usize, bj as usize, depth)
    }

    /// The node to start the next run at: stock the tool can still reach and that is at least
    /// `depth` deep, at the start of a stretch of it along the edge of the cleared ground, taken in
    /// the order of a spiral about the opening: by the turns out from its middle, and within a turn
    /// going the way the tool goes from where it ended. Once only thin layers are left the nearest
    /// is taken. When nothing is at the start of a stretch (the edge goes right round), any stock.
    fn next_start(&self, from: P2, depth: f64, spiral: bool) -> Option<(usize, usize)> {
        let g = self.sp.g;
        let c = self.core;
        let a_end = (from[1] - c[1]).atan2(from[0] - c[0]);
        for stretch in [true, false] {
            let mut best: Option<(f64, usize, usize)> = None;
            for j in 0..g.ny {
                for i in 0..g.nx {
                    if !self.uncut_node(i, j, depth) {
                        continue;
                    }
                    let q = g.at(i, j);
                    let key = if spiral {
                        let ang = (q[1] - c[1]).atan2(q[0] - c[0]);
                        let da = ((ang - a_end) * self.side).rem_euclid(2.0 * PI);
                        2.0 * PI * (geom::dist(q, c) + LINK_WEIGHT * geom::dist(q, from)) / self.aim
                            + da
                    } else {
                        (q[0] - from[0]).powi(2) + (q[1] - from[1]).powi(2)
                    };
                    if best.is_none_or(|b| key < b.0)
                        && (!stretch || self.starts_stretch(i, j, depth))
                    {
                        best = Some((key, i, j));
                    }
                }
            }
            if let Some(b) = best {
                return Some((b.1, b.2));
            }
        }
        None
    }

    /// Whether everything under the tool at `q` is cleared (the tool may be put down there).
    fn disc_cleared(&self, q: P2) -> bool {
        self.sp.feasible(q)
            && (0..144).all(|m| {
                let ang = m as f64 * PI / 72.0;
                [self.r, 0.96 * self.r].iter().all(|rad| {
                    self.field
                        .lookup([q[0] + rad * ang.cos(), q[1] + rad * ang.sin()])
                        <= self.thr
                })
            })
    }

    /// Points along a loop no more than `ds` apart (corners are points), the first repeated last.
    fn loop_points(&self, lp: &[geom::Seg]) -> Vec<P2> {
        let mut pts: Vec<P2> = Vec::new();
        for sg in lp {
            let n = ((sg.length() / self.ds).ceil() as usize).max(1);
            for k in 0..n {
                pts.push(sg.at(k as f64 / n as f64));
            }
        }
        if let Some(f) = pts.first().copied() {
            pts.push(f);
        }
        pts
    }

    /// Runs along the walls (the loops the tool's centre keeps `r + leave` from the walls on) over
    /// every stretch where stock was left, stretches that are near each other joined; a stretch
    /// begins on a cleared place so the tool is put down in the air. A step that would take more
    /// than the stepover is not made. Each run comes with how it is reached (`true`: by lifting).
    fn wall_runs(&mut self, climb: bool, from: P2, relax: f64) -> Vec<WallRun> {
        let mut out: Vec<WallRun> = Vec::new();
        let mut here = from;
        let loops = self.wall_loops.clone();
        for lp in &loops {
            let lp: Vec<geom::Seg> = if climb { lp.clone() } else { geom::reverse(lp) };
            let pts = self.loop_points(&lp);
            let n = pts.len().saturating_sub(1);
            if n < 3 {
                continue;
            }
            let ni = n as isize;
            let pt = |i: isize| pts[i.rem_euclid(ni) as usize];
            let heading = |i: isize| {
                let (a, b) = (pt(i), pt(i + 1));
                (b[1] - a[1]).atan2(b[0] - a[0])
            };
            // which steps cut anything
            let need: Vec<bool> = (0..ni)
                .map(|i| self.move_engagement(pt(i), pt(i + 1), heading(i)).0 > 0.02 * self.aim)
                .collect();
            if !need.iter().any(|x| *x) {
                continue;
            }
            // stretches of steps, going round the loop from the first step after a gap
            let start = need.iter().position(|x| !*x).map_or(0, |g| g + 1) as isize;
            let join = ((2.0 * self.r / self.ds).ceil() as isize).max(2);
            let mut spans: Vec<(isize, isize)> = Vec::new();
            let mut k = 0isize;
            while k < ni {
                if !need[(start + k).rem_euclid(ni) as usize] {
                    k += 1;
                    continue;
                }
                let (a, mut b, mut gap, mut m) = (k, k, 0isize, k + 1);
                while m < ni && gap <= join {
                    if need[(start + m).rem_euclid(ni) as usize] {
                        b = m;
                        gap = 0;
                    } else {
                        gap += 1;
                    }
                    m += 1;
                }
                spans.push((start + a, start + b));
                k = b + 1;
            }
            for (a, b) in spans {
                // back up to a place where the tool can be put down in the air
                let mut i0 = a;
                while a - i0 < ni && !self.disc_cleared(pt(i0)) {
                    i0 -= 1;
                }
                if a - i0 >= ni {
                    continue;
                }
                let mut cur: Option<WallRun> = None;
                let mut j = i0;
                while j <= b {
                    if cur.is_none() {
                        if self.disc_cleared(pt(j)) {
                            let lift = !self.link_clear(here, pt(j));
                            let fast = if lift {
                                None
                            } else {
                                self.fast_span(here, pt(j))
                            };
                            cur = Some((vec![pt(j)], Vec::new(), lift, fast));
                        }
                        j += 1;
                        continue;
                    }
                    let Some((run, es, _, _)) = cur.as_mut() else {
                        break;
                    };
                    let p = run[run.len() - 1];
                    let q = pt(j + 1);
                    let (avg, e) = self.move_engagement(p, q, heading(j));
                    if avg > relax * self.cap
                        || e > (if relax > 1.0 { 1.6 } else { 1.3 }) * relax * self.cap
                    {
                        // not this step: end the run here and begin again further on
                        self.close_wall_run(&mut cur, &mut out, &mut here);
                        j += 1;
                        continue;
                    }
                    self.field.add(p, q);
                    run.push(q);
                    es.push(avg.max(0.0));
                    j += 1;
                }
                self.close_wall_run(&mut cur, &mut out, &mut here);
            }
        }
        out
    }

    fn close_wall_run(&mut self, cur: &mut Option<WallRun>, out: &mut Vec<WallRun>, here: &mut P2) {
        let Some((mut run, mut es, lift, fast)) = cur.take() else {
            return;
        };
        while let Some(&e) = es.last() {
            if e > 1e-9 || run.len() <= 1 {
                break;
            }
            es.pop();
            run.pop();
        }
        if run.len() >= 2 {
            self.verts.extend(run.iter().skip(1).copied());
            *here = run[run.len() - 1];
            out.push((run, es, lift, fast));
        }
    }

    fn nearest_vertex(&self, q: P2) -> Option<P2> {
        self.verts.iter().copied().min_by(|a, b| {
            geom::dist(*a, q)
                .partial_cmp(&geom::dist(*b, q))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    }

    fn mark_skip(&mut self, i: usize, j: usize, radius: f64) {
        let g = self.sp.g;
        let n = (radius / g.h).ceil() as isize;
        for dj in -n..=n {
            for di in -n..=n {
                let (a, b) = (i as isize + di, j as isize + dj);
                if a < 0 || b < 0 || a as usize >= g.nx || b as usize >= g.ny {
                    continue;
                }
                if ((di * di + dj * dj) as f64).sqrt() * g.h <= radius {
                    self.skip[b as usize * g.nx + a as usize] = true;
                }
            }
        }
    }

    fn left_points(&self, most: usize) -> Vec<P2> {
        let g = self.sp.g;
        let mut out = Vec::new();
        for j in 0..g.ny {
            for i in 0..g.nx {
                let k = j * g.nx + i;
                if self.reach[k] && f64::from(self.field.d[k]) > self.thr + self.uncut_tol {
                    out.push(g.at(i, j));
                    if out.len() >= most {
                        return out;
                    }
                }
            }
        }
        out
    }

    fn uncut_area(&self) -> f64 {
        let g = self.sp.g;
        let mut n = 0usize;
        for k in 0..g.nx * g.ny {
            if self.reach[k] && f64::from(self.field.d[k]) > self.thr + self.uncut_tol {
                n += 1;
            }
        }
        n as f64 * g.h * g.h
    }
}

/// Leave out the points of a run that lie within `tol` of the straight line between the points
/// kept either side (Douglas and Peucker), so a straight stretch is one move.
fn thin(pts: &[P2], tol: f64) -> Vec<P2> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0usize, pts.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let mut far = (0.0, a);
        for k in a + 1..b {
            let d = seg_distance(pts[a], pts[b], pts[k]);
            if d > far.0 {
                far = (d, k);
            }
        }
        if far.0 > tol {
            keep[far.1] = true;
            stack.push((a, far.1));
            stack.push((far.1, b));
        }
    }
    pts.iter()
        .zip(&keep)
        .filter(|(_, k)| **k)
        .map(|(p, _)| *p)
        .collect()
}

/// The best place to open the pocket: the node farthest inside the walls.
fn roomiest(sp: &Space) -> Option<P2> {
    let g = sp.g;
    let mut best: Option<(f32, usize, usize)> = None;
    for j in 0..g.ny {
        for i in 0..g.nx {
            let v = sp.sd[j * g.nx + i];
            if best.is_none_or(|b| v > b.0) {
                best = Some((v, i, j));
            }
        }
    }
    best.map(|b| g.at(b.1, b.2))
}

/// Plan the clearing of one region of a pocket (the outline counter-clockwise, its islands
/// clockwise).
pub fn clear(region: &[Loop], cfg: &Config) -> Result<Clearing, String> {
    let r = cfg.r;
    let first = r + cfg.leave.max(0.0);
    let s = cfg.stepover;
    if !(s > 0.0 && s.is_finite()) {
        return Err("the stepover must be more than 0".into());
    }
    let bb = region
        .first()
        .map(|l| geom::bbox(l))
        .ok_or_else(|| "the pocket has no outline".to_owned())?;
    let want = cfg
        .cell
        .unwrap_or_else(|| (r / 8.0).min(s / 5.0).clamp(0.02, 0.25));
    let g = grid_for(bb, r + 6.0 * want, want);
    let h = g.h;
    let polys: Vec<Vec<P2>> = region.iter().map(|l| geom::polyline(l)).collect();
    let mut sd = vec![0f32; g.nx * g.ny];
    for j in 0..g.ny {
        for i in 0..g.nx {
            let p = g.at(i, j);
            let d = geom::distance_to(region, p);
            sd[j * g.nx + i] = if inside(&polys, p) { d } else { -d } as f32;
        }
    }
    let sp = Space {
        region,
        polys,
        first,
        g,
        sd,
    };
    let c_loops = geom::offset(region, first, true);
    if c_loops.is_empty() {
        return Err(format!(
            "the {} mm tool does not fit in the pocket: nothing is left once its radius is taken off the walls",
            super::plan::nice(2.0 * r)
        ));
    }
    // the stock the tool can reach: at least `leave` from the walls and within r of a place the
    // centre may go
    let mut reach = vec![false; g.nx * g.ny];
    for j in 0..g.ny {
        for i in 0..g.nx {
            let k = j * g.nx + i;
            let v = f64::from(sp.sd[k]);
            reach[k] = if v < cfg.leave - 1e-9 {
                false
            } else if v >= first - 1e-9 {
                true
            } else {
                geom::distance_to(&c_loops, g.at(i, j)) <= r + 1e-9
            };
        }
    }
    let side = if cfg.climb { 1.0 } else { -1.0 };
    let ds = (r / 10.0).clamp(0.05, 0.4);
    let turn_radius = cfg.turn_radius.max(2.0 * ds).min(4.0 * r.max(ds));
    let thr = r + (0.05 * h).max(0.005);
    let mut weight = [0.0; HALF + 1];
    for (k, w) in weight.iter_mut().enumerate() {
        *w = -(k as f64 * PI / HALF as f64).cos();
    }
    let cap = r + 3.0 * h + 0.1;
    let mut wk = Walker {
        sp: &sp,
        field: Field {
            g,
            d: vec![cap as f32; g.nx * g.ny],
            cap,
            log: None,
        },
        r,
        thr,
        ds,
        turn_radius,
        opening_at: None,
        aim: 0.92 * s,
        cap: s,
        side,
        verts: Vec::new(),
        reach,
        skip: vec![false; g.nx * g.ny],
        uncut_tol: (0.05 * h).max(0.005),
        core: [0.0, 0.0],
        wall_loops: c_loops,
        weight,
        steps: 0,
    };
    // the opening
    let c0 = roomiest(&sp).ok_or_else(|| "the pocket has no room for the tool".to_owned())?;
    let mut warnings = Vec::new();
    let seed = seed_opening(&mut wk, cfg, c0, &mut warnings, true);
    finish(wk, cfg, seed, warnings, ds, turn_radius)
}

/// Where a spiral begins: the way in and the first run's start and heading.
struct Seed {
    opening: Opening,
    start: P2,
    heading: f64,
}

impl Walker<'_> {
    /// How far from `c` the tool's centre may go in direction `u` (at most `limit`) while clear of
    /// the walls and, when `in_stock`, still in stock (not within the tool's radius of the path
    /// so far).
    fn room_in_stock(&self, c: P2, u: P2, limit: f64, in_stock: bool) -> f64 {
        let step = 0.5 * self.sp.g.h;
        let mut l = 0.0;
        while l + step <= limit {
            let q = [c[0] + u[0] * (l + step), c[1] + u[1] * (l + step)];
            if !self.sp.feasible(q) || (in_stock && self.field.lookup(q) <= self.thr) {
                break;
            }
            l += step;
        }
        l
    }

    /// The widest circle that may be bored at `c` for an opening: what the walls leave.
    fn circle_room(&self, c: P2) -> f64 {
        (self.sp.g.bilinear(&self.sp.sd, c).unwrap_or(self.sp.first) - self.sp.first).max(0.0)
            - 1e-6
    }

    /// Where a second spiral may begin: the place farthest from the walls and from the ground
    /// already cleared (so a spiral can grow all round it), if that is at least `min_room` from
    /// both, so the spiral is worth a way in of its own. `rh` is the circle the opening needs.
    fn second_site(&self, rh: f64, min_area: f64) -> Option<P2> {
        let g = self.sp.g;
        // the stock still there, summed over boxes (a square of the tool's area stands in for
        // its disc): `sum[(j * (nx + 1)) + i]` counts the nodes below and left of (i, j)
        let w = g.nx + 1;
        let mut sum = vec![0u32; w * (g.ny + 1)];
        for j in 0..g.ny {
            for i in 0..g.nx {
                let k = j * g.nx + i;
                let there = u32::from(
                    self.reach[k] && f64::from(self.field.d[k]) > self.thr + self.uncut_tol,
                );
                sum[(j + 1) * w + i + 1] =
                    there + sum[j * w + i + 1] + sum[(j + 1) * w + i] - sum[j * w + i];
            }
        }
        let n = ((0.886 * self.r / g.h).round() as usize).max(1);
        let mut best: Option<(f64, usize, usize)> = None;
        for j in 1..g.ny - 1 {
            for i in 1..g.nx - 1 {
                let k = j * g.nx + i;
                let room = f64::from(self.sp.sd[k]) - self.sp.first;
                if !self.reach[k] || room < 0.4 * rh + 1e-3 {
                    continue;
                }
                let (i0, i1) = (i.saturating_sub(n), (i + n + 1).min(g.nx));
                let (j0, j1) = (j.saturating_sub(n), (j + n + 1).min(g.ny));
                let cnt = sum[j1 * w + i1] + sum[j0 * w + i0] - sum[j0 * w + i1] - sum[j1 * w + i0];
                let area = f64::from(cnt) * g.h * g.h;
                // (the roomier of two places with the same stock wins)
                let score = area + 1e-3 * room;
                if area >= min_area && best.is_none_or(|b| score > b.0) {
                    best = Some((score, i, j));
                }
            }
        }
        best.map(|b| g.at(b.1, b.2))
    }

    /// Whether everything within `margin` of the tool's edge at `q` is cleared (and the tool's
    /// centre may be there): by what has been cut so far.
    fn point_cleared(&self, q: P2, margin: f64) -> bool {
        if !self.sp.feasible(q) {
            return false;
        }
        let rr = self.r + margin;
        for (f, na) in [(1.0, 72), (0.7, 48), (0.35, 24), (0.0, 1)] {
            for m in 0..na {
                let ang = m as f64 * 2.0 * PI / na as f64;
                let x = [q[0] + f * rr * ang.cos(), q[1] + f * rr * ang.sin()];
                if self.field.lookup(x) > self.thr {
                    return false;
                }
            }
        }
        true
    }

    /// Whether the tool may be anywhere along the straight move from `a` to `b` (and anywhere
    /// within `margin` of it) with everything under it cleared, by what has been cut so far.
    fn link_cleared(&self, a: P2, b: P2, margin: f64) -> bool {
        let n = ((geom::dist(a, b) / (0.5 * self.sp.g.h)).ceil() as usize).max(1);
        (0..=n).all(|k| {
            let t = k as f64 / n as f64;
            self.point_cleared([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], margin)
        })
    }

    /// The longest stretch of the straight link from `a` to `b` where the ground is cleared by
    /// more than `FAST_MARGIN` beyond the tool's edge (and at least 2 mm long): where the tool may
    /// move by a rapid at depth. The ends of a link are at the edge of stock, so they are fed.
    fn fast_span(&self, a: P2, b: P2) -> Option<(P2, P2)> {
        let len = geom::dist(a, b);
        let step = 0.5 * self.sp.g.h;
        let n = ((len / step).ceil() as usize).max(1);
        let at = |k: usize| {
            let t = k as f64 / n as f64;
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        };
        let (mut best, mut from): (Option<(usize, usize)>, Option<usize>) = (None, None);
        for k in 0..=n + 1 {
            let ok = k <= n && self.point_cleared(at(k), FAST_MARGIN);
            match (ok, from) {
                (true, None) => from = Some(k),
                (false, Some(f)) => {
                    if best.is_none_or(|(x, y)| k - 1 - f > y - x) {
                        best = Some((f, k - 1));
                    }
                    from = None;
                }
                _ => {}
            }
        }
        let (f, l) = best?;
        // (a step in from each end, for the cells between the samples)
        let (p, q) = (at(f + 1.min(l - f)), at(l - 1.min(l - f)));
        (geom::dist(p, q) >= 2.0).then_some((p, q))
    }
}

/// Open a spiral at `c0`: a circle (helix or plunge) or a straight slot (ramp), cut into the
/// field. The first opening is about the pocket's roomiest place; the others are in stock that
/// the first spiral could not reach.
fn seed_opening(
    wk: &mut Walker,
    cfg: &Config,
    c0: P2,
    warnings: &mut Vec<String>,
    first_opening: bool,
) -> Seed {
    let (r, ds) = (wk.r, wk.ds);
    let mut want_open = cfg.opening;
    if let Want::Slot(limit) = want_open {
        // the direction with the most room
        let mut best = (0.0, [1.0, 0.0]);
        for k in 0..16 {
            let a = k as f64 * PI / 8.0;
            let u = [a.cos(), a.sin()];
            let l = wk.room_in_stock(c0, u, limit, !first_opening);
            if l > best.0 + 1e-9 {
                best = (l, u);
            }
        }
        if best.0 < 2.0 * r {
            if first_opening {
                warnings.push(
                    "the pocket is too small for a ramp slot here, so the tool plunges and goes round a circle instead"
                        .to_owned(),
                );
            }
            want_open = Want::Circle(0.5 * r);
        } else {
            let a = c0;
            let b = [a[0] + best.1[0] * best.0, a[1] + best.1[1] * best.0];
            let n = ((best.0 / ds).ceil() as usize).max(1);
            for k in 0..n {
                let t0 = k as f64 / n as f64;
                let t1 = (k + 1) as f64 / n as f64;
                let p0 = [a[0] + (b[0] - a[0]) * t0, a[1] + (b[1] - a[1]) * t0];
                let p1 = [a[0] + (b[0] - a[0]) * t1, a[1] + (b[1] - a[1]) * t1];
                wk.field.add(p0, p1);
                wk.verts.push(p0);
            }
            wk.verts.push(b);
            return Seed {
                opening: Opening::Slot { a, b },
                start: b,
                heading: best.1[1].atan2(best.1[0]),
            };
        }
    }
    let rh = match want_open {
        Want::Circle(x) => x.max(0.0),
        Want::Slot(_) => 0.5 * r,
    }
    .min(r);
    // the circle must keep the tool clear of the walls all round
    let room_here = wk.circle_room(c0);
    let mut rh_used = rh;
    if rh > room_here {
        rh_used = room_here.max(0.0);
        if first_opening {
            warnings.push(format!(
                "the helix of {} mm does not fit at the roomiest place of the pocket, so a circle of {} mm is used",
                super::plan::nice(2.0 * rh),
                super::plan::nice(2.0 * rh_used)
            ));
        }
    }
    let (c, rh) = (c0, rh_used);
    if rh < 1e-9 {
        wk.field.add(c, c);
        wk.verts.push(c);
    } else {
        let n = 72;
        for k in 0..n {
            let a0 = k as f64 * 2.0 * PI / n as f64;
            let a1 = (k + 1) as f64 * 2.0 * PI / n as f64;
            let p0 = [c[0] + rh * a0.cos(), c[1] + rh * a0.sin()];
            let p1 = [c[0] + rh * a1.cos(), c[1] + rh * a1.sin()];
            wk.field.add(p0, p1);
            wk.verts.push(p0);
        }
    }
    Seed {
        opening: Opening::Circle { c, rh },
        start: [c[0] + rh, c[1]],
        heading: if cfg.climb { FRAC_PI_2 } else { -FRAC_PI_2 },
    }
}

/// The middle of an opening, the point its way in ends at, and its size (radius or length).
fn opening_core(o: &Opening) -> (P2, P2, f64) {
    match *o {
        Opening::Circle { c, rh } => (c, c, rh),
        Opening::Slot { a, b } => (a, b, geom::dist(a, b)),
    }
}

/// A run of the spiral phase shorter than this many tool radii is not made.
const MIN_RUN: f64 = 0.4;
/// Most second spirals.
const MAX_OPENINGS: usize = 12;
/// A second spiral is begun where the tool would find at least this part of its own area in stock.
const SECOND_AREA: f64 = 0.35;

fn finish(
    mut wk: Walker,
    cfg: &Config,
    seed: Seed,
    mut warnings: Vec<String>,
    ds: f64,
    turn_radius: f64,
) -> Result<Clearing, String> {
    let mut runs: Vec<Run> = Vec::new();
    let mut stats = Stats {
        cell: wk.sp.g.h,
        step: ds,
        turn_radius,
        openings: 1,
        ..Stats::default()
    };
    let mut weighted = 0.0;
    // a corner run counts in the length and the mean like any other, but not in the most or the
    // steps (its bites are counted apart)
    let mut account = |pts: &[P2], es: &[f64], corner: bool, stats: &mut Stats| {
        for (w, e) in pts.windows(2).zip(es) {
            let l = geom::dist(w[0], w[1]);
            stats.cut_length += l;
            weighted += e * l;
            if corner {
                stats.corner_engagement = stats.corner_engagement.max(*e);
            } else {
                stats.max_engagement = stats.max_engagement.max(*e);
                stats.steps += 1;
            }
        }
    };
    let opening = seed.opening;
    let rh_need = match cfg.opening {
        Want::Circle(x) => x.max(0.0).min(wk.r),
        Want::Slot(_) => 0.5 * wk.r,
    };
    wk.core = opening_core(&opening).0;
    wk.opening_at = Some(match opening {
        Opening::Circle { c, .. } => c,
        Opening::Slot { b, .. } => b,
    });
    let (pts, es) = wk.run(seed.start, seed.heading);
    wk.opening_at = None;
    account(&pts, &es, false, &mut stats);
    runs.push(Run {
        pts,
        lift: false,
        corner: false,
        open: None,
        low: false,
        fast: None,
    });
    let mut restarts = 0;
    // 0: runs in the order of a spiral about the opening (and about the second openings); 1: runs
    // along the walls; 2: whatever is left, the nearest first
    let mut phase = 0;
    // while the spiral is made, a bite too short to be worth putting the tool down for is not
    // made; once the spirals are done, what is left is taken the nearest first
    let mut short_ok = false;
    loop {
        if wk.steps >= MAX_STEPS {
            warnings.push(
                "the clearing was stopped after too many steps: give a larger stepover".to_owned(),
            );
            break;
        }
        restarts += 1;
        if restarts > 4000 {
            break;
        }
        let Some(p_end) = runs.last().and_then(|r| r.pts.last().copied()) else {
            break;
        };
        if phase == 1 || phase == 2 {
            let relax = if phase == 1 { 1.0 } else { CORNER_LIMIT };
            let corner = phase == 2;
            for (pts, es, lift, fast) in wk.wall_runs(cfg.climb, p_end, relax) {
                if corner {
                    stats.corner_runs += 1;
                }
                account(&pts, &es, corner, &mut stats);
                if lift {
                    stats.lifted_links += 1;
                } else {
                    stats.direct_links += 1;
                }
                runs.push(Run {
                    pts,
                    lift,
                    corner,
                    open: None,
                    low: false,
                    fast,
                });
            }
            phase += 1;
            if phase == 2 && !cfg.corners {
                phase = 3;
            }
            if phase == 3 {
                // the stock the spiral left because a bite was too short to be worth it: now
                // whatever is left is taken, the nearest first
                wk.skip.iter_mut().for_each(|x| *x = false);
            }
            continue;
        }
        let found = if phase == 0 {
            wk.next_start(p_end, 0.6 * wk.aim, true)
        } else {
            wk.next_start(p_end, wk.uncut_tol, false)
        };
        let Some((i, j)) = found else {
            if phase == 0 {
                // stock cut off from the spiral (the far side of an island, a dead end): a spiral
                // of its own, with its own way in
                if stats.openings < MAX_OPENINGS
                    && let Some(c2) = wk.second_site(rh_need, SECOND_AREA * PI * wk.r * wk.r)
                {
                    let mut ignore = Vec::new();
                    let sd = seed_opening(&mut wk, cfg, c2, &mut ignore, false);
                    wk.core = opening_core(&sd.opening).0;
                    wk.skip.iter_mut().for_each(|x| *x = false);
                    wk.opening_at = Some(match sd.opening {
                        Opening::Circle { c, .. } => c,
                        Opening::Slot { b, .. } => b,
                    });
                    let (pts, es) = wk.run(sd.start, sd.heading);
                    wk.opening_at = None;
                    account(&pts, &es, false, &mut stats);
                    stats.openings += 1;
                    stats.lifted_links += 1;
                    runs.push(Run {
                        pts,
                        lift: true,
                        corner: false,
                        open: Some(sd.opening),
                        low: false,
                        fast: None,
                    });
                    continue;
                }
                if !short_ok {
                    short_ok = true;
                    wk.skip.iter_mut().for_each(|x| *x = false);
                    continue;
                }
                phase = 1;
                continue;
            }
            if phase == 3 && cfg.corners {
                // what the stepover could not take: a last go with the bites allowed above it
                phase = 4;
                wk.cap *= CORNER_LIMIT;
                wk.skip.iter_mut().for_each(|x| *x = false);
                continue;
            }
            break;
        };
        let m = wk.sp.g.at(i, j);
        let Some(t) = wk.nearest_vertex(m) else {
            break;
        };
        let n = [m[0] - t[0], m[1] - t[1]];
        let nl = n[0].hypot(n[1]).max(1e-12);
        let n = [n[0] / nl, n[1] / nl];
        // the stock on the right (climb) or left of the way
        let tau = if cfg.climb {
            [-n[1], n[0]]
        } else {
            [n[1], -n[0]]
        };
        let heading = tau[1].atan2(tau[0]);
        // begin just clear of the stock, a hair from touching it, when the tool may be put down
        // there; else at the nearest place the path has been
        let near = [
            m[0] - n[0] * (wk.r + 0.05 + wk.uncut_tol),
            m[1] - n[1] * (wk.r + 0.05 + wk.uncut_tol),
        ];
        let t = if wk.disc_cleared(near) {
            near
        } else {
            wk.nearest_vertex(near).unwrap_or(t)
        };
        let lift = !wk.link_clear(p_end, t);
        let fast = if lift { None } else { wk.fast_span(p_end, t) };
        let verts_before = wk.verts.len();
        wk.field.try_begin();
        let (pts, es) = wk.run(t, heading);
        let length: f64 = pts.windows(2).map(|w| geom::dist(w[0], w[1])).sum();
        if pts.len() < 2 || (phase == 0 && !short_ok && length < MIN_RUN * wk.r) {
            // too short to be worth putting the tool down for: leave the stock to the runs
            // along the walls and to the bites at the end
            wk.field.try_undo();
            wk.verts.truncate(verts_before);
            wk.mark_skip(i, j, (3.0 * wk.sp.g.h).max(0.25 * wk.r));
            continue;
        }
        wk.field.try_keep();
        if pts.len() < 3 {
            // a single bite: what it cut is cut, so it is made; do not try this place again
            wk.mark_skip(i, j, (3.0 * wk.sp.g.h).max(0.25 * wk.r));
        }
        wk.verts.push(t);
        let corner = phase == 4;
        if corner {
            stats.corner_runs += 1;
        }
        account(&pts, &es, corner, &mut stats);
        if lift {
            stats.lifted_links += 1;
        } else {
            stats.direct_links += 1;
        }
        runs.push(Run {
            pts,
            lift,
            corner,
            open: None,
            low: false,
            fast,
        });
    }
    stats.runs = runs.len();
    stats.mean_engagement = if stats.cut_length > 0.0 {
        weighted / stats.cut_length
    } else {
        0.0
    };
    stats.uncut_area = wk.uncut_area();
    if stats.uncut_area > 0.5 {
        warnings.push(format!(
            "about {} mm2 of stock the tool could reach was left by the adaptive clearing (it could not be taken within the stepover): the finishing pass or a smaller tool will have to take it",
            super::plan::nice(stats.uncut_area)
        ));
    }
    let left = wk.left_points(300);
    // on the levels below the first, a run may be reached just above the floor of the level above
    // when the way to it is through ground that whole level cleared
    for k in 1..runs.len() {
        let Some(from) = runs[k - 1].pts.last().copied() else {
            continue;
        };
        let (to, margin) = match runs[k].open {
            Some(o) => {
                let (_, end, m) = opening_core(&o);
                (end, m.min(wk.r))
            }
            None => (runs[k].pts[0], 0.0),
        };
        runs[k].low = wk.link_cleared(from, to, margin);
    }
    let (_, open_end, open_size) = opening_core(&opening);
    let wrap_low = runs
        .last()
        .and_then(|r| r.pts.last().copied())
        .is_some_and(|from| wk.link_cleared(from, open_end, open_size.min(wk.r)));
    for run in &mut runs {
        run.pts = thin(&run.pts, 0.002);
    }
    Ok(Clearing {
        opening,
        runs,
        stats,
        warnings,
        left,
        wrap_low,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mill::geom::Seg;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Loop {
        vec![
            Seg::line([x0, y0], [x1, y0]),
            Seg::line([x1, y0], [x1, y1]),
            Seg::line([x1, y1], [x0, y1]),
            Seg::line([x0, y1], [x0, y0]),
        ]
    }

    fn cfg(r: f64, s: f64) -> Config {
        Config {
            r,
            leave: 0.0,
            stepover: s,
            climb: true,
            turn_radius: 0.5 * r,
            opening: Want::Circle(0.5 * r),
            corners: true,
            cell: None,
        }
    }

    /// A raster oracle written apart from the planner: the first step of a clearing that takes more
    /// than `limit` and where.
    fn first_heavy(c: &Clearing, r: f64, bb: [f64; 4], limit: f64) -> Option<String> {
        let cell = 0.04;
        let (x0, y0) = (bb[0] - r - 1.0, bb[1] - r - 1.0);
        let nx = ((bb[2] - bb[0] + 2.0 * r + 2.0) / cell) as usize + 1;
        let ny = ((bb[3] - bb[1] + 2.0 * r + 2.0) / cell) as usize + 1;
        let mut cut = vec![false; nx * ny];
        let mut mark = |a: P2, b: P2| -> f64 {
            let mut fresh = 0usize;
            let i0 = (((a[0].min(b[0]) - r - x0) / cell).floor().max(0.0)) as usize;
            let i1 = ((((a[0].max(b[0]) + r - x0) / cell).ceil()) as usize).min(nx);
            let j0 = (((a[1].min(b[1]) - r - y0) / cell).floor().max(0.0)) as usize;
            let j1 = ((((a[1].max(b[1]) + r - y0) / cell).ceil()) as usize).min(ny);
            for j in j0..j1 {
                for i in i0..i1 {
                    if cut[j * nx + i] {
                        continue;
                    }
                    let q = [x0 + (i as f64 + 0.5) * cell, y0 + (j as f64 + 0.5) * cell];
                    if seg_distance(a, b, q) <= r {
                        cut[j * nx + i] = true;
                        fresh += 1;
                    }
                }
            }
            fresh as f64 * cell * cell
        };
        // an opening: the way in cuts the circle (or the slot) it is made along
        let open = |mark: &mut dyn FnMut(P2, P2) -> f64, o: Opening| match o {
            Opening::Circle { c: m, rh } => {
                for k in 0..72 {
                    let a0 = k as f64 * 2.0 * PI / 72.0;
                    let a1 = (k + 1) as f64 * 2.0 * PI / 72.0;
                    mark(
                        [m[0] + rh * a0.cos(), m[1] + rh * a0.sin()],
                        [m[0] + rh * a1.cos(), m[1] + rh * a1.sin()],
                    );
                }
            }
            Opening::Slot { a, b } => {
                mark(a, b);
            }
        };
        open(&mut mark, c.opening);
        let mut here: Option<P2> = None;
        for (ri, run) in c.runs.iter().enumerate() {
            if let Some(o) = run.open {
                open(&mut mark, o);
            } else if let Some(h) = here {
                // the link: a straight move when it is not lifted
                if !run.lift {
                    let e = mark(h, run.pts[0]) / geom::dist(h, run.pts[0]).max(1e-9);
                    if e > 0.05 {
                        return Some(format!(
                            "link into run {ri} cuts {e} ({h:?} -> {:?})",
                            run.pts[0]
                        ));
                    }
                }
            }
            for (k, w) in run.pts.windows(2).enumerate() {
                let l = geom::dist(w[0], w[1]);
                let e = mark(w[0], w[1]) / l.max(1e-9);
                if e > limit && !run.corner {
                    return Some(format!(
                        "run {ri} step {k} of {}: {e} at {:?}",
                        run.pts.len(),
                        w[0]
                    ));
                }
            }
            here = run.pts.last().copied();
        }
        None
    }

    #[test]
    fn shapes_are_cleared_within_the_stepover_by_an_independent_raster() {
        let shapes: Vec<(&str, Vec<Vec<Seg>>, f64, f64)> = vec![
            ("rect", vec![rect(0.0, 0.0, 40.0, 30.0)], 3.0, 1.0),
            (
                "island",
                vec![
                    rect(0.0, 0.0, 50.0, 40.0),
                    vec![Seg::circle([25.0, 20.0], 6.0)],
                ],
                3.0,
                1.0,
            ),
            (
                "isl3",
                vec![
                    rect(10.0, 10.0, 50.0, 40.0),
                    vec![Seg::circle([24.0, 25.0], 4.0)],
                ],
                3.0,
                1.0,
            ),
            (
                "ell",
                vec![vec![
                    Seg::line([0.0, 0.0], [40.0, 0.0]),
                    Seg::line([40.0, 0.0], [40.0, 15.0]),
                    Seg::line([40.0, 15.0], [15.0, 15.0]),
                    Seg::line([15.0, 15.0], [15.0, 40.0]),
                    Seg::line([15.0, 40.0], [0.0, 40.0]),
                    Seg::line([0.0, 40.0], [0.0, 0.0]),
                ]],
                3.0,
                1.0,
            ),
            (
                "disc",
                vec![vec![Seg::circle([20.0, 20.0], 18.0)]],
                3.0,
                1.0,
            ),
            ("slot", vec![rect(0.0, 0.0, 80.0, 12.0)], 3.0, 1.0),
            ("small", vec![rect(0.0, 0.0, 9.0, 9.0)], 3.0, 1.0),
            ("fine", vec![rect(0.0, 0.0, 30.0, 20.0)], 1.5, 0.4),
        ];
        for (name, loops, r, s) in shapes {
            let regions = geom::regions(&loops);
            let region = &regions[0];
            let c = clear(region, &cfg(r, s)).unwrap_or_else(|e| panic!("{name}: {e}"));
            let bb = geom::bbox(&region[0]);
            assert!(!c.runs.is_empty(), "{name}");
            assert!(
                c.stats.max_engagement <= s + 1e-9,
                "{name}: {}",
                c.stats.max_engagement
            );
            assert!(
                c.stats.uncut_area < 1.0,
                "{name}: {} mm2 left",
                c.stats.uncut_area
            );
            // the raster written apart from the planner: no step takes more than 1.5 stepovers
            // (the planner's own instants are held to 1.3, the raster's cells are coarse)
            assert_eq!(first_heavy(&c, r, bb, 1.5 * s), None, "{name}");
        }
    }

    #[test]
    fn a_pocket_round_a_boss_travels_less_between_runs_than_it_cuts() {
        // the cover plate of the machining scene: 110 x 64 pocket round a boss of radius 14,
        // a tool of radius 3 and a stepover of 1.5
        let loops = vec![
            rect(-55.0, -32.0, 55.0, 32.0),
            vec![Seg::circle([0.0, 0.0], 14.0)],
        ];
        let regions = geom::regions(&loops);
        let c = clear(&regions[0], &cfg(3.0, 1.5)).unwrap();
        // the straight travel from the end of each run to the start of the next, summed here
        // from the runs' points (the planner's own statistics are not used)
        let mut here: Option<P2> = None;
        let mut travel = 0.0;
        let mut cut = 0.0;
        for run in &c.runs {
            if let (Some(h), Some(f)) = (here, run.pts.first()) {
                travel += geom::dist(h, *f);
            }
            cut += run
                .pts
                .windows(2)
                .map(|w| geom::dist(w[0], w[1]))
                .sum::<f64>();
            here = run.pts.last().copied().or(here);
        }
        assert!(c.stats.uncut_area < 1.0, "{} mm2 left", c.stats.uncut_area);
        assert!(c.stats.max_engagement <= 1.5 + 1e-9);
        assert!(
            travel < 0.9 * cut,
            "links {travel:.0} mm against {cut:.0} mm of cutting"
        );
    }
}
