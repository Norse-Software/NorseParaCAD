//! Where every flange is, folded and flat, and the flat pattern that comes out of it.

use crate::geom::{self, P2};
use crate::model::{Direction, EdgeSel, Flange, ReliefKind, SheetError, Tree, edge_geometry, fail};

/// The number of straight pieces a round relief's half-round bottom is drawn with.
pub const RELIEF_ARC_SEGMENTS: usize = 24;

type V3 = [f64; 3];

/// A place on the top surface of the sheet along a bend's start line or a flange's free edge: the
/// origin (at `s = 0` of the edge), the direction `u` along the edge for growing local x, `v` out
/// along the sheet and `w` out of the top face. Right-handed: `u x v = w`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub origin: V3,
    pub u: V3,
    pub v: V3,
    pub w: V3,
}

fn add(a: V3, b: V3, k: f64) -> V3 {
    [a[0] + k * b[0], a[1] + k * b[1], a[2] + k * b[2]]
}

fn mix(a: V3, ka: f64, b: V3, kb: f64) -> V3 {
    [
        ka * a[0] + kb * b[0],
        ka * a[1] + kb * b[1],
        ka * a[2] + kb * b[2],
    ]
}

/// One flange placed: its frames folded and its blank flat.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub id: i64,
    pub parent: Option<i64>,
    /// The base edge it is on, through its ancestors.
    pub edge: usize,
    /// The part of the edge it covers, as distances along the edge from its start.
    pub s_range: [f64; 2],
    /// The same as a range of the frame's local x (the frames run along `u`, which is the edge
    /// direction for a clockwise base and against it for a counter-clockwise one).
    pub x_range: [f64; 2],
    pub width: f64,
    pub length: f64,
    pub angle: f64,
    pub radius: f64,
    pub direction: Direction,
    pub allowance: f64,
    /// What corners took off the flange at its start and end side (a flange on the base).
    pub trim: [f64; 2],
    /// The way local x runs against the distance along the edge: 1, or -1.
    pub sigma: f64,
    /// At the start of the bend, on the top surface.
    pub start: Frame,
    /// At the end of the bend, where the leg starts.
    pub bend_end: Frame,
    /// At the free end of the leg.
    pub tip: Frame,
    /// The flat start line of the bend zone at `s = 0`, the direction `d` along the edge and the
    /// outward direction `n`, all in the flat pattern's plane.
    pub flat_o: P2,
    pub flat_d: P2,
    pub flat_n: P2,
}

impl Placed {
    /// A point of the flat blank of this flange: `s` along the edge from its start, `y` outward from
    /// the start line of the bend zone.
    pub fn flat_point(&self, s: f64, y: f64) -> P2 {
        [
            self.flat_o[0] + s * self.flat_d[0] + y * self.flat_n[0],
            self.flat_o[1] + s * self.flat_d[1] + y * self.flat_n[1],
        ]
    }

    /// The blank of the flange, bend zone and leg, as a rectangle running the way the base's
    /// outline does.
    pub fn flat_rect(&self) -> Vec<P2> {
        let h = self.allowance + self.length;
        let [s0, s1] = self.s_range;
        vec![
            self.flat_point(s0, 0.0),
            self.flat_point(s0, h),
            self.flat_point(s1, h),
            self.flat_point(s1, 0.0),
        ]
    }
}

/// One relief notch cut out of the plate beside the end of a flange's bend.
#[derive(Debug, Clone, PartialEq)]
pub struct ReliefCut {
    pub flange: i64,
    /// At the start side of the flange (lower distance along the edge), else at its end side.
    pub at_start: bool,
    pub kind: ReliefKind,
    pub edge: usize,
    /// Along the edge, from its start: the notch covers this range.
    pub s_range: [f64; 2],
    /// How deep it goes into the plate from the bend's start line.
    pub depth: f64,
    /// The way the outline of the flat pattern goes round the notch, from its lower-s top corner
    /// to the higher-s one (both on the edge). In the base's coordinates.
    pub path: Vec<P2>,
    /// The notch as a closed polygon.
    pub polygon: Vec<P2>,
    /// Its area.
    pub area: f64,
}

/// Every flange placed, in the order of the tree.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub placed: Vec<Placed>,
    /// The relief notches of the flanges that have one.
    pub reliefs: Vec<ReliefCut>,
    /// The cut-outs, placed in the flat pattern.
    pub holes: Vec<crate::HoleCut>,
    /// The stamped forms, placed on the plate.
    pub forms: Vec<crate::FormPlaced>,
    /// The reliefs cut at corners where two flanges meet.
    pub corner_reliefs: Vec<crate::CornerReliefCut>,
    /// The tabs overlapping corners add to the legs of their flanges.
    pub corner_tabs: Vec<crate::CornerTab>,
}

