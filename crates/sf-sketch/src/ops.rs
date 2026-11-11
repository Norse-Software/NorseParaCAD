//! Editing drawn geometry: offset, trim, extend, split, fillet and chamfer of
//! corners, and moving, copying, rotating, scaling, mirroring and patterning.
//!
//! Every operation works on lines, circles and arcs (the copying ones also on
//! ellipses and splines); trim, extend, split and offset also on parabolas and
//! hyperbolas (see [`crate::conic`]: their crossings are found numerically, and an
//! offset is a chain of tangent arcs within [`crate::conic::OFFSET_TOLERANCE`]). Geometry that is joined shares a point, so the results
//! are joined the same way: a closed chain that is offset stays closed, and the
//! two halves of a split line meet at one point. What an operation cannot keep
//! true (an equal length that no longer is, a point that has gone) is dropped and
//! reported in [`Edit::dropped_constraints`], never left lying.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::PI;

use crate::conic::{ConicFrame, OffsetPiece};
use crate::model::has_radius;
use crate::{POINT_MERGE_TOL, Sketch, TOL};

pub type Pt = [f64; 2];

/// What an operation did, by id.
#[derive(Debug, Default, Clone)]
pub struct Edit {
    /// Entities that are new.
    pub created: Vec<u64>,
    /// Entities that were there and now are different.
    pub changed: Vec<u64>,
    /// Entities that are gone.
    pub removed: Vec<u64>,
    /// Constraints that are new.
    pub constraints: Vec<u64>,
    /// Constraints that no longer fit and were taken away.
    pub dropped_constraints: Vec<u64>,
}

/// Why an operation was refused: a sentence that names the entities.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct OpError(pub String);

type R<T> = Result<T, OpError>;

fn err<T>(s: impl Into<String>) -> R<T> {
    Err(OpError(s.into()))
}

// ---------------------------------------------------------------- vectors

fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}
fn add(a: Pt, b: Pt) -> Pt {
    [a[0] + b[0], a[1] + b[1]]
}
fn mul(a: Pt, k: f64) -> Pt {
    [a[0] * k, a[1] * k]
}
fn dot(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: Pt, b: Pt) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn len(a: Pt) -> f64 {
    a[0].hypot(a[1])
}
fn dist(a: Pt, b: Pt) -> f64 {
    len(sub(a, b))
}
fn unit(a: Pt) -> Pt {
    let n = len(a);
    [a[0] / n, a[1] / n]
}
fn left(a: Pt) -> Pt {
    [-a[1], a[0]]
}
fn angle_of(a: Pt) -> f64 {
    a[1].atan2(a[0])
}
fn wrap(a: f64) -> f64 {
    a.rem_euclid(2.0 * PI)
}
fn polar(c: Pt, r: f64, a: f64) -> Pt {
    [c[0] + r * a.cos(), c[1] + r * a.sin()]
}

// ----------------------------------------------------------------- curves

/// The geometry of a line, circle or arc, for working out where they meet.
#[derive(Clone, Copy, Debug)]
enum Curve {
    Line(Pt, Pt),
    Circle(Pt, f64),
    /// Centre, radius, start angle, and the sweep (counter-clockwise, 0 to 2 pi).
    Arc(Pt, f64, f64, f64),
    /// A parabola or hyperbola from its start to its end, both as `v` (the distance across its
    /// axis). The parameter is the change in `v` from the start, in the direction of the end.
    Conic(ConicFrame, f64, f64),
}

/// +1 when a conic piece from `vs` to `ve` runs towards larger `v`.
fn conic_sign(vs: f64, ve: f64) -> f64 {
    if ve >= vs { 1.0 } else { -1.0 }
}

/// Zero on the whole curve (an infinite line, a full circle, the whole branch), of opposite signs
/// on its two sides.
fn level(c: &Curve, p: Pt) -> f64 {
    match *c {
        Curve::Line(a, b) => cross(unit(sub(b, a)), sub(p, a)),
        Curve::Circle(o, r) | Curve::Arc(o, r, _, _) => dist(p, o) - r,
        Curve::Conic(f, _, _) => f.offset(p),
    }
}

/// How far from `o` the drawn piece of a curve reaches at most.
fn reach_from(c: &Curve, o: Pt) -> f64 {
    match *c {
        Curve::Line(a, b) => dist(a, o).max(dist(b, o)),
        Curve::Circle(m, r) | Curve::Arc(m, r, _, _) => dist(m, o) + r,
        Curve::Conic(f, vs, ve) => dist(f.at(vs), o)
            .max(dist(f.at(ve), o))
            .max(dist(f.origin, o) + f.size),
    }
}

impl Curve {
    /// The size of the parameter range: a length for a line, an angle otherwise.
    fn span(&self) -> f64 {
        match *self {
            Curve::Line(a, b) => dist(a, b),
            Curve::Circle(..) => 2.0 * PI,
            Curve::Arc(_, _, _, sweep) => sweep,
            Curve::Conic(_, vs, ve) => (ve - vs).abs(),
        }
    }

    /// How close to an end of the range counts as being at it.
    fn eps(&self) -> f64 {
        match self {
            Curve::Line(..) => 1e-7,
            _ => 1e-8,
        }
    }

    fn at(&self, u: f64) -> Pt {
        match *self {
            Curve::Line(a, b) => add(a, mul(unit(sub(b, a)), u)),
            Curve::Circle(c, r) => polar(c, r, u),
            Curve::Arc(c, r, a0, _) => polar(c, r, a0 + u),
            Curve::Conic(f, vs, ve) => f.at(vs + conic_sign(vs, ve) * u),
        }
    }

    /// The parameter of the point of the curve nearest to `p`. On a line or an
    /// arc it is held to the range; on a circle it goes round.
    fn u_of(&self, p: Pt) -> f64 {
        match *self {
            Curve::Line(a, b) => {
                let d = sub(b, a);
                (dot(sub(p, a), d) / len(d)).clamp(0.0, len(d))
            }
            Curve::Circle(c, _) => wrap(angle_of(sub(p, c))),
            Curve::Arc(c, _, a0, sweep) => {
                let s = wrap(angle_of(sub(p, c)) - a0);
                if s <= sweep {
                    s
                } else if s - sweep < 2.0 * PI - s {
                    sweep
                } else {
                    0.0
                }
            }
            Curve::Conic(f, vs, ve) => {
                // a point on the curve is told by its place across the axis; another by the
                // nearest point of the piece
                let v = if f.offset(p).abs() < 1e-9 {
                    f.local(p).1
                } else {
                    f.nearest(p, vs, ve)
                };
                ((v - vs) * conic_sign(vs, ve)).clamp(0.0, (ve - vs).abs())
            }
        }
    }

    /// Whether the point (taken to be on the full line or circle) is on the
    /// piece of it that is drawn.
    fn holds(&self, p: Pt) -> bool {
        match *self {
            Curve::Line(a, b) => {
                let d = sub(b, a);
                let u = dot(sub(p, a), d) / len(d);
                u >= -1e-7 && u <= len(d) + 1e-7
            }
            Curve::Circle(..) => true,
            Curve::Arc(c, _, a0, sweep) => {
                let s = wrap(angle_of(sub(p, c)) - a0);
                s <= sweep + 1e-9 || s >= 2.0 * PI - 1e-9
            }
            Curve::Conic(f, vs, ve) => {
                let u = (f.local(p).1 - vs) * conic_sign(vs, ve);
                let slack = 1e-7 * (ve - vs).abs().max(1.0);
                u >= -slack && u <= (ve - vs).abs() + slack
            }
        }
    }

