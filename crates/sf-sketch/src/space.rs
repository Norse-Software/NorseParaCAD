//! Sketches in space (3D sketches): points with x, y and z, lines, arcs and splines between them,
//! and constraints that hold them. It is a separate model and a separate solve from the 2D
//! sketch: the 2D path (its unknowns, its residuals, the order of its work) is untouched, so a 2D
//! sketch solves exactly as before.
//!
//! The solve is the same damped least squares (`lstsq::minimise`) on a vector of unknowns, here
//! the x, y and z of every point in order of id. Constraint kinds:
//!
//! | kind | takes | holds |
//! |---|---|---|
//! | `coincident` | 2 points | the same place (3 equations) |
//! | `distance` | 2 points, a value | the straight distance between them (a dimension) |
//! | `fix` | points or entities | where they are |
//! | `on_plane` | 1 point, a plane | the point on the plane (origin and normal) |
//! | `parallel_axis` | 1 line, an axis | the line along the axis |
//! | `perpendicular_axis` | 1 line, an axis | the line square to the axis |
//! | `equal` | 2 lines | the same length |
//! | `parallel` / `perpendicular` | 2 lines | their directions |
//! | `point_on` | 1 point, 1 line | the point on the (endless) line |
//!
//! Entities: `line` (2 points), `arc` (3 points: start, a point it passes, end; the circle through
//! them, so an arc needs no radius unknown), `spline` (the points it passes, Catmull-Rom as the 2D
//! spline), `point` (1 point).

use std::collections::{BTreeSet, HashMap};

use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use crate::lstsq::{self, Residuals};
use crate::model::SketchError;
use crate::{POINT_MERGE_TOL, TOL};

pub type P3 = [f64; 3];

/// The constraint kinds of a sketch in space.
pub const SPACE_CONSTRAINT_KINDS: [&str; 10] = [
    "coincident",
    "distance",
    "fix",
    "on_plane",
    "parallel_axis",
    "perpendicular_axis",
    "equal",
    "parallel",
    "perpendicular",
    "point_on",
];

/// The entity kinds of a sketch in space.
pub const SPACE_ENTITY_KINDS: [&str; 4] = ["line", "arc", "spline", "point"];

const FIXED_WEIGHT: f64 = 50.0;
const DRAG_WEIGHT: f64 = 0.05;

#[derive(Debug, Clone, PartialEq)]
pub struct SpacePoint {
    pub id: u64,
    pub at: P3,
    pub fixed: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpaceEntity {
    pub id: u64,
    pub kind: String,
    pub points: Vec<u64>,
    pub construction: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpaceConstraint {
    pub id: u64,
    pub kind: String,
    pub points: Vec<u64>,
    pub entities: Vec<u64>,
    pub value: f64,
    pub expression: String,
    /// d1, d2 ... for a dimension.
    pub name: String,
    pub driving: bool,
    /// The axis of `parallel_axis` and `perpendicular_axis` (a unit vector).
    pub axis: Option<P3>,
    /// The plane of `on_plane`: a point of it and its unit normal.
    pub plane: Option<(P3, P3)>,
}

impl SpaceConstraint {
    pub fn is_dimension(&self) -> bool {
        self.kind == "distance"
    }
}

/// A sketch whose points are in space.
#[derive(Debug, Clone, Default)]
pub struct SpaceSketch {
    pub name: String,
    pub points: IndexMap<u64, SpacePoint>,
    pub entities: IndexMap<u64, SpaceEntity>,
    pub constraints: IndexMap<u64, SpaceConstraint>,
    next_id: u64,
    /// What the last solve found.
    pub dof: usize,
    pub solve_message: String,
    pub conflicting: Vec<u64>,
    pub free_points: BTreeSet<u64>,
}

// ------------------------------------------------------------------ vectors

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: P3, k: f64) -> P3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: P3, b: P3) -> P3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: P3) -> f64 {
    dot(a, a).sqrt()
}
/// A unit vector, or `None` for one with no length.
pub fn unit3(a: P3) -> Option<P3> {
    let n = norm(a);
    (n > TOL).then(|| mul(a, 1.0 / n))
}

