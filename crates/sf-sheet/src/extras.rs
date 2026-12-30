//! Contour flanges, corners, cut-outs and stamped forms: what sits on top of the base and the
//! flanges of the model. They use the same conventions (see the crate documentation).

use crate::geom::{self, P2};
use crate::layout::Layout;
use crate::model::{Direction, EdgeSel, Flange, Relief, SheetError, Tree, edge_geometry, fail};

/// The number of straight pieces a dimple's circle is drawn with.
pub const CIRCLE_SEGMENTS: usize = 24;

/// A circle as a counter-clockwise polygon of [`CIRCLE_SEGMENTS`] corners, the first on the +x side.
pub fn circle_polygon(centre: P2, radius: f64) -> Vec<P2> {
    (0..CIRCLE_SEGMENTS)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / CIRCLE_SEGMENTS as f64;
            [centre[0] + radius * a.cos(), centre[1] + radius * a.sin()]
        })
        .collect()
}

// ------------------------------------------------------------------ contour

/// The legs and bends of an open profile drawn as points `[v, w]`: `v` runs out along the sheet
/// from the edge, `w` up from the top face. Returns `(leg length, turn)` for each segment: the
/// turn of the first segment is its angle from the sheet (the bend at the edge), the turn of every
/// other is the angle it turns away from the segment before (positive: up, towards the top face
/// side of the segment before; negative: down). Segments in line with the one before are joined
/// to it. The length of a segment is the straight leg: the bends come on top of it.
pub fn contour_segments(points: &[P2]) -> Result<Vec<(f64, f64)>, SheetError> {
    if points.len() < 2 {
        return fail("a profile needs at least 2 points");
    }
    let mut out: Vec<(f64, f64)> = Vec::new();
    let mut prev_angle = 0.0_f64;
    for (i, w) in points.windows(2).enumerate() {
        let (dv, dw) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
        let len = dv.hypot(dw);
        if !len.is_finite() || len < 1e-9 {
            return fail(format!(
                "the profile has a segment of no length at point {i}"
            ));
        }
        let angle = dw.atan2(dv).to_degrees();
        let mut turn = angle - prev_angle;
        while turn > 180.0 + 1e-9 {
            turn -= 360.0;
        }
        while turn < -180.0 - 1e-9 {
            turn += 360.0;
        }
        if turn.abs() < 1e-6 {
            match out.last_mut() {
                Some(last) => last.0 += len,
                None => {
                    return fail(
                        "the first segment of the profile runs along the sheet: it must leave the edge at an angle (a flange bends at the edge)",
                    );
                }
            }
        } else {
            out.push((len, turn));
        }
        prev_angle = angle;
    }
    Ok(out)
}

/// The number a link of a contour flange's chain is known by: the first is the feature's own.
pub fn contour_flange_id(id: i64, k: usize) -> i64 {
    if k == 0 { id } else { -(id * 1000 + k as i64) }
}

impl Tree {
    /// Add a contour flange: a chain of flanges along an edge of the base (or an `offset` and
    /// `width` of it), one per segment of `segments` (see [`contour_segments`]). A relief goes
    /// with the first of them. Returns the numbers of the flanges, first to last. Either all of
    /// them are added or none.
    #[allow(clippy::too_many_arguments)]
    pub fn add_contour(
        &mut self,
        id: i64,
        edge: EdgeSel,
        offset: f64,
        width: Option<f64>,
        segments: &[(f64, f64)],
        radius: Option<f64>,
        relief: Relief,
    ) -> Result<Vec<i64>, SheetError> {
        if segments.is_empty() {
            return fail("a contour flange needs at least one segment");
        }
        if segments.len() > 999 {
            return fail("a contour flange has at most 999 segments");
        }
        let (flanges, reliefs) = (self.flanges.len(), self.reliefs.len());
        let mut ids = Vec::new();
        for (k, &(len, turn)) in segments.iter().enumerate() {
            if !turn.is_finite() || turn.abs() < 1e-9 || turn.abs() > 180.0 + 1e-9 {
                self.flanges.truncate(flanges);
                self.reliefs.truncate(reliefs);
                return fail(format!(
                    "segment {} turns by {turn} degrees: a bend is above 0 and at most 180 degrees",
                    k + 1
                ));
            }
            let fid = contour_flange_id(id, k);
            let f = Flange {
                id: fid,
                parent: if k == 0 {
                    None
                } else {
                    Some(contour_flange_id(id, k - 1))
                },
                edge: if k == 0 { Some(edge) } else { None },
                offset: if k == 0 { offset } else { 0.0 },
                width: if k == 0 { width } else { None },
                length: len,
                angle: turn.abs(),
                radius,
                direction: if turn > 0.0 {
                    Direction::Up
                } else {
                    Direction::Down
                },
            };
            let r = if k == 0 {
                self.add_flange_with_relief(f, relief)
            } else {
                self.add_flange(f)
            };
            if let Err(e) = r {
                self.flanges.truncate(flanges);
                self.reliefs.truncate(reliefs);
                return fail(format!("segment {}: {}", k + 1, e.0));
            }
            ids.push(fid);
        }
        Ok(ids)
    }
}