    /// Where this curve, taken whole (an infinite line, a full circle), meets
    /// another taken whole.
    fn meets(&self, other: &Curve) -> Vec<Pt> {
        // a conic: walked in small steps, looking for where the other curve's side changes. This
        // one is walked far enough to reach every place of the other's drawn piece (so an extend
        // finds what lies beyond its end); another one only along its drawn piece.
        if let Curve::Conic(f, vs, ve) = *self {
            let m = reach_from(other, f.origin);
            let (lo, hi) = (vs.min(ve).min(-m), vs.max(ve).max(m));
            return f
                .crossings(lo, hi, |p| level(other, p))
                .into_iter()
                .map(|v| f.at(v))
                .collect();
        }
        if let Curve::Conic(f, vs, ve) = *other {
            let pad = 1e-6 * (ve - vs).abs().max(1.0);
            let (lo, hi) = (vs.min(ve) - pad, vs.max(ve) + pad);
            return f
                .crossings(lo, hi, |p| level(self, p))
                .into_iter()
                .map(|v| f.at(v))
                .collect();
        }
        let full = |c: &Curve| match *c {
            Curve::Line(a, b) => (Some((a, b)), None),
            Curve::Circle(c, r) | Curve::Arc(c, r, _, _) => (None, Some((c, r))),
            Curve::Conic(..) => (None, None),
        };
        match (full(self), full(other)) {
            ((Some(l1), _), (Some(l2), _)) => line_line(l1, l2),
            ((Some(l), _), (_, Some(c))) | ((_, Some(c)), (Some(l), _)) => line_circle(l, c),
            ((_, Some(c1)), (_, Some(c2))) => circle_circle(c1, c2),
            _ => vec![],
        }
    }
}

fn line_line((p1, q1): (Pt, Pt), (p2, q2): (Pt, Pt)) -> Vec<Pt> {
    let (d1, d2) = (sub(q1, p1), sub(q2, p2));
    let den = cross(d1, d2);
    if den.abs() <= 1e-12 * len(d1) * len(d2) {
        return vec![];
    }
    let t = cross(sub(p2, p1), d2) / den;
    vec![add(p1, mul(d1, t))]
}

fn line_circle((p, q): (Pt, Pt), (c, r): (Pt, f64)) -> Vec<Pt> {
    let d = unit(sub(q, p));
    let foot = add(p, mul(d, dot(sub(c, p), d)));
    let h2 = r * r - dist(foot, c).powi(2);
    if h2 < -1e-9 * r * r {
        return vec![];
    }
    let h = h2.max(0.0).sqrt();
    if h < 1e-7 {
        vec![foot]
    } else {
        vec![add(foot, mul(d, h)), sub(foot, mul(d, h))]
    }
}

fn circle_circle((c1, r1): (Pt, f64), (c2, r2): (Pt, f64)) -> Vec<Pt> {
    let d = dist(c1, c2);
    let slack = 1e-9 * (r1 + r2).max(1.0);
    if d < 1e-12 || d > r1 + r2 + slack || d < (r1 - r2).abs() - slack {
        return vec![];
    }
    let a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
    let h = (r1 * r1 - a * a).max(0.0).sqrt();
    let axis = unit(sub(c2, c1));
    let base = add(c1, mul(axis, a));
    if h < 1e-7 {
        vec![base]
    } else {
        vec![add(base, mul(left(axis), h)), sub(base, mul(left(axis), h))]
    }
}

/// Where another entity crosses one: the parameter along it, the point, the crossing entity.
type Crossing = (f64, Pt, u64);

/// Entity kinds the operations that cut and join understand.
fn is_cuttable(kind: &str) -> bool {
    matches!(kind, "line" | "circle" | "arc" | "parabola" | "hyperbola")
}

impl Sketch {
    fn entity_label(&self, id: u64) -> String {
        match self.entities.get(&id) {
            Some(e) => format!("{} {id}", e.kind.replace('_', " ")),
            None => format!("entity {id}"),
        }
    }

    fn need(&self, id: u64) -> R<&crate::Entity> {
        self.entities
            .get(&id)
            .ok_or_else(|| OpError(format!("There is no entity {id}.")))
    }

    fn xy(&self, pid: u64) -> R<Pt> {
        self.points
            .get(&pid)
            .map(|p| [p.x, p.y])
            .ok_or_else(|| OpError(format!("There is no point {pid}.")))
    }

    /// The geometry of a line, circle or arc, or `None` for other entities.
    fn curve(&self, id: u64) -> R<Curve> {
        let e = self.need(id)?;
        let at = |i: usize| -> R<Pt> {
            self.xy(*e
                .points
                .get(i)
                .ok_or_else(|| OpError(format!("{} has too few points.", self.entity_label(id))))?)
        };
        match e.kind.as_str() {
            "line" => {
                let (a, b) = (at(0)?, at(1)?);
                if dist(a, b) < TOL {
                    return err(format!("{} has no length.", self.entity_label(id)));
                }
                Ok(Curve::Line(a, b))
            }
            "circle" => {
                if e.radius < TOL {
                    return err(format!("{} has no radius.", self.entity_label(id)));
                }
                Ok(Curve::Circle(at(0)?, e.radius))
            }
            "arc" => {
                if e.radius < TOL {
                    return err(format!("{} has no radius.", self.entity_label(id)));
                }
                let (a0, a1) = self.arc_angles(id).ok_or_else(|| {
                    OpError(format!("{} is not well formed.", self.entity_label(id)))
                })?;
                // a clockwise arc covers the same stretch as the counter-clockwise one from its end
                let (a0, sweep) = if e.ccw { (a0, a1 - a0) } else { (a1, a0 - a1) };
                Ok(Curve::Arc(at(0)?, e.radius, a0, sweep))
            }
            "parabola" | "hyperbola" => {
                let (Some(f), Some((vs, ve))) = (self.conic_frame(id), self.conic_range(id)) else {
                    return err(format!("{} is not well formed.", self.entity_label(id)));
                };
                if (ve - vs).abs() < TOL {
                    return err(format!("{} has no length.", self.entity_label(id)));
                }
                Ok(Curve::Conic(f, vs, ve))
            }
            other => err(format!(
                "{} is a {}: this works on lines, circles, arcs, parabolas and hyperbolas.",
                self.entity_label(id),
                other.replace('_', " ")
            )),
        }
    }

    /// Make every arc run counter-clockwise by swapping the ends of one that
    /// does not: the same arc, written the usual way.
    fn normalise_arc(&mut self, id: u64) {
        if let Some(e) = self.entities.get_mut(&id)
            && e.kind == "arc"
            && !e.ccw
            && e.points.len() == 3
        {
            e.points.swap(1, 2);
            e.ccw = true;
        }
    }

    /// A point at this place: one that is already there, or a new one that is
    /// held on `on` (a point where one entity cuts another stays on it).
    fn node(&mut self, p: Pt, on: Option<u64>, edit: &mut Edit) -> u64 {
        if let Some(id) = self.point_at(p[0], p[1], POINT_MERGE_TOL) {
            return id;
        }
        let id = self.add_point(p[0], p[1], false);
        if let Some(o) = on {
            edit.constraints
                .push(self.constrain("point_on", &[id], &[o]));
        }
        id
    }

