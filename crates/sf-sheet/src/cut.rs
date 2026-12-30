//! A cut through the sheet from a drawn outline: each closed loop is a hole cut square to the
//! sheet, as if it were cut in the flat blank before the sheet was bent. Where a loop runs over a
//! bend, the hole follows the bend (the bend zone is mapped by angle: a point `y` into a bend zone
//! of allowance `BA` and angle `A` sits at the angle `A * y / BA`), and on a leg it goes straight
//! through the leg.
//!
//! The loops are given in the flat pattern's coordinates (the base's, seen from the top face).
//! A loop that lies wholly in one place (the plate, one bend zone or one leg) may have any simple
//! shape; a loop that runs from one place into another must stay one piece in each place it
//! covers (a convex loop always does: a circle, a slot, a rectangle), and in a bend zone every
//! line along the bend may cross it only once.

use crate::geom::{self, P2};
use crate::layout::{Layout, Placed};
use crate::model::{SheetError, Tree, fail};

/// The number of straight pieces a full circle of a sheet cut is drawn with (arcs get their share).
pub const CUT_ARC_SEGMENTS: usize = 96;

/// A cut through the sheet: one or more closed loops in the flat pattern, each a hole.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetCut {
    pub id: i64,
    pub loops: Vec<Vec<P2>>,
}

/// Where a piece of a cut lies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutRegion {
    /// The plate: the piece is in the base's coordinates.
    Plate,
    /// The bend zone of this flange: the piece is in its `(s, y)` (along the edge, out from the
    /// start line of the bend), with `y` from 0 to the allowance.
    Bend(i64),
    /// The leg of this flange, in the same `(s, y)`, with `y` from the allowance on.
    Leg(i64),
}

/// One piece of a loop of a cut, in one place.
#[derive(Debug, Clone, PartialEq)]
pub struct CutPiece {
    pub region: CutRegion,
    /// Counter-clockwise in its own coordinates (see [`CutRegion`]).
    pub polygon: Vec<P2>,
    pub area: f64,
}

/// One loop of a cut placed in the flat pattern and split into the places it covers.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedLoop {
    pub id: i64,
    /// The loop, counter-clockwise, in the flat pattern.
    pub polygon: Vec<P2>,
    pub area: f64,
    pub pieces: Vec<CutPiece>,
}

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

fn cross(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// Whether a counter-clockwise polygon has no inward corner.
pub fn is_convex(p: &[P2]) -> bool {
    let n = p.len();
    let scale = geom::signed_area(p).abs().max(1e-300);
    (0..n).all(|i| {
        let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        cross(sub(b, a), sub(c, b)) >= -1e-12 * scale
    })
}

/// A simple counter-clockwise polygon cut into triangles (ear clipping).
pub fn triangles(p: &[P2]) -> Vec<[P2; 3]> {
    let mut idx: Vec<usize> = (0..p.len()).collect();
    let mut out = Vec::new();
    let mut guard = 0;
    while idx.len() > 3 && guard < 10 * p.len() * p.len() + 10 {
        guard += 1;
        let n = idx.len();
        let mut cut = None;
        for k in 0..n {
            let (a, b, c) = (p[idx[(k + n - 1) % n]], p[idx[k]], p[idx[(k + 1) % n]]);
            if cross(sub(b, a), sub(c, b)) <= 0.0 {
                continue;
            }
            let inside = idx.iter().any(|&j| {
                let q = p[j];
                if q == a || q == b || q == c {
                    return false;
                }
                cross(sub(b, a), sub(q, a)) >= 0.0
                    && cross(sub(c, b), sub(q, b)) >= 0.0
                    && cross(sub(a, c), sub(q, c)) >= 0.0
            });
            if !inside {
                cut = Some(k);
                out.push([a, b, c]);
                break;
            }
        }
        match cut {
            Some(k) => {
                idx.remove(k);
            }
            None => break,
        }
    }
    if idx.len() == 3 {
        out.push([p[idx[0]], p[idx[1]], p[idx[2]]]);
    }
    out
}

/// The area two polygons have in common, when `cut` (the counter-clockwise loop) need not be
/// convex: it is taken in triangles.
fn common(other: &[P2], tris: &[[P2; 3]]) -> f64 {
    tris.iter()
        .map(|t| geom::overlap_area(other, t.as_slice()))
        .sum()
}

/// The polygon in a flange's `(s, y)`.
fn to_local(p: &Placed, poly: &[P2]) -> Vec<P2> {
    let local: Vec<P2> = poly
        .iter()
        .map(|q| {
            let r = sub(*q, p.flat_o);
            [dot(r, p.flat_d), dot(r, p.flat_n)]
        })
        .collect();
    geom::ccw(&local)
}

fn rect(x: [f64; 2], y: [f64; 2]) -> Vec<P2> {
    vec![[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]]
}

/// The horizontal stretch (lowest and highest `s`) of a polygon at the height `y`, or none when
/// the line misses it.
pub fn span_at(poly: &[P2], y: f64) -> Option<[f64; 2]> {
    let n = poly.len();
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a[1] - y) * (b[1] - y) > 0.0 {
            continue;
        }
        if (a[1] - b[1]).abs() < 1e-12 {
            lo = lo.min(a[0].min(b[0]));
            hi = hi.max(a[0].max(b[0]));
        } else {
            let t = (y - a[1]) / (b[1] - a[1]);
            let s = a[0] + t * (b[0] - a[0]);
            lo = lo.min(s);
            hi = hi.max(s);
        }
    }
    (lo <= hi).then_some([lo, hi])
}