// ------------------------------------------------------------------ corners

/// How the seam between two flanges at a corner of the base is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CornerKind {
    /// The flanges meet: no gap.
    Closed,
    /// The flanges are cut back so that a seam of `gap` is left between them.
    Open,
    /// The leg of the first flange runs on past the corner and covers the end of the second,
    /// which stops `gap` short of it (see `corner_overlap`). Both flanges are bent 90 degrees.
    Overlap,
}

impl CornerKind {
    pub fn name(self) -> &'static str {
        match self {
            CornerKind::Closed => "closed",
            CornerKind::Open => "open",
            CornerKind::Overlap => "overlap",
        }
    }

    pub fn parse(text: &str) -> Option<CornerKind> {
        match text.trim().to_ascii_lowercase().as_str() {
            "closed" => Some(CornerKind::Closed),
            "open" => Some(CornerKind::Open),
            "overlap" | "overlapping" => Some(CornerKind::Overlap),
            _ => None,
        }
    }
}

/// The seam of two flanges on neighbouring edges of the base that both reach the corner between
/// the edges, which must be a right angle, with both flanges bent up (or both down) by at most 90
/// degrees. Closed: the flanges meet. Open: each is cut back by half the gap, so the seam is
/// `gap` wide; the flat blanks are narrower by the same.
#[derive(Debug, Clone, PartialEq)]
pub struct Corner {
    pub id: i64,
    pub flange1: i64,
    pub flange2: i64,
    pub kind: CornerKind,
    pub gap: f64,
}

impl Corner {
    fn validate(&self) -> Result<(), SheetError> {
        if self.flange1 == self.flange2 {
            return fail("a corner joins two different flanges");
        }
        if !self.gap.is_finite() || self.gap < 0.0 {
            return fail(format!(
                "the corner gap must not be negative, got {}",
                self.gap
            ));
        }
        match self.kind {
            CornerKind::Closed if self.gap != 0.0 => fail(format!(
                "a closed corner has no gap: leave the gap at 0 or make the corner open (got {})",
                self.gap
            )),
            CornerKind::Open if self.gap <= 0.0 => {
                fail("an open corner needs a gap above 0".to_owned())
            }
            _ => Ok(()),
        }
    }
}

impl Tree {
    /// Add a corner between two flanges (see [`Corner`]). The tree is left alone when it is refused.
    pub fn add_corner(&mut self, c: Corner) -> Result<(), SheetError> {
        c.validate()?;
        self.check_overlap_corner(&c)?;
        if self.corners.iter().any(|o| o.id == c.id) {
            return fail(format!("there is already a corner with id {}", c.id));
        }
        for fid in [c.flange1, c.flange2] {
            let Some(f) = self.flanges.iter().find(|f| f.id == fid) else {
                return fail(format!("the flange {fid} does not exist"));
            };
            if f.parent.is_some() {
                return fail(format!(
                    "flange {fid} is on another flange: a corner joins flanges on the base"
                ));
            }
            if f.angle > 90.0 + 1e-9 {
                return fail(format!(
                    "flange {fid} is bent {} degrees: a corner is made for flanges bent at most 90 degrees",
                    f.angle
                ));
            }
        }
        if self.corners.iter().any(|o| {
            [o.flange1, o.flange2].contains(&c.flange1)
                && [o.flange1, o.flange2].contains(&c.flange2)
        }) {
            return fail("these two flanges have a corner already");
        }
        for fid in [c.flange1, c.flange2] {
            if self.flanges.iter().any(|f| f.parent == Some(fid)) {
                return fail(format!(
                    "flange {fid} has another flange on it: make the corner before that flange (a corner cuts the flange itself)"
                ));
            }
        }
        self.corners.push(c);
        if let Err(e) = self.layout() {
            self.corners.pop();
            return Err(e);
        }
        Ok(())
    }