    /// Like [`Sketch::node`], but never one of `avoid` (the vertex, focus or centre of a conic,
    /// which must not become one of its ends).
    fn node_avoiding(&mut self, p: Pt, on: Option<u64>, avoid: &[u64], edit: &mut Edit) -> u64 {
        match self.point_at(p[0], p[1], POINT_MERGE_TOL) {
            Some(id) if !avoid.contains(&id) => id,
            _ => {
                let id = self.add_point(p[0], p[1], false);
                if let Some(o) = on {
                    edit.constraints
                        .push(self.constrain("point_on", &[id], &[o]));
                }
                id
            }
        }
    }

    /// The points of an entity that are not its ends: the frame of a parabola or hyperbola.
    fn frame_points(&self, id: u64) -> Vec<u64> {
        match self.entities.get(&id) {
            Some(e) if crate::conic::is_conic(&e.kind) => e.points[..2].to_vec(),
            _ => vec![],
        }
    }

    fn used_by_entities(&self, pid: u64) -> bool {
        self.entities.values().any(|e| e.points.contains(&pid))
    }

    /// Take away points that no entity uses any more, with the constraints that
    /// were holding them.
    fn release(&mut self, pts: &[u64], edit: &mut Edit) {
        for &p in pts {
            if self.used_by_entities(p) || self.points.get(&p).is_none_or(|pt| pt.origin) {
                continue;
            }
            let held: Vec<u64> = self
                .constraints
                .values()
                .filter(|c| c.points.contains(&p))
                .map(|c| c.id)
                .collect();
            for c in held {
                self.constraints.shift_remove(&c);
                edit.dropped_constraints.push(c);
            }
            self.points.shift_remove(&p);
        }
    }

    /// Drop the constraints of this kind that name the entity.
    fn scrub(&mut self, entity: u64, kinds: &[&str], edit: &mut Edit) {
        let gone: Vec<u64> = self
            .constraints
            .values()
            .filter(|c| c.entities.contains(&entity) && kinds.contains(&c.kind.as_str()))
            .map(|c| c.id)
            .collect();
        for c in gone {
            self.constraints.shift_remove(&c);
            edit.dropped_constraints.push(c);
        }
    }

    /// The same constraints for a second piece: what stays true of a part of the
    /// original (level, upright, parallel ...) is said of the new piece too.
    fn echo(&mut self, from: u64, to: u64, edit: &mut Edit) {
        let copies: Vec<(String, Vec<u64>, Vec<u64>)> = self
            .constraints
            .values()
            .filter(|c| {
                c.entities.contains(&from)
                    && matches!(
                        c.kind.as_str(),
                        "horizontal" | "vertical" | "parallel" | "perpendicular" | "collinear"
                    )
            })
            .map(|c| {
                (
                    c.kind.clone(),
                    c.points.clone(),
                    c.entities
                        .iter()
                        .map(|&e| if e == from { to } else { e })
                        .collect(),
                )
            })
            .collect();
        for (kind, points, entities) in copies {
            if let Ok(id) = self.add_constraint(&kind, &points, &entities, 0.0, "") {
                edit.constraints.push(id);
            }
        }
    }

    // ------------------------------------------------------------- the cuts