/// A bend as a line in the flat pattern.
#[derive(Debug, Clone, PartialEq)]
pub struct BendLine {
    /// 1, 2, ... in the order the flanges were added.
    pub bend: usize,
    /// The id the flange was given.
    pub flange: i64,
    pub from: P2,
    pub to: P2,
    pub angle: f64,
    pub direction: Direction,
    pub radius: f64,
    pub allowance: f64,
    /// The length of the bend line: the flange's width.
    pub length: f64,
}

/// The flat blank.
#[derive(Debug, Clone, PartialEq)]
pub struct FlatPattern {
    /// The outline, counter-clockwise, as one closed polygon (the last point is not repeated).
    pub outline: Vec<P2>,
    /// The base polygon and the blank rectangle of each flange, in the order of the tree.
    pub pieces: Vec<Vec<P2>>,
    pub bends: Vec<BendLine>,
    /// The relief notches, as closed polygons (already cut out of `outline`).
    pub cutouts: Vec<Vec<P2>>,
    /// The cut-outs: holes inside the outline (their area is already taken off `area`).
    pub holes: Vec<crate::HoleCut>,
    /// The marks of the stamped forms.
    pub marks: Vec<(i64, crate::FormKind, Vec<crate::FormMark>)>,
    pub min: P2,
    pub max: P2,
    /// The sum of the areas of the pieces, less the relief notches.
    pub area: f64,
}

impl FlatPattern {
    pub fn width(&self) -> f64 {
        self.max[0] - self.min[0]
    }

    pub fn height(&self) -> f64 {
        self.max[1] - self.min[1]
    }
}

impl Tree {
    /// Work out where each flange is.
    pub fn layout(&self) -> Result<Layout, SheetError> {
        let t = self.def.thickness;
        let mut placed: Vec<Placed> = Vec::new();
        for f in &self.flanges {
            let p = self.place(f, &placed, t)?;
            placed.push(p);
        }
        let mut layout = Layout {
            placed,
            reliefs: Vec::new(),
            holes: Vec::new(),
            forms: Vec::new(),
            corner_reliefs: Vec::new(),
            corner_tabs: Vec::new(),
        };
        layout.reliefs = self.relief_cuts(&layout)?;
        layout.check_overlaps(self)?;
        layout.corner_reliefs = self.place_corner_reliefs(&layout)?;
        layout.corner_tabs = self.place_corner_tabs(&layout)?;
        layout.holes = self.place_cutouts(&layout)?;
        let cuts = self.place_sheet_cuts(&layout)?;
        layout.holes.extend(cuts);
        layout.forms = self.place_forms(&layout)?;
        Ok(layout)
    }

    /// The relief notches of the flanges that have one: at the start side of the flange if the
    /// plate goes on there (the flange does not begin at the corner), and at its end side if the
    /// plate goes on there. A notch is at most `width` wide, and ends at the corner when less
    /// than that is left of the edge.
    fn relief_cuts(&self, layout: &Layout) -> Result<Vec<ReliefCut>, SheetError> {
        let mut cuts = Vec::new();
        for p in &layout.placed {
            let Some((_, rel)) = self.reliefs.iter().find(|(id, _)| *id == p.id) else {
                continue;
            };
            if rel.kind == ReliefKind::None {
                continue;
            }
            rel.validate()?;
            if p.parent.is_some() {
                return fail("a relief goes with a flange on the base");
            }
            let len = edge_geometry(&self.base, p.edge)?.2;
            let [s0, s1] = p.s_range;
            let mut sides: Vec<(bool, f64, f64)> = Vec::new();
            // a corner's gap is not a place for a relief: the plate there is its own
            if s0 - p.trim[0] > 1e-9 {
                let left = (s0 - rel.width).max(0.0);
                sides.push((true, left, s0 - left));
            }
            if s1 + p.trim[1] < len - 1e-9 {
                let right = (s1 + rel.width).min(len);
                sides.push((false, s1, right - s1));
            }
            for (at_start, left, wa) in sides {
                let local = notch_path(left, wa, rel.depth, rel.kind == ReliefKind::Round);
                let path: Vec<P2> = local.iter().map(|&(s, y)| p.flat_point(s, y)).collect();
                let area = geom::signed_area(&path).abs();
                cuts.push(ReliefCut {
                    flange: p.id,
                    at_start,
                    kind: rel.kind,
                    edge: p.edge,
                    s_range: [left, left + wa],
                    depth: rel.depth,
                    polygon: path.clone(),
                    path,
                    area,
                });
            }
        }
        Ok(cuts)
    }

