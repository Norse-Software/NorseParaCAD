//! The assembly as the file keeps it: placed occurrences of parts, and constraints
//! between them. Read from the document's JSON and written back into it; what this
//! version does not know is kept in `extra` on every level, so a file written by a newer
//! one survives a round trip.

use serde_json::{Map, Value, json};
use sf_core::params::py_str;
use sf_naming::ShapeRef;

use crate::joint::Joint;
use crate::pattern::Pattern;
use crate::placement::{Placement, V3};

// ------------------------------------------------------------------ reading helpers

pub fn text(m: &Value, key: &str, default: &str) -> String {
    m.get(key).map_or_else(|| default.to_owned(), py_str)
}

/// `bool(data.get(key, default))`, truthiness as the old program read it.
pub fn flag(m: &Value, key: &str, default: bool) -> bool {
    match m.get(key) {
        None => default,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Null) => false,
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

pub fn int(m: &Value, key: &str, default: i64) -> i64 {
    match m.get(key) {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|x| x as i64))
            .unwrap_or(default),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(default),
        Some(Value::Bool(b)) => i64::from(*b),
        _ => default,
    }
}

pub fn float(m: &Value, key: &str, default: f64) -> f64 {
    match m.get(key) {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(default),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(default),
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        _ => default,
    }
}

pub fn triple(m: &Value, key: &str, default: V3) -> V3 {
    let Some(a) = m.get(key).and_then(Value::as_array) else {
        return default;
    };
    let mut out = default;
    for (slot, x) in out.iter_mut().zip(a) {
        *slot = x.as_f64().unwrap_or(0.0);
    }
    out
}

pub fn extra_of(v: &Value, known: &[&str]) -> Map<String, Value> {
    v.as_object()
        .map(|o| {
            o.iter()
                .filter(|(k, _)| !known.contains(&k.as_str()))
                .map(|(k, x)| (k.clone(), x.clone()))
                .collect()
        })
        .unwrap_or_default()
}

pub fn finish(mut m: Map<String, Value>, extra: &Map<String, Value>) -> Value {
    for (k, v) in extra {
        m.entry(k.clone()).or_insert_with(|| v.clone());
    }
    Value::Object(m)
}

// ------------------------------------------------------------------ the kinds

pub const MATE: &str = "mate";
pub const FLUSH: &str = "flush";
pub const ANGLE: &str = "angle";
pub const TANGENT: &str = "tangent";
pub const INSERT: &str = "insert";
/// Every kind of constraint.
pub const KINDS: [&str; 5] = [MATE, FLUSH, ANGLE, TANGENT, INSERT];

pub const PLANE: &str = "plane";
pub const AXIS: &str = "axis";
pub const CIRCLE: &str = "circle";
pub const POINT: &str = "point";

// ------------------------------------------------------------------ the pieces

/// A part (or another assembly) a placement refers to. The path is relative to the
/// assembly's file, so a project folder can be moved as a unit; `name` is the file name
/// as it was when the reference was made, which is what makes a broken link reportable.
#[derive(Debug, Clone, PartialEq)]
pub struct ComponentRef {
    pub path: String,
    pub name: String,
    pub label: String,
    pub transform: Vec<f64>,
    pub suppressed: bool,
    pub extra: Map<String, Value>,
}

impl Default for ComponentRef {
    fn default() -> Self {
        ComponentRef {
            path: String::new(),
            name: String::new(),
            label: String::new(),
            transform: vec![0.0; 6],
            suppressed: false,
            extra: Map::new(),
        }
    }
}

impl ComponentRef {
    pub fn from_json(v: &Value) -> ComponentRef {
        let transform = v.get("transform").and_then(Value::as_array).map_or_else(
            || vec![0.0; 6],
            |a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect(),
        );
        ComponentRef {
            path: text(v, "path", ""),
            name: text(v, "name", ""),
            label: text(v, "label", ""),
            transform,
            suppressed: flag(v, "suppressed", false),
            extra: extra_of(v, &["path", "name", "label", "transform", "suppressed"]),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("path".into(), json!(self.path));
        m.insert("name".into(), json!(self.name));
        m.insert("label".into(), json!(self.label));
        m.insert("transform".into(), json!(self.transform));
        m.insert("suppressed".into(), json!(self.suppressed));
        finish(m, &self.extra)
    }
}

/// The geometry a constraint attaches to, in the component's own coordinates: a point, a
/// direction and a radius, which between them describe every piece worth mating.
///
/// | kind | from | origin | direction |
/// |---|---|---|---|
/// | `plane` | a flat face | on the face | the outward normal |
/// | `axis` | a cylinder or a line | on the axis | along it |
/// | `circle` | a circular edge | the centre | along its axis |
/// | `point` | a vertex | the point | none |
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub kind: String,
    pub origin: V3,
    pub direction: V3,
    pub radius: f64,
    pub label: String,
    pub extra: Map<String, Value>,
}