    /// Where the other entities cross this one: parameter along it, the point,
    /// and the entity that crosses. Crossings at the very ends of a line or arc
    /// are left out, since they cut nothing.
    fn crossings(&self, id: u64) -> R<(Curve, Vec<Crossing>)> {
        let me = self.curve(id)?;
        let mut found: Vec<Crossing> = Vec::new();
        for (&oid, o) in &self.entities {
            if oid == id || !is_cuttable(&o.kind) {
                continue;
            }
            let Ok(other) = self.curve(oid) else { continue };
            for p in me.meets(&other) {
                if me.holds(p) && other.holds(p) {
                    found.push((me.u_of(p), p, oid));
                }
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        let span = me.span();
        let eps = me.eps();
        let circle = matches!(me, Curve::Circle(..));
        found.retain(|f| circle || (f.0 > eps && f.0 < span - eps));
        // two entities meeting this one at the same place are one cut
        found.dedup_by(|b, a| (b.0 - a.0).abs() <= eps);
        if circle
            && found.len() > 1
            && (found[0].0 + 2.0 * PI - found[found.len() - 1].0).abs() <= eps
        {
            found.pop();
        }
        Ok((me, found))
    }

    /// Remove the piece of a line, arc or circle that holds `at`, between the
    /// nearest crossings on either side of it. A line or arc cut in the middle
    /// becomes two; a circle cut at two crossings or more becomes an arc.
    pub fn trim(&mut self, id: u64, at: Pt) -> R<Edit> {
        self.need(id)?;
        self.normalise_arc(id);
        let (me, cuts) = self.crossings(id)?;
        if cuts.is_empty() {
            return err(format!(
                "{} does not cross anything, so there is nothing to trim it to; remove it instead.",
                self.entity_label(id)
            ));
        }
        let mut edit = Edit::default();
        let u0 = me.u_of(at);
        if let Curve::Circle(_, r) = me {
            if cuts.len() < 2 {
                return err(format!(
                    "{} is crossed only once, so trimming would leave nothing: it needs two crossings.",
                    self.entity_label(id)
                ));
            }
            // the cut before and the cut after the pick, going round
            let before = cuts
                .iter()
                .rev()
                .find(|c| c.0 < u0)
                .unwrap_or(&cuts[cuts.len() - 1]);
            let after = cuts.iter().find(|c| c.0 > u0).unwrap_or(&cuts[0]);
            // what is kept runs from `after` round to `before`
            let start = self.node(after.1, Some(after.2), &mut edit);
            let end = self.node(before.1, Some(before.2), &mut edit);
            let centre = self.need(id)?.points[0];
            let e = self.entities.get_mut(&id).expect("checked");
            e.kind = "arc".to_owned();
            e.points = vec![centre, start, end];
            e.radius = r;
            e.ccw = true;
            edit.changed.push(id);
            return Ok(edit);
        }
        let before = cuts.iter().rev().find(|c| c.0 < u0);
        let after = cuts.iter().find(|c| c.0 > u0);
        let (start_idx, end_idx) = self.ends_of(id)?;
        let old: Vec<u64> = self.need(id)?.points.clone();
        let avoid = self.frame_points(id);
        match (before, after) {
            (Some(b), Some(a)) => {
                // cut out the middle: this one keeps its start, a new one gets its end
                let to_b = self.node_avoiding(b.1, Some(b.2), &avoid, &mut edit);
                let from_a = self.node_avoiding(a.1, Some(a.2), &avoid, &mut edit);
                let new = self.clone_entity(id, &mut edit);
                self.entities.get_mut(&id).expect("checked").points[end_idx] = to_b;
                self.entities.get_mut(&new).expect("made").points[start_idx] = from_a;
                self.finish_split(id, new, &mut edit);
            }
            (None, Some(a)) => {
                let from_a = self.node_avoiding(a.1, Some(a.2), &avoid, &mut edit);
                self.entities.get_mut(&id).expect("checked").points[start_idx] = from_a;
                self.after_shortening(id, &mut edit);
            }
            (Some(b), None) => {
                let to_b = self.node_avoiding(b.1, Some(b.2), &avoid, &mut edit);
                self.entities.get_mut(&id).expect("checked").points[end_idx] = to_b;
                self.after_shortening(id, &mut edit);
            }
            (None, None) => unreachable!("there is at least one cut"),
        }
        edit.changed.push(id);
        self.release(&old, &mut edit);
        Ok(edit)
    }

    /// Which entries of `points` are the start and the end of this entity.
    fn ends_of(&self, id: u64) -> R<(usize, usize)> {
        match self.need(id)?.kind.as_str() {
            "line" => Ok((0, 1)),
            "arc" => Ok((1, 2)),
            "parabola" | "hyperbola" => Ok((2, 3)),
            _ => err(format!("{} has no ends.", self.entity_label(id))),
        }
    }

    /// An entity of the same kind and radius with the same points; the caller
    /// replaces the points that differ.
    fn clone_entity(&mut self, id: u64, edit: &mut Edit) -> u64 {
        let mut e = self.entities[&id].clone();
        e.id = self.new_id();
        e.extra = Default::default();
        let new = e.id;
        self.entities.insert(new, e);
        edit.created.push(new);
        new
    }

    /// Two pieces of one entity: each says what stays true of it.
    fn finish_split(&mut self, first: u64, second: u64, edit: &mut Edit) {
        // one centre, or one hyperbola's frame: the same radius (b) keeps them one curve
        let round = matches!(self.entities[&first].kind.as_str(), "arc" | "hyperbola");
        self.scrub(first, &["equal", "midpoint"], edit);
        self.echo(first, second, edit);
        if round {
            // one centre, so the same radius keeps them one circle
            let id = self.constrain("equal", &[], &[first, second]);
            edit.constraints.push(id);
        }
    }

    /// An entity that is now shorter is not the length it was.
    fn after_shortening(&mut self, id: u64, edit: &mut Edit) {
        self.scrub(id, &["equal", "midpoint"], edit);
    }

    /// Make a line or arc longer at its start or end, to the first entity that
    /// is in the way. `at_start` picks the end.
    pub fn extend(&mut self, id: u64, at_start: bool) -> R<Edit> {
        self.need(id)?;
        if self.entities[&id].kind == "circle" {
            return err("A circle has no ends to extend.");
        }
        self.normalise_arc(id);
        let me = self.curve(id)?;
        let (start_idx, end_idx) = self.ends_of(id)?;
        let span = me.span();
        // how far past the chosen end each candidate lies
        let mut best: Option<(f64, Pt, u64)> = None;
        for (&oid, o) in &self.entities {
            if oid == id || !is_cuttable(&o.kind) {
                continue;
            }
            let Ok(other) = self.curve(oid) else { continue };
            for p in me.meets(&other) {
                if !other.holds(p) {
                    continue;
                }
                let ahead = match me {
                    Curve::Line(a, b) => {
                        let d = unit(sub(b, a));
                        let along = dot(sub(p, a), d);
                        if at_start { -along } else { along - span }
                    }
                    Curve::Arc(c, _, a0, sweep) => {
                        let s = wrap(angle_of(sub(p, c)) - a0);
                        if s <= sweep + 1e-9 {
                            continue;
                        }
                        if at_start { 2.0 * PI - s } else { s - sweep }
                    }
                    Curve::Conic(f, vs, ve) => {
                        let u = (f.local(p).1 - vs) * conic_sign(vs, ve);
                        if at_start { -u } else { u - span }
                    }
                    Curve::Circle(..) => continue,
                };
                if ahead > me.eps() && best.as_ref().is_none_or(|b| ahead < b.0) {
                    best = Some((ahead, p, oid));
                }
            }
        }
        let Some((_, p, target)) = best else {
            return err(format!(
                "Nothing is in the way: {} does not reach another entity from its {}.",
                self.entity_label(id),
                if at_start { "start" } else { "end" }
            ));
        };
        let mut edit = Edit::default();
        let avoid = self.frame_points(id);
        let node = self.node_avoiding(p, Some(target), &avoid, &mut edit);
        let idx = if at_start { start_idx } else { end_idx };
        let old = self.entities[&id].points[idx];
        self.entities.get_mut(&id).expect("checked").points[idx] = node;
        self.after_shortening(id, &mut edit);
        edit.changed.push(id);
        self.release(&[old], &mut edit);
        Ok(edit)
    }

    /// Which end of a line or arc is nearer to a point: true for the start.
    pub fn nearer_start(&self, id: u64, near: Pt) -> R<bool> {
        let (s, e) = self.ends_of(id)?;
        let pts = &self.need(id)?.points;
        let (a, b) = (self.xy(pts[s])?, self.xy(pts[e])?);
        Ok(dist(a, near) < dist(b, near))
    }

    /// Cut a line or arc in two at the point of it nearest to `at`.
    pub fn split(&mut self, id: u64, at: Pt) -> R<Edit> {
        self.need(id)?;
        if self.entities[&id].kind == "circle" {
            return err("A circle has no ends to split at: trim it between two crossings instead.");
        }
        self.normalise_arc(id);
        let me = self.curve(id)?;
        let u = me.u_of(at);
        if u <= me.eps() || u >= me.span() - me.eps() {
            return err(format!(
                "The split point is at an end of {}, so it would not be cut in two.",
                self.entity_label(id)
            ));
        }
        let (start_idx, end_idx) = self.ends_of(id)?;
        let mut edit = Edit::default();
        let p = me.at(u);
        // not welded: a point already there that is somewhere else on top of it is another matter
        // (but never a conic's own vertex, focus or centre)
        let avoid = self.frame_points(id);
        let mid = match self.point_at(p[0], p[1], POINT_MERGE_TOL) {
            Some(existing) if !avoid.contains(&existing) => existing,
            _ => self.add_point(p[0], p[1], false),
        };
        let new = self.clone_entity(id, &mut edit);
        self.entities.get_mut(&id).expect("checked").points[end_idx] = mid;
        self.entities.get_mut(&new).expect("made").points[start_idx] = mid;
        self.finish_split(id, new, &mut edit);
        edit.changed.push(id);
        Ok(edit)
    }

    // ------------------------------------------------------------- corners

    /// The corner that a fillet or chamfer is made at: the point, and the two
    /// lines that end there. Either two lines are named, or a place: the nearest
    /// point where exactly two lines end.
    fn corner(&self, lines: Option<[u64; 2]>, near: Option<Pt>) -> R<(u64, u64, u64)> {
        if let Some([a, b]) = lines {
            for l in [a, b] {
                if self.need(l)?.kind != "line" {
                    return err(format!(
                        "{} is not a line: a corner here is made of two lines.",
                        self.entity_label(l)
                    ));
                }
            }
            if a == b {
                return err("Name two different lines.");
            }
            let (pa, pb) = (&self.entities[&a].points, &self.entities[&b].points);
            let shared: Vec<u64> = pa.iter().copied().filter(|p| pb.contains(p)).collect();
            return match shared.as_slice() {
                [p] => Ok((*p, a, b)),
                [] => err(format!(
                    "Lines {a} and {b} do not meet: they share no end point."
                )),
                _ => err(format!(
                    "Lines {a} and {b} share both ends; there is no corner."
                )),
            };
        }
        let near =
            near.ok_or_else(|| OpError("Say where the corner is, or name its two lines.".into()))?;
        let mut best: Option<(f64, u64, u64, u64)> = None;
        let mut at_point: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for e in self.entities.values().filter(|e| e.kind == "line") {
            for &p in &e.points {
                at_point.entry(p).or_default().push(e.id);
            }
        }
        for (p, ls) in at_point {
            if ls.len() == 2
                && let Ok(xy) = self.xy(p)
            {
                let d = dist(xy, near);
                if best.as_ref().is_none_or(|b| d < b.0) {
                    best = Some((d, p, ls[0], ls[1]));
                }
            }
        }
        best.map(|(_, p, a, b)| (p, a, b))
            .ok_or_else(|| OpError("There is no corner of two lines in this sketch.".to_owned()))
    }

    /// The other end of a line, seen from one of its ends.
    fn far_end(&self, line: u64, from: u64) -> R<u64> {
        let pts = &self.need(line)?.points;
        Ok(if pts[0] == from { pts[1] } else { pts[0] })
    }

    /// The two lines of a corner as unit directions pointing away from it, with
    /// their lengths and the angle between them.
    #[allow(clippy::type_complexity)]
    fn corner_shape(&self, corner: u64, a: u64, b: u64) -> R<(Pt, [Pt; 2], [f64; 2], f64)> {
        let p = self.xy(corner)?;
        let (pa, pb) = (
            self.xy(self.far_end(a, corner)?)?,
            self.xy(self.far_end(b, corner)?)?,
        );
        let (da, db) = (sub(pa, p), sub(pb, p));
        let (la, lb) = (len(da), len(db));
        if la < TOL || lb < TOL {
            return err("A line at this corner has no length.");
        }
        let (ua, ub) = (unit(da), unit(db));
        if cross(ua, ub).abs() < 1e-9 {
            return err(format!(
                "Lines {a} and {b} run along one straight line at their meeting point: there is no corner to round or cut."
            ));
        }
        let theta = dot(ua, ub).clamp(-1.0, 1.0).acos();
        Ok((p, [ua, ub], [la, lb], theta))
    }

    /// Put new end points on the two lines of a corner in place of the corner
    /// point, which goes if nothing else uses it.
    fn cut_corner(
        &mut self,
        corner: u64,
        a: u64,
        b: u64,
        ta: Pt,
        tb: Pt,
        edit: &mut Edit,
    ) -> (u64, u64) {
        let (na, nb) = (
            self.add_point(ta[0], ta[1], false),
            self.add_point(tb[0], tb[1], false),
        );
        for (line, new) in [(a, na), (b, nb)] {
            let e = self.entities.get_mut(&line).expect("checked");
            for p in e.points.iter_mut() {
                if *p == corner {
                    *p = new;
                }
            }
            edit.changed.push(line);
            self.scrub(line, &["equal", "midpoint"], edit);
        }
        self.release(&[corner], edit);
        (na, nb)
    }

    /// Round a corner of two lines with a tangent arc of the given radius. The
    /// lines are shortened to the tangent points, and tangent constraints hold the
    /// arc to them. With `dimension` the radius is also given as a dimension.
    pub fn fillet_corner(
        &mut self,
        lines: Option<[u64; 2]>,
        near: Option<Pt>,
        radius: f64,
        dimension: bool,
    ) -> R<Edit> {
        let (corner, a, b) = self.corner(lines, near)?;
        let (p, [ua, ub], [la, lb], theta) = self.corner_shape(corner, a, b)?;
        let t = radius / (theta / 2.0).tan();
        for (line, l) in [(a, la), (b, lb)] {
            if t >= l - 1e-9 {
                return err(format!(
                    "A radius of {radius} needs {t:.4} of line {line} on each side of the corner, but line {line} is only {l:.4} long."
                ));
            }
        }
        let ta = add(p, mul(ua, t));
        let tb = add(p, mul(ub, t));
        let centre = add(p, mul(unit(add(ua, ub)), radius / (theta / 2.0).sin()));
        let mut edit = Edit::default();
        let (na, nb) = self.cut_corner(corner, a, b, ta, tb, &mut edit);
        let c = self.add_point(centre[0], centre[1], false);
        let ccw = cross(sub(ta, centre), sub(tb, centre)) > 0.0;
        let (s, e) = if ccw { (na, nb) } else { (nb, na) };
        let arc = self.add_entity("arc", vec![c, s, e], radius, false);
        edit.created.push(arc);
        edit.constraints
            .push(self.constrain("tangent", &[], &[a, arc]));
        edit.constraints
            .push(self.constrain("tangent", &[], &[b, arc]));
        if dimension && let Ok(id) = self.add_constraint("radius", &[], &[arc], radius, "") {
            edit.constraints.push(id);
        }
        Ok(edit)
    }

    /// Cut a corner of two lines with a straight line, `da` along the first line
    /// from the corner and `db` along the second.
    pub fn chamfer_corner(
        &mut self,
        lines: Option<[u64; 2]>,
        near: Option<Pt>,
        da: f64,
        db: f64,
    ) -> R<Edit> {
        let (corner, a, b) = self.corner(lines, near)?;
        let (p, [ua, ub], [la, lb], _) = self.corner_shape(corner, a, b)?;
        for (line, l, d) in [(a, la, da), (b, lb, db)] {
            if d >= l - 1e-9 {
                return err(format!(
                    "A chamfer distance of {d} is as long as line {line} ({l:.4}) or longer."
                ));
            }
        }
        let mut edit = Edit::default();
        let (na, nb) = self.cut_corner(
            corner,
            a,
            b,
            add(p, mul(ua, da)),
            add(p, mul(ub, db)),
            &mut edit,
        );
        let cut = self.add_line_ids(na, nb, false);
        edit.created.push(cut);
        Ok(edit)
    }
}

// -------------------------------------------------------------- transforms

/// A change of place that keeps shapes: it can be a shift, a turn, a uniform
/// scaling or a reflection.
#[derive(Debug, Clone, Copy)]
pub enum Move {
    Shift(Pt),
    Rotate {
        about: Pt,
        angle: f64,
    },
    Scale {
        about: Pt,
        factor: f64,
    },
    /// A reflection in the line through `through` along `direction`.
    Mirror {
        through: Pt,
        direction: Pt,
    },
}

impl Move {
    pub fn apply(&self, p: Pt) -> Pt {
        match *self {
            Move::Shift(d) => add(p, d),
            Move::Rotate { about, angle } => {
                let v = sub(p, about);
                let (s, c) = angle.sin_cos();
                add(about, [v[0] * c - v[1] * s, v[0] * s + v[1] * c])
            }
            Move::Scale { about, factor } => add(about, mul(sub(p, about), factor)),
            Move::Mirror { through, direction } => {
                let d = unit(direction);
                let v = sub(p, through);
                let along = mul(d, dot(v, d));
                add(through, sub(mul(along, 2.0), v))
            }
        }
    }

    fn factor(&self) -> f64 {
        match *self {
            Move::Scale { factor, .. } => factor,
            _ => 1.0,
        }
    }

    fn reverses(&self) -> bool {
        matches!(self, Move::Mirror { .. })
    }
}

fn copyable(kind: &str) -> bool {
    matches!(
        kind,
        "line" | "circle" | "arc" | "ellipse" | "elliptic_arc" | "spline" | "point"
    )
}

impl Sketch {
    fn checked_entities(&self, ids: &[u64]) -> R<Vec<u64>> {
        if ids.is_empty() {
            return err("Name at least one entity.");
        }
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for &id in ids {
            let e = self.need(id)?;
            if !copyable(&e.kind) {
                return err(format!(
                    "{} cannot be moved or copied.",
                    self.entity_label(id)
                ));
            }
            if seen.insert(id) {
                out.push(id);
            }
        }
        Ok(out)
    }

    /// Change the place of entities where they are. Points they share with
    /// others come along, and constraints still hold afterwards, so the result is
    /// as close to the new place as they allow. A fixed point refuses.
    pub fn transform(&mut self, ids: &[u64], mv: &Move) -> R<Edit> {
        let ids = self.checked_entities(ids)?;
        let mut points: Vec<u64> = Vec::new();
        for &id in &ids {
            for &p in &self.entities[&id].points {
                if !points.contains(&p) {
                    points.push(p);
                }
            }
        }
        for &p in &points {
            if self.points.get(&p).is_some_and(|pt| pt.fixed) {
                return err(format!(
                    "Point {p} is fixed, so what it belongs to cannot be moved; remove the fix first."
                ));
            }
        }
        for &p in &points {
            let pt = self.points.get_mut(&p).expect("listed");
            let q = mv.apply([pt.x, pt.y]);
            (pt.x, pt.y) = (q[0], q[1]);
        }
        for &id in &ids {
            let e = self.entities.get_mut(&id).expect("listed");
            if has_radius(&e.kind) {
                e.radius *= mv.factor();
            }
        }
        Ok(Edit {
            changed: ids,
            ..Edit::default()
        })
    }

    /// Copies of entities, placed by `mv`. A copy's points are joined to a point
    /// already at that place, so a copy that touches something is joined to it, and
    /// entities that shared a point share the copy of it. With `mirror_axis` the
    /// copied points are held symmetric to the old ones about that line, and
    /// equal radii are held equal.
    pub fn copy_moved(&mut self, ids: &[u64], mv: &Move, mirror_axis: Option<u64>) -> R<Edit> {
        let ids = self.checked_entities(ids)?;
        let mut edit = Edit::default();
        let mut map: HashMap<u64, u64> = HashMap::new();
        let mut pairs: Vec<(u64, u64)> = Vec::new();
        let mut fresh = |sk: &mut Sketch, pid: u64, map: &mut HashMap<u64, u64>| -> u64 {
            if let Some(&n) = map.get(&pid) {
                return n;
            }
            let at = sk.points.get(&pid).map_or([0.0, 0.0], |p| [p.x, p.y]);
            let q = mv.apply(at);
            let n = sk.point_for(q[0], q[1], true);
            map.insert(pid, n);
            if n != pid {
                pairs.push((pid, n));
            }
            n
        };
        let mut made = Vec::new();
        for &id in &ids {
            let src = self.entities[&id].clone();
            let mut points: Vec<u64> = src
                .points
                .iter()
                .map(|&p| fresh(self, p, &mut map))
                .collect();
            if mv.reverses() {
                // a reflected arc runs the other way round: keep it counter-clockwise
                match src.kind.as_str() {
                    "arc" => points.swap(1, 2),
                    "elliptic_arc" => points.swap(2, 3),
                    _ => {}
                }
            }
            let mut e = src;
            e.id = self.new_id();
            e.points = points;
            e.extra = Default::default();
            if has_radius(&e.kind) {
                e.radius *= mv.factor();
            }
            made.push((id, e.id));
            edit.created.push(e.id);
            self.entities.insert(e.id, e);
        }
        if let Some(axis) = mirror_axis {
            for (old, new) in pairs {
                edit.constraints.push(
                    self.add_constraint("symmetric", &[old, new], &[axis], 0.0, "")
                        .expect("known"),
                );
            }
            for (old, new) in made {
                if matches!(self.entities[&old].kind.as_str(), "circle" | "arc") {
                    edit.constraints
                        .push(self.constrain("equal", &[], &[old, new]));
                }
            }
        }
        Ok(edit)
    }

    /// The reflection that mirrors in the sketch's X axis, its Y axis, or a line
    /// of the sketch.
    pub fn mirror_move(&self, axis: &MirrorAxis) -> R<Move> {
        match *axis {
            MirrorAxis::X => Ok(Move::Mirror {
                through: [0.0, 0.0],
                direction: [1.0, 0.0],
            }),
            MirrorAxis::Y => Ok(Move::Mirror {
                through: [0.0, 0.0],
                direction: [0.0, 1.0],
            }),
            MirrorAxis::Line(id) => {
                if self.need(id)?.kind != "line" {
                    return err(format!(
                        "{} is not a line, so it cannot be a mirror axis.",
                        self.entity_label(id)
                    ));
                }
                let Curve::Line(a, b) = self.curve(id)? else {
                    unreachable!("a line")
                };
                Ok(Move::Mirror {
                    through: a,
                    direction: sub(b, a),
                })
            }
        }
    }
}

/// What to mirror in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorAxis {
    X,
    Y,
    Line(u64),
}

// ------------------------------------------------------------------ offset

/// Which side of a chain an offset goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Left of the chain, walking it from its first end (a circle's left is inside).
    Left,
    Right,
    Both,
    /// Into a closed loop.
    Inside,
    /// Out of a closed loop.
    Outside,
}

