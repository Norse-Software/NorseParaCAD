//! The definition, the base and the flanges, and the checks that come with them.

use std::fmt;

use crate::geom::{self, P2};

/// What a sheet-metal part's wrong inputs say. The text is meant for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetError(pub String);

impl fmt::Display for SheetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SheetError {}

pub(crate) fn fail<T>(text: impl Into<String>) -> Result<T, SheetError> {
    Err(SheetError(text.into()))
}

/// The sheet: thickness, default bend radius, K-factor and material.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetDef {
    pub thickness: f64,
    /// The inner radius of a bend that does not name its own.
    pub radius: f64,
    /// Where the neutral line lies in the thickness, as a fraction from the inner surface: 0 to 0.5.
    pub k_factor: f64,
    pub material: String,
}

impl SheetDef {
    pub fn validate(&self) -> Result<(), SheetError> {
        if !self.thickness.is_finite() || self.thickness <= 0.0 {
            return fail(format!("thickness must be above 0, got {}", self.thickness));
        }
        if !self.radius.is_finite() || self.radius < 0.0 {
            return fail(format!(
                "bend radius must not be negative, got {}",
                self.radius
            ));
        }
        if !self.k_factor.is_finite() || !(0.0..=0.5).contains(&self.k_factor) {
            return fail(format!(
                "K-factor must be from 0 to 0.5, got {}",
                self.k_factor
            ));
        }
        Ok(())
    }
}

/// The length of the neutral line of a bend: `angle * (radius + k * thickness)`, the angle in degrees.
pub fn bend_allowance(angle_deg: f64, radius: f64, k_factor: f64, thickness: f64) -> f64 {
    angle_deg.to_radians() * (radius + k_factor * thickness)
}

/// One row of a bend deduction table: for a sheet of this thickness bent this angle on this inner
/// radius, the bend deduction `BD = 2 (r + t) tan(angle / 2) - BA` the press brake's table gives.
/// The bend allowance of a bend that has a row is `2 (r + t) tan(angle / 2) - BD`, whatever the
/// K-factor says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BendDeduction {
    pub thickness: f64,
    pub radius: f64,
    /// Degrees, above 0 and below 180.
    pub angle: f64,
    /// mm; may be negative for a very wide bend, but the allowance it gives must stay above 0.
    pub deduction: f64,
}

impl BendDeduction {
    /// Whether the row says something sensible.
    pub fn validate(&self) -> Result<(), SheetError> {
        if !(self.thickness.is_finite() && self.thickness > 0.0) {
            return fail(format!(
                "a deduction row needs a thickness above 0, got {}",
                self.thickness
            ));
        }
        if !(self.radius.is_finite() && self.radius >= 0.0) {
            return fail(format!(
                "a deduction row needs a radius of 0 or more, got {}",
                self.radius
            ));
        }
        if !(self.angle.is_finite() && self.angle > 0.0 && self.angle < 180.0) {
            return fail(format!(
                "a deduction row needs an angle above 0 and below 180 degrees, got {}",
                self.angle
            ));
        }
        if !self.deduction.is_finite() {
            return fail("a deduction row needs a number for the deduction");
        }
        if self.allowance() <= 0.0 {
            return fail(format!(
                "a deduction of {} mm leaves no bend allowance: it must be below {:.4} mm",
                self.deduction,
                self.setback_sum()
            ));
        }
        Ok(())
    }

    /// Twice the outside setback: the two legs measured to the virtual sharp.
    pub fn setback_sum(&self) -> f64 {
        2.0 * (self.radius + self.thickness) * (self.angle.to_radians() / 2.0).tan()
    }

    /// The bend allowance the row gives.
    pub fn allowance(&self) -> f64 {
        self.setback_sum() - self.deduction
    }

    fn matches(&self, angle: f64, radius: f64, thickness: f64) -> bool {
        (self.thickness - thickness).abs() < 1e-6
            && (self.radius - radius).abs() < 1e-6
            && (self.angle - angle).abs() < 1e-6
    }
}

/// Which way a flange bends from the sheet: towards the top face (up) or the bottom face (down).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
}

impl Direction {
    pub fn name(self) -> &'static str {
        match self {
            Direction::Up => "up",
            Direction::Down => "down",
        }
    }

    pub fn parse(text: &str) -> Option<Direction> {
        match text.trim().to_ascii_lowercase().as_str() {
            "up" => Some(Direction::Up),
            "down" => Some(Direction::Down),
            _ => None,
        }
    }
}

/// The plate: a simple closed polygon in the XY plane, on height `z0`.
#[derive(Debug, Clone, PartialEq)]
pub struct Base {
    /// The corners, in either direction round. Edge `i` runs from point `i` to point `i + 1`.
    pub points: Vec<P2>,
    /// The height of the underside.
    pub z0: f64,
}