impl Default for Frame {
    fn default() -> Self {
        Frame {
            kind: POINT.to_owned(),
            origin: [0.0; 3],
            direction: [0.0, 0.0, 1.0],
            radius: 0.0,
            label: String::new(),
            extra: Map::new(),
        }
    }
}

impl Frame {
    /// Whether the frame has an axis to be collinear with: an axis or a circle.
    pub fn axial(&self) -> bool {
        self.kind == AXIS || self.kind == CIRCLE
    }

    pub fn from_json(v: &Value) -> Frame {
        Frame {
            kind: text(v, "kind", POINT),
            origin: triple(v, "origin", [0.0; 3]),
            direction: triple(v, "direction", [0.0, 0.0, 1.0]),
            radius: float(v, "radius", 0.0),
            label: text(v, "label", ""),
            extra: extra_of(v, &["kind", "origin", "direction", "radius", "label"]),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("kind".into(), json!(self.kind));
        m.insert("origin".into(), json!(self.origin));
        m.insert("direction".into(), json!(self.direction));
        m.insert("radius".into(), json!(self.radius));
        m.insert("label".into(), json!(self.label));
        finish(m, &self.extra)
    }
}

/// Which piece of which component a constraint holds on to.
#[derive(Debug, Clone, PartialEq)]
pub struct Attachment {
    pub occurrence: i64,
    /// `face` or `edge`.
    pub kind: String,
    /// How to find the piece again after the part changes (see `sf-naming`).
    pub reference: Option<ShapeRef>,
    pub frame: Frame,
    pub extra: Map<String, Value>,
}

impl Default for Attachment {
    fn default() -> Self {
        Attachment {
            occurrence: 0,
            kind: "face".to_owned(),
            reference: None,
            frame: Frame::default(),
            extra: Map::new(),
        }
    }
}

impl Attachment {
    pub fn valid(&self) -> bool {
        self.occurrence > 0
    }

    pub fn from_json(v: &Value) -> Attachment {
        // an empty reference is no reference
        let reference = v.get("ref").filter(|r| match r {
            Value::Object(o) => !o.is_empty(),
            Value::Null => false,
            _ => true,
        });
        Attachment {
            occurrence: int(v, "occurrence", 0),
            kind: text(v, "kind", "face"),
            reference: reference.map(ShapeRef::from_json),
            frame: Frame::from_json(v.get("frame").unwrap_or(&Value::Null)),
            extra: extra_of(v, &["occurrence", "kind", "ref", "frame"]),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("occurrence".into(), json!(self.occurrence));
        m.insert("kind".into(), json!(self.kind));
        m.insert(
            "ref".into(),
            self.reference
                .as_ref()
                .map_or(Value::Null, ShapeRef::to_json),
        );
        m.insert("frame".into(), self.frame.to_json());
        finish(m, &self.extra)
    }
}

/// One relationship between two occurrences. `offset` is an expression over the
/// assembly's parameters (millimetres, or degrees for an angle).
#[derive(Debug, Clone, PartialEq)]
pub struct Constraint {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub a: Attachment,
    pub b: Attachment,
    pub offset: String,
    pub flip: bool,
    pub suppressed: bool,
    pub extra: Map<String, Value>,
}

impl Constraint {
    pub fn uses(&self, occurrence: i64) -> bool {
        self.a.occurrence == occurrence || self.b.occurrence == occurrence
    }