    /// How much a flange on the base loses at its start and end side to its corners, and the
    /// checks that go with it: both flanges on neighbouring edges, both reaching the corner, a
    /// right angle between the edges, the same bend direction.
    pub(crate) fn corner_trim(
        &self,
        f: &Flange,
        edge: usize,
        edge_len: f64,
        s0: f64,
        s1: f64,
    ) -> Result<[f64; 2], SheetError> {
        let mut trim = [0.0, 0.0];
        let n = self.base.points.len();
        for c in &self.corners {
            if c.flange1 != f.id && c.flange2 != f.id {
                continue;
            }
            let other = if c.flange1 == f.id {
                c.flange2
            } else {
                c.flange1
            };
            let Some(o) = self.flanges.iter().find(|o| o.id == other) else {
                return fail(format!("the flange {other} of a corner does not exist"));
            };
            if o.direction != f.direction {
                return fail(format!(
                    "flanges {} and {} bend in different directions: they do not meet at a corner",
                    f.id, other
                ));
            }
            let oe = match o.edge {
                Some(sel) => self.resolve_edge(sel)?,
                None => return fail(format!("flange {other} has no edge")),
            };
            let half = c.cut_back(self, f);
            // the corner at the end of this edge (the other flange is on the next edge), or at its start
            let (at_end, corner) = if oe == (edge + 1) % n {
                (true, (edge + 1) % n)
            } else if (oe + 1) % n == edge {
                (false, edge)
            } else {
                return fail(format!(
                    "flanges {} and {} are not on neighbouring edges of the base",
                    f.id, other
                ));
            };
            // the angle between the edges at the corner must be a right angle
            let (p0, p1, p2) = (
                self.base.points[(corner + n - 1) % n],
                self.base.points[corner],
                self.base.points[(corner + 1) % n],
            );
            let (a, b) = (
                [p1[0] - p0[0], p1[1] - p0[1]],
                [p2[0] - p1[0], p2[1] - p1[1]],
            );
            let cosine = (a[0] * b[0] + a[1] * b[1]) / (a[0].hypot(a[1]) * b[0].hypot(b[1]));
            if cosine.abs() > 1e-6 {
                return fail(format!(
                    "the corner of the base between flanges {} and {} is not a right angle: a corner is made for right-angled corners",
                    f.id, other
                ));
            }
            if at_end {
                if (s1 - edge_len).abs() > 1e-9 {
                    return fail(format!(
                        "flange {} does not reach the corner it shares with flange {other}: make it run to the end of its edge",
                        f.id
                    ));
                }
                trim[1] += half;
            } else {
                if s0.abs() > 1e-9 {
                    return fail(format!(
                        "flange {} does not reach the corner it shares with flange {other}: make it start at the start of its edge",
                        f.id
                    ));
                }
                trim[0] += half;
            }
        }
        Ok(trim)
    }
}

// ------------------------------------------------------------------ corner reliefs

/// The number of straight pieces the quarter circle of a round corner relief is drawn with in the
/// flat pattern (the folded solid has the true circle).
pub const CORNER_ARC_SEGMENTS: usize = 24;

/// The shape of the relief cut at a corner where two flanges meet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CornerReliefKind {
    None,
    /// A square of `size` on each side of the corner point: `size` by `size` out of the plate,
    /// and in each flange `size` along its edge (less the seam) by `size` across its flat blank.
    Square,
    /// As the square, but the part in the plate is a quarter circle of radius `size` about the
    /// corner point; in the flanges it is the same as the square.
    Round,
}

impl CornerReliefKind {
    pub fn name(self) -> &'static str {
        match self {
            CornerReliefKind::None => "none",
            CornerReliefKind::Square => "square",
            CornerReliefKind::Round => "round",
        }
    }

    pub fn parse(text: &str) -> Option<CornerReliefKind> {
        match text.trim().to_ascii_lowercase().as_str() {
            "" | "none" => Some(CornerReliefKind::None),
            "square" => Some(CornerReliefKind::Square),
            "round" | "circle" => Some(CornerReliefKind::Round),
            _ => None,
        }
    }
}

/// A corner relief: the kind and its size in mm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CornerRelief {
    pub kind: CornerReliefKind,
    pub size: f64,
}

impl CornerRelief {
    pub const NONE: CornerRelief = CornerRelief {
        kind: CornerReliefKind::None,
        size: 0.0,
    };
}

