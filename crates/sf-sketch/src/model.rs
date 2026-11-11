//! The data of a sketch, and how it is read from and written to JSON.

use std::collections::BTreeSet;

use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use crate::TOL;

#[derive(Debug, thiserror::Error)]
pub enum SketchError {
    #[error("the sketch data is not valid: {0}")]
    Invalid(String),
    #[error("zero-length direction vector")]
    ZeroDirection,
    #[error("unknown constraint {0:?}")]
    UnknownConstraint(String),
}

fn bad<T>(what: &str) -> Result<T, SketchError> {
    Err(SketchError::Invalid(what.to_owned()))
}

/// Constraint kinds. A kind that is not here is refused when added.
pub const CONSTRAINT_KINDS: [&str; 26] = [
    "coincident",
    "horizontal",
    "vertical",
    "parallel",
    "perpendicular",
    "equal",
    "distance",
    "distance_x",
    "distance_y",
    "distance_pl",
    "distance_radial",
    "radius",
    "diameter",
    "point_on",
    "tangent",
    "angle",
    "symmetric",
    "fix",
    "ground",
    "concentric",
    "midpoint",
    "collinear",
    "radius_major",
    "radius_minor",
    "arc_length",
    "distance_sym",
];

/// Kinds that carry a number the user typed, and so get a name (d1, d2, ...)
/// that other dimensions can refer to.
pub const DIMENSION_KINDS: [&str; 12] = [
    "distance",
    "distance_x",
    "distance_y",
    "distance_pl",
    "distance_radial",
    "radius",
    "diameter",
    "angle",
    "radius_major",
    "radius_minor",
    "arc_length",
    "distance_sym",
];

/// Entity kinds that carry a radius unknown for the solver: circles, arcs,
/// ellipses (whose radius is the minor one) and hyperbolas (the conjugate semi-axis).
pub fn has_radius(kind: &str) -> bool {
    matches!(
        kind,
        "circle" | "arc" | "ellipse" | "elliptic_arc" | "hyperbola"
    )
}

/// An ellipse (points: centre, end of the major axis; radius: minor radius) or an
/// elliptic arc (the same, then start and end points).
pub fn is_ellipse(kind: &str) -> bool {
    matches!(kind, "ellipse" | "elliptic_arc")
}

// ------------------------------------------------------------------ helpers

fn number(v: &Value, key: &str, default: f64) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(default)
}

fn flag(v: &Value, key: &str, default: bool) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn text(v: &Value, key: &str, default: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or(default)
        .to_owned()
}

fn ids(v: &Value, key: &str) -> Vec<u64> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_default()
}

fn pair(v: &Value, key: &str) -> [f64; 2] {
    let a = v.get(key).and_then(Value::as_array);
    let at = |i: usize| {
        a.and_then(|a| a.get(i))
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
    };
    [at(0), at(1)]
}

/// The keys of an object that are not in `known`, in file order.
fn leftovers(v: &Value, known: &[&str]) -> Map<String, Value> {
    v.as_object()
        .map(|o| {
            o.iter()
                .filter(|(k, _)| !known.contains(&k.as_str()))
                .map(|(k, x)| (k.clone(), x.clone()))
                .collect()
        })
        .unwrap_or_default()
}

fn put(out: &mut Map<String, Value>, extra: &Map<String, Value>) {
    for (k, v) in extra {
        out.insert(k.clone(), v.clone());
    }
}

fn float(x: f64) -> Value {
    serde_json::Number::from_f64(x).map_or(Value::Null, Value::Number)
}

fn floats(xs: &[f64]) -> Value {
    Value::Array(xs.iter().map(|&x| float(x)).collect())
}

fn id_list(xs: &[u64]) -> Value {
    Value::Array(xs.iter().map(|&x| Value::from(x)).collect())
}

// -------------------------------------------------------------------- plane

/// A placed 2D coordinate system in 3D space.
#[derive(Debug, Clone, PartialEq)]
pub struct Plane {
    pub origin: [f64; 3],
    pub normal: [f64; 3],
    pub xdir: [f64; 3],
    pub name: String,
}