    pub fn from_json(v: &Value) -> Constraint {
        Constraint {
            id: int(v, "id", 0),
            kind: text(v, "kind", MATE),
            name: text(v, "name", ""),
            a: Attachment::from_json(v.get("a").unwrap_or(&Value::Null)),
            b: Attachment::from_json(v.get("b").unwrap_or(&Value::Null)),
            offset: text(v, "offset", "0"),
            flip: flag(v, "flip", false),
            suppressed: flag(v, "suppressed", false),
            extra: extra_of(
                v,
                &[
                    "id",
                    "kind",
                    "name",
                    "a",
                    "b",
                    "offset",
                    "flip",
                    "suppressed",
                ],
            ),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("kind".into(), json!(self.kind));
        m.insert("name".into(), json!(self.name));
        m.insert("a".into(), self.a.to_json());
        m.insert("b".into(), self.b.to_json());
        m.insert("offset".into(), json!(self.offset));
        m.insert("flip".into(), json!(self.flip));
        m.insert("suppressed".into(), json!(self.suppressed));
        finish(m, &self.extra)
    }
}

/// One placed instance of a referenced file.
#[derive(Debug, Clone, PartialEq)]
pub struct Occurrence {
    pub id: i64,
    pub reference: ComponentRef,
    pub name: String,
    pub placement: Placement,
    /// The pose a grounded component had when it was grounded, or last placed by hand.
    /// `None` is "never recorded", which is how files written before it existed read,
    /// and is taken to be the origin.
    pub grounded_placement: Option<Placement>,
    pub grounded: bool,
    pub suppressed: bool,
    pub visible: bool,
    pub extra: Map<String, Value>,
}

impl Occurrence {
    /// Which of the part's own axes are flipped before it is turned and shifted: a
    /// mirrored copy is the same file with a flip, which a rotation cannot say.
    pub fn reflect(&self) -> [bool; 3] {
        let list = self.extra.get("reflect").and_then(Value::as_array);
        [0, 1, 2].map(|k| {
            list.and_then(|l| l.get(k))
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
    }

    pub fn set_reflect(&mut self, mask: [bool; 3]) {
        if mask == [false; 3] {
            self.extra.remove("reflect");
        } else {
            self.extra.insert("reflect".into(), json!(mask));
        }
    }

    /// Whether the occurrence is a mirror image of its file.
    pub fn mirrored(&self) -> bool {
        self.reflect().iter().filter(|f| **f).count() % 2 == 1
    }

    pub fn from_json(v: &Value) -> Occurrence {
        let reference = ComponentRef::from_json(v.get("ref").unwrap_or(&Value::Null));
        let mut placement = Placement::from_json(v.get("placement").unwrap_or(&Value::Null));
        if v.get("placement").is_none() && !reference.transform.is_empty() {
            // the transform list is the older way of storing a placement
            let mut t = reference.transform.clone();
            t.extend([0.0; 6]);
            placement = Placement::new([t[0], t[1], t[2]], [t[3], t[4], t[5]]);
        }
        let grounded_placement = v
            .get("grounded_placement")
            .filter(|p| p.is_object())
            .map(Placement::from_json);
        Occurrence {
            id: int(v, "id", 0),
            reference,
            name: text(v, "name", ""),
            placement,
            grounded_placement,
            grounded: flag(v, "grounded", false),
            suppressed: flag(v, "suppressed", false),
            visible: flag(v, "visible", true),
            extra: extra_of(
                v,
                &[
                    "id",
                    "name",
                    "ref",
                    "placement",
                    "grounded",
                    "suppressed",
                    "visible",
                    "grounded_placement",
                ],
            ),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("name".into(), json!(self.name));
        m.insert("ref".into(), self.reference.to_json());
        m.insert("placement".into(), self.placement.to_json());
        m.insert("grounded".into(), json!(self.grounded));
        m.insert("suppressed".into(), json!(self.suppressed));
        m.insert("visible".into(), json!(self.visible));
        if let Some(p) = &self.grounded_placement {
            // only written when there is one, so older files read the same
            m.insert("grounded_placement".into(), p.to_json());
        }
        finish(m, &self.extra)
    }
}

// ------------------------------------------------------------------ the assembly

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Assembly {
    pub occurrences: Vec<Occurrence>,
    pub constraints: Vec<Constraint>,
    pub patterns: Vec<Pattern>,
    pub joints: Vec<Joint>,
    next_id: i64,
}

fn splitext_stem(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) if i > 0 => &name[..i],
        _ => name,
    }
}

impl Assembly {
    pub fn new() -> Assembly {
        Assembly {
            occurrences: Vec::new(),
            constraints: Vec::new(),
            patterns: Vec::new(),
            joints: Vec::new(),
            next_id: 1,
        }
    }

    pub fn new_id(&mut self) -> i64 {
        let i = self.next_id;
        self.next_id += 1;
        i
    }

    /// `Bracket:1`, `Bracket:2` and so on: the first free number for that base.
    pub fn unique_name(&self, base: &str) -> String {
        let mut i = 1;
        while self
            .occurrences
            .iter()
            .any(|o| o.name == format!("{base}:{i}"))
        {
            i += 1;
        }
        format!("{base}:{i}")
    }