/// A corner relief placed: where it is and what it takes out.
///
/// In the frame of the corner, `c(u, v) = corner + u e1 + v e2`, with `e1` along the edge that
/// starts at the corner (flange `start_flange` is on it) and `e2` along the edge that ends there
/// (flange `end_flange`): the plate is the quarter `u, v >= 0`. With the seam `g` (0 for a closed
/// corner) and the size `a` the relief takes out `[0, a] x [0, a]` of the plate (a quarter circle of
/// radius `a` when round), `[g/2, a]` along each flange's edge by `[0, a]` across its blank.
#[derive(Debug, Clone, PartialEq)]
pub struct CornerReliefCut {
    pub corner: i64,
    pub kind: CornerReliefKind,
    pub size: f64,
    /// The base point at the corner, and its index.
    pub at: P2,
    pub point: usize,
    pub e1: P2,
    pub e2: P2,
    /// Half the seam of the corner.
    pub half_gap: f64,
    /// The flange whose edge starts at the corner, and the part of its edge the relief takes
    /// (distances from the edge's start).
    pub start_flange: i64,
    pub start_s: [f64; 2],
    /// The flange whose edge ends at the corner, and the part of its edge the relief takes.
    pub end_flange: i64,
    pub end_s: [f64; 2],
    /// The way the outline goes round the relief, from the end flange's side to the start
    /// flange's side, in the base's coordinates.
    pub path: Vec<P2>,
    /// The relief as a closed polygon (the part in the plate and the parts in the two blanks).
    pub polygon: Vec<P2>,
    /// The area it takes out of the flat blank: the polygon's area (a round relief's quarter
    /// circle is drawn with [`CORNER_ARC_SEGMENTS`] straight pieces).
    pub area: f64,
    /// The part in the plate on its own, as a convex polygon.
    pub plate_polygon: Vec<P2>,
}

impl CornerReliefCut {
    /// A point in the frame of the corner.
    pub fn c(&self, u: f64, v: f64) -> P2 {
        [
            self.at[0] + u * self.e1[0] + v * self.e2[0],
            self.at[1] + u * self.e1[1] + v * self.e2[1],
        ]
    }
}

impl Tree {
    /// Add a corner (see [`Corner`]) with a relief cut at the corner point. The tree is left alone
    /// when either is refused.
    pub fn add_corner_with_relief(
        &mut self,
        c: Corner,
        relief: CornerRelief,
    ) -> Result<(), SheetError> {
        let id = c.id;
        self.add_corner(c)?;
        if relief.kind == CornerReliefKind::None {
            return Ok(());
        }
        if !relief.size.is_finite() || relief.size <= 0.0 {
            self.corners.pop();
            return fail(format!(
                "a corner relief needs a size above 0, got {}",
                relief.size
            ));
        }
        self.corner_reliefs.push((id, relief));
        if let Err(e) = self.layout() {
            self.corner_reliefs.pop();
            self.corners.pop();
            return Err(e);
        }
        Ok(())
    }

