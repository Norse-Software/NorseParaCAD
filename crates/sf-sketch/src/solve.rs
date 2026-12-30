//! Solving a sketch: the residuals every constraint contributes, the solve
//! itself, and what it says afterwards (degrees of freedom, which points and
//! radii are still loose, which constraints conflict).
//!
//! The residuals, the weights and the order of work follow the old app's solver
//! exactly, quirks included, because a sketch saved by it must solve the same.

use std::collections::{BTreeSet, HashMap, HashSet};

use nalgebra::DMatrix;
use sf_core::expr;

use crate::TOL;
use crate::lstsq::{self, Residuals};
use crate::model::{Constraint, Sketch, has_radius, is_ellipse};

/// Above this many driving constraints the exact search for a minimal conflicting set
/// (one solve per constraint) is not made; the constraints with a large residual are listed.
const MAX_CONFLICT_SEARCH: usize = 80;

/// How a solve is set up.
#[derive(Debug, Clone)]
pub struct SolveOptions {
    /// Named parameters that dimension expressions may use.
    pub scope: HashMap<String, f64>,
    /// Points pinned to a place with a weak pull, used while dragging. Real
    /// constraints win: the cursor only chooses which solution inside the
    /// remaining freedom is reached.
    pub anchors: HashMap<u64, (f64, f64)>,
    /// The same for the radii of circles and arcs.
    pub radius_anchors: HashMap<u64, f64>,
    pub max_iter: usize,
}

impl Default for SolveOptions {
    fn default() -> Self {
        SolveOptions {
            scope: HashMap::new(),
            anchors: HashMap::new(),
            radius_anchors: HashMap::new(),
            max_iter: 60,
        }
    }
}

/// How hard a drag anchor pulls.
const DRAG_WEIGHT: f64 = 0.05;
/// Fixed points are held by a stiff pull towards where they are.
const FIXED_WEIGHT: f64 = 50.0;
const RAD_TO_DEG: f64 = 57.29577951308232;
/// Where a reference dimension keeps the expression it had while it drove.
pub const KEPT_EXPRESSION: &str = "kept_expression";
const TAU: f64 = std::f64::consts::TAU;

/// Python's `%` for a positive modulus: the result has the sign of the divisor.
fn modulo(a: f64, b: f64) -> f64 {
    let m = a % b;
    if m != 0.0 && (m < 0.0) != (b < 0.0) {
        m + b
    } else {
        m
    }
}

enum Unknown {
    X(u64),
    Y(u64),
    R(u64),
}

struct EntityInfo {
    kind: String,
    points: Vec<u64>,
    radius: f64,
    ccw: bool,
}

struct Spec {
    kind: String,
    points: Vec<u64>,
    entities: Vec<u64>,
    val: f64,
    /// An angle: the corner of the two lines it measures.
    quadrant: Option<u8>,
}

/// The residual function of a sketch, ready to be evaluated at a state.
struct System {
    px: HashMap<u64, usize>,
    py: HashMap<u64, usize>,
    rr: HashMap<u64, usize>,
    entities: HashMap<u64, EntityInfo>,
    arcs: Vec<u64>,
    elliptic_arcs: Vec<u64>,
    /// Parabolas and hyperbolas: their ends are held on the curve.
    conics: Vec<u64>,
    /// Texts: their two points are held a text height apart.
    texts: Vec<u64>,
    fixed: Vec<(u64, f64, f64)>,
    specs: Vec<Spec>,
}

type Pt = (f64, f64);

impl System {
    fn build(
        sketch: &Sketch,
        index: &Index,
        scope: &HashMap<String, f64>,
        only: Option<&HashSet<u64>>,
    ) -> System {
        let value_of = |c: &Constraint| -> f64 {
            if !c.expression.is_empty() {
                expr::evaluate(&c.expression, scope).unwrap_or(c.value)
            } else {
                c.value
            }
        };
        let specs = sketch
            .constraints
            .values()
            .filter(|c| c.driving && only.is_none_or(|o| o.contains(&c.id)))
            .map(|c| Spec {
                kind: c.kind.clone(),
                points: c.points.clone(),
                entities: c.entities.clone(),
                val: value_of(c),
                quadrant: crate::angle::stored(c),
            })
            .collect();
        System {
            px: index.px.clone(),
            py: index.py.clone(),
            rr: index.rr.clone(),
            entities: sketch
                .entities
                .values()
                .map(|e| {
                    (
                        e.id,
                        EntityInfo {
                            kind: e.kind.clone(),
                            points: e.points.clone(),
                            radius: e.radius,
                            ccw: e.ccw,
                        },
                    )
                })
                .collect(),
            arcs: sketch
                .entities
                .values()
                .filter(|e| e.kind == "arc")
                .map(|e| e.id)
                .collect(),
            elliptic_arcs: sketch
                .entities
                .values()
                .filter(|e| e.kind == "elliptic_arc")
                .map(|e| e.id)
                .collect(),
            conics: sketch
                .entities
                .values()
                .filter(|e| crate::conic::is_conic(&e.kind))
                .map(|e| e.id)
                .collect(),
            texts: sketch
                .entities
                .values()
                .filter(|e| e.kind == "text")
                .map(|e| e.id)
                .collect(),
            fixed: sketch
                .points
                .values()
                .filter(|p| p.fixed)
                .map(|p| (p.id, p.x, p.y))
                .collect(),
            specs,
        }
    }