    pub fn occurrence(&self, id: i64) -> Option<&Occurrence> {
        self.occurrences.iter().find(|o| o.id == id)
    }

    pub fn constraint(&self, id: i64) -> Option<&Constraint> {
        self.constraints.iter().find(|c| c.id == id)
    }

    pub fn constraints_on(&self, occurrence: i64) -> Vec<&Constraint> {
        self.constraints
            .iter()
            .filter(|c| c.uses(occurrence))
            .collect()
    }

    /// The referenced files, in placement order.
    pub fn components(&self) -> Vec<&ComponentRef> {
        self.occurrences.iter().map(|o| &o.reference).collect()
    }

    /// Read the assembly from a document's model (the object a file keeps its geometry
    /// in). An assembly written before placements existed lists only `components`: every
    /// reference becomes an occurrence at the origin.
    pub fn from_model(model: &Map<String, Value>) -> Assembly {
        let raw: Vec<Value> = match model.get("occurrences") {
            Some(Value::Array(a)) => a.clone(),
            Some(_) => Vec::new(),
            None => model
                .get("components")
                .and_then(Value::as_array)
                .map(|list| list.iter().map(|c| json!({"ref": c})).collect())
                .unwrap_or_default(),
        };
        let mut a = Assembly::new();
        a.occurrences = raw.iter().map(Occurrence::from_json).collect();
        a.constraints = model
            .get("constraints")
            .and_then(Value::as_array)
            .map(|l| l.iter().map(Constraint::from_json).collect())
            .unwrap_or_default();
        a.patterns = model
            .get("patterns")
            .and_then(Value::as_array)
            .map(|l| l.iter().map(Pattern::from_json).collect())
            .unwrap_or_default();
        a.joints = model
            .get("joints")
            .and_then(Value::as_array)
            .map(|l| l.iter().map(Joint::from_json).collect())
            .unwrap_or_default();

        for i in 0..a.occurrences.len() {
            if a.occurrences[i].name.is_empty() {
                let r = &a.occurrences[i].reference;
                let base = if !r.label.is_empty() {
                    r.label.clone()
                } else if !splitext_stem(&r.name).is_empty() {
                    splitext_stem(&r.name).to_owned()
                } else {
                    "Component".to_owned()
                };
                a.occurrences[i].name = a.unique_name(&base);
            }
        }

        let known = a
            .occurrences
            .iter()
            .map(|o| o.id)
            .chain(a.constraints.iter().map(|c| c.id))
            .chain(a.patterns.iter().map(|p| p.id))
            .chain(a.joints.iter().map(|j| j.id))
            .max();
        let stored = model
            .get("next_id")
            .map(|v| int(&json!({"x": v}), "x", 1))
            .unwrap_or(1);
        a.next_id = stored.max(known.map_or(1, |m| m + 1));
        for i in 0..a.occurrences.len() {
            if a.occurrences[i].id == 0 {
                a.occurrences[i].id = a.new_id();
            }
        }
        a
    }

    /// Write the assembly into a model, over what is there: everything else in it
    /// (parameters, material, rules, whatever a newer version added) is left alone.
    pub fn write_into(&self, model: &mut Map<String, Value>) {
        model.insert("next_id".into(), json!(self.next_id));
        model.insert(
            "occurrences".into(),
            Value::Array(self.occurrences.iter().map(Occurrence::to_json).collect()),
        );
        model.insert(
            "constraints".into(),
            Value::Array(self.constraints.iter().map(Constraint::to_json).collect()),
        );
        // written only when there are some, so a file without them reads and writes as before
        for (key, list) in [
            (
                "patterns",
                self.patterns
                    .iter()
                    .map(Pattern::to_json)
                    .collect::<Vec<_>>(),
            ),
            (
                "joints",
                self.joints.iter().map(Joint::to_json).collect::<Vec<_>>(),
            ),
        ] {
            if list.is_empty() {
                model.remove(key);
            } else {
                model.insert(key.into(), Value::Array(list));
            }
        }
        // a mirror of the occurrence list in the plain reference form, so anything that
        // only wants to know what the file depends on can read it without placements
        model.insert(
            "components".into(),
            Value::Array(
                self.occurrences
                    .iter()
                    .map(|o| o.reference.to_json())
                    .collect(),
            ),
        );
    }
}
