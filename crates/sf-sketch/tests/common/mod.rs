#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(dead_code)]
//! Helpers for the sketch tests: the fixtures, the operation language the
//! reference scenarios are written in, and comparison of numbers in JSON.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::Value;
use sf_sketch::{Plane, Sketch, script};

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

pub fn fixture() -> Value {
    let path = root().join("oracle/sketch.json");
    serde_json::from_str(&std::fs::read_to_string(&path).expect("read oracle/sketch.json"))
        .expect("parse")
}

/// Close enough: numbers the reference rounded to 12 digits and solved with
/// other linear algebra, so a tolerance a long way inside any drawing's accuracy.
pub fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-7 * a.abs().max(b.abs()).max(1.0)
}

/// Whether two JSON values are the same, numbers compared with `close`.
pub fn same_json(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => close(x.as_f64().unwrap(), y.as_f64().unwrap()),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same_json(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| same_json(v, w)))
        }
        _ => a == b,
    }
}

/// The first place two JSON values differ, for a message.
pub fn first_difference(a: &Value, b: &Value, at: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    Some(w) => {
                        if let Some(d) = first_difference(v, w, &format!("{at}.{k}")) {
                            return Some(d);
                        }
                    }
                    None => return Some(format!("{at}.{k} is missing")),
                }
            }
            y.keys()
                .find(|k| !x.contains_key(*k))
                .map(|k| format!("{at}.{k} is extra"))
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!("{at}: {} items, want {}", x.len(), y.len()));
            }
            x.iter()
                .zip(y)
                .enumerate()
                .find_map(|(i, (p, q))| first_difference(p, q, &format!("{at}[{i}]")))
        }
        _ if same_json(a, b) => None,
        _ => Some(format!("{at}: {a} vs {b}")),
    }
}

fn list(v: Vec<u64>) -> Value {
    Value::Array(v.into_iter().map(Value::from).collect())
}

// ------------------------------------------------------------ the language

pub fn plane_of(scenario: &Value) -> Plane {
    script::plane_from_json(scenario.get("plane")).unwrap()
}

/// What an operation gave back, as the reference recorded it, and for a solve
/// whether it converged.
pub fn apply(
    sketch: &mut Sketch,
    op: &Value,
    names: &mut HashMap<String, Value>,
) -> (Value, Option<bool>) {
    let done = script::apply(sketch, op, names).unwrap();
    (done.returned, done.converged)
}

/// What a solve leaves behind, in the shape the reference recorded it.
pub fn state(sketch: &Sketch) -> Value {
    let n = |x: f64| serde_json::Number::from_f64(x).map_or(Value::Null, Value::Number);
    let sorted = |s: &std::collections::BTreeSet<u64>| list(s.iter().copied().collect());
    let mut conflicting = sketch.conflicting.clone();
    conflicting.sort_unstable();
    serde_json::json!({
        "dof": sketch.dof,
        "message": sketch.solve_message,
        "conflicting": list(conflicting),
        "free_points": sorted(&sketch.free_points),
        "free_radii": sorted(&sketch.free_radii),
        "points": sketch.points.iter().map(|(i, p)| (i.to_string(), serde_json::json!([n(p.x), n(p.y)]))).collect::<serde_json::Map<_, _>>(),
        "radii": sketch.entities.iter().filter(|(_, e)| matches!(e.kind.as_str(), "circle" | "arc")).map(|(i, e)| (i.to_string(), n(e.radius))).collect::<serde_json::Map<_, _>>(),
        "dimensions": sketch.constraints.values().filter(|c| !c.name.is_empty()).map(|c| (c.name.clone(), n(c.value))).collect::<serde_json::Map<_, _>>(),
        "entity_constrained": sketch.entities.keys().map(|i| (i.to_string(), Value::Bool(sketch.entity_constrained(*i)))).collect::<serde_json::Map<_, _>>(),
        "point_constrained": sketch.points.keys().map(|i| (i.to_string(), Value::Bool(sketch.point_constrained(*i)))).collect::<serde_json::Map<_, _>>(),
    })
}
