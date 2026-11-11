#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F6, step 1): persistent references, against the Python
//! reference.
//!
//! 151 shapes: boxes, a cylinder, plates with holes, wedges, a sphere and the kernel's
//! own recipes, each also resized, moved by little and by a lot, turned, rounded and
//! mirrored, plus 36 plates with random holes edited at random, so that choices come
//! close and every weight of the score matters. The old code
//! takes a fingerprint of every face, edge and corner, makes a reference to each,
//! and looks each up again in an edited version of the shape. The Rust code must
//! take the same fingerprints, pick the same candidate, be as sure or as unsure,
//! and refresh what it remembers to the same numbers. Then the sets: picked twice,
//! picked on a body one step ahead, and resolved against seven other shapes.

use std::collections::HashMap;
use std::path::Path;

use serde_json::{Value, json};
use sf_kernel::Shape;
use sf_naming::{Fingerprint, RefKind, RefSet, ShapeRef, normalise_geom};

fn fixture() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../oracle/naming.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("read oracle/naming.json"))
        .expect("parse")
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

fn first_difference(a: &Value, b: &Value, at: &str) -> Option<String> {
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

/// The old program wrote OpenCASCADE's names for surface and curve kinds; the Rust
/// side writes plain words. Say the expected ones in those.
fn plain(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, x)| {
                    let x = if k == "geom" {
                        json!(normalise_geom(x.as_str().unwrap()))
                    } else {
                        plain(x)
                    };
                    (k.clone(), x)
                })
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(plain).collect()),
        other => other.clone(),
    }
}

fn kind(text: &str) -> RefKind {
    RefKind::parse(text).unwrap()
}

fn shapes(fx: &Value) -> HashMap<String, Shape> {
    sf_kernel::init();
    fx["shapes"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(n, t)| (n.clone(), Shape::from_brep(t.as_str().unwrap()).unwrap()))
        .collect()
}

fn pool(shape: &Shape, k: RefKind) -> Vec<Shape> {
    match k {
        RefKind::Face => shape.faces().unwrap(),
        RefKind::Edge => shape.edges().unwrap(),
        RefKind::Vertex => shape.vertices().unwrap(),
    }
}

fn index_of(shape: &Shape, k: RefKind, found: &Shape) -> Value {
    pool(shape, k)
        .iter()
        .position(|c| c.same_as(found))
        .map_or(Value::Null, |i| json!(i))
}

fn fingerprint_json(f: &Fingerprint) -> Value {
    let mut m = serde_json::Map::new();
    m.insert("kind".into(), json!(f.kind.as_str()));
    m.insert("index".into(), json!(f.index));
    m.insert("centre".into(), json!(f.centre));
    m.insert("size".into(), json!(f.size));
    m.insert("geom".into(), json!(f.geom));
    if let Some(n) = f.normal {
        m.insert("normal".into(), json!(n));
    }
    Value::Object(m)
}

