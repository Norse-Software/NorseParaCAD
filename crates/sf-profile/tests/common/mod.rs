#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(dead_code)]
//! Helpers for the profile tests: the fixtures, comparison of JSON with numbers
//! in it, and what the reference recorded about a sketch, as Rust measures it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sf_kernel::{Kind, Shape};
use sf_profile as profile;
use sf_sketch::{Sketch, script};

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

pub fn fixture() -> Value {
    let path = root().join("oracle/profile.json");
    serde_json::from_str(&std::fs::read_to_string(&path).expect("read oracle/profile.json"))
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

/// A sketch built from a list of operations on a plane, as the scenarios say.
pub fn build(plane: Option<&Value>, ops: &Value) -> Sketch {
    let mut sketch = Sketch::new(script::plane_from_json(plane).unwrap(), "S");
    let mut names = HashMap::new();
    for op in ops.as_array().unwrap() {
        script::apply(&mut sketch, op, &mut names).unwrap();
    }
    sketch
}

fn three(p: [f64; 3]) -> Value {
    json!([p[0], p[1], p[2]])
}

fn bbox(s: &Shape) -> Value {
    s.bounding_box()
        .unwrap()
        .map_or(Value::Null, |b| json!([three(b.min), three(b.max)]))
}

pub fn face_facts(f: &Shape) -> Value {
    json!({
        "area": f.area().unwrap(),
        "centre": three(f.centre().unwrap()),
        "wires": f.count(Kind::Wire),
        "edges": f.count(Kind::Edge),
        "vertices": f.count(Kind::Vertex),
        "bbox": bbox(f),
    })
}

pub fn wire_facts(w: &Shape) -> Value {
    let edges = w.edges().unwrap();
    json!({
        "edges": edges.len(),
        "length": edges.iter().map(|e| e.length().unwrap()).sum::<f64>(),
        "centre": edges.first().map_or(Value::Null, |e| three(e.centre().unwrap())),
        "bbox": bbox(w),
    })
}

/// Everything the reference recorded about one sketch, measured here.
pub fn facts(sketch: &Sketch) -> Value {
    let (loops, open) = sketch.chains();
    let edges: serde_json::Map<String, Value> = sketch
        .entities
        .keys()
        .map(|&id| {
            let v = profile::sketch_edge(sketch, id).map_or(
                Value::Null,
                |e| json!({"length": e.length().unwrap(), "centre": three(e.centre().unwrap())}),
            );
            (id.to_string(), v)
        })
        .collect();
    let regions: Vec<Value> = profile::sketch_regions(sketch)
        .iter()
        .map(|r| {
            json!({"index": r.index, "area": r.area, "centre": r.centre, "centroid": r.centroid, "face": face_facts(&r.face)})
        })
        .collect();
    let profile_facts = match profile::sketch_profile(sketch, None) {
        Ok(p) => {
            let faces = p.faces().unwrap();
            json!({"faces": faces.len(), "area": faces.iter().map(|f| f.area().unwrap()).sum::<f64>(),
                   "is_compound": p.kind() == Some(Kind::Compound)})
        }
        Err(e) => json!({"error": e.0}),
    };
    let path = match profile::sketch_path_wire(sketch) {
        Ok(w) => wire_facts(&w),
        Err(e) => json!({"error": e.0}),
    };
    json!({
        "chains": {"loops": loops, "open": open},
        "edges": edges,
        "wires": profile::sketch_wires(sketch).iter().map(wire_facts).collect::<Vec<_>>(),
        "faces": profile::sketch_faces(sketch).iter().map(face_facts).collect::<Vec<_>>(),
        "region_faces": profile::sketch_regions_faces(sketch).iter().map(face_facts).collect::<Vec<_>>(),
        "regions": regions,
        "profile": profile_facts,
        "path": path,
    })
}