    /// The corner reliefs placed (see [`CornerReliefCut`]), with their checks: the relief is wider
    /// than half the seam, shorter than both flat blanks and the flanges' part of their edges, and
    /// its part in the plate lies in the plate.
    pub(crate) fn place_corner_reliefs(
        &self,
        layout: &Layout,
    ) -> Result<Vec<CornerReliefCut>, SheetError> {
        let n = self.base.points.len();
        let base = geom::ccw(&self.base.points);
        let mut out = Vec::new();
        for (cid, rel) in &self.corner_reliefs {
            if rel.kind == CornerReliefKind::None {
                continue;
            }
            let Some(c) = self.corners.iter().find(|c| c.id == *cid) else {
                return fail(format!(
                    "the corner {cid} of a corner relief does not exist"
                ));
            };
            if c.kind == CornerKind::Overlap {
                return fail(
                    "an overlapping corner has no corner relief: the bends leave a square hole under the legs already",
                );
            }
            let find = |id: i64| {
                layout
                    .placed
                    .iter()
                    .find(|p| p.id == id)
                    .ok_or_else(|| SheetError(format!("the flange {id} is not placed")))
            };
            let (p1, p2) = (find(c.flange1)?, find(c.flange2)?);
            // the start flange is on the edge that starts at the corner
            let (start, end) = if p1.edge == (p2.edge + 1) % n {
                (p1, p2)
            } else if p2.edge == (p1.edge + 1) % n {
                (p2, p1)
            } else {
                return fail("the flanges of a corner relief are not on neighbouring edges");
            };
            let point = start.edge;
            let at = self.base.points[point];
            let (_, d1, _, _) = edge_geometry(&self.base, start.edge)?;
            let (_, d2, end_len, _) = edge_geometry(&self.base, end.edge)?;
            let e1 = d1;
            let e2 = [-d2[0], -d2[1]];
            let a = rel.size;
            let g = c.gap / 2.0;
            if a <= g + 1e-9 {
                return fail(format!(
                    "the corner relief ({a}) must be bigger than half the seam ({g}): it would cut nothing out of the flanges"
                ));
            }
            for p in [start, end] {
                let h = p.allowance + p.length;
                if a >= h - 1e-9 {
                    return fail(format!(
                        "the corner relief ({a}) must be shorter than the flat blank of flange {} ({h:.3}: bend zone {:.3} + leg {:.3})",
                        p.id, p.allowance, p.length
                    ));
                }
            }
            if a > start.s_range[1] + 1e-9 {
                return fail(format!(
                    "the corner relief ({a}) is longer than flange {} along its edge ({:.3})",
                    start.id, start.s_range[1]
                ));
            }
            if end_len - a < end.s_range[0] - 1e-9 {
                return fail(format!(
                    "the corner relief ({a}) is longer than flange {} along its edge ({:.3})",
                    end.id,
                    end_len - end.s_range[0]
                ));
            }
            let mut cut = CornerReliefCut {
                corner: *cid,
                kind: rel.kind,
                size: a,
                at,
                point,
                e1,
                e2,
                half_gap: g,
                start_flange: start.id,
                start_s: [start.s_range[0], a],
                end_flange: end.id,
                end_s: [end_len - a, end.s_range[1]],
                path: Vec::new(),
                polygon: Vec::new(),
                area: 0.0,
                plate_polygon: Vec::new(),
            };
            let square = vec![cut.c(0.0, 0.0), cut.c(a, 0.0), cut.c(a, a), cut.c(0.0, a)];
            // the plate's part must be in the plate (this also asks for a corner that points out)
            let in_plate = geom::overlap_area(&base, &square);
            if in_plate < a * a * (1.0 - 1e-9) {
                return fail(format!(
                    "the corner relief does not fit in the plate: {a} by {a} mm at the corner, and only {in_plate:.3} mm2 of it is plate"
                ));
            }
            let mut plate_part: Vec<P2> = vec![cut.c(0.0, a)];
            if rel.kind == CornerReliefKind::Round {
                for k in 1..CORNER_ARC_SEGMENTS {
                    let th =
                        std::f64::consts::FRAC_PI_2 * (1.0 - k as f64 / CORNER_ARC_SEGMENTS as f64);
                    plate_part.push(cut.c(a * th.cos(), a * th.sin()));
                }
            } else {
                plate_part.push(cut.c(a, a));
            }
            plate_part.push(cut.c(a, 0.0));
            let mut path = vec![cut.c(-a, g), cut.c(-a, a)];
            path.extend(plate_part.iter().copied());
            path.push(cut.c(a, -a));
            path.push(cut.c(g, -a));
            let mut polygon = path.clone();
            polygon.push(cut.c(g, 0.0));
            if g > 0.0 {
                polygon.push(cut.c(0.0, 0.0));
            }
            polygon.push(cut.c(0.0, g));
            let polygon = geom::ccw(&geom::tidy(&polygon));
            let mut plate_polygon = plate_part;
            plate_polygon.push(cut.c(0.0, 0.0));
            cut.area = geom::signed_area(&polygon).abs();
            cut.plate_polygon = geom::ccw(&plate_polygon);
            cut.path = path;
            cut.polygon = polygon;
            out.push(cut);
        }
        Ok(out)
    }
}

// ------------------------------------------------------------------ cut-outs

/// A rectangular cut-out, given in the flat pattern of one flange: `s_start` and `width` along the
/// flange from its start side, `y_start` and `length` across from the start line of the bend
/// (negative: into the plate beside the flange; the bend zone and the leg follow, as in the flat
/// pattern). It is a hole through the sheet, so it runs across the fold when it covers the bend.
#[derive(Debug, Clone, PartialEq)]
pub struct Cutout {
    pub id: i64,
    pub flange: i64,
    pub s_start: f64,
    pub width: f64,
    pub y_start: f64,
    pub length: f64,
}

/// A cut-out placed: its corners in the flat pattern and its area.
#[derive(Debug, Clone, PartialEq)]
pub struct HoleCut {
    pub id: i64,
    pub flange: i64,
    /// Along the edge, from its start.
    pub s_range: [f64; 2],
    /// Across, from the start line of the bend of its flange.
    pub y_range: [f64; 2],
    /// Counter-clockwise, in the base's coordinates.
    pub polygon: Vec<P2>,
    pub area: f64,
}