/// One entity of a walked chain, and which way the walk goes along it.
#[derive(Clone, Copy)]
struct Step {
    id: u64,
    forward: bool,
    curve: Curve,
}

impl Step {
    /// The curve as walked: a line from where the walk enters it, an arc as it
    /// is when walked forwards (counter-clockwise) or backwards.
    fn walk_start(&self) -> Pt {
        match (self.curve, self.forward) {
            (Curve::Line(a, b), f) => {
                if f {
                    a
                } else {
                    b
                }
            }
            (c @ Curve::Arc(..), f) => c.at(if f { 0.0 } else { c.span() }),
            (c, _) => c.at(0.0),
        }
    }

    fn walk_end(&self) -> Pt {
        match (self.curve, self.forward) {
            (Curve::Line(a, b), f) => {
                if f {
                    b
                } else {
                    a
                }
            }
            (c @ Curve::Arc(..), f) => c.at(if f { c.span() } else { 0.0 }),
            (c, _) => c.at(0.0),
        }
    }

    /// The curve shifted to its left (negative: right) by `delta`; `None` when
    /// an arc's radius would reach zero.
    fn shifted(&self, delta: f64) -> Option<Curve> {
        match self.curve {
            Curve::Line(a, b) => {
                let (a, b) = if self.forward { (a, b) } else { (b, a) };
                let n = mul(left(unit(sub(b, a))), delta);
                Some(Curve::Line(add(a, n), add(b, n)))
            }
            Curve::Arc(c, r, a0, sweep) => {
                // walked forwards the centre is on the left; walked backwards, on the right
                let r2 = if self.forward { r - delta } else { r + delta };
                (r2 > TOL).then_some(Curve::Arc(c, r2, a0, sweep))
            }
            Curve::Circle(c, r) => {
                let r2 = r - delta;
                (r2 > TOL).then_some(Curve::Circle(c, r2))
            }
            // a conic is offset on its own, as arcs (`Sketch::conic_offset`)
            Curve::Conic(..) => None,
        }
    }
}