    fn eval(&self, x: &[f64]) -> Vec<f64> {
        let mut out = Vec::new();
        // the ends of an arc must lie on its own radius
        for id in &self.arcs {
            let e = &self.entities[id];
            let rows: Option<Vec<f64>> = (|| {
                let (cx, cy) = self.point(x, *e.points.first()?)?;
                let r = self.radius(x, *id)?;
                e.points[1..]
                    .iter()
                    .map(|&pid| {
                        self.point(x, pid)
                            .map(|(px, py)| (px - cx).hypot(py - cy) - r)
                    })
                    .collect()
            })();
            if let Some(rows) = rows {
                out.extend(rows);
            }
        }
        // the ends of an elliptic arc must lie on its own ellipse
        for id in &self.elliptic_arcs {
            let e = &self.entities[id];
            let rows: Option<Vec<f64>> = (|| {
                let minor = self.radius(x, *id)?;
                e.points[2..]
                    .iter()
                    .map(|&pid| self.ellipse_offset(x, e, pid, minor))
                    .collect()
            })();
            if let Some(rows) = rows {
                out.extend(rows);
            }
        }
        // the ends of a parabola or hyperbola must lie on the curve
        for id in &self.conics {
            let e = &self.entities[id];
            let rows: Option<Vec<f64>> = (|| {
                let frame = self.conic(x, *id)?;
                e.points[2..]
                    .iter()
                    .map(|&pid| self.point(x, pid).map(|(px, py)| frame.offset([px, py])))
                    .collect()
            })();
            if let Some(rows) = rows {
                out.extend(rows);
            }
        }
        // the direction handle of a text stays one text height from where the text starts
        for id in &self.texts {
            let e = &self.entities[id];
            if let Some(((ax, ay), (bx, by))) = self.line(x, *id) {
                out.push((bx - ax).hypot(by - ay) - e.radius);
            }
        }
        for &(pid, fx, fy) in &self.fixed {
            if let Some((px, py)) = self.point(x, pid) {
                out.push((px - fx) * FIXED_WEIGHT);
                out.push((py - fy) * FIXED_WEIGHT);
            }
        }
        for spec in &self.specs {
            // a constraint that names something that is not there is skipped
            if let Some(rows) = self.rows(x, spec) {
                out.extend(rows);
            }
        }
        out
    }

    fn point(&self, x: &[f64], pid: u64) -> Option<Pt> {
        Some((x[*self.px.get(&pid)?], x[*self.py.get(&pid)?]))
    }

    fn radius(&self, x: &[f64], eid: u64) -> Option<f64> {
        Some(x[*self.rr.get(&eid)?])
    }

    /// How far a point is from an ellipse, in the sense of `rho - 1` scaled by
    /// the minor radius so that it has the size of a length: zero on the curve.
    /// The ellipse's points are its centre and the end of its major axis.
    fn ellipse_offset(&self, x: &[f64], e: &EntityInfo, pid: u64, minor: f64) -> Option<f64> {
        let (cx, cy) = self.point(x, *e.points.first()?)?;
        let (mx, my) = self.point(x, *e.points.get(1)?)?;
        let (px, py) = self.point(x, pid)?;
        let a = (mx - cx).hypot(my - cy);
        let b = minor.abs();
        if a < TOL || b < TOL {
            return Some(0.0);
        }
        let (ex, ey) = ((mx - cx) / a, (my - cy) / a);
        let u = (px - cx) * ex + (py - cy) * ey;
        let v = -(px - cx) * ey + (py - cy) * ex;
        Some(((u / a).hypot(v / b) - 1.0) * b.min(a))
    }

    /// The frame of a parabola or hyperbola at a state.
    fn conic(&self, x: &[f64], eid: u64) -> Option<crate::conic::ConicFrame> {
        let e = self.entities.get(&eid)?;
        let (ax, ay) = self.point(x, *e.points.first()?)?;
        let (bx, by) = self.point(x, *e.points.get(1)?)?;
        let b = if e.kind == "hyperbola" {
            self.radius(x, eid)?
        } else {
            0.0
        };
        crate::conic::ConicFrame::new(e.kind == "hyperbola", [ax, ay], [bx, by], b)
    }

    fn line(&self, x: &[f64], eid: u64) -> Option<(Pt, Pt)> {
        let e = self.entities.get(&eid)?;
        Some((
            self.point(x, *e.points.first()?)?,
            self.point(x, *e.points.get(1)?)?,
        ))
    }