    fn place(&self, f: &Flange, placed: &[Placed], t: f64) -> Result<Placed, SheetError> {
        f.validate(&self.def)?;
        let r = f.radius.unwrap_or(self.def.radius);
        // where it sits: the parent's free end, or an edge of the base
        let (edge, range, start, flat_o, flat_d, flat_n) = match f.parent {
            Some(pid) => {
                let Some(p) = placed.iter().find(|p| p.id == pid) else {
                    return fail(format!("the parent flange {pid} does not exist"));
                };
                let h = p.allowance + p.length;
                let o = [p.flat_o[0] + h * p.flat_n[0], p.flat_o[1] + h * p.flat_n[1]];
                (p.edge, p.s_range, p.tip, o, p.flat_d, p.flat_n)
            }
            None => {
                let sel = f.edge.unwrap_or(EdgeSel::Index(0));
                let i = self.resolve_edge(sel)?;
                let (a, d, len, n) = edge_geometry(&self.base, i)?;
                let top = self.base.z0 + t;
                // u = n x z, so that (u, n, z) is right-handed
                let u = [n[1], -n[0], 0.0];
                let frame = Frame {
                    origin: [a[0], a[1], top],
                    u,
                    v: [n[0], n[1], 0.0],
                    w: [0.0, 0.0, 1.0],
                };
                (i, [0.0, len], frame, a, d, n)
            }
        };
        let [lo, hi] = range;
        let mut s0 = lo + f.offset;
        let mut s1 = match f.width {
            Some(w) => s0 + w,
            None => hi,
        };
        if s0 >= hi - 1e-9 || s1 > hi + 1e-9 || s1 <= s0 + 1e-12 {
            return fail(format!(
                "the flange is wider than its edge: it takes {s0:.3} to {s1:.3} along an edge that ends at {hi:.3}"
            ));
        }
        // corners with a seam cut the flange back at the corner side
        let mut trim = [0.0, 0.0];
        if f.parent.is_none() {
            trim = self.corner_trim(f, edge, hi, s0, s1)?;
            s0 += trim[0];
            s1 -= trim[1];
            if s1 <= s0 + 1e-9 {
                return fail(format!(
                    "the corner gap leaves nothing of flange {}: it is only {:.3} wide",
                    f.id,
                    s1 + trim[1] - (s0 - trim[0])
                ));
            }
        }
        // x = d . u times s
        let sigma = (flat_d[0] * start.u[0] + flat_d[1] * start.u[1]).signum();
        let x_range = if sigma > 0.0 { [s0, s1] } else { [-s1, -s0] };

        let th = f.angle.to_radians();
        let (sn, cs) = th.sin_cos();
        let allowance = self.allowance_of(f.angle, r);
        // the bend turns the frame about its u axis
        let (bend_end, tip) = match f.direction {
            Direction::Up => {
                let o = mix(
                    add(start.origin, start.v, r * sn),
                    1.0,
                    start.w,
                    r * (1.0 - cs),
                );
                let v = mix(start.v, cs, start.w, sn);
                let w = mix(start.v, -sn, start.w, cs);
                let e = Frame {
                    origin: o,
                    u: start.u,
                    v,
                    w,
                };
                let tipf = Frame {
                    origin: add(o, v, f.length),
                    ..e
                };
                (e, tipf)
            }
            Direction::Down => {
                let ro = t + r;
                let o = mix(
                    add(start.origin, start.v, ro * sn),
                    1.0,
                    start.w,
                    -ro * (1.0 - cs),
                );
                let v = mix(start.v, cs, start.w, -sn);
                let w = mix(start.v, sn, start.w, cs);
                let e = Frame {
                    origin: o,
                    u: start.u,
                    v,
                    w,
                };
                let tipf = Frame {
                    origin: add(o, v, f.length),
                    ..e
                };
                (e, tipf)
            }
        };
        Ok(Placed {
            id: f.id,
            parent: f.parent,
            edge,
            s_range: [s0, s1],
            x_range,
            width: s1 - s0,
            length: f.length,
            angle: f.angle,
            radius: r,
            direction: f.direction,
            allowance,
            trim,
            sigma,
            start,
            bend_end,
            tip,
            flat_o,
            flat_d,
            flat_n,
        })
    }
}

