//! Joints: a friendlier layer over constraints.
//!
//! A joint is a named set of constraints (which the solver understands) together with what
//! a person means by it: which kind of movement it allows, how far, and where it stands
//! now. Driving a joint moves the component by that movement; the constraints stay as they
//! are, and are satisfied before and after.

use serde_json::{Map, Value, json};

use crate::model::{extra_of, finish, float, int, text};

pub const FIXED: &str = "fixed";
pub const REVOLUTE: &str = "revolute";
pub const SLIDER: &str = "slider";
pub const CYLINDRICAL: &str = "cylindrical";
pub const BALL: &str = "ball";
pub const PLANAR: &str = "planar";
/// Every kind of joint.
pub const JOINT_KINDS: [&str; 6] = [FIXED, REVOLUTE, SLIDER, CYLINDRICAL, BALL, PLANAR];

/// How many ways the second component can move in the first's frame, by kind.
pub fn nominal_dof(kind: &str) -> usize {
    match kind {
        FIXED => 0,
        REVOLUTE | SLIDER => 1,
        CYLINDRICAL => 2,
        _ => 3,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Joint {
    pub id: i64,
    pub name: String,
    pub kind: String,
    /// The occurrence that stays (the first side) and the one that moves.
    pub a: i64,
    pub b: i64,
    /// The constraints that make the joint, in the order they were made; the first holds
    /// the axis the joint turns or slides along.
    pub constraints: Vec<i64>,
    /// The range of the turn, degrees (revolute and cylindrical).
    pub limits: Option<[f64; 2]>,
    /// The range of the slide, millimetres (slider and cylindrical).
    pub slide_limits: Option<[f64; 2]>,
    /// Where the turn stands, degrees from where the joint was made.
    pub value: f64,
    /// Where the slide stands, millimetres from where the joint was made.
    pub slide: f64,
    pub extra: Map<String, Value>,
}

fn range(v: &Value, key: &str) -> Option<[f64; 2]> {
    let a = v.get(key)?.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])
}

impl Joint {
    pub fn from_json(v: &Value) -> Joint {
        Joint {
            id: int(v, "id", 0),
            name: text(v, "name", ""),
            kind: text(v, "kind", FIXED),
            a: int(v, "a", 0),
            b: int(v, "b", 0),
            constraints: v
                .get("constraints")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_i64).collect())
                .unwrap_or_default(),
            limits: range(v, "limits"),
            slide_limits: range(v, "slide_limits"),
            value: float(v, "value", 0.0),
            slide: float(v, "slide", 0.0),
            extra: extra_of(
                v,
                &[
                    "id",
                    "name",
                    "kind",
                    "a",
                    "b",
                    "constraints",
                    "limits",
                    "slide_limits",
                    "value",
                    "slide",
                ],
            ),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("name".into(), json!(self.name));
        m.insert("kind".into(), json!(self.kind));
        m.insert("a".into(), json!(self.a));
        m.insert("b".into(), json!(self.b));
        m.insert("constraints".into(), json!(self.constraints));
        m.insert("limits".into(), json!(self.limits));
        m.insert("slide_limits".into(), json!(self.slide_limits));
        m.insert("value".into(), json!(self.value));
        m.insert("slide".into(), json!(self.slide));
        finish(m, &self.extra)
    }
}