/// The circle through three points in space: centre, radius, and the unit normal of its plane
/// (the turn from `a` through `b` to `c` is counter-clockwise about it). `None` when they are in
/// a line.
pub fn circle_through(a: P3, b: P3, c: P3) -> Option<(P3, f64, P3)> {
    let (u, v) = (sub(b, a), sub(c, a));
    let w = cross(u, v);
    let ww = dot(w, w);
    if ww < 1e-12 * dot(u, u).max(1.0) * dot(v, v).max(1.0) {
        return None;
    }
    // centre = a + ((|u|^2 v - |v|^2 u) x w) / (2 |w|^2)
    let t = cross(sub(mul(v, dot(u, u)), mul(u, dot(v, v))), w);
    let centre = add(a, mul(t, 1.0 / (2.0 * ww)));
    Some((centre, norm(sub(a, centre)), mul(w, 1.0 / ww.sqrt())))
}

/// The arc from `a` through `b` to `c` as points, `n` pieces; a straight line when the three are
/// in a line.
pub fn arc_samples(a: P3, b: P3, c: P3, n: usize) -> Vec<P3> {
    let Some((o, r, axis)) = circle_through(a, b, c) else {
        return vec![a, c];
    };
    let x = mul(sub(a, o), 1.0 / r);
    let y = cross(axis, x);
    let angle = |p: P3| {
        let d = sub(p, o);
        dot(d, y).atan2(dot(d, x)).rem_euclid(std::f64::consts::TAU)
    };
    let sweep = angle(c);
    let n = n.max(2);
    (0..=n)
        .map(|i| {
            let t = sweep * i as f64 / n as f64;
            add(o, add(mul(x, r * t.cos()), mul(y, r * t.sin())))
        })
        .collect()
}

/// The angle an arc from `a` through `b` to `c` turns through, in radians, and its radius.
pub fn arc_sweep(a: P3, b: P3, c: P3) -> Option<(f64, f64)> {
    let (o, r, axis) = circle_through(a, b, c)?;
    let x = mul(sub(a, o), 1.0 / r);
    let y = cross(axis, x);
    let d = sub(c, o);
    Some((
        dot(d, y).atan2(dot(d, x)).rem_euclid(std::f64::consts::TAU),
        r,
    ))
}

/// Catmull-Rom through points in space (the 2D spline's curve, one more coordinate).
pub fn spline_samples3(pts: &[P3], segments: usize) -> Vec<P3> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let mut ext = vec![pts[0]];
    ext.extend_from_slice(pts);
    ext.push(pts[pts.len() - 1]);
    let per = 2.max(segments / 1.max(pts.len() - 1));
    let mut out = Vec::new();
    for w in ext.windows(4) {
        let (p0, p1, p2, p3) = (w[0], w[1], w[2], w[3]);
        for j in 0..per {
            let t = j as f64 / per as f64;
            let (t2, t3) = (t * t, t * t * t);
            let one = |k: usize| {
                0.5 * ((2.0 * p1[k])
                    + (-p0[k] + p2[k]) * t
                    + (2.0 * p0[k] - 5.0 * p1[k] + 4.0 * p2[k] - p3[k]) * t2
                    + (-p0[k] + 3.0 * p1[k] - 3.0 * p2[k] + p3[k]) * t3)
            };
            out.push([one(0), one(1), one(2)]);
        }
    }
    out.push(pts[pts.len() - 1]);
    out
}

fn bad<T>(what: impl Into<String>) -> Result<T, SketchError> {
    Err(SketchError::Invalid(what.into()))
}

fn triple(v: &Value) -> Option<P3> {
    let a = v.as_array()?;
    Some([
        a.first()?.as_f64()?,
        a.get(1)?.as_f64()?,
        a.get(2)?.as_f64()?,
    ])
}