/// The path round a relief notch, as (distance along the edge, y) with y below 0 into the plate:
/// from `(left, 0)` to `(left + width, 0)`. A round notch is a slot of that width whose bottom is
/// a half circle drawn with [`RELIEF_ARC_SEGMENTS`] straight pieces.
fn notch_path(left: f64, width: f64, depth: f64, round: bool) -> Vec<(f64, f64)> {
    let right = left + width;
    if !round {
        return vec![(left, 0.0), (left, -depth), (right, -depth), (right, 0.0)];
    }
    let rho = width / 2.0;
    let cy = -(depth - rho);
    let mut v = vec![(left, 0.0)];
    for k in 0..=RELIEF_ARC_SEGMENTS {
        let th =
            std::f64::consts::PI + std::f64::consts::PI * k as f64 / RELIEF_ARC_SEGMENTS as f64;
        let x = if k == RELIEF_ARC_SEGMENTS {
            right
        } else {
            left + rho + rho * th.cos()
        };
        v.push((x, cy + rho * th.sin()));
    }
    v.push((right, 0.0));
    v
}

impl Layout {
    /// A relief must lie in the plate (so it cannot run into a flange's blank, which the check
    /// of the blanks against the plate rules out), clear of the other reliefs, and clear of the
    /// flanges beside it on the edge.
    fn check_reliefs(&self, tree: &Tree) -> Result<(), SheetError> {
        let base = geom::ccw(&tree.base.points);
        let tol = 1e-7 * (1.0 + tree.base.area().sqrt());
        let boxes: Vec<Vec<P2>> = self
            .reliefs
            .iter()
            .map(|c| {
                let Some(p) = self.placed.iter().find(|p| p.id == c.flange) else {
                    return Vec::new();
                };
                let [a, b] = c.s_range;
                geom::ccw(&[
                    p.flat_point(a, 0.0),
                    p.flat_point(a, -c.depth),
                    p.flat_point(b, -c.depth),
                    p.flat_point(b, 0.0),
                ])
            })
            .collect();
        for (i, c) in self.reliefs.iter().enumerate() {
            let want = (c.s_range[1] - c.s_range[0]) * c.depth;
            if geom::overlap_area(&base, &boxes[i]) < want - tol {
                return fail(format!(
                    "the relief of flange {} does not fit in the plate: it needs {:.3} mm of plate beside the flange and only part of it is there",
                    c.flange, c.depth
                ));
            }
            for p in &self.placed {
                if p.parent.is_none()
                    && p.id != c.flange
                    && p.edge == c.edge
                    && p.s_range[0] < c.s_range[1] - 1e-9
                    && p.s_range[1] > c.s_range[0] + 1e-9
                {
                    return fail(format!(
                        "the relief of flange {} would run under flange {}: leave a gap of at least the relief width between the flanges, or use no relief",
                        c.flange, p.id
                    ));
                }
            }
            for (k, other) in boxes.iter().enumerate().take(i) {
                if geom::overlap_area(other, &boxes[i]) > tol {
                    return fail(format!(
                        "the relief of flange {} overlaps the relief of flange {}: leave a gap of at least the relief width between the flanges",
                        c.flange, self.reliefs[k].flange
                    ));
                }
            }
        }
        Ok(())
    }

    /// The flange blanks must not run into one another or into the base.
    fn check_overlaps(&self, tree: &Tree) -> Result<(), SheetError> {
        self.check_reliefs(tree)?;
        let base = geom::ccw(&tree.base.points);
        let rects: Vec<Vec<P2>> = self.placed.iter().map(Placed::flat_rect).collect();
        let tol = 1e-7 * (1.0 + tree.base.area().sqrt());
        for (i, a) in rects.iter().enumerate() {
            let id = self.placed[i].id;
            if geom::overlap_area(&base, a) > tol {
                return fail(format!(
                    "the flange is longer than possible: the blank of flange {id} would run into the base in the flat pattern"
                ));
            }
            for (j, b) in rects.iter().enumerate().take(i) {
                if geom::overlap_area(b, a) > tol {
                    return fail(format!(
                        "the flange is longer than possible: the blank of flange {id} would overlap the blank of flange {} in the flat pattern (corner relief is not made)",
                        self.placed[j].id
                    ));
                }
            }
        }
        Ok(())
    }

    fn children(&self, parent: Option<i64>, edge: usize) -> Vec<&Placed> {
        let mut v: Vec<&Placed> = self
            .placed
            .iter()
            .filter(|p| p.parent == parent && (parent.is_some() || p.edge == edge))
            .collect();
        v.sort_by(|a, b| a.s_range[0].total_cmp(&b.s_range[0]));
        v
    }