impl Sketch {
    /// Which of the chosen entities are joined, as groups. Circles are alone.
    fn chain_groups(&self, ids: &[u64]) -> Vec<Vec<u64>> {
        let mut groups: Vec<Vec<u64>> = Vec::new();
        let ends = |id: u64| -> Vec<u64> {
            let e = &self.entities[&id];
            match e.kind.as_str() {
                "arc" => e.points[1..].to_vec(),
                "line" => e.points.clone(),
                _ => vec![],
            }
        };
        for &id in ids {
            let mine = ends(id);
            let joined: Vec<usize> = groups
                .iter()
                .enumerate()
                .filter(|(_, g)| g.iter().any(|&o| ends(o).iter().any(|p| mine.contains(p))))
                .map(|(i, _)| i)
                .collect();
            let mut merged = vec![id];
            for &i in joined.iter().rev() {
                merged.extend(groups.remove(i));
            }
            groups.push(merged);
        }
        groups
    }

    /// Put a joined group of lines and arcs in walking order. Returns the steps
    /// and whether they close a loop.
    fn walk(&self, group: &[u64]) -> R<(Vec<Step>, bool)> {
        let ends = |id: u64| -> (u64, u64) {
            let e = &self.entities[&id];
            if e.kind == "arc" {
                (e.points[1], e.points[2])
            } else {
                (e.points[0], e.points[1])
            }
        };
        let mut degree: BTreeMap<u64, usize> = BTreeMap::new();
        for &id in group {
            let (a, b) = ends(id);
            *degree.entry(a).or_default() += 1;
            *degree.entry(b).or_default() += 1;
        }
        if let Some((p, _)) = degree.iter().find(|(_, d)| **d > 2) {
            return err(format!(
                "More than two of the chosen entities meet at point {p}: a chain cannot branch."
            ));
        }
        let open_ends: Vec<u64> = degree
            .iter()
            .filter(|(_, d)| **d == 1)
            .map(|(p, _)| *p)
            .collect();
        let closed = open_ends.is_empty();
        if !closed && open_ends.len() != 2 {
            return err("The chosen entities do not form one chain.");
        }
        let mut cur = if closed {
            ends(group[0]).0
        } else {
            open_ends[0]
        };
        let begin = cur;
        let mut used: BTreeSet<u64> = BTreeSet::new();
        let mut steps = Vec::new();
        while used.len() < group.len() {
            let Some(&next) = group.iter().find(|&&id| {
                !used.contains(&id) && {
                    let (a, b) = ends(id);
                    a == cur || b == cur
                }
            }) else {
                break;
            };
            let (a, b) = ends(next);
            let forward = a == cur;
            used.insert(next);
            steps.push(Step {
                id: next,
                forward,
                curve: self.curve(next)?,
            });
            cur = if forward { b } else { a };
        }
        if used.len() != group.len() {
            return err("The chosen entities do not form one chain.");
        }
        Ok((steps, closed && cur == begin))
    }