impl Base {
    pub fn validate(&self) -> Result<(), SheetError> {
        let n = self.points.len();
        if n < 3 {
            return fail(format!("the base needs at least 3 corners, got {n}"));
        }
        if self.points.iter().flatten().any(|c| !c.is_finite()) || !self.z0.is_finite() {
            return fail("the base has a corner that is not a number");
        }
        for i in 0..n {
            if geom::dist(self.points[i], self.points[(i + 1) % n]) < 1e-9 {
                return fail(format!("the base has a zero-length edge at corner {i}"));
            }
        }
        if geom::signed_area(&self.points).abs() < 1e-9 {
            return fail("the base has no area");
        }
        if geom::self_intersects(&self.points) {
            return fail("the base outline crosses itself");
        }
        Ok(())
    }

    pub fn area(&self) -> f64 {
        geom::signed_area(&self.points).abs()
    }

    pub fn edge_count(&self) -> usize {
        self.points.len()
    }
}

/// An edge of the base as geometry: its start, the unit direction from start to end, the length and
/// the outward unit normal (in the plane).
pub fn edge_geometry(base: &Base, i: usize) -> Result<(P2, P2, f64, P2), SheetError> {
    let n = base.points.len();
    if i >= n {
        return fail(format!(
            "the base has {n} edges, numbered from 0: there is no edge {i}"
        ));
    }
    let (a, b) = (base.points[i], base.points[(i + 1) % n]);
    let len = geom::dist(a, b);
    let d = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
    let sign = if geom::signed_area(&base.points) >= 0.0 {
        1.0
    } else {
        -1.0
    };
    // the inside of a counter-clockwise polygon is on the left of its edges
    Ok((a, d, len, [sign * d[1], -sign * d[0]]))
}

/// How a flange on the base names its edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EdgeSel {
    /// The edge from corner `i` to corner `i + 1`.
    Index(usize),
    /// The edge nearest to this point (only x and y count).
    Near(P2),
}

/// One flange.
#[derive(Debug, Clone, PartialEq)]
pub struct Flange {
    /// A number the caller knows it by (the feature's id); unique in the tree.
    pub id: i64,
    /// The flange it is on, or none for a flange on the base.
    pub parent: Option<i64>,
    /// The base edge; needed for a flange on the base, left out for one on a flange (it is on the
    /// parent's free end).
    pub edge: Option<EdgeSel>,
    /// Along the edge, from its start side.
    pub offset: f64,
    /// Along the edge; none: the rest of the edge.
    pub width: Option<f64>,
    /// The straight leg after the bend.
    pub length: f64,
    /// The bend angle in degrees: above 0, at most 180.
    pub angle: f64,
    /// The inner radius of the bend; none: the sheet's.
    pub radius: Option<f64>,
    pub direction: Direction,
}

impl Flange {
    pub(crate) fn validate(&self, def: &SheetDef) -> Result<(), SheetError> {
        if !self.angle.is_finite() || self.angle <= 0.0 || self.angle > 180.0 {
            return fail(format!(
                "bend angle must be above 0 and at most 180 degrees, got {}",
                self.angle
            ));
        }
        let r = self.radius.unwrap_or(def.radius);
        if !r.is_finite() || r < 0.0 {
            return fail(format!("bend radius must not be negative, got {r}"));
        }
        if !self.length.is_finite() || self.length <= 0.0 {
            return fail(format!(
                "flange length must be above 0, got {}",
                self.length
            ));
        }
        if !self.offset.is_finite() || self.offset < 0.0 {
            return fail(format!(
                "flange offset must not be negative, got {}",
                self.offset
            ));
        }
        if let Some(w) = self.width
            && (!w.is_finite() || w <= 0.0)
        {
            return fail(format!("flange width must be above 0, got {w}"));
        }
        Ok(())
    }
}

/// The shape of a relief cut: none, a rectangle, or a slot with a round bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReliefKind {
    None,
    Rectangular,
    Round,
}

impl ReliefKind {
    pub fn name(self) -> &'static str {
        match self {
            ReliefKind::None => "none",
            ReliefKind::Rectangular => "rectangular",
            ReliefKind::Round => "round",
        }
    }

    pub fn parse(text: &str) -> Option<ReliefKind> {
        match text.trim().to_ascii_lowercase().as_str() {
            "none" | "" => Some(ReliefKind::None),
            "rectangular" => Some(ReliefKind::Rectangular),
            "round" => Some(ReliefKind::Round),
            _ => None,
        }
    }
}

/// A bend relief on a flange: at each end of its bend where the plate goes on beside the flange, a
/// notch `width` along the edge and `depth` into the plate (measured from the bend's start line)
/// is cut, so the plate does not tear where the bend stops. See [`crate::ReliefCut`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Relief {
    pub kind: ReliefKind,
    pub width: f64,
    pub depth: f64,
}

