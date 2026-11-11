#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(dead_code)]
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sf_cam::{
    Job, Pass, Profile, Sheet, Tool, ToolpathReport, detect_cut_face, flatten, generate, wire_area,
    wire_bbox,
};
use sf_kernel::{EdgeKind, Shape};

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

pub fn fixture() -> Value {
    let path = root().join("oracle/cam.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("read oracle/cam.json"))
        .expect("parse")
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * a.abs().max(b.abs()).max(1.0)
}

/// The first place two JSON values differ, numbers within `tol` (relative to their size, at
/// least 1).
pub fn first_difference(a: &Value, b: &Value, at: &str, tol: f64) -> Option<String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            (!close(x.as_f64().unwrap(), y.as_f64().unwrap(), tol))
                .then(|| format!("{at}: {a} vs {b}"))
        }
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    Some(w) => {
                        if let Some(d) = first_difference(v, w, &format!("{at}.{k}"), tol) {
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
                .find_map(|(i, (p, q))| first_difference(p, q, &format!("{at}[{i}]"), tol))
        }
        _ => (a != b).then(|| format!("{at}: {a} vs {b}")),
    }
}

pub fn edge_facts(e: &Shape) -> Value {
    let g = e.edge_geometry().unwrap();
    let kind = match g.kind {
        EdgeKind::Line => "line",
        EdgeKind::Circle => "circle",
        EdgeKind::Other => "other",
    };
    json!({"kind": kind, "a": g.first, "b": g.last, "reversed": e.is_reversed(), "length": e.length().unwrap()})
}

pub fn wire_facts(w: &Option<Shape>) -> Value {
    let Some(w) = w else { return Value::Null };
    let (x0, y0, x1, y1) = wire_bbox(w);
    json!({"bbox": [x0, y0, x1, y1], "area": wire_area(w),
           "edges": sf_cam::ordered_edges(w).iter().map(edge_facts).collect::<Vec<_>>()})
}

pub fn pass_facts(p: &Pass) -> Value {
    json!({"part_id": p.part_id, "part_name": p.part_name, "key": p.key, "label": p.label, "side": p.side,
           "outer": p.outer, "order": p.order, "error": p.error, "ok": p.ok(), "summary": p.summary(),
           "wire": wire_facts(&p.wire),
           "lead_in": p.lead_in.as_ref().map_or(Value::Null, edge_facts),
           "lead_out": p.lead_out.as_ref().map_or(Value::Null, edge_facts),
           "edges": p.edges().iter().map(edge_facts).collect::<Vec<_>>()})
}

/// Holes of the same size came in the order of the last digit of their areas in the old program,
/// which nobody can keep; here they come in the order of their keys. Compare passes by part and
/// key instead, without the running number.
pub fn passes_by_key(passes: &mut Value) {
    let Some(a) = passes.as_array_mut() else {
        return;
    };
    for pass in a.iter_mut() {
        pass["order"] = Value::Null;
    }
    a.sort_by_key(|p| {
        (
            p["part_id"].as_i64(),
            p["outer"].as_bool(),
            p["key"].as_str().unwrap_or("").to_owned(),
        )
    });
}

/// The flat profile of every shape of `toolpaths.json`, `None` where it is not a sheet.
pub fn flats_of(fx: &Value) -> HashMap<String, Option<Profile>> {
    let mut flats: HashMap<String, Option<Profile>> = HashMap::new();
    for (name, brep) in fx["shapes"].as_object().unwrap() {
        let shape = Shape::from_brep(brep.as_str().unwrap()).unwrap();
        let d = detect_cut_face(&shape);
        flats.insert(
            name.clone(),
            d.ok.then(|| flatten(d.face.as_ref().unwrap(), d.thickness).unwrap()),
        );
    }
    flats
}

/// A case of `toolpaths.json` cut.
pub fn report_of(case: &Value, flats: &HashMap<String, Option<Profile>>) -> ToolpathReport {
    let mut jobs = Vec::new();
    for j in case["jobs"].as_array().unwrap() {
        let pos = j["position"].as_array().unwrap();
        jobs.push(Job {
            part_id: j["id"].as_i64().unwrap(),
            name: j["name"].as_str().unwrap().to_owned(),
            profile: flats[j["shape"].as_str().unwrap()].clone(),
            position: [pos[0].as_f64().unwrap(), pos[1].as_f64().unwrap()],
            rotation: j["rotation"].as_f64().unwrap_or(0.0),
            mirror: false,
            sides: j["sides"].as_object().map_or(vec![], |o| {
                o.iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
                    .collect()
            }),
        });
    }
    for id in case["no_profile"].as_array().into_iter().flatten() {
        jobs.push(Job {
            part_id: id.as_i64().unwrap(),
            name: "Nothing".into(),
            profile: None,
            position: [0.0; 2],
            rotation: 0.0,
            mirror: false,
            sides: vec![],
        });
    }
    let st = case["sheet"].as_array().unwrap();
    let f = |i: usize| st[i].as_f64().unwrap();
    let stock = Sheet {
        width: f(0),
        height: f(1),
        thickness: f(2),
        margin: f(3),
    };
    let tool = Tool {
        diameter: case["tool"].as_f64().unwrap(),
        plunge: true,
        name: String::new(),
    };
    generate(&jobs, &tool, &stock, case["lead"].as_f64().unwrap_or(0.0))
}