    /// The residuals of one constraint at a state, or `None` when it refers to
    /// something that does not exist.
    fn rows(&self, x: &[f64], c: &Spec) -> Option<Vec<f64>> {
        let pt = |i: usize| self.point(x, *c.points.get(i)?);
        let ent = |i: usize| self.entities.get(c.entities.get(i)?);
        let ln = |i: usize| self.line(x, *c.entities.get(i)?);
        let val = c.val;
        let unit = |n: f64| if n == 0.0 { 1.0 } else { n };
        let dirs = |a: (Pt, Pt), b: (Pt, Pt)| {
            let d1 = (a.1.0 - a.0.0, a.1.1 - a.0.1);
            let d2 = (b.1.0 - b.0.0, b.1.1 - b.0.1);
            (d1, d2, unit(d1.0.hypot(d1.1)), unit(d2.0.hypot(d2.1)))
        };
        Some(match c.kind.as_str() {
            "coincident" => {
                let ((ax, ay), (bx, by)) = (pt(0)?, pt(1)?);
                vec![ax - bx, ay - by]
            }
            "concentric" => {
                let (e1, e2) = (ent(0)?, ent(1)?);
                let ((ax, ay), (bx, by)) = (
                    self.point(x, *e1.points.first()?)?,
                    self.point(x, *e2.points.first()?)?,
                );
                vec![ax - bx, ay - by]
            }
            // a line level or upright, or two points level or upright with each other (lined
            // up while drawing: no line runs between them)
            "horizontal" | "vertical" => {
                let ((ax, ay), (bx, by)) = if c.entities.is_empty() {
                    (pt(0)?, pt(1)?)
                } else {
                    ln(0)?
                };
                vec![if c.kind == "horizontal" {
                    ay - by
                } else {
                    ax - bx
                }]
            }
            "parallel" => {
                let (d1, d2, n1, n2) = dirs(ln(0)?, ln(1)?);
                vec![(d1.0 * d2.1 - d1.1 * d2.0) / (n1 * n2)]
            }
            "collinear" => {
                // two lines on one infinite line: parallel, and the second's start
                // on the first; parallel alone would let them sit on separate tracks
                let (a, p) = (ln(0)?, ln(1)?);
                let (d1, d2, n1, n2) = dirs(a, p);
                vec![
                    (d1.0 * d2.1 - d1.1 * d2.0) / (n1 * n2),
                    ((p.0.0 - a.0.0) * d1.1 - (p.0.1 - a.0.1) * d1.0) / n1,
                ]
            }
            "perpendicular" => {
                let (d1, d2, n1, n2) = dirs(ln(0)?, ln(1)?);
                vec![(d1.0 * d2.0 + d1.1 * d2.1) / (n1 * n2)]
            }
            "equal" => {
                let (e1, e2) = (c.entities[0], c.entities[1]);
                let (i1, i2) = (self.entities.get(&e1)?, self.entities.get(&e2)?);
                if i1.kind == "line" && i2.kind == "line" {
                    let ((a, b), (p, q)) = (self.line(x, e1)?, self.line(x, e2)?);
                    vec![(b.0 - a.0).hypot(b.1 - a.1) - (q.0 - p.0).hypot(q.1 - p.1)]
                } else {
                    vec![self.radius(x, e1)? - self.radius(x, e2)?]
                }
            }
            "distance" => {
                let ((ax, ay), (bx, by)) = (pt(0)?, pt(1)?);
                vec![(bx - ax).hypot(by - ay) - val]
            }
            "distance_x" => vec![(pt(1)?.0 - pt(0)?.0) - val],
            "distance_y" => vec![(pt(1)?.1 - pt(0)?.1) - val],
            "distance_pl" => {
                // a point held a set distance from a line, measured square onto it. The
                // line is given as its two ends, not as an entity, so that swapping them
                // flips which side the point is held on and the residual can stay signed
                let ((px, py), (ax, ay), (bx, by)) = (pt(0)?, pt(1)?, pt(2)?);
                let (dx, dy) = (bx - ax, by - ay);
                let n = dx.hypot(dy);
                if n < TOL {
                    return Some(vec![]);
                }
                vec![((px - ax) * dy - (py - ay) * dx) / n - val]
            }
            "distance_radial" => {
                let (r1, r2) = (
                    self.radius(x, *c.entities.first()?)?,
                    self.radius(x, *c.entities.get(1)?)?,
                );
                let sign = if ent(0)?.radius >= ent(1)?.radius {
                    1.0
                } else {
                    -1.0
                };
                vec![sign * (r1 - r2) - val]
            }
            "radius" => vec![self.radius(x, *c.entities.first()?)? - val],
            "radius_minor" => vec![self.radius(x, *c.entities.first()?)? - val],
            "radius_major" => {
                let e = ent(0)?;
                let ((cx, cy), (mx, my)) = (
                    self.point(x, *e.points.first()?)?,
                    self.point(x, *e.points.get(1)?)?,
                );
                vec![(mx - cx).hypot(my - cy) - val]
            }
            "diameter" => vec![2.0 * self.radius(x, *c.entities.first()?)? - val],
            "point_on" => {
                let e = ent(0)?;
                let (px, py) = pt(0)?;
                if e.kind == "line" {
                    let ((ax, ay), (bx, by)) = ln(0)?;
                    let (dx, dy) = (bx - ax, by - ay);
                    let n = unit(dx.hypot(dy));
                    vec![((px - ax) * dy - (py - ay) * dx) / n]
                } else if crate::conic::is_conic(&e.kind) {
                    let frame = self.conic(x, c.entities[0])?;
                    vec![frame.offset([px, py])]
                } else if is_ellipse(&e.kind) {
                    vec![self.ellipse_offset(
                        x,
                        e,
                        *c.points.first()?,
                        self.radius(x, c.entities[0])?,
                    )?]
                } else {
                    let (cx, cy) = self.point(x, *e.points.first()?)?;
                    vec![(px - cx).hypot(py - cy) - self.radius(x, c.entities[0])?]
                }
            }
            "midpoint" => {
                let ((ax, ay), (bx, by)) = ln(0)?;
                let (px, py) = pt(0)?;
                vec![px - 0.5 * (ax + bx), py - 0.5 * (ay + by)]
            }
            "tangent" => {
                let (id1, id2) = (*c.entities.first()?, *c.entities.get(1)?);
                let (e1, e2) = (ent(0)?, ent(1)?);
                let ((line_id, line), (circ_id, circ)) = if e1.kind == "line" {
                    ((id1, e1), (id2, e2))
                } else {
                    ((id2, e2), (id1, e1))
                };
                if line.kind == "line" && crate::conic::is_conic(&circ.kind) {
                    // a line touching a parabola or a hyperbola
                    let ((ax, ay), (bx, by)) = self.line(x, line_id)?;
                    let frame = self.conic(x, circ_id)?;
                    vec![frame.tangent_offset([ax, ay], [bx, by])?]
                } else if line.kind == "line" && matches!(circ.kind.as_str(), "circle" | "arc") {
                    let ((ax, ay), (bx, by)) = self.line(x, line_id)?;
                    let (cx, cy) = self.point(x, *circ.points.first()?)?;
                    let (dx, dy) = (bx - ax, by - ay);
                    let n = unit(dx.hypot(dy));
                    // a line that ends on an end of the arc (a slot's rail, a tangent arc drawn
                    // on from a line): the line is square to the radius at that shared point.
                    // The distance form below says the same there, but its row is then a copy
                    // of the arc's own "this end is on my radius" row (same gradient), so the
                    // Jacobian loses rank and `redundant` calls every such tangent repeated.
                    let shared = if circ.kind == "arc" {
                        line.points
                            .iter()
                            .find(|p| circ.points.get(1..).is_some_and(|ends| ends.contains(p)))
                    } else {
                        None
                    };
                    if let Some(&p) = shared {
                        let (px, py) = self.point(x, p)?;
                        return Some(vec![(dx * (px - cx) + dy * (py - cy)) / n]);
                    }
                    let dist = ((cx - ax) * dy - (cy - ay) * dx).abs() / n;
                    vec![dist - self.radius(x, circ_id)?]
                } else {
                    let ((ax, ay), (bx, by)) = (
                        self.point(x, *e1.points.first()?)?,
                        self.point(x, *e2.points.first()?)?,
                    );
                    let d = (bx - ax).hypot(by - ay);
                    // outside each other (d = r1 + r2) or one inside the other (d = |r1 - r2|):
                    // whichever the circles are nearer to
                    let (r1, r2) = (self.radius(x, id1)?, self.radius(x, id2)?);
                    let (outer, inner) = ((r1 + r2).abs(), (r1 - r2).abs());
                    let aim = if (d - inner).abs() < (d - outer).abs() {
                        inner
                    } else {
                        outer
                    };
                    vec![d - aim]
                }
            }
            "angle" => {
                let ((a, b), (p, q)) = (ln(0)?, ln(1)?);
                if let Some(quad) = c.quadrant {
                    let m = crate::angle::measured_degrees(
                        [b.0 - a.0, b.1 - a.1],
                        [q.0 - p.0, q.1 - p.1],
                        quad,
                        val,
                    );
                    return Some(vec![(m - val) / RAD_TO_DEG]);
                }
                let a1 = (b.1 - a.1).atan2(b.0 - a.0);
                let a2 = (q.1 - p.1).atan2(q.0 - p.0);
                let diff = modulo((a2 - a1) * RAD_TO_DEG, 360.0);
                let target = modulo(val, 360.0);
                let delta = modulo(diff - target + 180.0, 360.0) - 180.0;
                vec![delta / RAD_TO_DEG]
            }
            "symmetric" => {
                let ((ax, ay), (bx, by)) = (pt(0)?, pt(1)?);
                let (la, lb) = ln(0)?;
                let (dx, dy) = (lb.0 - la.0, lb.1 - la.1);
                let n = unit(dx.hypot(dy));
                let (mx, my) = (0.5 * (ax + bx), 0.5 * (ay + by));
                vec![
                    ((mx - la.0) * dy - (my - la.1) * dx) / n,
                    ((bx - ax) * dx + (by - ay) * dy) / n,
                ]
            }
            "arc_length" => {
                let e = ent(0)?;
                let (cx, cy) = self.point(x, *e.points.first()?)?;
                let (sx, sy) = self.point(x, *e.points.get(1)?)?;
                let (ex, ey) = self.point(x, *e.points.get(2)?)?;
                let (a0, a1) = ((sy - cy).atan2(sx - cx), (ey - cy).atan2(ex - cx));
                let sweep = if e.ccw {
                    modulo(a1 - a0, TAU)
                } else {
                    modulo(a0 - a1, TAU)
                };
                vec![self.radius(x, *c.entities.first()?)? * sweep - val]
            }
            "distance_sym" => {
                // twice the distance of a point from a line: the width of a profile
                // that is drawn on one side of its axis and turned about it
                let (px, py) = pt(0)?;
                let ((ax, ay), (bx, by)) = ln(0)?;
                let (dx, dy) = (bx - ax, by - ay);
                let n = unit(dx.hypot(dy));
                vec![2.0 * (((px - ax) * dy - (py - ay) * dx) / n).abs() - val]
            }
            // "fix" and "ground" are held on the point itself
            _ => vec![],
        })
    }
}