impl Relief {
    pub(crate) fn validate(&self) -> Result<(), SheetError> {
        if self.kind == ReliefKind::None {
            return Ok(());
        }
        if !self.width.is_finite() || self.width <= 0.0 {
            return fail(format!("relief width must be above 0, got {}", self.width));
        }
        if !self.depth.is_finite() || self.depth <= 0.0 {
            return fail(format!("relief depth must be above 0, got {}", self.depth));
        }
        if self.kind == ReliefKind::Round && self.depth < self.width / 2.0 {
            return fail(format!(
                "a round relief is a slot with a half-round bottom: its depth ({}) must be at least half its width ({})",
                self.depth,
                self.width / 2.0
            ));
        }
        Ok(())
    }
}

/// How a hem closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HemKind {
    /// The return leg lies against the sheet: a bend of 180 degrees.
    Closed,
    /// The return leg stands off the sheet by the gap angle: a bend of 180 degrees less the gap.
    Open,
}

impl HemKind {
    pub fn name(self) -> &'static str {
        match self {
            HemKind::Closed => "closed",
            HemKind::Open => "open",
        }
    }

    pub fn parse(text: &str) -> Option<HemKind> {
        match text.trim().to_ascii_lowercase().as_str() {
            "closed" => Some(HemKind::Closed),
            "open" => Some(HemKind::Open),
            _ => None,
        }
    }
}

/// A hem: the edge of the sheet folded back on itself. It is a flange whose bend is 180 degrees
/// (closed) or 180 degrees less the gap angle (open), with the return leg as its leg.
///
/// The flat pattern rule: the developed length of a hem is the return leg plus the bend allowance
/// of its bend, `(180 - gap) * (radius + K * thickness)` with the angle in radians (the gap is 0
/// for a closed hem). A closed hem with no radius given has radius 0, so that the return leg
/// lies against the sheet; an open hem with no radius given has the sheet's radius.
#[derive(Debug, Clone, PartialEq)]
pub struct Hem {
    /// The number the hem is known by (the feature's id).
    pub id: i64,
    pub edge: EdgeSel,
    pub offset: f64,
    pub width: Option<f64>,
    /// The straight return leg after the bend.
    pub length: f64,
    pub kind: HemKind,
    /// For an open hem: the angle between the return leg and the sheet, in degrees, above 0 and
    /// below 180. Must be 0 for a closed hem.
    pub gap_angle: f64,
    pub radius: Option<f64>,
    pub direction: Direction,
}

impl Hem {
    /// The bend angle of the hem in degrees.
    pub fn bend_angle(&self) -> f64 {
        180.0 - self.gap_angle
    }

    /// The flange that builds the hem.
    pub fn flange(&self) -> Result<Flange, SheetError> {
        if !self.gap_angle.is_finite() {
            return fail("the gap angle is not a number");
        }
        match self.kind {
            HemKind::Closed => {
                if self.gap_angle != 0.0 {
                    return fail(format!(
                        "a closed hem has no gap: leave the gap angle at 0 or make the hem open (got {})",
                        self.gap_angle
                    ));
                }
            }
            HemKind::Open => {
                if self.gap_angle <= 0.0 || self.gap_angle >= 180.0 {
                    return fail(format!(
                        "the gap angle of an open hem must be above 0 and below 180 degrees, got {}",
                        self.gap_angle
                    ));
                }
            }
        }
        Ok(Flange {
            id: self.id,
            parent: None,
            edge: Some(self.edge),
            offset: self.offset,
            width: self.width,
            length: self.length,
            angle: self.bend_angle(),
            radius: match (self.radius, self.kind) {
                (Some(r), _) => Some(r),
                (None, HemKind::Closed) => Some(0.0),
                (None, HemKind::Open) => None,
            },
            direction: self.direction,
        })
    }
}

/// The whole sheet-metal part: definition, base and flanges, parents before their children.
#[derive(Debug, Clone, PartialEq)]
pub struct Tree {
    pub def: SheetDef,
    pub base: Base,
    pub flanges: Vec<Flange>,
    /// The reliefs of the flanges that have one, by flange id.
    pub reliefs: Vec<(i64, Relief)>,
    /// The corners where two flanges meet, with their seam gap (see [`crate::Corner`]).
    pub corners: Vec<crate::Corner>,
    /// The reliefs cut at corners, by corner id (see [`crate::CornerRelief`]).
    pub corner_reliefs: Vec<(i64, crate::CornerRelief)>,
    /// The cut-outs through the plate, the bends and the legs (see [`crate::Cutout`]).
    pub cutouts: Vec<crate::Cutout>,
    /// The stamped forms: dimples, beads and louvres (see [`crate::Form`]).
    pub forms: Vec<crate::Form>,
    /// The bend deduction table: a bend with a row here gets its allowance from the row, not from
    /// the K-factor.
    pub deductions: Vec<BendDeduction>,
    /// The cuts through the sheet from drawn outlines (see [`crate::SheetCut`]).
    pub sheet_cuts: Vec<crate::SheetCut>,
}