impl Cutout {
    fn validate(&self) -> Result<(), SheetError> {
        for (what, v) in [
            ("start along the flange", self.s_start),
            ("width", self.width),
            ("start across the bend", self.y_start),
            ("length", self.length),
        ] {
            if !v.is_finite() {
                return fail(format!("the cut-out {what} is not a number"));
            }
        }
        if self.s_start < 0.0 {
            return fail(format!(
                "the cut-out must start at 0 or more along the flange, got {}",
                self.s_start
            ));
        }
        if self.width <= 0.0 || self.length <= 0.0 {
            return fail(format!(
                "the cut-out needs a width and a length above 0, got {} by {}",
                self.width, self.length
            ));
        }
        Ok(())
    }
}

impl Tree {
    /// Add a cut-out (see [`Cutout`]); refused when it is not wholly inside the flat blank of the
    /// sheet, or meets another cut-out.
    pub fn add_cutout(&mut self, c: Cutout) -> Result<(), SheetError> {
        c.validate()?;
        if self.cutouts.iter().any(|o| o.id == c.id) {
            return fail(format!("there is already a cut-out with id {}", c.id));
        }
        self.cutouts.push(c);
        if let Err(e) = self.layout() {
            self.cutouts.pop();
            return Err(e);
        }
        Ok(())
    }

    pub(crate) fn place_cutouts(&self, layout: &Layout) -> Result<Vec<HoleCut>, SheetError> {
        let base = geom::ccw(&self.base.points);
        let tol = 1e-7 * (1.0 + self.base.area().sqrt());
        let mut out: Vec<HoleCut> = Vec::new();
        for c in &self.cutouts {
            let Some(p) = layout.placed.iter().find(|p| p.id == c.flange) else {
                return fail(format!(
                    "the flange {} of cut-out {} does not exist",
                    c.flange, c.id
                ));
            };
            let sa = p.s_range[0] + c.s_start;
            let sb = sa + c.width;
            if sb > p.s_range[1] + 1e-9 {
                return fail(format!(
                    "the cut-out sticks out at the side: it takes {sa:.3} to {sb:.3} along the edge and the flange only {:.3} to {:.3}",
                    p.s_range[0], p.s_range[1]
                ));
            }
            let (ya, yb) = (c.y_start, c.y_start + c.length);
            let h = p.allowance + p.length;
            if yb > h + 1e-9 {
                return fail(format!(
                    "the cut-out runs past the end of the flange: it reaches {yb:.3} mm across the flat blank, which is {h:.3} mm long (bend zone {:.3} + leg {:.3})",
                    p.allowance, p.length
                ));
            }
            if p.parent.is_some() && ya < -1e-9 {
                return fail(
                    "a cut-out on a flange that sits on another flange stays inside its own blank: start at 0 or more",
                );
            }
            let polygon = geom::ccw(&[
                p.flat_point(sa, ya),
                p.flat_point(sb, ya),
                p.flat_point(sb, yb),
                p.flat_point(sa, yb),
            ]);
            let area = c.width * c.length;
            let mut covered = geom::overlap_area(&base, &polygon);
            for q in &layout.placed {
                covered += geom::overlap_area(&q.flat_rect(), &polygon);
            }
            for r in &layout.reliefs {
                covered -= geom::overlap_area(&r.polygon, &polygon);
            }
            for r in &layout.corner_reliefs {
                covered -= geom::overlap_area(&r.polygon, &polygon);
            }
            if covered < area - tol.max(1e-6) {
                return fail(format!(
                    "the cut-out is not wholly inside the flat blank: {:.3} of its {:.3} mm2 lies outside the plate and the flanges (a cut-out is a hole, not a notch in the edge)",
                    area - covered,
                    area
                ));
            }
            for o in &out {
                if geom::overlap_area(&o.polygon, &polygon) > tol.max(1e-6) {
                    return fail(format!(
                        "cut-out {} overlaps cut-out {}: move one of them",
                        c.id, o.id
                    ));
                }
            }
            out.push(HoleCut {
                id: c.id,
                flange: c.flange,
                s_range: [sa, sb],
                y_range: [ya, yb],
                polygon,
                area,
            });
        }
        Ok(out)
    }
}

// ------------------------------------------------------------------ forms