fn unit(v: [f64; 3]) -> Result<[f64; 3], SketchError> {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if n < TOL {
        return Err(SketchError::ZeroDirection);
    }
    Ok([v[0] / n, v[1] / n, v[2] / n])
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Plane {
    /// The normal is made a unit vector, and `xdir` is made perpendicular to it
    /// (Gram-Schmidt); a zero or parallel `xdir` is replaced by one that fits.
    pub fn new(
        origin: [f64; 3],
        normal: [f64; 3],
        xdir: [f64; 3],
        name: &str,
    ) -> Result<Plane, SketchError> {
        let normal = unit(normal)?;
        let sub = |v: [f64; 3], d: f64| {
            [
                v[0] - d * normal[0],
                v[1] - d * normal[1],
                v[2] - d * normal[2],
            ]
        };
        let mut x = sub(xdir, dot(xdir, normal));
        if (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt() < TOL {
            let fallback = if normal[0].abs() > 0.9 {
                [0.0, 0.0, 1.0]
            } else {
                [1.0, 0.0, 0.0]
            };
            x = sub(fallback, dot(fallback, normal));
        }
        Ok(Plane {
            origin,
            normal,
            xdir: unit(x)?,
            name: name.to_owned(),
        })
    }

    pub fn xy() -> Plane {
        Plane {
            origin: [0.0; 3],
            normal: [0.0, 0.0, 1.0],
            xdir: [1.0, 0.0, 0.0],
            name: "XY Plane".to_owned(),
        }
    }

    pub fn ydir(&self) -> [f64; 3] {
        let (n, x) = (self.normal, self.xdir);
        [
            n[1] * x[2] - n[2] * x[1],
            n[2] * x[0] - n[0] * x[2],
            n[0] * x[1] - n[1] * x[0],
        ]
    }

    /// A point of the sketch as a point in space.
    pub fn to_3d(&self, u: f64, v: f64) -> [f64; 3] {
        let (o, x, y) = (self.origin, self.xdir, self.ydir());
        [
            o[0] + x[0] * u + y[0] * v,
            o[1] + x[1] * u + y[1] * v,
            o[2] + x[2] * u + y[2] * v,
        ]
    }

    /// A point in space as a point of the sketch.
    pub fn to_2d(&self, p: [f64; 3]) -> [f64; 2] {
        let d = [
            p[0] - self.origin[0],
            p[1] - self.origin[1],
            p[2] - self.origin[2],
        ];
        [dot(d, self.xdir), dot(d, self.ydir())]
    }

    fn from_json(v: &Value) -> Result<Plane, SketchError> {
        let triple = |key: &str, default: [f64; 3]| {
            let a = v.get(key).and_then(Value::as_array);
            let at = |i: usize| {
                a.and_then(|a| a.get(i))
                    .and_then(Value::as_f64)
                    .unwrap_or(default[i])
            };
            [at(0), at(1), at(2)]
        };
        Plane::new(
            triple("origin", [0.0; 3]),
            triple("normal", [0.0, 0.0, 1.0]),
            triple("xdir", [1.0, 0.0, 0.0]),
            &text(v, "name", "Plane"),
        )
    }

    fn to_json(&self) -> Value {
        json!({"origin": floats(&self.origin), "normal": floats(&self.normal), "xdir": floats(&self.xdir), "name": self.name})
    }
}

// --------------------------------------------------------------- primitives

#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    pub id: u64,
    pub x: f64,
    pub y: f64,
    pub fixed: bool,
    /// The sketch's grounded origin: made with every sketch, never pruned.
    pub origin: bool,
    pub extra: Map<String, Value>,
}

/// A line (two points), circle (its centre), arc (centre, start, end),
/// ellipse (centre, end of the major axis; `radius` is the minor radius),
/// elliptic arc (centre, major end, start, end), parabola (vertex, focus, start, end),
/// hyperbola (centre, vertex, start, end; `radius` is the conjugate semi-axis) or spline (its points). `points` are ids into the sketch's point pool.
#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    pub id: u64,
    pub kind: String,
    pub points: Vec<u64>,
    pub radius: f64,
    pub construction: bool,
    /// Arcs run counter-clockwise from the start to the end point when true.
    pub ccw: bool,
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Constraint {
    pub id: u64,
    pub kind: String,
    pub points: Vec<u64>,
    pub entities: Vec<u64>,
    pub value: f64,
    pub expression: String,
    /// d1, d2, ... for dimensions, so one can be written into another's expression.
    pub name: String,
    pub driving: bool,
    pub label_offset: [f64; 2],
    pub extra: Map<String, Value>,
}

impl Constraint {
    pub fn is_dimension(&self) -> bool {
        DIMENSION_KINDS.contains(&self.kind.as_str())
    }
}

/// Sketch geometry that is a shadow of the model rather than drawn. Kept and
/// moved when the model changes, so a dimension drawn to it survives.
#[derive(Debug, Clone, PartialEq)]
pub struct Projection {
    pub id: u64,
    pub source: Map<String, Value>,
    pub entities: Vec<u64>,
    pub construction: bool,
    pub stale: bool,
    pub extra: Map<String, Value>,
}

/// A constrained 2D profile on a plane.
#[derive(Debug, Clone)]
pub struct Sketch {
    pub name: String,
    pub plane: Plane,
    pub points: IndexMap<u64, Point>,
    pub entities: IndexMap<u64, Entity>,
    pub constraints: IndexMap<u64, Constraint>,
    pub projections: Vec<Projection>,
    pub(crate) next_id: u64,
    /// What the last solve found.
    pub dof: usize,
    pub solve_message: String,
    pub conflicting: Vec<u64>,
    pub free_points: BTreeSet<u64>,
    pub free_radii: BTreeSet<u64>,
    /// Keys of the sketch's JSON this version does not know.
    pub extra: Map<String, Value>,
}

impl Sketch {
    pub fn new(plane: Plane, name: &str) -> Sketch {
        Sketch {
            name: name.to_owned(),
            plane,
            points: IndexMap::new(),
            entities: IndexMap::new(),
            constraints: IndexMap::new(),
            projections: Vec::new(),
            next_id: 1,
            dof: 0,
            solve_message: String::new(),
            conflicting: Vec::new(),
            free_points: BTreeSet::new(),
            free_radii: BTreeSet::new(),
            extra: Map::new(),
        }
    }

    /// The id the next point, entity or constraint will get.
    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    pub(crate) fn new_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Read a sketch from the JSON a document holds. Missing keys take the old
    /// defaults, so a sketch saved before a key existed reads fine, and keys
    /// this version does not know are kept for writing back.
    pub fn from_json(v: &Value) -> Result<Sketch, SketchError> {
        if !v.is_object() {
            return bad("a sketch is a JSON object");
        }
        let plane = match v.get("plane") {
            Some(p) => Plane::from_json(p)?,
            None => Plane::from_json(&json!({}))?,
        };
        let mut s = Sketch::new(plane, &text(v, "name", "Sketch"));
        for p in v
            .get("points")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            let (Some(id), Some(x), Some(y)) = (
                p.get("id").and_then(Value::as_u64),
                p.get("x").and_then(Value::as_f64),
                p.get("y").and_then(Value::as_f64),
            ) else {
                return bad("a point needs id, x and y");
            };
            s.points.insert(
                id,
                Point {
                    id,
                    x,
                    y,
                    fixed: flag(p, "fixed", false),
                    origin: flag(p, "origin", false),
                    extra: leftovers(p, &["id", "x", "y", "fixed", "origin"]),
                },
            );
        }
        for e in v
            .get("entities")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            let Some(id) = e.get("id").and_then(Value::as_u64) else {
                return bad("an entity needs an id");
            };
            s.entities.insert(
                id,
                Entity {
                    id,
                    kind: text(e, "kind", "line"),
                    points: ids(e, "points"),
                    radius: number(e, "radius", 0.0),
                    construction: flag(e, "construction", false),
                    ccw: flag(e, "ccw", true),
                    extra: leftovers(
                        e,
                        &["id", "kind", "points", "radius", "construction", "ccw"],
                    ),
                },
            );
        }
        for c in v
            .get("constraints")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            let (Some(id), Some(kind)) = (
                c.get("id").and_then(Value::as_u64),
                c.get("kind").and_then(Value::as_str),
            ) else {
                return bad("a constraint needs an id and a kind");
            };
            s.constraints.insert(
                id,
                Constraint {
                    id,
                    kind: kind.to_owned(),
                    points: ids(c, "points"),
                    entities: ids(c, "entities"),
                    value: number(c, "value", 0.0),
                    expression: text(c, "expression", ""),
                    name: text(c, "name", ""),
                    driving: flag(c, "driving", true),
                    label_offset: pair(c, "label_offset"),
                    extra: leftovers(
                        c,
                        &[
                            "id",
                            "kind",
                            "points",
                            "entities",
                            "value",
                            "expression",
                            "name",
                            "driving",
                            "label_offset",
                        ],
                    ),
                },
            );
        }
        for r in v
            .get("projections")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            s.projections.push(Projection {
                id: r.get("id").and_then(Value::as_u64).unwrap_or(0),
                source: r
                    .get("source")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default(),
                entities: ids(r, "entities"),
                construction: flag(r, "construction", false),
                stale: flag(r, "stale", false),
                extra: leftovers(r, &["id", "source", "entities", "construction", "stale"]),
            });
        }
        let highest = s
            .points
            .keys()
            .chain(s.entities.keys())
            .chain(s.constraints.keys())
            .copied()
            .max()
            .unwrap_or(0);
        s.next_id = v
            .get("next_id")
            .and_then(Value::as_u64)
            .unwrap_or(highest.max(1) + 1);
        s.extra = leftovers(
            v,
            &[
                "name",
                "plane",
                "next_id",
                "points",
                "entities",
                "constraints",
                "projections",
            ],
        );
        Ok(s)
    }

    /// The JSON a document holds for this sketch.
    pub fn to_json(&self) -> Value {
        let points: Vec<Value> = self
            .points
            .values()
            .map(|p| {
                let mut m = Map::new();
                m.insert("id".into(), p.id.into());
                m.insert("x".into(), float(p.x));
                m.insert("y".into(), float(p.y));
                m.insert("fixed".into(), p.fixed.into());
                m.insert("origin".into(), p.origin.into());
                put(&mut m, &p.extra);
                Value::Object(m)
            })
            .collect();
        let entities: Vec<Value> = self
            .entities
            .values()
            .map(|e| {
                let mut m = Map::new();
                m.insert("id".into(), e.id.into());
                m.insert("kind".into(), e.kind.clone().into());
                m.insert("points".into(), id_list(&e.points));
                m.insert("radius".into(), float(e.radius));
                m.insert("construction".into(), e.construction.into());
                m.insert("ccw".into(), e.ccw.into());
                put(&mut m, &e.extra);
                Value::Object(m)
            })
            .collect();
        let constraints: Vec<Value> = self
            .constraints
            .values()
            .map(|c| {
                let mut m = Map::new();
                m.insert("id".into(), c.id.into());
                m.insert("kind".into(), c.kind.clone().into());
                m.insert("points".into(), id_list(&c.points));
                m.insert("entities".into(), id_list(&c.entities));
                m.insert("value".into(), float(c.value));
                m.insert("expression".into(), c.expression.clone().into());
                m.insert("name".into(), c.name.clone().into());
                m.insert("driving".into(), c.driving.into());
                m.insert("label_offset".into(), floats(&c.label_offset));
                put(&mut m, &c.extra);
                Value::Object(m)
            })
            .collect();
        let projections: Vec<Value> = self
            .projections
            .iter()
            .map(|r| {
                let mut m = Map::new();
                m.insert("id".into(), r.id.into());
                m.insert("source".into(), Value::Object(r.source.clone()));
                m.insert("entities".into(), id_list(&r.entities));
                m.insert("construction".into(), r.construction.into());
                m.insert("stale".into(), r.stale.into());
                put(&mut m, &r.extra);
                Value::Object(m)
            })
            .collect();
        let mut out = Map::new();
        out.insert("name".into(), self.name.clone().into());
        out.insert("plane".into(), self.plane.to_json());
        out.insert("next_id".into(), self.next_id.into());
        out.insert("points".into(), Value::Array(points));
        out.insert("entities".into(), Value::Array(entities));
        out.insert("constraints".into(), Value::Array(constraints));
        out.insert("projections".into(), Value::Array(projections));
        put(&mut out, &self.extra);
        Value::Object(out)
    }

    pub fn copy(&self) -> Sketch {
        Sketch::from_json(&self.to_json()).expect("a sketch always writes valid JSON")
    }

    // ---- what a solve says about the geometry

    /// True when nothing about this entity can move any more.
    pub fn entity_constrained(&self, id: u64) -> bool {
        let Some(e) = self.entities.get(&id) else {
            return false;
        };
        if e.points.iter().any(|p| self.free_points.contains(p)) {
            return false;
        }
        !(has_radius(&e.kind) && self.free_radii.contains(&e.id))
    }

    pub fn point_constrained(&self, id: u64) -> bool {
        !self.free_points.contains(&id)
    }

    /// A short description of a constraint, for lists of conflicts: `d2: distance 25 mm (point 4 and point 7)`,
    /// `horizontal line 5`, `coincident point 4 and point 7`.
    pub fn describe_constraint(&self, c: &Constraint) -> String {
        let mut parts: Vec<String> = c
            .entities
            .iter()
            .map(|id| {
                let kind = self.entities.get(id).map_or("curve", |e| e.kind.as_str());
                format!("{} {id}", kind.replace('_', " "))
            })
            .collect();
        parts.extend(c.points.iter().map(|id| format!("point {id}")));
        let joined = parts.join(" and ");
        let kind = c.kind.replace('_', " ");
        if c.is_dimension() {
            let unit = if c.kind == "angle" { "\u{b0}" } else { " mm" };
            let mut n = format!("{:.3}", c.value);
            while n.contains('.') && (n.ends_with('0') || n.ends_with('.')) {
                n.pop();
            }
            let tag = if c.driving { "" } else { " (reference)" };
            format!("{}: {kind} {n}{unit} ({joined}){tag}", c.name)
        } else {
            format!("{kind} {joined}")
        }
    }

    pub fn dimension(&self, name: &str) -> Option<&Constraint> {
        self.constraints.values().find(|c| c.name == name)
    }

    /// The next free d1, d2, ... in this sketch.
    pub fn next_dimension_name(&self) -> String {
        let taken: BTreeSet<&str> = self
            .constraints
            .values()
            .filter(|c| !c.name.is_empty())
            .map(|c| c.name.as_str())
            .collect();
        (1..)
            .map(|i| format!("d{i}"))
            .find(|n| !taken.contains(n.as_str()))
            .expect("an unbounded range")
    }
}