impl Tree {
    /// The row of the deduction table for a bend of this angle and inner radius in this sheet.
    pub fn deduction_for(&self, angle: f64, radius: f64) -> Option<&BendDeduction> {
        self.deductions
            .iter()
            .find(|d| d.matches(angle, radius, self.def.thickness))
    }

    /// The bend allowance of a bend: from the deduction table when it has a row for it, otherwise
    /// from the K-factor.
    pub fn allowance_of(&self, angle: f64, radius: f64) -> f64 {
        match self.deduction_for(angle, radius) {
            Some(d) => d.allowance(),
            None => bend_allowance(angle, radius, self.def.k_factor, self.def.thickness),
        }
    }

    pub fn new(def: SheetDef, base: Base) -> Result<Tree, SheetError> {
        def.validate()?;
        base.validate()?;
        Ok(Tree {
            def,
            base,
            flanges: Vec::new(),
            reliefs: Vec::new(),
            corners: Vec::new(),
            corner_reliefs: Vec::new(),
            cutouts: Vec::new(),
            forms: Vec::new(),
            deductions: Vec::new(),
            sheet_cuts: Vec::new(),
        })
    }

    /// Add a flange with a bend relief at the ends of its bend. The relief goes with flanges on
    /// the base only; it is refused if it does not fit (see [`Tree::layout`]).
    pub fn add_flange_with_relief(&mut self, f: Flange, relief: Relief) -> Result<(), SheetError> {
        if relief.kind == ReliefKind::None {
            return self.add_flange(f);
        }
        relief.validate()?;
        if f.parent.is_some() {
            return fail(
                "a relief goes with a flange on the base: a flange on another flange has none",
            );
        }
        let id = f.id;
        self.reliefs.push((id, relief));
        if let Err(e) = self.add_flange(f) {
            self.reliefs.pop();
            return Err(e);
        }
        Ok(())
    }

    /// Add a hem (see [`Hem`]).
    pub fn add_hem(&mut self, h: &Hem) -> Result<(), SheetError> {
        self.add_flange(h.flange()?)
    }

    /// Add a flange after checking it: its own numbers, its edge or parent, that it fits on the
    /// edge, and that its blank does not run into the rest of the blank.
    pub fn add_flange(&mut self, mut f: Flange) -> Result<(), SheetError> {
        f.validate(&self.def)?;
        if self.flanges.iter().any(|o| o.id == f.id) {
            return fail(format!("there is already a flange with id {}", f.id));
        }
        match (f.parent, f.edge) {
            (None, None) => {
                return fail("a flange on the base needs its edge (an index or a point near it)");
            }
            (None, Some(sel)) => {
                // a point near an edge is settled now, so the flange keeps its edge
                f.edge = Some(EdgeSel::Index(self.resolve_edge(sel)?));
            }
            (Some(p), edge) => {
                if edge.is_some() {
                    return fail(
                        "a flange on another flange sits on its free end: leave the edge out",
                    );
                }
                if !self.flanges.iter().any(|o| o.id == p) {
                    return fail(format!("the parent flange {p} does not exist"));
                }
            }
        }
        self.flanges.push(f);
        if let Err(e) = self.layout() {
            self.flanges.pop();
            return Err(e);
        }
        Ok(())
    }

    /// Where an edge selection ends up: the index of a base edge.
    pub fn resolve_edge(&self, sel: EdgeSel) -> Result<usize, SheetError> {
        match sel {
            EdgeSel::Index(i) => {
                edge_geometry(&self.base, i)?;
                Ok(i)
            }
            EdgeSel::Near(p) => {
                let n = self.base.points.len();
                let mut near: Vec<(usize, f64)> = (0..n)
                    .map(|i| {
                        (
                            i,
                            geom::point_segment(
                                p,
                                self.base.points[i],
                                self.base.points[(i + 1) % n],
                            ),
                        )
                    })
                    .collect();
                near.sort_by(|a, b| a.1.total_cmp(&b.1));
                // a point at a corner is as near to both edges: it does not say which
                if let [first, second, ..] = near.as_slice()
                    && (second.1 - first.1).abs() < 1e-6
                {
                    return fail(format!(
                        "the point is at a corner, as near to edge {} as to edge {}: click along an edge, away from its ends",
                        first.0.min(second.0),
                        first.0.max(second.0)
                    ));
                }
                Ok(near.first().map_or(0, |e| e.0))
            }
        }
    }
}