/// Whether a clipped polygon is one simple piece: clipping a shape with inward corners can leave
/// two pieces joined by a seam of no width along the clip line, which crosses itself.
fn one_piece(p: &[P2]) -> bool {
    p.len() >= 3 && !geom::self_intersects(p)
}

/// Whether every line `y = c` crosses the polygon at most twice (one stretch).
fn one_stretch_per_line(poly: &[P2]) -> bool {
    let mut ys: Vec<f64> = poly.iter().map(|q| q[1]).collect();
    ys.sort_by(f64::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    let n = poly.len();
    ys.windows(2).all(|w| {
        let y = (w[0] + w[1]) / 2.0;
        let crossings = (0..n)
            .filter(|&i| {
                let (a, b) = (poly[i], poly[(i + 1) % n]);
                (a[1] - y) * (b[1] - y) < 0.0
            })
            .count();
        crossings <= 2
    })
}

impl SheetCut {
    fn validate(&self) -> Result<(), SheetError> {
        if self.loops.is_empty() {
            return fail("the cut has no closed outline");
        }
        for (k, l) in self.loops.iter().enumerate() {
            if l.iter().flatten().any(|c| !c.is_finite()) {
                return fail(format!(
                    "outline {} of the cut has a point that is not a number",
                    k + 1
                ));
            }
            let t = geom::tidy(l);
            if t.len() < 3 || geom::signed_area(&t).abs() < 1e-9 {
                return fail(format!("outline {} of the cut has no area", k + 1));
            }
            if geom::self_intersects(&t) {
                return fail(format!("outline {} of the cut crosses itself", k + 1));
            }
        }
        Ok(())
    }
}

impl Tree {
    /// Add a cut through the sheet (see [`SheetCut`]); refused when a loop is not wholly inside
    /// the flat blank, meets another cut, or runs from one place into another without being convex.
    pub fn add_sheet_cut(&mut self, c: SheetCut) -> Result<(), SheetError> {
        c.validate()?;
        if self.sheet_cuts.iter().any(|o| o.id == c.id) || self.cutouts.iter().any(|o| o.id == c.id)
        {
            return fail(format!("there is already a cut with id {}", c.id));
        }
        self.sheet_cuts.push(c);
        if let Err(e) = self.layout() {
            self.sheet_cuts.pop();
            return Err(e);
        }
        Ok(())
    }

    /// Every loop of the sheet cuts with this id, placed and split (see [`PlacedLoop`]). `layout`
    /// is the part's layout (its holes include the cuts already placed).
    pub fn sheet_cut_loops(&self, layout: &Layout, id: i64) -> Result<Vec<PlacedLoop>, SheetError> {
        let Some(c) = self.sheet_cuts.iter().find(|c| c.id == id) else {
            return fail(format!("there is no sheet cut {id}"));
        };
        c.loops
            .iter()
            .map(|l| self.split_loop(layout, id, l))
            .collect()
    }

    /// One closed outline in the flat pattern split into the places it covers, without adding it
    /// to the part: what a hole that was drilled before a bend needs to follow the bend. `id` is
    /// only for the messages.
    pub fn split_outline(
        &self,
        layout: &Layout,
        id: i64,
        outline: &[P2],
    ) -> Result<PlacedLoop, SheetError> {
        SheetCut {
            id,
            loops: vec![outline.to_vec()],
        }
        .validate()?;
        self.split_loop(layout, id, outline)
    }

    /// The holes the sheet cuts make in the flat pattern, after the other holes of `layout`.
    pub(crate) fn place_sheet_cuts(
        &self,
        layout: &Layout,
    ) -> Result<Vec<crate::HoleCut>, SheetError> {
        let tol = 1e-6 * (1.0 + self.base.area());
        let mut out: Vec<crate::HoleCut> = Vec::new();
        for c in &self.sheet_cuts {
            for (k, l) in c.loops.iter().enumerate() {
                let placed = self.split_loop(layout, c.id, l)?;
                let tris = triangles(&placed.polygon);
                for o in layout.holes.iter().chain(out.iter()) {
                    if common(&o.polygon, &tris) > tol {
                        return fail(format!(
                            "outline {} of cut {} overlaps cut {}: move one of them",
                            k + 1,
                            c.id,
                            o.id
                        ));
                    }
                }
                let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
                for q in &placed.polygon {
                    for i in 0..2 {
                        lo[i] = lo[i].min(q[i]);
                        hi[i] = hi[i].max(q[i]);
                    }
                }
                let flange = placed
                    .pieces
                    .iter()
                    .find_map(|p| match p.region {
                        CutRegion::Bend(f) | CutRegion::Leg(f) => Some(f),
                        CutRegion::Plate => None,
                    })
                    .unwrap_or(0);
                out.push(crate::HoleCut {
                    id: c.id,
                    flange,
                    s_range: [lo[0], hi[0]],
                    y_range: [lo[1], hi[1]],
                    polygon: placed.polygon,
                    area: placed.area,
                });
            }
        }
        Ok(out)
    }

    fn split_loop(&self, layout: &Layout, id: i64, l: &[P2]) -> Result<PlacedLoop, SheetError> {
        let poly = geom::ccw(&geom::tidy(l));
        let area = geom::signed_area(&poly);
        let tol = 1e-7 * (1.0 + area.abs() + self.base.area().sqrt());
        let tris = triangles(&poly);
        let in_tris: f64 = tris.iter().map(|t| geom::signed_area(t).abs()).sum();
        if (in_tris - area).abs() > tol.max(1e-6 * area) {
            return fail(format!(
                "the outline of cut {id} could not be split into triangles: draw it as a simple closed outline"
            ));
        }
        // it must lie in the blank: the plate and the flanges less the reliefs
        let base = geom::ccw(&self.base.points);
        let mut covered = common(&base, &tris);
        for p in &layout.placed {
            covered += common(&p.flat_rect(), &tris);
        }
        for r in &layout.reliefs {
            covered -= common(&r.polygon, &tris);
        }
        for r in &layout.corner_reliefs {
            covered -= common(&r.polygon, &tris);
        }
        if covered < area - tol.max(1e-6) {
            return fail(format!(
                "the cut is not wholly inside the flat blank: {:.3} of its {:.3} mm2 lies outside the plate and the flanges (a cut is a hole, not a notch in the edge)",
                area - covered,
                area
            ));
        }
        let convex = is_convex(&poly);
        let mut pieces: Vec<CutPiece> = Vec::new();
        let mut plate = poly.clone();
        let mut in_flanges = 0.0;
        let crossing = || {
            fail::<()>(format!(
                "cut {id} runs from one place of the sheet into another (plate, bend, leg) and falls apart there into more than one piece: split it so that each piece stays whole, or make it convex"
            ))
        };
        for p in &layout.placed {
            let local = to_local(p, &poly);
            let h = p.allowance + p.length;
            let blank = rect(p.s_range, [0.0, h]);
            let on = geom::signed_area(&geom::clip_convex(&local, &blank)).abs();
            if on <= tol {
                continue;
            }
            for (region, y) in [
                (CutRegion::Bend(p.id), [0.0, p.allowance]),
                (CutRegion::Leg(p.id), [p.allowance, h]),
            ] {
                if y[1] - y[0] <= 1e-12 {
                    continue;
                }
                let piece = geom::clip_convex(&local, &rect(p.s_range, y));
                let a = geom::signed_area(&piece).abs();
                if a <= tol {
                    continue;
                }
                let whole = (a - area).abs() <= tol.max(1e-9 * area);
                let polygon = if whole {
                    local.clone()
                } else {
                    geom::ccw(&geom::tidy(&piece))
                };
                if !whole && !convex && !one_piece(&polygon) {
                    crossing()?;
                }
                if matches!(region, CutRegion::Bend(_)) && !one_stretch_per_line(&polygon) {
                    return fail(format!(
                        "the part of cut {id} in the bend of flange {} has more than one stretch across the bend at some place: split it so that each line along the bend crosses it once",
                        p.id
                    ));
                }
                in_flanges += a;
                pieces.push(CutPiece {
                    region,
                    polygon,
                    area: a,
                });
            }
            // the plate is what lies on the inner side of the start line of every flange on the
            // base that the cut reaches
            if p.parent.is_none() {
                let big = 1e3 * (1.0 + area.abs().sqrt() + self.base.area().sqrt() + h);
                let half = geom::ccw(&[
                    p.flat_point(p.s_range[0] - big, 0.0),
                    p.flat_point(p.s_range[1] + big, 0.0),
                    p.flat_point(p.s_range[1] + big, -big),
                    p.flat_point(p.s_range[0] - big, -big),
                ]);
                plate = geom::clip_convex(&plate, &half);
            }
        }
        let plate = geom::ccw(&geom::tidy(&plate));
        let plate_area = if plate.len() >= 3 {
            geom::signed_area(&plate).abs()
        } else {
            0.0
        };
        if plate_area > tol {
            if (plate_area - area).abs() > tol && !convex && !one_piece(&plate) {
                crossing()?;
            }
            pieces.insert(
                0,
                CutPiece {
                    region: CutRegion::Plate,
                    polygon: plate,
                    area: plate_area,
                },
            );
        }
        let total = plate_area.max(0.0) + in_flanges;
        if (total - area).abs() > tol.max(1e-6 * area) {
            return fail(format!(
                "cut {id} could not be split into the plate, the bends and the legs ({total:.3} of {area:.3} mm2 found): keep it away from where flanges meet, or split it"
            ));
        }
        Ok(PlacedLoop {
            id,
            polygon: poly,
            area,
            pieces,
        })
    }
}