/// Where each unknown sits in the state vector: every point's x and y in order
/// of id, then the radius of every circle and arc in order of id.
struct Index {
    layout: Vec<Unknown>,
    px: HashMap<u64, usize>,
    py: HashMap<u64, usize>,
    rr: HashMap<u64, usize>,
}

impl Sketch {
    fn variables(&self) -> (Index, Vec<f64>) {
        let mut index = Index {
            layout: vec![],
            px: HashMap::new(),
            py: HashMap::new(),
            rr: HashMap::new(),
        };
        let mut x0 = Vec::new();
        let mut ids: Vec<u64> = self.points.keys().copied().collect();
        ids.sort_unstable();
        for id in ids {
            let p = &self.points[&id];
            index.px.insert(id, x0.len());
            index.layout.push(Unknown::X(id));
            x0.push(p.x);
            index.py.insert(id, x0.len());
            index.layout.push(Unknown::Y(id));
            x0.push(p.y);
        }
        let mut eids: Vec<u64> = self.entities.keys().copied().collect();
        eids.sort_unstable();
        for id in eids {
            let e = &self.entities[&id];
            if has_radius(&e.kind) {
                index.rr.insert(id, x0.len());
                index.layout.push(Unknown::R(id));
                x0.push(e.radius);
            }
        }
        (index, x0)
    }