/// The stamped forms of the library. Their geometry is fixed (see the notes on each).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormKind {
    /// A round bump with walls at 45 degrees: `size` is the diameter where it leaves the sheet,
    /// `height` how far it rises above the top face. The same shape is pressed into the underside,
    /// so the sheet keeps its thickness and the volume does not change.
    Dimple,
    /// A raised ridge of `length` with walls at 45 degrees: `size` is its width at the foot,
    /// `height` its rise. Pressed through the sheet like a dimple.
    Bead,
    /// A tab of `size` (along the hinge) by `length` (across) cut out of the plate along three
    /// sides and bent up `angle` degrees about the fourth. `at` is the middle of the hinge.
    Louvre,
}

impl FormKind {
    pub fn name(self) -> &'static str {
        match self {
            FormKind::Dimple => "dimple",
            FormKind::Bead => "bead",
            FormKind::Louvre => "louvre",
        }
    }

    pub fn parse(text: &str) -> Option<FormKind> {
        match text.trim().to_ascii_lowercase().as_str() {
            "dimple" => Some(FormKind::Dimple),
            "bead" => Some(FormKind::Bead),
            "louvre" | "louver" => Some(FormKind::Louvre),
            _ => None,
        }
    }

    pub const ALL: [FormKind; 3] = [FormKind::Dimple, FormKind::Bead, FormKind::Louvre];
}

/// One stamped form on the top face of the base plate.
#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    pub id: i64,
    pub kind: FormKind,
    /// Where it is, in the base's coordinates: the centre of a dimple or bead, the middle of the
    /// hinge of a louvre.
    pub at: P2,
    /// Turns the form about `at`, in degrees from the +x direction (a bead's length runs along it;
    /// a louvre's tab runs 90 degrees from it).
    pub rotation: f64,
    pub size: f64,
    /// A bead's length or a louvre's tab length; unused for a dimple.
    pub length: f64,
    /// How far a dimple or bead rises; unused for a louvre.
    pub height: f64,
    /// A louvre's bend angle in degrees, above 0 and at most 90; unused for the others.
    pub angle: f64,
}

/// A mark the flat pattern gets for a form: a polyline (closed or not) with what it marks.
#[derive(Debug, Clone, PartialEq)]
pub struct FormMark {
    /// `outline` (where the tool stands) or `bend` (a louvre's hinge).
    pub role: &'static str,
    pub points: Vec<P2>,
    pub closed: bool,
}

/// A form placed: the outline it takes on the plate and its marks.
#[derive(Debug, Clone, PartialEq)]
pub struct FormPlaced {
    pub id: i64,
    pub kind: FormKind,
    pub footprint: Vec<P2>,
    pub marks: Vec<FormMark>,
}

impl Form {
    fn validate(&self, thickness: f64) -> Result<(), SheetError> {
        let nums = [
            self.at[0],
            self.at[1],
            self.rotation,
            self.size,
            self.length,
            self.height,
            self.angle,
        ];
        if nums.iter().any(|v| !v.is_finite()) {
            return fail("a number of the form is not a number");
        }
        if self.size <= 0.0 {
            return fail(format!("the form size must be above 0, got {}", self.size));
        }
        match self.kind {
            FormKind::Dimple => {
                if self.height <= 0.0 {
                    return fail(format!(
                        "a dimple needs a height above 0, got {}",
                        self.height
                    ));
                }
                if self.size <= 2.0 * self.height {
                    return fail(format!(
                        "a dimple with walls at 45 degrees and a height of {} needs a diameter above {}, got {}",
                        self.height,
                        2.0 * self.height,
                        self.size
                    ));
                }
            }
            FormKind::Bead => {
                if self.height <= 0.0 || self.length <= 0.0 {
                    return fail(format!(
                        "a bead needs a height and a length above 0, got {} and {}",
                        self.height, self.length
                    ));
                }
                if self.size <= 2.0 * self.height {
                    return fail(format!(
                        "a bead with walls at 45 degrees and a height of {} needs a width above {}, got {}",
                        self.height,
                        2.0 * self.height,
                        self.size
                    ));
                }
            }
            FormKind::Louvre => {
                if self.length <= 0.0 {
                    return fail(format!(
                        "a louvre needs a tab length above 0, got {}",
                        self.length
                    ));
                }
                if self.angle <= 0.0 || self.angle > 90.0 {
                    return fail(format!(
                        "a louvre bends its tab by an angle above 0 and at most 90 degrees, got {}",
                        self.angle
                    ));
                }
            }
        }
        if thickness <= 0.0 {
            return fail("the sheet has no thickness");
        }
        Ok(())
    }