    /// Does a closed walk go counter-clockwise?
    fn walks_ccw(steps: &[Step]) -> bool {
        let mut poly: Vec<Pt> = Vec::new();
        for s in steps {
            let n = 24;
            let pts: Vec<Pt> = match s.curve {
                Curve::Line(..) => vec![s.walk_start(), s.walk_end()],
                c => (0..=n)
                    .map(|i| {
                        let u = c.span() * f64::from(i) / f64::from(n);
                        c.at(if s.forward { u } else { c.span() - u })
                    })
                    .collect(),
            };
            poly.extend(pts);
        }
        crate::polygon_area(&poly) > 0.0
    }

    /// Offset lines, arcs and circles by `distance`, to one side or both, and
    /// make the copies. Joined entities are offset as one chain: each corner is
    /// where the neighbours' offset curves meet, so the copy of a closed chain is
    /// closed. `toward`, a place, picks the side instead of `side` when given.
    pub fn offset(
        &mut self,
        ids: &[u64],
        distance: f64,
        side: Side,
        toward: Option<Pt>,
        construction: bool,
    ) -> R<Edit> {
        if ids.is_empty() {
            return err("Name at least one entity to offset.");
        }
        if !(distance.is_finite() && distance > 0.0) {
            return err(format!(
                "The offset distance must be a positive number, not {distance}."
            ));
        }
        let mut unique = Vec::new();
        for &id in ids {
            let e = self.need(id)?;
            if !is_cuttable(&e.kind) {
                return err(format!(
                    "{} cannot be offset: only lines, circles, arcs, parabolas and hyperbolas can.",
                    self.entity_label(id)
                ));
            }
            if !unique.contains(&id) {
                unique.push(id);
            }
        }
        for &id in &unique {
            self.normalise_arc(id);
        }
        let mut edit = Edit::default();
        // work everything out before anything is drawn, so a refusal leaves the sketch as it was
        let mut plan: Vec<(Vec<Step>, bool, f64)> = Vec::new();
        let mut conic_plan: Vec<Vec<OffsetPiece>> = Vec::new();
        for group in self.chain_groups(&unique) {
            if let [id] = group[..]
                && crate::conic::is_conic(&self.entities[&id].kind)
            {
                conic_plan.extend(self.conic_offset(id, &unique, distance, side, toward)?);
                continue;
            }
            let (steps, closed) = if group.len() == 1 && self.entities[&group[0]].kind == "circle" {
                (
                    vec![Step {
                        id: group[0],
                        forward: true,
                        curve: self.curve(group[0])?,
                    }],
                    true,
                )
            } else {
                self.walk(&group)?
            };
            let signs: Vec<f64> = match (side, toward) {
                (_, Some(p)) => vec![self.side_of(&steps, p)],
                (Side::Left, _) => vec![1.0],
                (Side::Right, _) => vec![-1.0],
                (Side::Both, _) => vec![1.0, -1.0],
                (Side::Inside | Side::Outside, _) => {
                    if !closed {
                        return err(format!(
                            "`inside` and `outside` need a closed loop, but the chain through entity {} is open; use left or right.",
                            steps[0].id
                        ));
                    }
                    let ccw = steps.len() == 1 || Self::walks_ccw(&steps);
                    // a circle is walked counter-clockwise, so its left is inside
                    let inside = if ccw { 1.0 } else { -1.0 };
                    vec![if side == Side::Inside {
                        inside
                    } else {
                        -inside
                    }]
                }
            };
            for s in signs {
                plan.push((steps.clone(), closed, s * distance));
            }
        }
        let mut joined: Vec<Vec<(u64, Curve, Vec<Pt>)>> = Vec::new();
        for (steps, closed, delta) in &plan {
            joined.push(self.offset_chain(steps, *closed, *delta)?);
        }
        // everything checked: draw
        for (chain, (steps, closed, _)) in joined.into_iter().zip(&plan) {
            self.draw_offset(chain, steps, *closed, construction, &mut edit);
        }
        for pieces in conic_plan {
            self.draw_pieces(&pieces, construction, &mut edit);
        }
        Ok(edit)
    }

    /// The copies of a parabola or hyperbola offset by `distance`, one chain of tangent arcs per
    /// side (see [`ConicFrame::offset_pieces`]). It is walked from the end with the lower point
    /// id, like a chain. A conic joined to another of the chosen curves is refused: its copy
    /// would not be joined to theirs.
    fn conic_offset(
        &self,
        id: u64,
        chosen: &[u64],
        distance: f64,
        side: Side,
        toward: Option<Pt>,
    ) -> R<Vec<Vec<OffsetPiece>>> {
        let e = &self.entities[&id];
        let (ps, pe) = (e.points[2], e.points[3]);
        if let Some(&other) = chosen.iter().find(|&&o| {
            o != id
                && self.entities[&o]
                    .points
                    .iter()
                    .any(|p| *p == ps || *p == pe)
        }) {
            return err(format!(
                "{} is joined to {} among the chosen curves: a parabola or hyperbola is offset on its own, so offset them one at a time and join the copies with Trim or Extend.",
                self.entity_label(id),
                self.entity_label(other)
            ));
        }
        let Curve::Conic(f, vs, ve) = self.curve(id)? else {
            return err(format!("{} is not well formed.", self.entity_label(id)));
        };
        let (vs, ve) = if pe < ps { (ve, vs) } else { (vs, ve) };
        let signs: Vec<f64> = match (side, toward) {
            (_, Some(p)) => {
                let v = f.nearest(p, vs, ve);
                let d = f.derivative(v);
                let t = mul(d, conic_sign(vs, ve));
                vec![if cross(t, sub(p, f.at(v))) > 0.0 {
                    1.0
                } else {
                    -1.0
                }]
            }
            (Side::Left, _) => vec![1.0],
            (Side::Right, _) => vec![-1.0],
            (Side::Both, _) => vec![1.0, -1.0],
            (Side::Inside | Side::Outside, _) => {
                return err(format!(
                    "`inside` and `outside` need a closed loop, but {} is open; use left or right.",
                    self.entity_label(id)
                ));
            }
        };
        let mut out = Vec::new();
        for s in signs {
            let (pieces, _) = f.offset_pieces(vs, ve, s * distance).map_err(|why| {
                OpError(format!(
                    "{} cannot be offset by {distance}: {why}.",
                    self.entity_label(id)
                ))
            })?;
            out.push(pieces);
        }
        Ok(out)
    }