    /// Write a solved state back. Fixed points stay where they were.
    fn apply(&mut self, index: &Index, x: &[f64]) {
        for (i, u) in index.layout.iter().enumerate() {
            match u {
                Unknown::X(id) => {
                    if let Some(p) = self.points.get_mut(id).filter(|p| !p.fixed) {
                        p.x = x[i];
                    }
                }
                Unknown::Y(id) => {
                    if let Some(p) = self.points.get_mut(id).filter(|p| !p.fixed) {
                        p.y = x[i];
                    }
                }
                Unknown::R(id) => {
                    if let Some(e) = self.entities.get_mut(id) {
                        e.radius = x[i];
                    }
                }
            }
        }
    }

    /// The named parameters plus every dimension of this sketch. A dimension may
    /// be written in terms of another ("(10 - 2 + d2) / 2"), so they are resolved
    /// in passes: each round adds those whose expressions can now be worked out,
    /// and stops when a round adds nothing. What is left refers to something that
    /// does not exist, or to itself round a loop, and keeps its last good value
    /// rather than taking the whole sketch down.
    pub fn dimension_scope(&mut self, scope: &HashMap<String, f64>) -> HashMap<String, f64> {
        let mut out = scope.clone();
        let mut pending: Vec<u64> = self
            .constraints
            .values()
            .filter(|c| !c.name.is_empty() && c.is_dimension())
            .map(|c| c.id)
            .collect();
        while !pending.is_empty() {
            let mut progressed = Vec::new();
            for &id in &pending {
                let c = self.constraints.get_mut(&id).expect("pending ids exist");
                if c.expression.is_empty() {
                    out.insert(c.name.clone(), c.value);
                    progressed.push(id);
                    continue;
                }
                // cached on the constraint too, so if what it refers to later goes
                // away the dimension holds its last good number
                if let Ok(v) = expr::evaluate(&c.expression, &out) {
                    c.value = v;
                    out.insert(c.name.clone(), v);
                    progressed.push(id);
                }
            }
            if progressed.is_empty() {
                for &id in &pending {
                    let c = &self.constraints[&id];
                    out.entry(c.name.clone()).or_insert(c.value);
                }
                break;
            }
            pending.retain(|id| !progressed.contains(id));
        }
        out
    }