#[test]
fn every_face_edge_and_corner_is_fingerprinted_as_the_old_code_did() {
    let fx = fixture();
    let all = shapes(&fx);
    assert_eq!(
        all.len(),
        151,
        "the fixture changed size: read why before changing this"
    );
    let mut wrong = Vec::new();
    for (name, per_kind) in fx["fingerprints"].as_object().unwrap() {
        for (k, want) in per_kind.as_object().unwrap() {
            let k = kind(k);
            let got: Vec<Value> = pool(&all[name], k)
                .iter()
                .enumerate()
                .map(|(i, s)| fingerprint_json(&Fingerprint::of(s, k, i).unwrap()))
                .collect();
            if let Some(d) = first_difference(&Value::Array(got), &plain(want), "") {
                wrong.push(format!("{name} {}: {d}", k.as_str()));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn every_reference_finds_what_the_old_code_found() {
    let fx = fixture();
    let all = shapes(&fx);
    let list = fx["resolutions"].as_array().unwrap();
    assert_eq!(
        list.len(),
        5340,
        "the fixture changed size: read why before changing this"
    );
    let (mut wrong, mut unsure, mut nothing) = (Vec::new(), 0, 0);
    for r in list {
        let (before, after, k) = (
            r["before"].as_str().unwrap(),
            r["after"].as_str().unwrap(),
            kind(r["kind"].as_str().unwrap()),
        );
        let i = r["index"].as_u64().unwrap() as usize;
        let label = format!("{before} -> {after} {} {i}", k.as_str());
        // some references were made without knowing where they sat inside the part
        let within = r["within"].as_bool().unwrap();
        let mut reference = ShapeRef::capture(
            &pool(&all[before], k)[i],
            k,
            i,
            within.then_some(&all[before]),
        )
        .unwrap();
        if let Some(d) = first_difference(&reference.to_json(), &plain(&r["captured"]), "") {
            wrong.push(format!("{label}: captured {d}"));
            continue;
        }
        let found = reference.rebind(&all[after]).unwrap();
        let got = found
            .as_ref()
            .map_or(Value::Null, |f| index_of(&all[after], k, f));
        if got != r["found"] {
            wrong.push(format!("{label}: found {got}, want {}", r["found"]));
            continue;
        }
        if reference.resolved != r["resolved"].as_bool().unwrap() {
            wrong.push(format!(
                "{label}: resolved {}, want {}",
                reference.resolved, r["resolved"]
            ));
            continue;
        }
        if let Some(d) = first_difference(&reference.to_json(), &plain(&r["rebound"]), "") {
            wrong.push(format!("{label}: rebound {d}"));
        }
        unsure += usize::from(!reference.resolved);
        nothing += usize::from(found.is_none());
    }
    assert!(
        wrong.is_empty(),
        "{} of {} differ:\n{}",
        wrong.len(),
        list.len(),
        wrong
            .iter()
            .take(25)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert_eq!(
        (unsure, nothing),
        (795, 325),
        "the mix of sure, unsure and lost must be the reference's"
    );
}

#[test]
fn sets_capture_and_resolve_as_the_old_code_did() {
    let fx = fixture();
    let all = shapes(&fx);
    let mut wrong = Vec::new();
    for s in fx["sets"].as_array().unwrap() {
        let label = s["label"].as_str().unwrap();
        let (k, shape) = (
            kind(s["kind"].as_str().unwrap()),
            &all[s["shape"].as_str().unwrap()],
        );
        // what was picked is rebuilt the way the generator did
        let picked: Vec<Shape> = match label {
            "a_face_picked_twice_is_kept_once" => {
                let faces = shape.faces().unwrap();
                let top: Vec<Shape> = faces
                    .iter()
                    .filter(|f| f.centre().unwrap()[2] > 19.0)
                    .cloned()
                    .collect();
                let bottom: Vec<Shape> = faces
                    .iter()
                    .filter(|f| f.centre().unwrap()[2] < 1.0)
                    .cloned()
                    .collect();
                [top.clone(), top, bottom].concat()
            }
            "every_face_of_a_box" => shape.faces().unwrap(),
            "every_edge_of_a_box" => shape.edges().unwrap(),
            "edges_of_a_plate" => shape
                .edges()
                .unwrap()
                .into_iter()
                .filter(|e| e.length().unwrap() > 50.0)
                .collect(),
            "faces_of_two_holes" => shape
                .faces()
                .unwrap()
                .into_iter()
                .filter(|f| f.surface_type().unwrap().as_str() == "cylinder")
                .collect(),
            "picked_on_a_body_one_step_ahead" => all[s["picked_from"].as_str().unwrap()]
                .faces()
                .unwrap()
                .into_iter()
                .filter(|f| f.centre().unwrap()[2] > 19.0)
                .collect(),
            other => panic!("no recipe for {other}"),
        };
        let mut set = RefSet::new();
        set.capture_from(shape, k, &picked).unwrap();
        if let Some(d) = first_difference(&Value::Array(set.to_json()), &plain(&s["refs"]), "") {
            wrong.push(format!("{label}: captured {d}"));
            continue;
        }
        for (after, want) in s
            .get("after")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            let mut fresh = RefSet::from_json(&set.to_json());
            let (found, lost) = fresh.resolve_all(&all[after]).unwrap();
            let got_found: Vec<Value> = found.iter().map(|f| index_of(&all[after], k, f)).collect();
            if Value::Array(got_found.clone()) != want["found"] || json!(lost) != want["lost"] {
                wrong.push(format!(
                    "{label} -> {after}: found {got_found:?} lost {lost:?}, want {} {}",
                    want["found"], want["lost"]
                ));
                continue;
            }
            if let Some(d) =
                first_difference(&Value::Array(fresh.to_json()), &plain(&want["refs"]), "")
            {
                wrong.push(format!("{label} -> {after}: refreshed {d}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
