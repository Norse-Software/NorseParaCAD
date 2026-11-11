#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F2): the Rust kernel against the Python reference.
//!
//! `oracle/kernel.json` holds recipes (build a shape step by step) and what the
//! old kernel measured for each result: volume, area, centre, box, counts, and
//! the area, length and centre of every face and edge in the order the old
//! kernel listed them. Replaying a recipe here must give the same numbers, and
//! the same errors for the recipes that are meant to fail.

mod common;

use common::{close, recipes, v3};
use serde_json::Value;
use sf_kernel::{BoolOp, KernelError, Kind, Shape};

fn compare(name: &str, shape: &Shape, want: &Value, unordered: bool, wrong: &mut Vec<String>) {
    let mut note = |what: &str, got: String, expect: String| {
        wrong.push(format!("{name}: {what}: got {got}, want {expect}"))
    };
    let props = shape.properties().expect("properties");
    let num = |k: &str| want[k].as_f64().unwrap();
    if !close(props.volume, num("volume")) {
        note(
            "volume",
            props.volume.to_string(),
            num("volume").to_string(),
        );
    }
    if !close(props.area, num("area")) {
        note("area", props.area.to_string(), num("area").to_string());
    }
    let w = v3(&want["centre"]);
    if (0..3).any(|i| !close(props.centre[i], w[i])) {
        note("centre", format!("{:?}", props.centre), format!("{w:?}"));
    }
    let b = props.bbox.expect("box");
    for (what, got, key) in [
        ("bbox min", b.min, "bbox_min"),
        ("bbox max", b.max, "bbox_max"),
    ] {
        let w = v3(&want[key]);
        if (0..3).any(|i| !close(got[i], w[i])) {
            note(what, format!("{got:?}"), format!("{w:?}"));
        }
    }
    for (what, got, key) in [
        ("faces", props.faces, "faces"),
        ("edges", props.edges, "edges"),
        ("vertices", props.vertices, "vertices"),
        ("solids", props.solids, "solids"),
    ] {
        if got as u64 != want[key].as_u64().unwrap() {
            note(what, got.to_string(), want[key].to_string());
        }
    }
    if shape.is_valid() != want["valid"].as_bool().unwrap() {
        note(
            "valid",
            shape.is_valid().to_string(),
            want["valid"].to_string(),
        );
    }
    if unordered {
        // the faces of this shape come in another order from the reference's
        // (it is built another way), so the lists are compared sorted
        let sorted = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v
        };
        let got_areas = sorted(
            shape
                .faces()
                .expect("faces")
                .iter()
                .map(|f| f.area().unwrap())
                .collect(),
        );
        let want_areas = sorted(
            want["face_areas"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_f64().unwrap())
                .collect(),
        );
        let got_lengths = sorted(
            shape
                .edges()
                .expect("edges")
                .iter()
                .map(|e| e.length().unwrap())
                .collect(),
        );
        let want_lengths = sorted(
            want["edge_lengths"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| l.as_f64().unwrap())
                .collect(),
        );
        let same = |a: &[f64], b: &[f64]| {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| close(*x, *y))
        };
        if !same(&got_areas, &want_areas) {
            note(
                "sorted face areas",
                format!("{got_areas:?}"),
                format!("{want_areas:?}"),
            );
        }
        if !same(&got_lengths, &want_lengths) {
            note(
                "sorted edge lengths",
                format!("{got_lengths:?}"),
                format!("{want_lengths:?}"),
            );
        }
        return;
    }
    // every face and edge, in the order the old kernel listed them
    let faces = shape.faces().expect("faces");
    let edges = shape.edges().expect("edges");
    for (i, face) in faces.iter().enumerate() {
        let (a, c) = (face.area().unwrap(), face.centre().unwrap());
        let (wa, wc) = (
            want["face_areas"][i].as_f64().unwrap(),
            v3(&want["face_centres"][i]),
        );
        if !close(a, wa) || (0..3).any(|k| !close(c[k], wc[k])) {
            note(
                &format!("face {i}"),
                format!("area {a} centre {c:?}"),
                format!("area {wa} centre {wc:?}"),
            );
        }
    }
    for (i, edge) in edges.iter().enumerate() {
        let (l, c) = (edge.length().unwrap(), edge.centre().unwrap());
        let (wl, wc) = (
            want["edge_lengths"][i].as_f64().unwrap(),
            v3(&want["edge_centres"][i]),
        );
        if !close(l, wl) || (0..3).any(|k| !close(c[k], wc[k])) {
            note(
                &format!("edge {i}"),
                format!("length {l} centre {c:?}"),
                format!("length {wl} centre {wc:?}"),
            );
        }
    }
}

#[test]
fn every_recipe_matches_the_python_reference() {
    let recipes = recipes();
    assert_eq!(
        recipes.len(),
        76,
        "the fixture changed size: update this test only after reading why"
    );
    let mut wrong = Vec::new();
    let (mut worked, mut failed_as_expected) = (0, 0);
    for rec in &recipes {
        let name = rec["name"].as_str().unwrap();
        let mut done: Vec<Shape> = Vec::new();
        let mut outcome: Result<(), KernelError> = Ok(());
        for step in rec["steps"].as_array().unwrap() {
            match common::run_step(step, &done) {
                Ok(shape) => done.push(shape),
                Err(e) => {
                    outcome = Err(e);
                    break;
                }
            }
        }
        match (rec.get("error"), outcome) {
            (Some(want), Err(e)) => {
                if e.0 != want.as_str().unwrap() {
                    wrong.push(format!("{name}: error {:?}, want {want}", e.0));
                }
                failed_as_expected += 1;
            }
            (Some(want), Ok(())) => wrong.push(format!(
                "{name}: worked, but the reference failed with {want}"
            )),
            (None, Err(e)) => wrong.push(format!(
                "{name}: failed with {:?}, the reference worked",
                e.0
            )),
            (None, Ok(())) => {
                compare(
                    name,
                    done.last().unwrap(),
                    &rec["result"],
                    rec.get("unordered").is_some(),
                    &mut wrong,
                );
                worked += 1;
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems ({worked} worked, {failed_as_expected} failed as expected):\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(
        worked >= 40 && failed_as_expected >= 10,
        "{worked} / {failed_as_expected}"
    );
}

#[test]
fn topology_order_is_stable_between_runs() {
    sf_kernel::init();
    let make = || {
        let plate = sf_kernel::box_shape(100.0, 60.0, 10.0, [0.0; 3], false).unwrap();
        let hole = sf_kernel::cylinder(6.0, 30.0, [30.0, 30.0, -5.0], [0.0, 0.0, 1.0]).unwrap();
        sf_kernel::boolean(&plate, &hole, BoolOp::Cut).unwrap()
    };
    let (a, b) = (make(), make());
    let centres = |s: &Shape| -> Vec<[f64; 3]> {
        s.faces()
            .unwrap()
            .iter()
            .map(|f| f.centre().unwrap())
            .collect()
    };
    assert_eq!(centres(&a), centres(&b));
    assert_eq!(a.count(Kind::Face), 7);
}