    /// The point `(x, y)` of the form's own frame in the base's coordinates.
    pub fn to_base(&self, x: f64, y: f64) -> P2 {
        let (s, c) = self.rotation.to_radians().sin_cos();
        [self.at[0] + x * c - y * s, self.at[1] + x * s + y * c]
    }

    /// The footprint and the marks of the form.
    pub fn place(&self) -> FormPlaced {
        let rect = |x0: f64, x1: f64, y0: f64, y1: f64| -> Vec<P2> {
            vec![
                self.to_base(x0, y0),
                self.to_base(x1, y0),
                self.to_base(x1, y1),
                self.to_base(x0, y1),
            ]
        };
        let (footprint, marks) = match self.kind {
            FormKind::Dimple => {
                let foot = circle_polygon(self.at, self.size / 2.0);
                let top = circle_polygon(self.at, self.size / 2.0 - self.height);
                (
                    foot.clone(),
                    vec![
                        FormMark {
                            role: "outline",
                            points: foot,
                            closed: true,
                        },
                        FormMark {
                            role: "outline",
                            points: top,
                            closed: true,
                        },
                    ],
                )
            }
            FormKind::Bead => {
                let (l, w) = (self.length / 2.0, self.size / 2.0);
                let foot = rect(-l, l, -w, w);
                (
                    foot.clone(),
                    vec![FormMark {
                        role: "outline",
                        points: foot,
                        closed: true,
                    }],
                )
            }
            FormKind::Louvre => {
                let w = self.size / 2.0;
                let foot = rect(-w, w, 0.0, self.length);
                // the three cut sides, then the hinge
                let cut = vec![
                    self.to_base(-w, 0.0),
                    self.to_base(-w, self.length),
                    self.to_base(w, self.length),
                    self.to_base(w, 0.0),
                ];
                (
                    foot,
                    vec![
                        FormMark {
                            role: "outline",
                            points: cut,
                            closed: false,
                        },
                        FormMark {
                            role: "bend",
                            points: vec![self.to_base(-w, 0.0), self.to_base(w, 0.0)],
                            closed: false,
                        },
                    ],
                )
            }
        };
        FormPlaced {
            id: self.id,
            kind: self.kind,
            footprint,
            marks,
        }
    }
}

impl Tree {
    /// Add a stamped form (see [`Form`]); refused when it does not lie wholly on the plate, meets a
    /// flange, a relief or another form.
    pub fn add_form(&mut self, f: Form) -> Result<(), SheetError> {
        f.validate(self.def.thickness)?;
        if self.forms.iter().any(|o| o.id == f.id) {
            return fail(format!("there is already a form with id {}", f.id));
        }
        self.forms.push(f);
        if let Err(e) = self.layout() {
            self.forms.pop();
            return Err(e);
        }
        Ok(())
    }

    pub(crate) fn place_forms(&self, layout: &Layout) -> Result<Vec<FormPlaced>, SheetError> {
        let base = geom::ccw(&self.base.points);
        let tol = 1e-7 * (1.0 + self.base.area().sqrt());
        let mut out: Vec<FormPlaced> = Vec::new();
        for f in &self.forms {
            let placed = f.place();
            let foot = geom::ccw(&placed.footprint);
            let area = geom::signed_area(&foot).abs();
            let inside = geom::overlap_area(&base, &foot);
            if inside < area - tol.max(1e-6) {
                return fail(format!(
                    "the {} does not lie wholly on the plate: {:.3} of its {:.3} mm2 is outside the outline",
                    f.kind.name(),
                    area - inside,
                    area
                ));
            }
            for q in &layout.placed {
                if geom::overlap_area(&q.flat_rect(), &foot) > tol.max(1e-6) {
                    return fail(format!(
                        "the {} runs into the bend or the blank of flange {}: move it away from the edge",
                        f.kind.name(),
                        q.id
                    ));
                }
            }
            for r in &layout.reliefs {
                if geom::overlap_area(&r.polygon, &foot) > tol.max(1e-6) {
                    return fail(format!(
                        "the {} runs into the relief of flange {}: move it",
                        f.kind.name(),
                        r.flange
                    ));
                }
            }
            for o in &out {
                if geom::overlap_area(&geom::ccw(&o.footprint), &foot) > tol.max(1e-6) {
                    return fail(format!(
                        "the {} meets the {} {}: move one of them",
                        f.kind.name(),
                        o.kind.name(),
                        o.id
                    ));
                }
            }
            out.push(FormPlaced {
                footprint: foot,
                ..placed
            });
        }
        Ok(out)
    }
}