    /// Solve the constraint system in place. True when it converged.
    pub fn solve(&mut self, options: &SolveOptions) -> bool {
        if self.points.is_empty() {
            self.dof = 0;
            self.solve_message = "empty sketch".to_owned();
            self.free_points.clear();
            self.free_radii.clear();
            return true;
        }
        let scope = self.dimension_scope(&options.scope);
        let (index, x0) = self.variables();
        let start = x0.clone();
        let n = x0.len();
        let system = System::build(self, &index, &scope, None);
        let hard = |x: &[f64]| system.eval(x);

        let anchor_rows: Vec<(usize, usize, f64, f64)> = options
            .anchors
            .iter()
            .filter_map(|(pid, (ax, ay))| {
                Some((*index.px.get(pid)?, *index.py.get(pid)?, *ax, *ay))
            })
            .collect();
        let radius_rows: Vec<(usize, f64)> = options
            .radius_anchors
            .iter()
            .filter_map(|(eid, r)| Some((*index.rr.get(eid)?, *r)))
            .collect();
        // the anchors pull weakly: real constraints win
        let full = |x: &[f64]| {
            let mut base = system.eval(x);
            for &(ix, iy, ax, ay) in &anchor_rows {
                base.push((x[ix] - ax) * DRAG_WEIGHT);
                base.push((x[iy] - ay) * DRAG_WEIGHT);
            }
            for &(ir, ar) in &radius_rows {
                base.push((x[ir] - ar) * DRAG_WEIGHT);
            }
            base
        };

        if full(&x0).is_empty() {
            self.dof = n;
            self.solve_message = "unconstrained".to_owned();
            self.conflicting.clear();
            self.analyse_freedom(&index, &DMatrix::zeros(0, n), 0);
            self.refresh_reference_values();
            return true;
        }

        // Dragging runs in two passes. The first uses the soft anchors to choose
        // which solution inside the remaining freedom to head for; the second
        // drops them and solves the real constraints from there, so dimensions
        // stay exact however hard the user pulls.
        let mut x = lstsq::minimise(&full as Residuals<'_>, x0, options.max_iter);
        if !anchor_rows.is_empty() || !radius_rows.is_empty() {
            x = lstsq::minimise(&hard as Residuals<'_>, x, options.max_iter);
        }

        let residual = hard(&x);
        let converged = residual.iter().all(|r| r.abs() < 1e-6);

        // radii stay positive
        for (i, u) in index.layout.iter().enumerate() {
            if matches!(u, Unknown::R(_)) && x[i] < 0.0 {
                x[i] = x[i].abs();
            }
        }
        self.apply(&index, &x);

        let j = if residual.is_empty() {
            DMatrix::zeros(0, n)
        } else {
            lstsq::jacobian(&hard as Residuals<'_>, &x, &residual)
        };
        let mut rank = if j.is_empty() {
            0
        } else {
            lstsq::rank(&j, 1e-8)
        };
        let mut j = j;
        if converged
            && rank > 0
            && let Some((fewer, r)) = self.rank_without_repeats(&index, &scope, &x, &j, rank)
        {
            j = fewer;
            rank = r;
        }
        self.dof = n.saturating_sub(rank);
        self.analyse_freedom(&index, &j, rank);
        if !converged {
            self.solve_message = "over-constrained or inconsistent".to_owned();
            self.conflicting = self.find_conflicts(&index, &scope, &x, &start, options.max_iter);
        } else if self.dof == 0 {
            self.solve_message = "fully constrained".to_owned();
            self.conflicting.clear();
        } else {
            self.solve_message = format!("{} DOF", self.dof);
            self.conflicting.clear();
        }
        self.refresh_reference_values();
        converged
    }

    /// The Jacobian and its rank without the driving dimensions that only repeat the others,
    /// or `None` when none does. The absolute cut-off `solve` counts rank with reads the error
    /// of a forward difference as rank: a distance of 40 mm along a horizontal line, given
    /// again as a horizontal distance of 40 mm, would seem to take one more degree of freedom
    /// away. A dimension repeats the others when taking its rows out leaves the rank relative
    /// to the largest singular value (as [`lstsq::degrees_of_freedom`], and
    /// [`Sketch::redundant`]) as it was. Looked for only when the two counts of the whole
    /// Jacobian differ, latest dimension first (of two copies the older one keeps driving).
    fn rank_without_repeats(
        &self,
        index: &Index,
        scope: &HashMap<String, f64>,
        x: &[f64],
        j: &DMatrix<f64>,
        rank: usize,
    ) -> Option<(DMatrix<f64>, usize)> {
        let n = x.len();
        let relative = |m: &DMatrix<f64>| n - lstsq::degrees_of_freedom(m, n);
        let base = relative(j);
        if base >= rank {
            return None;
        }
        let driving: Vec<u64> = self
            .constraints
            .values()
            .filter(|c| c.driving)
            .map(|c| c.id)
            .collect();
        if driving.len() > MAX_CONFLICT_SEARCH {
            return None;
        }
        let jacobian_of = |keep: &HashSet<u64>| {
            let system = System::build(self, index, scope, Some(keep));
            let rows = system.eval(x);
            let f = |v: &[f64]| system.eval(v);
            let m = if rows.is_empty() {
                DMatrix::zeros(0, n)
            } else {
                lstsq::jacobian(&f as Residuals<'_>, x, &rows)
            };
            (rows.len(), m)
        };
        let mut keep: HashSet<u64> = driving.iter().copied().collect();
        let mut rows_now = j.nrows();
        let mut dropped = false;
        for id in driving.iter().rev() {
            if !self.constraints[id].is_dimension() {
                continue;
            }
            let mut trial = keep.clone();
            trial.remove(id);
            let (rows, m) = jacobian_of(&trial);
            if rows < rows_now && relative(&m) == base {
                keep = trial;
                rows_now = rows;
                dropped = true;
            }
        }
        if !dropped {
            return None;
        }
        let (_, m) = jacobian_of(&keep);
        let r = if m.is_empty() {
            0
        } else {
            lstsq::rank(&m, 1e-8)
        };
        Some((m, r))
    }

    /// Which points and radii the constraints still leave loose. The null space
    /// of the constraint Jacobian is exactly the set of ways the sketch can still
    /// move; a variable that appears in none of those directions is pinned down.
    fn analyse_freedom(&mut self, index: &Index, j: &DMatrix<f64>, rank: usize) {
        let n = index.layout.len();
        self.free_points = BTreeSet::new();
        self.free_radii = BTreeSet::new();
        if n == 0 {
            return;
        }
        if j.is_empty() {
            self.free_points = self.points.keys().copied().collect();
            self.free_radii = self
                .entities
                .values()
                .filter(|e| has_radius(&e.kind))
                .map(|e| e.id)
                .collect();
            return;
        }
        if !lstsq::matrix_is_finite(j) {
            // an analysis that cannot be made says nothing is pinned down
            self.free_points = self.points.keys().copied().collect();
            self.free_radii = self
                .entities
                .values()
                .filter(|e| has_radius(&e.kind))
                .map(|e| e.id)
                .collect();
            return;
        }
        if rank >= n {
            return;
        }
        let basis = lstsq::null_basis(j, n, rank);
        for (i, u) in index.layout.iter().enumerate() {
            if basis.iter().map(|row| row[i].abs()).fold(0.0, f64::max) > 1e-7 {
                match u {
                    Unknown::X(id) | Unknown::Y(id) => {
                        self.free_points.insert(*id);
                    }
                    Unknown::R(id) => {
                        self.free_radii.insert(*id);
                    }
                }
            }
        }
    }

    /// The constraints that cannot all hold, after a failed solve.
    ///
    /// Computed with a deletion filter: start from every driving constraint and visit them
    /// oldest first; take one out, solve the rest from the same starting geometry as the
    /// failed solve, and if the rest still does not solve, the one taken out was not needed
    /// for the conflict and stays out; if the rest solves, it was needed and goes back in.
    /// What is left is a set that does not solve, and in which removing any one constraint
    /// makes the rest solve (a minimal conflicting set, as far as the numeric solver can
    /// tell from this starting geometry). The oldest constraints are dropped first, so the
    /// set tends to hold the newest constraint that broke an earlier, consistent sketch.
    /// With more than `MAX_CONFLICT_SEARCH` constraints, or if the search finds nothing, the
    /// constraints whose own residual is still large are listed instead.
    fn find_conflicts(
        &self,
        index: &Index,
        scope: &HashMap<String, f64>,
        x: &[f64],
        start: &[f64],
        max_iter: usize,
    ) -> Vec<u64> {
        let driving: Vec<u64> = self
            .constraints
            .values()
            .filter(|c| c.driving)
            .map(|c| c.id)
            .collect();
        if driving.len() <= MAX_CONFLICT_SEARCH {
            let solves = |keep: &HashSet<u64>| {
                let system = System::build(self, index, scope, Some(keep));
                let hard = |v: &[f64]| system.eval(v);
                let got = lstsq::minimise(&hard as Residuals<'_>, start.to_vec(), max_iter);
                hard(&got).iter().all(|r| r.abs() < 1e-6)
            };
            let mut keep: HashSet<u64> = driving.iter().copied().collect();
            for id in &driving {
                keep.remove(id);
                if solves(&keep) {
                    keep.insert(*id);
                }
            }
            if !keep.is_empty() && keep.len() < driving.len() {
                return driving.into_iter().filter(|id| keep.contains(id)).collect();
            }
        }
        self.constraints
            .values()
            .filter(|c| c.driving)
            .filter(|c| {
                let only: HashSet<u64> = HashSet::from([c.id]);
                let res = System::build(self, index, scope, Some(&only)).eval(x);
                res.iter().map(|r| r.abs()).fold(0.0, f64::max) > 1e-4 && !res.is_empty()
            })
            .map(|c| c.id)
            .collect()
    }

    /// What a dimension measures in the sketch as it is now, in millimetres or degrees.
    /// `None` when something it names is gone.
    pub fn measure(&self, c: &Constraint) -> Option<f64> {
        let pt = |i: usize| self.points.get(c.points.get(i)?).map(|p| (p.x, p.y));
        let ent = |i: usize| self.entities.get(c.entities.get(i)?);
        let ends = |e: &crate::model::Entity| -> Option<((f64, f64), (f64, f64))> {
            let a = self.points.get(e.points.first()?)?;
            let b = self.points.get(e.points.get(1)?)?;
            Some(((a.x, a.y), (b.x, b.y)))
        };
        Some(match c.kind.as_str() {
            "distance" => {
                let (a, b) = (pt(0)?, pt(1)?);
                (b.0 - a.0).hypot(b.1 - a.1)
            }
            "distance_x" => pt(1)?.0 - pt(0)?.0,
            "distance_y" => pt(1)?.1 - pt(0)?.1,
            "distance_pl" => {
                let (p, a, b) = (pt(0)?, pt(1)?, pt(2)?);
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let n = dx.hypot(dy);
                if n < TOL {
                    return None;
                }
                ((p.0 - a.0) * dy - (p.1 - a.1) * dx) / n
            }
            "distance_sym" => {
                let p = pt(0)?;
                let (a, b) = ends(ent(0)?)?;
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let n = dx.hypot(dy);
                if n < TOL {
                    return None;
                }
                2.0 * (((p.0 - a.0) * dy - (p.1 - a.1) * dx) / n).abs()
            }
            "distance_radial" => {
                let (e1, e2) = (ent(0)?, ent(1)?);
                if e1.radius >= e2.radius {
                    e1.radius - e2.radius
                } else {
                    e2.radius - e1.radius
                }
            }
            "radius" | "radius_minor" => ent(0)?.radius,
            "diameter" => 2.0 * ent(0)?.radius,
            "radius_major" => {
                let ((cx, cy), (mx, my)) = ends(ent(0)?)?;
                (mx - cx).hypot(my - cy)
            }
            "angle" => {
                let ((a, b), (p, q)) = (ends(ent(0)?)?, ends(ent(1)?)?);
                if let Some(quad) = crate::angle::stored(c) {
                    return Some(crate::angle::measured_degrees(
                        [b.0 - a.0, b.1 - a.1],
                        [q.0 - p.0, q.1 - p.1],
                        quad,
                        c.value,
                    ));
                }
                let a1 = (b.1 - a.1).atan2(b.0 - a.0);
                let a2 = (q.1 - p.1).atan2(q.0 - p.0);
                modulo((a2 - a1) * RAD_TO_DEG, 360.0)
            }
            "arc_length" => {
                let e = ent(0)?;
                let sweep = self.arc_angles(e.id).map(|(a0, a1)| (a1 - a0).abs())?;
                e.radius * sweep
            }
            _ => return None,
        })
    }

    /// Whether the constraint `id` over-constrains the sketch: without it the sketch solves,
    /// and with it the sketch either no longer solves (it fights the others) or has no fewer
    /// degrees of freedom (it repeats what the others already hold). A drafting tool makes such
    /// a dimension a reference dimension instead of letting it drive. False when the sketch
    /// did not solve without it either: then this constraint is not what is wrong.
    pub fn over_constrains(&self, id: u64, options: &SolveOptions) -> bool {
        if !self.constraints.contains_key(&id) {
            return false;
        }
        let mut without = self.clone();
        without.constraints.shift_remove(&id);
        if !without.solve(options) {
            return false;
        }
        let mut with = self.clone();
        let solved = with.solve(options);
        !solved || with.dof >= without.dof
    }

    /// The driving constraints that repeat what the others already hold: the sketch solves, and
    /// taking any one of them out leaves just as much free (their rows of the constraint
    /// Jacobian depend on the others). Two that repeat each other are both listed, since either
    /// can go. Read at the sketch as it stands (solve it first); empty when it does not solve
    /// (then [`Sketch::conflicting`] says what is wrong), when nothing repeats, or with more than
    /// `MAX_CONFLICT_SEARCH` driving constraints (one Jacobian per constraint would be too slow).
    pub fn redundant(&self, options: &SolveOptions) -> Vec<u64> {
        // (working out the dimensions' numbers writes them on the constraints: on a copy)
        let mut me = self.clone();
        let scope = me.dimension_scope(&options.scope);
        let me = &me;
        let (index, x) = me.variables();
        let full = System::build(me, &index, &scope, None);
        let r0 = full.eval(&x);
        if r0.is_empty() || r0.iter().any(|r| r.abs() >= 1e-6) {
            return vec![];
        }
        let driving: Vec<u64> = me
            .constraints
            .values()
            .filter(|c| c.driving)
            .map(|c| c.id)
            .collect();
        if driving.is_empty() || driving.len() > MAX_CONFLICT_SEARCH {
            return vec![];
        }
        // relative to the largest singular value, as `degrees_of_freedom`: a forward-difference
        // Jacobian is only good to about the square root of machine epsilon
        let rank_of = |rows: &[f64], system: &System| -> usize {
            let f = |v: &[f64]| system.eval(v);
            let j = lstsq::jacobian(&f as Residuals<'_>, &x, rows);
            x.len() - lstsq::degrees_of_freedom(&j, x.len())
        };
        let rank = rank_of(&r0, &full);
        if rank >= r0.len() {
            return vec![];
        }
        let all: HashSet<u64> = driving.iter().copied().collect();
        driving
            .into_iter()
            .filter(|id| {
                let mut keep = all.clone();
                keep.remove(id);
                let without = System::build(me, &index, &scope, Some(&keep));
                let rows = without.eval(&x);
                // a constraint that gives no rows (what it names is gone) repeats nothing
                rows.len() < r0.len() && rank_of(&rows, &without) == rank
            })
            .collect()
    }

    /// A dimension that does not drive only reports: its number is what the geometry has.
    /// (An expression it was given while it drove is set aside, because it would otherwise
    /// overwrite the measured number the next time the dimensions are worked out. It comes
    /// back when the dimension drives again: [`KEPT_EXPRESSION`].)
    pub fn refresh_reference_values(&mut self) {
        let fresh: Vec<(u64, f64)> = self
            .constraints
            .values()
            .filter(|c| !c.driving && c.is_dimension())
            .filter_map(|c| self.measure(c).map(|v| (c.id, v)))
            .collect();
        for (id, v) in fresh {
            if let Some(c) = self.constraints.get_mut(&id) {
                c.value = v;
                if !c.expression.is_empty() {
                    let kept = std::mem::take(&mut c.expression);
                    c.extra.insert(KEPT_EXPRESSION.into(), kept.into());
                }
            }
        }
    }
}
