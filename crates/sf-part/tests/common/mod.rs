#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(dead_code)]
//! Helpers for the part tests: the fixtures, and what a rebuild came to as
//! numbers that can be compared with what the reference recorded.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use sf_part::Rebuilt;

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

pub fn fixture() -> Value {
    let path = root().join("oracle/part.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("read oracle/part.json"))
        .expect("parse")
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-7 * a.abs().max(b.abs()).max(1.0)
}

pub fn first_difference(a: &Value, b: &Value, at: &str) -> Option<String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            (!close(x.as_f64().unwrap(), y.as_f64().unwrap())).then(|| format!("{at}: {a} vs {b}"))
        }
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
        _ => (a != b).then(|| format!("{at}: {a} vs {b}")),
    }
}

/// What the reference recorded, measured on a rebuild.
pub fn facts(built: &Rebuilt) -> Value {
    let bodies: Vec<Value> = built
        .bodies
        .iter()
        .filter(|b| b.valid())
        .map(|b| {
            let p = b.shape.properties().unwrap();
            let bb = p.bbox.unwrap();
            json!({
                "name": b.name, "volume": p.volume, "area": p.area, "centre": p.centre,
                "bbox_min": bb.min, "bbox_max": bb.max,
                "solids": p.solids, "faces": p.faces, "edges": p.edges,
            })
        })
        .collect();
    json!({
        "errors": built.errors.iter().map(|(i, m)| json!([i, m.replace(root().to_str().unwrap(), "<root>")])).collect::<Vec<_>>(),
        "bodies": bodies,
        "invalid_bodies": built.bodies.iter().filter(|b| !b.valid()).count(),
        "projections": projection_facts(built),
    })
}

/// The ends of an arc without which is which: the new program turns an arc round when
/// the old one would have drawn the long way (see `project_for_sketch`).
fn arc_order(mut points: Vec<[f64; 2]>, kind: &str) -> Vec<[f64; 2]> {
    if kind == "arc" && points.len() == 3 {
        points[1..].sort_by(|a, b| a.partial_cmp(b).unwrap());
    }
    points
}

/// Where the shadows on each sketch are after a rebuild, and whether they are stale.
fn projection_facts(built: &Rebuilt) -> Value {
    let mut out = Vec::new();
    for (id, sketch) in &built.sketches {
        for rec in &sketch.projections {
            let entities: Vec<Value> = rec
                .entities
                .iter()
                .filter_map(|e| sketch.entities.get(e))
                .map(|e| {
                    json!({"kind": e.kind, "radius": e.radius,
                           "fixed": e.points.iter().all(|p| sketch.points[p].fixed),
                           "points": arc_order(e.points.iter().map(|p| {
                               let p = &sketch.points[p];
                               [p.x, p.y]
                           }).collect(), &e.kind)})
                })
                .collect();
            out.push(json!({"sketch": id, "stale": rec.stale, "entities": entities}));
        }
    }
    Value::Array(out)
}

pub fn model_of(input: &Value) -> Map<String, Value> {
    input.as_object().unwrap().clone()
}

// ------------------------------------------------------- building parts by hand

use std::collections::HashMap;

use sf_sketch::{Plane, Sketch, script};

/// A sketch feature, drawn with the same operations the scenarios use.
pub fn sketch_feature(id: i64, plane_name: &str, ops: Value) -> Value {
    let plane = match plane_name {
        "XZ" => Plane::new([0.0; 3], [0.0, -1.0, 0.0], [1.0, 0.0, 0.0], "XZ"),
        "YZ" => Plane::new([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], "YZ"),
        other => Plane::new([0.0; 3], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], other),
    }
    .unwrap();
    let mut sketch = Sketch::new(plane, &format!("Sketch{id}"));
    let mut names = HashMap::new();
    for op in ops.as_array().unwrap() {
        script::apply(&mut sketch, op, &mut names).unwrap();
    }
    json!({"id": id, "name": format!("Sketch{id}"), "type": "sketch", "suppressed": false,
           "sketch": sketch.to_json(), "shared": false})
}

pub fn rect(p1: [f64; 2], p2: [f64; 2]) -> Value {
    json!({"op": "rectangle", "p1": p1, "p2": p2})
}

pub fn circle(c: [f64; 2], r: f64) -> Value {
    json!({"op": "circle", "center": c, "radius": r})
}

/// A feature with the fields given, over the defaults a new one has.
pub fn feature(kind: &str, id: i64, fields: Value) -> Value {
    let mut f = json!({"id": id, "name": format!("{kind}{id}"), "type": kind, "suppressed": false});
    f.as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    f
}

pub fn part(features: Vec<Value>) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("parameters".into(), json!([]));
    m.insert("features".into(), Value::Array(features));
    m
}

pub fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0)
}

/// The one body of a rebuild, measured.
pub fn only_body(built: &Rebuilt) -> sf_kernel::Properties {
    assert!(built.errors.is_empty(), "errors: {:?}", built.errors);
    let live: Vec<_> = built.bodies.iter().filter(|b| b.valid()).collect();
    assert_eq!(live.len(), 1, "bodies: {}", live.len());
    live[0].shape.properties().unwrap()
}

/// A box is where it should be, to the padding the kernel gives boxes.
pub fn box_is(b: &sf_kernel::BBox, min: [f64; 3], max: [f64; 3]) {
    for i in 0..3 {
        assert!(
            (b.min[i] - min[i]).abs() < 1e-6 && (b.max[i] - max[i]).abs() < 1e-6,
            "{:?} {:?} want {min:?} {max:?}",
            b.min,
            b.max
        );
    }
}