    /// The path the outline takes round a flange and what hangs on its free end, from its start
    /// side to its end side.
    fn detour(&self, p: &Placed, out: &mut Vec<P2>) {
        let h = p.allowance + p.length;
        let [s0, s1] = p.s_range;
        for c in self
            .reliefs
            .iter()
            .filter(|c| c.flange == p.id && c.at_start)
        {
            out.extend(c.path.iter().copied());
        }
        out.push(p.flat_point(s0, 0.0));
        out.push(p.flat_point(s0, h));
        // what is on the free end runs along it from the start side
        for c in self.children(Some(p.id), p.edge) {
            self.detour(c, out);
        }
        out.push(p.flat_point(s1, h));
        out.push(p.flat_point(s1, 0.0));
        for c in self
            .reliefs
            .iter()
            .filter(|c| c.flange == p.id && !c.at_start)
        {
            out.extend(c.path.iter().copied());
        }
    }
}

impl Tree {
    /// The flat pattern: outline, bend lines, size and area.
    pub fn flat_pattern(&self) -> Result<FlatPattern, SheetError> {
        let layout = self.layout()?;
        let n = self.base.points.len();
        let mut path: Vec<P2> = Vec::new();
        let mut at_point: Vec<usize> = Vec::with_capacity(n);
        for (i, &corner) in self.base.points.iter().enumerate() {
            at_point.push(path.len());
            path.push(corner);
            for c in layout.children(None, i) {
                layout.detour(c, &mut path);
            }
        }
        let path = with_corner_reliefs(&path, &at_point, &layout.corner_reliefs)?;
        let path = crate::corner_overlap::with_corner_tabs(&path, &layout)?;
        let outline = geom::ccw(&geom::tidy(&path));

        let mut pieces = vec![self.base.points.clone()];
        let mut area = self.base.area();
        let mut bends = Vec::new();
        for (k, p) in layout.placed.iter().enumerate() {
            let rect = p.flat_rect();
            area += geom::signed_area(&rect).abs();
            pieces.push(rect);
            let mid = p.allowance / 2.0;
            bends.push(BendLine {
                bend: k + 1,
                flange: p.id,
                from: p.flat_point(p.s_range[0], mid),
                to: p.flat_point(p.s_range[1], mid),
                angle: p.angle,
                direction: p.direction,
                radius: p.radius,
                allowance: p.allowance,
                length: p.width,
            });
        }
        area -= layout.reliefs.iter().map(|c| c.area).sum::<f64>();
        area -= layout.holes.iter().map(|h| h.area).sum::<f64>();
        area -= layout.corner_reliefs.iter().map(|c| c.area).sum::<f64>();
        area += layout.corner_tabs.iter().map(|c| c.area).sum::<f64>();
        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        for q in &outline {
            for k in 0..2 {
                min[k] = min[k].min(q[k]);
                max[k] = max[k].max(q[k]);
            }
        }
        Ok(FlatPattern {
            outline,
            pieces,
            bends,
            cutouts: layout
                .reliefs
                .iter()
                .map(|c| c.polygon.clone())
                .chain(layout.corner_reliefs.iter().map(|c| c.polygon.clone()))
                .collect(),
            holes: layout.holes.clone(),
            marks: layout
                .forms
                .iter()
                .map(|f| (f.id, f.kind, f.marks.clone()))
                .collect(),
            min,
            max,
            area,
        })
    }
}

/// The outline with the corner reliefs cut into it: at each corner with a relief, the run
/// "end of the flange before the corner, the corner point, start of the flange after it" is
/// replaced by the way round the relief. `at_point[i]` is where base point `i` is in `path`.
fn with_corner_reliefs(
    path: &[P2],
    at_point: &[usize],
    cuts: &[crate::CornerReliefCut],
) -> Result<Vec<P2>, SheetError> {
    if cuts.is_empty() {
        return Ok(path.to_vec());
    }
    let m = path.len();
    let mut skip = vec![false; m];
    let mut insert: Vec<Option<&crate::CornerReliefCut>> = vec![None; m];
    for c in cuts {
        let k = at_point[c.point];
        let (before, after) = ((k + m - 1) % m, (k + 1) % m);
        let near = |p: P2, q: P2| geom::dist(p, q) <= 1e-7 * (1.0 + q[0].abs() + q[1].abs());
        if !near(path[before], c.c(0.0, c.half_gap)) || !near(path[after], c.c(c.half_gap, 0.0)) {
            return fail(
                "the outline does not run round the corner of a corner relief as expected: both flanges must reach the corner",
            );
        }
        skip[before] = true;
        skip[after] = true;
        insert[k] = Some(c);
    }
    let mut out = Vec::with_capacity(m + 32);
    for k in 0..m {
        if let Some(c) = insert[k] {
            out.extend(c.path.iter().copied());
        } else if !skip[k] {
            out.push(path[k]);
        }
    }
    Ok(out)
}