fn id_list(v: &Value) -> Vec<u64> {
    v.as_array()
        .map(|a| a.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_default()
}

impl SpaceSketch {
    pub fn new(name: &str) -> SpaceSketch {
        SpaceSketch {
            name: name.to_owned(),
            next_id: 1,
            ..SpaceSketch::default()
        }
    }

    fn new_id(&mut self) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        id
    }

    // ------------------------------------------------------------ the file

    pub fn from_json(v: &Value) -> Result<SpaceSketch, SketchError> {
        if !v.is_object() {
            return bad("a sketch in space is a JSON object");
        }
        let mut s = SpaceSketch::new(v["name"].as_str().unwrap_or("3D Sketch"));
        for p in v["points"].as_array().map_or(&[][..], Vec::as_slice) {
            let (Some(id), Some(at)) = (p["id"].as_u64(), triple(&p["at"])) else {
                return bad("a point in space needs an id and three coordinates");
            };
            let fixed = p["fixed"].as_bool().unwrap_or(false);
            s.points.insert(id, SpacePoint { id, at, fixed });
        }
        for e in v["entities"].as_array().map_or(&[][..], Vec::as_slice) {
            let Some(id) = e["id"].as_u64() else {
                return bad("an entity needs an id");
            };
            let kind = e["kind"].as_str().unwrap_or("line").to_owned();
            if !SPACE_ENTITY_KINDS.contains(&kind.as_str()) {
                return bad(format!("unknown kind of curve in space: {kind}"));
            }
            s.entities.insert(
                id,
                SpaceEntity {
                    id,
                    kind,
                    points: id_list(&e["points"]),
                    construction: e["construction"].as_bool().unwrap_or(false),
                },
            );
        }
        for c in v["constraints"].as_array().map_or(&[][..], Vec::as_slice) {
            let (Some(id), Some(kind)) = (c["id"].as_u64(), c["kind"].as_str()) else {
                return bad("a constraint needs an id and a kind");
            };
            let plane = match (triple(&c["plane"]["origin"]), triple(&c["plane"]["normal"])) {
                (Some(o), Some(n)) => Some((o, n)),
                _ => None,
            };
            s.constraints.insert(
                id,
                SpaceConstraint {
                    id,
                    kind: kind.to_owned(),
                    points: id_list(&c["points"]),
                    entities: id_list(&c["entities"]),
                    value: c["value"].as_f64().unwrap_or(0.0),
                    expression: c["expression"].as_str().unwrap_or("").to_owned(),
                    name: c["name"].as_str().unwrap_or("").to_owned(),
                    driving: c["driving"].as_bool().unwrap_or(true),
                    axis: triple(&c["axis"]),
                    plane,
                },
            );
        }
        let highest = s
            .points
            .keys()
            .chain(s.entities.keys())
            .chain(s.constraints.keys())
            .copied()
            .max()
            .unwrap_or(0);
        s.next_id = v["next_id"].as_u64().unwrap_or(0).max(highest + 1);
        Ok(s)
    }

    pub fn to_json(&self) -> Value {
        let points: Vec<Value> = self
            .points
            .values()
            .map(|p| json!({"id": p.id, "at": p.at, "fixed": p.fixed}))
            .collect();
        let entities: Vec<Value> = self
            .entities
            .values()
            .map(|e| json!({"id": e.id, "kind": e.kind, "points": e.points, "construction": e.construction}))
            .collect();
        let constraints: Vec<Value> = self
            .constraints
            .values()
            .map(|c| {
                let mut m = Map::new();
                m.insert("id".into(), c.id.into());
                m.insert("kind".into(), c.kind.clone().into());
                m.insert("points".into(), json!(c.points));
                m.insert("entities".into(), json!(c.entities));
                m.insert("value".into(), json!(c.value));
                m.insert("expression".into(), c.expression.clone().into());
                m.insert("name".into(), c.name.clone().into());
                m.insert("driving".into(), c.driving.into());
                if let Some(a) = c.axis {
                    m.insert("axis".into(), json!(a));
                }
                if let Some((o, n)) = c.plane {
                    m.insert("plane".into(), json!({"origin": o, "normal": n}));
                }
                Value::Object(m)
            })
            .collect();
        json!({"name": self.name, "next_id": self.next_id, "points": points,
               "entities": entities, "constraints": constraints})
    }

    // ------------------------------------------------------------ drawing

    pub fn add_point(&mut self, at: P3, fixed: bool) -> u64 {
        let id = self.new_id();
        self.points.insert(id, SpacePoint { id, at, fixed });
        id
    }

    /// An existing point within `tol` of a place, the nearest.
    pub fn point_at(&self, at: P3, tol: f64) -> Option<u64> {
        self.points
            .values()
            .map(|p| (norm(sub(p.at, at)), p.id))
            .filter(|(d, _)| *d <= tol)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
    }

    fn point_for(&mut self, at: P3, weld: bool) -> u64 {
        if weld && let Some(id) = self.point_at(at, POINT_MERGE_TOL) {
            return id;
        }
        self.add_point(at, false)
    }

    fn add_entity(&mut self, kind: &str, points: Vec<u64>, construction: bool) -> u64 {
        let id = self.new_id();
        self.entities.insert(
            id,
            SpaceEntity {
                id,
                kind: kind.to_owned(),
                points,
                construction,
            },
        );
        id
    }

    /// A line; ends at a point already there are joined to it when `weld`.
    pub fn add_line(&mut self, from: P3, to: P3, weld: bool, construction: bool) -> u64 {
        let a = self.point_for(from, weld);
        let b = self.point_for(to, weld);
        self.add_entity("line", vec![a, b], construction)
    }

    /// Lines through the points in order, joined end to end (and back to the first when closed).
    pub fn add_polyline(&mut self, pts: &[P3], closed: bool, construction: bool) -> Vec<u64> {
        let mut ids: Vec<u64> = pts.iter().map(|p| self.point_for(*p, true)).collect();
        if closed && let Some(&first) = ids.first() {
            ids.push(first);
        }
        ids.windows(2)
            .map(|w| self.add_entity("line", vec![w[0], w[1]], construction))
            .collect()
    }

    /// An arc from `start` through `through` to `end`.
    pub fn add_arc(&mut self, start: P3, through: P3, end: P3, construction: bool) -> u64 {
        let a = self.point_for(start, true);
        let m = self.add_point(through, false);
        let b = self.point_for(end, true);
        self.add_entity("arc", vec![a, m, b], construction)
    }

    /// A smooth curve through the points; its ends join points already there.
    pub fn add_spline(&mut self, pts: &[P3], construction: bool) -> u64 {
        let last = pts.len().saturating_sub(1);
        let ids: Vec<u64> = pts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                if i == 0 || i == last {
                    self.point_for(*p, true)
                } else {
                    self.add_point(*p, false)
                }
            })
            .collect();
        self.add_entity("spline", ids, construction)
    }

    /// A point of its own that can be picked and constrained.
    pub fn add_point_entity(&mut self, at: P3, fixed: bool) -> u64 {
        let p = self.point_for(at, true);
        if fixed && let Some(q) = self.points.get_mut(&p) {
            q.fixed = true;
        }
        self.add_entity("point", vec![p], false)
    }

    /// Add a constraint (not checked here beyond its kind: the commands check what it takes).
    /// `fix` also sets the points' flag, as in the 2D sketch.
    #[allow(clippy::too_many_arguments)]
    pub fn add_constraint(
        &mut self,
        kind: &str,
        points: &[u64],
        entities: &[u64],
        value: f64,
        expression: &str,
        axis: Option<P3>,
        plane: Option<(P3, P3)>,
    ) -> Result<u64, SketchError> {
        if !SPACE_CONSTRAINT_KINDS.contains(&kind) {
            return Err(SketchError::UnknownConstraint(kind.to_owned()));
        }
        let axis = match axis {
            Some(a) => Some(unit3(a).ok_or(SketchError::ZeroDirection)?),
            None => None,
        };
        let plane = match plane {
            Some((o, n)) => Some((o, unit3(n).ok_or(SketchError::ZeroDirection)?)),
            None => None,
        };
        if kind == "fix" {
            for pid in self.held_points(points, entities) {
                if let Some(p) = self.points.get_mut(&pid) {
                    p.fixed = true;
                }
            }
        }
        let id = self.new_id();
        let name = if kind == "distance" {
            let taken: BTreeSet<String> =
                self.constraints.values().map(|c| c.name.clone()).collect();
            (1..)
                .map(|i| format!("d{i}"))
                .find(|n| !taken.contains(n))
                .expect("an unbounded range")
        } else {
            String::new()
        };
        self.constraints.insert(
            id,
            SpaceConstraint {
                id,
                kind: kind.to_owned(),
                points: points.to_vec(),
                entities: entities.to_vec(),
                value,
                expression: expression.to_owned(),
                name,
                driving: true,
                axis,
                plane,
            },
        );
        Ok(id)
    }

    fn held_points(&self, points: &[u64], entities: &[u64]) -> Vec<u64> {
        let mut out = points.to_vec();
        for e in entities {
            if let Some(e) = self.entities.get(e) {
                out.extend(e.points.iter().copied());
            }
        }
        out
    }

    /// Take a constraint away; a fix lets its points go again.
    pub fn remove_constraint(&mut self, id: u64) -> bool {
        let Some(c) = self.constraints.shift_remove(&id) else {
            return false;
        };
        if c.kind == "fix" {
            let still: BTreeSet<u64> = self
                .constraints
                .values()
                .filter(|k| k.kind == "fix")
                .flat_map(|k| self.held_points(&k.points, &k.entities))
                .collect();
            for pid in self.held_points(&c.points, &c.entities) {
                if !still.contains(&pid)
                    && let Some(p) = self.points.get_mut(&pid)
                {
                    p.fixed = false;
                }
            }
        }
        true
    }

    /// Take an entity away, with the constraints that name it and the points nothing else uses.
    pub fn remove_entity(&mut self, id: u64) -> bool {
        let Some(_) = self.entities.shift_remove(&id) else {
            return false;
        };
        let named: Vec<u64> = self
            .constraints
            .values()
            .filter(|c| c.entities.contains(&id))
            .map(|c| c.id)
            .collect();
        for c in named {
            self.remove_constraint(c);
        }
        let used: BTreeSet<u64> = self
            .entities
            .values()
            .flat_map(|e| e.points.iter().copied())
            .collect();
        self.points.retain(|p, _| used.contains(p));
        let dangling: Vec<u64> = self
            .constraints
            .values()
            .filter(|c| c.points.iter().any(|p| !self.points.contains_key(p)))
            .map(|c| c.id)
            .collect();
        for c in dangling {
            self.constraints.shift_remove(&c);
        }
        true
    }

    // ------------------------------------------------------------ geometry

    pub fn at(&self, pid: u64) -> Option<P3> {
        self.points.get(&pid).map(|p| p.at)
    }

    /// A curve as points in space, `segments` pieces for an arc or spline.
    pub fn polyline(&self, id: u64, segments: usize) -> Vec<P3> {
        let Some(e) = self.entities.get(&id) else {
            return vec![];
        };
        let pts: Vec<P3> = e.points.iter().filter_map(|p| self.at(*p)).collect();
        match e.kind.as_str() {
            "line" | "point" => pts,
            "arc" if pts.len() == 3 => arc_samples(pts[0], pts[1], pts[2], segments),
            "spline" => spline_samples3(&pts, segments * pts.len().max(2)),
            _ => vec![],
        }
    }

    /// The length of a curve: exact for lines and arcs, of a fine polyline for a spline.
    pub fn curve_length(&self, id: u64) -> f64 {
        let Some(e) = self.entities.get(&id) else {
            return 0.0;
        };
        if e.kind == "arc"
            && let [a, b, c] = e.points.as_slice()
            && let (Some(a), Some(b), Some(c)) = (self.at(*a), self.at(*b), self.at(*c))
            && let Some((sweep, r)) = arc_sweep(a, b, c)
        {
            return sweep * r;
        }
        self.polyline(id, 256)
            .windows(2)
            .map(|w| norm(sub(w[1], w[0])))
            .sum()
    }

    fn ends(e: &SpaceEntity) -> Option<(u64, u64)> {
        match e.kind.as_str() {
            "line" | "arc" | "spline" => Some((*e.points.first()?, *e.points.last()?)),
            _ => None,
        }
    }

    /// The curves (construction left out) as chains joined end to end, each as entity ids in
    /// order with a flag saying whether that curve runs backwards along the chain. The longest
    /// chain first.
    pub fn chains(&self) -> Vec<Vec<(u64, bool)>> {
        let curves: Vec<(&SpaceEntity, (u64, u64))> = self
            .entities
            .values()
            .filter(|e| !e.construction)
            .filter_map(|e| Self::ends(e).map(|x| (e, x)))
            .collect();
        let mut by_point: HashMap<u64, Vec<u64>> = HashMap::new();
        let ends: HashMap<u64, (u64, u64)> = curves.iter().map(|(e, x)| (e.id, *x)).collect();
        for (e, (a, b)) in &curves {
            by_point.entry(*a).or_default().push(e.id);
            by_point.entry(*b).or_default().push(e.id);
        }
        let mut unused: BTreeSet<u64> = curves.iter().map(|(e, _)| e.id).collect();
        let mut out = Vec::new();
        while let Some(&start) = unused.iter().next() {
            unused.remove(&start);
            let (head, tail) = ends[&start];
            let mut chain = std::collections::VecDeque::from([(start, false)]);
            // grow forwards from the tail, then backwards from the head
            for forwards in [true, false] {
                let mut at = if forwards { tail } else { head };
                loop {
                    let next = by_point
                        .get(&at)
                        .and_then(|c| c.iter().copied().find(|id| unused.contains(id)));
                    let Some(next) = next else { break };
                    unused.remove(&next);
                    let (a, b) = ends[&next];
                    if forwards {
                        chain.push_back((next, a != at));
                        at = if a == at { b } else { a };
                    } else {
                        chain.push_front((next, b != at));
                        at = if b == at { a } else { b };
                    }
                }
            }
            out.push(chain.into_iter().collect::<Vec<_>>());
        }
        out.sort_by(|a: &Vec<(u64, bool)>, b| {
            let len =
                |c: &Vec<(u64, bool)>| c.iter().map(|(id, _)| self.curve_length(*id)).sum::<f64>();
            len(b).total_cmp(&len(a))
        });
        out
    }

    /// The length of the longest chain of curves: the path a sweep follows.
    pub fn path_length(&self) -> f64 {
        self.chains().first().map_or(0.0, |c| {
            c.iter().map(|(id, _)| self.curve_length(*id)).sum()
        })
    }

    /// The box round every point.
    pub fn bounds(&self) -> Option<(P3, P3)> {
        let mut it = self.points.values().map(|p| p.at);
        let first = it.next()?;
        Some(it.fold((first, first), |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])],
                [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])],
            )
        }))
    }

    // ------------------------------------------------------------ solving

    /// What a dimension measures now.
    pub fn measure(&self, c: &SpaceConstraint) -> Option<f64> {
        match c.kind.as_str() {
            "distance" => Some(norm(sub(
                self.at(*c.points.get(1)?)?,
                self.at(*c.points.first()?)?,
            ))),
            _ => None,
        }
    }

    /// Solve in place with the parameters in `scope`; `anchors` pull points weakly towards a
    /// place, as a drag does. True when every constraint holds.
    pub fn solve(&mut self, scope: &HashMap<String, f64>, anchors: &HashMap<u64, P3>) -> bool {
        // dimension values, an expression may use the parameters and earlier dimensions
        let mut names = scope.clone();
        let ids: Vec<u64> = self.constraints.keys().copied().collect();
        for id in &ids {
            let c = self.constraints.get_mut(id).expect("listed");
            if !c.expression.is_empty()
                && let Ok(v) = sf_core::expr::evaluate(&c.expression, &names)
            {
                c.value = v;
            }
            if !c.name.is_empty() {
                names.insert(c.name.clone(), c.value);
            }
        }
        let mut order: Vec<u64> = self.points.keys().copied().collect();
        order.sort_unstable();
        let index: HashMap<u64, usize> =
            order.iter().enumerate().map(|(i, p)| (*p, 3 * i)).collect();
        let x0: Vec<f64> = order.iter().flat_map(|p| self.points[p].at).collect();
        let n = x0.len();
        if n == 0 {
            self.dof = 0;
            self.solve_message = "empty sketch".into();
            self.conflicting.clear();
            self.free_points.clear();
            return true;
        }
        let system = SpaceSystem {
            index: &index,
            sketch: self,
        };
        let hard = |x: &[f64]| system.eval(x, None);
        let anchor_rows: Vec<(usize, P3)> = anchors
            .iter()
            .filter_map(|(p, at)| Some((*index.get(p)?, *at)))
            .collect();
        let soft = |x: &[f64]| {
            let mut r = system.eval(x, None);
            for (i, at) in &anchor_rows {
                for k in 0..3 {
                    r.push((x[i + k] - at[k]) * DRAG_WEIGHT);
                }
            }
            r
        };
        let mut x = if soft(&x0).is_empty() {
            x0.clone()
        } else {
            lstsq::minimise(&soft as Residuals<'_>, x0.clone(), 80)
        };
        if !anchor_rows.is_empty() && !hard(&x).is_empty() {
            x = lstsq::minimise(&hard as Residuals<'_>, x, 80);
        }
        let residual = hard(&x);
        let converged = residual.iter().all(|r| r.abs() < 1e-6);
        let (rank, free) = if residual.is_empty() {
            (0, order.iter().copied().collect::<BTreeSet<u64>>())
        } else {
            let j = lstsq::jacobian(&hard as Residuals<'_>, &x, &residual);
            if lstsq::matrix_is_finite(&j) {
                let rank = lstsq::rank(&j, 1e-8);
                let mut free = BTreeSet::new();
                if rank < n {
                    let basis = lstsq::null_basis(&j, n, rank);
                    for (k, p) in order.iter().enumerate() {
                        let moves = (0..3).any(|d| {
                            basis
                                .iter()
                                .map(|row| row[3 * k + d].abs())
                                .fold(0.0, f64::max)
                                > 1e-7
                        });
                        if moves {
                            free.insert(*p);
                        }
                    }
                }
                (rank, free)
            } else {
                (0, order.iter().copied().collect())
            }
        };
        let conflicting: Vec<u64> = if converged {
            vec![]
        } else {
            self.constraints
                .values()
                .filter(|c| c.driving)
                .filter(|c| system.eval(&x, Some(c.id)).iter().any(|r| r.abs() > 1e-4))
                .map(|c| c.id)
                .collect()
        };
        for (k, p) in order.iter().enumerate() {
            let pt = self.points.get_mut(p).expect("listed");
            if !pt.fixed {
                pt.at = [x[3 * k], x[3 * k + 1], x[3 * k + 2]];
            }
        }
        self.dof = n.saturating_sub(rank);
        self.free_points = free;
        self.conflicting = conflicting;
        self.solve_message = if !converged {
            "over-constrained or inconsistent".into()
        } else if self.dof == 0 {
            "fully constrained".into()
        } else {
            format!("{} DOF", self.dof)
        };
        converged
    }
}

struct SpaceSystem<'a> {
    index: &'a HashMap<u64, usize>,
    sketch: &'a SpaceSketch,
}

impl SpaceSystem<'_> {
    fn p(&self, x: &[f64], pid: u64) -> Option<P3> {
        let i = *self.index.get(&pid)?;
        Some([x[i], x[i + 1], x[i + 2]])
    }

    fn line(&self, x: &[f64], eid: u64) -> Option<(P3, P3)> {
        let e = self.sketch.entities.get(&eid)?;
        if e.kind != "line" {
            return None;
        }
        Some((
            self.p(x, *e.points.first()?)?,
            self.p(x, *e.points.get(1)?)?,
        ))
    }

    /// The residuals at a state; with `only`, those of that one constraint.
    fn eval(&self, x: &[f64], only: Option<u64>) -> Vec<f64> {
        let mut out = Vec::new();
        if only.is_none() {
            for p in self.sketch.points.values().filter(|p| p.fixed) {
                if let Some(q) = self.p(x, p.id) {
                    out.extend((0..3).map(|k| (q[k] - p.at[k]) * FIXED_WEIGHT));
                }
            }
        }
        for c in self.sketch.constraints.values() {
            if !c.driving || only.is_some_and(|o| o != c.id) {
                continue;
            }
            if let Some(rows) = self.rows(x, c) {
                out.extend(rows);
            }
        }
        out
    }

    fn rows(&self, x: &[f64], c: &SpaceConstraint) -> Option<Vec<f64>> {
        let pt = |i: usize| self.p(x, *c.points.get(i)?);
        let ln = |i: usize| self.line(x, *c.entities.get(i)?);
        let dir = |l: (P3, P3)| {
            let d = sub(l.1, l.0);
            let n = norm(d);
            mul(d, if n < TOL { 1.0 } else { 1.0 / n })
        };
        Some(match c.kind.as_str() {
            "coincident" => sub(pt(0)?, pt(1)?).to_vec(),
            "distance" => vec![norm(sub(pt(1)?, pt(0)?)) - c.value],
            "on_plane" => {
                let (o, n) = c.plane?;
                vec![dot(sub(pt(0)?, o), n)]
            }
            "parallel_axis" => cross(dir(ln(0)?), c.axis?).to_vec(),
            "perpendicular_axis" => vec![dot(dir(ln(0)?), c.axis?)],
            "equal" => {
                let (a, b) = (ln(0)?, ln(1)?);
                vec![norm(sub(a.1, a.0)) - norm(sub(b.1, b.0))]
            }
            "parallel" => cross(dir(ln(0)?), dir(ln(1)?)).to_vec(),
            "perpendicular" => vec![dot(dir(ln(0)?), dir(ln(1)?))],
            "point_on" => {
                let l = ln(0)?;
                cross(sub(pt(0)?, l.0), dir(l)).to_vec()
            }
            _ => vec![],
        })
    }
}