    /// Draw a chain of offset pieces, joined end to end.
    fn draw_pieces(&mut self, pieces: &[OffsetPiece], construction: bool, edit: &mut Edit) {
        let Some(first) = pieces.first() else {
            return;
        };
        let mut at = self.add_point(first.from[0], first.from[1], false);
        for p in pieces {
            let next = self.add_point(p.to[0], p.to[1], false);
            let id = if p.radius == 0.0 {
                self.add_line_ids(at, next, construction)
            } else {
                let c = self.add_point(p.centre[0], p.centre[1], false);
                // an arc is kept counter-clockwise: one walked clockwise has its ends swapped
                let pts = if p.ccw {
                    vec![c, at, next]
                } else {
                    vec![c, next, at]
                };
                self.add_entity("arc", pts, p.radius, construction)
            };
            edit.created.push(id);
            at = next;
        }
    }

    /// Which side of the first step a place is on: +1 left, -1 right.
    fn side_of(&self, steps: &[Step], p: Pt) -> f64 {
        let s = &steps[0];
        let on_left = match s.curve {
            Curve::Line(..) => {
                cross(sub(s.walk_end(), s.walk_start()), sub(p, s.walk_start())) > 0.0
            }
            Curve::Arc(c, r, _, _) | Curve::Circle(c, r) => {
                let inside = dist(p, c) < r;
                if s.forward { inside } else { !inside }
            }
            // never in a chain (offset on its own)
            Curve::Conic(..) => true,
        };
        if on_left { 1.0 } else { -1.0 }
    }

    /// The offset curve of every step, with the two points where it meets its
    /// neighbours (start, end), all checked.
    fn offset_chain(
        &self,
        steps: &[Step],
        closed: bool,
        delta: f64,
    ) -> R<Vec<(u64, Curve, Vec<Pt>)>> {
        let d = delta.abs();
        let mut shifted = Vec::new();
        for s in steps {
            let Some(c) = s.shifted(delta) else {
                let r = match s.curve {
                    Curve::Arc(_, r, ..) | Curve::Circle(_, r) => r,
                    Curve::Line(..) | Curve::Conic(..) => 0.0,
                };
                return err(format!(
                    "An offset of {d} would collapse the radius of {} (radius {r}) to zero or less.",
                    self.entity_label(s.id)
                ));
            };
            shifted.push(c);
        }
        let n = steps.len();
        if n == 1 && matches!(steps[0].curve, Curve::Circle(..)) {
            return Ok(vec![(steps[0].id, shifted[0], vec![])]);
        }
        // where step i meets step i+1; for an open chain also the two outer ends
        let mut joints: Vec<Pt> = Vec::new();
        let count = if closed { n } else { n - 1 };
        for i in 0..count {
            let j = (i + 1) % n;
            let v = steps[i].walk_end();
            let found = shifted[i].meets(&shifted[j]);
            let near = found
                .into_iter()
                .min_by(|a, b| dist(*a, v).total_cmp(&dist(*b, v)));
            let p = match near {
                Some(p) => p,
                None => {
                    // parallel lines in a row: the corner moves straight across
                    if let (Curve::Line(a, b), Curve::Line(c, e)) = (shifted[i], shifted[j])
                        && cross(sub(b, a), sub(e, c)).abs()
                            <= 1e-9 * len(sub(b, a)) * len(sub(e, c))
                    {
                        b
                    } else {
                        return err(format!(
                            "The offset of {} and of {} do not meet near their corner at ({:.4}, {:.4}), so the corner cannot be joined.",
                            self.entity_label(steps[i].id),
                            self.entity_label(steps[j].id),
                            v[0],
                            v[1]
                        ));
                    }
                }
            };
            joints.push(p);
        }
        // the free end of a chain: the end point moved square off the curve
        let free = |i: usize, at_start: bool| -> Pt {
            match shifted[i] {
                Curve::Line(a, b) => {
                    if at_start {
                        a
                    } else {
                        b
                    }
                }
                Curve::Arc(c, r, ..) | Curve::Circle(c, r) => {
                    let s = &steps[i];
                    let p = if at_start {
                        s.walk_start()
                    } else {
                        s.walk_end()
                    };
                    polar(c, r, angle_of(sub(p, c)))
                }
                Curve::Conic(..) => steps[i].walk_start(),
            }
        };
        let mut out = Vec::new();
        for i in 0..n {
            let start = if i == 0 && !closed {
                free(0, true)
            } else {
                joints[(i + n - 1) % n]
            };
            let end = if i == n - 1 && !closed {
                free(i, false)
            } else {
                joints[i % joints.len().max(1)]
            };
            // a piece that has turned round has been squeezed out of existence
            let flipped = match (steps[i].curve, shifted[i]) {
                (Curve::Line(..), Curve::Line(..)) => {
                    let t = unit(sub(steps[i].walk_end(), steps[i].walk_start()));
                    dot(sub(end, start), t) <= TOL
                }
                (Curve::Arc(c, _, _, old), Curve::Arc(..)) => {
                    let (s0, e0) = if steps[i].forward {
                        (start, end)
                    } else {
                        (end, start)
                    };
                    let sweep = wrap(angle_of(sub(e0, c)) - angle_of(sub(s0, c)));
                    (sweep - old).abs() > PI
                }
                _ => false,
            };
            if flipped {
                return err(format!(
                    "An offset of {d} would squeeze {} out of existence.",
                    self.entity_label(steps[i].id)
                ));
            }
            out.push((steps[i].id, shifted[i], vec![start, end]));
        }
        Ok(out)
    }

    fn draw_offset(
        &mut self,
        chain: Vec<(u64, Curve, Vec<Pt>)>,
        steps: &[Step],
        closed: bool,
        construction: bool,
        edit: &mut Edit,
    ) {
        if chain.len() == 1 && chain[0].2.is_empty() {
            let Curve::Circle(c, r) = chain[0].1 else {
                return;
            };
            edit.created.push(self.add_circle(c, r, construction));
            return;
        }
        let n = chain.len();
        // one point per joint, shared by the two entities it joins
        let mut nodes: Vec<u64> = Vec::new();
        for (i, (_, _, ends)) in chain.iter().enumerate() {
            if i == 0 {
                nodes.push(self.add_point(ends[0][0], ends[0][1], false));
            }
            if i == n - 1 && closed {
                nodes.push(nodes[0]);
            } else {
                nodes.push(self.add_point(ends[1][0], ends[1][1], false));
            }
        }
        for (i, (_, curve, _)) in chain.iter().enumerate() {
            let (a, b) = (nodes[i], nodes[i + 1]);
            let id = match curve {
                Curve::Arc(c, r, ..) => {
                    let cp = self.add_point(c[0], c[1], false);
                    // an arc is kept counter-clockwise: walked backwards, its ends swap
                    let pts = if steps[i].forward {
                        vec![cp, a, b]
                    } else {
                        vec![cp, b, a]
                    };
                    self.add_entity("arc", pts, *r, construction)
                }
                _ => self.add_line_ids(a, b, construction),
            };
            edit.created.push(id);
        }
    }
}
