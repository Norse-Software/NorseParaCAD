#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F3): the Rust sketch against the Python reference.
//!
//! 52 scenarios (every constraint, every shape the old app draws, dimension
//! expressions, over- and under-constrained sketches, dragging, a tilted plane)
//! are replayed operation by operation. What each drawing operation returns
//! (the ids), and what each solve leaves (where every point and radius is, the
//! degrees of freedom, which points and radii are loose, which constraints
//! conflict, the message) must match. Then the 77 sketches in the example
//! documents are read, written back, solved as saved, and solved again after
//! being knocked out of shape.

mod common;

use std::collections::HashMap;

use common::{apply, close, first_difference, fixture, plane_of, same_json, state};
use serde_json::Value;
use sf_sketch::{Sketch, SolveOptions};

/// A deliberate difference from the old app (parity item "reference dimensions"): a dimension
/// that does not drive used to keep the number it was typed with (99 here); now it shows what
/// the geometry measures (10, the length the line has). Nothing else about the scenario differs.
fn reference_follows_geometry(name: &str) -> bool {
    name == "driven_dimension_is_ignored"
}

#[test]
fn every_scenario_gives_what_the_python_sketch_gave() {
    let fx = fixture();
    let scenarios = fx["scenarios"].as_object().unwrap();
    assert_eq!(
        scenarios.len(),
        52,
        "the fixture changed size: read why before changing this"
    );
    let mut wrong = Vec::new();
    for (name, sc) in scenarios {
        let mut sketch = Sketch::new(plane_of(sc), "Sketch");
        let mut names = HashMap::new();
        for (op, want) in sc["ops"]
            .as_array()
            .unwrap()
            .iter()
            .zip(sc["results"].as_array().unwrap())
        {
            let (got, converged) = apply(&mut sketch, op, &mut names);
            let kind = op["op"].as_str().unwrap();
            if kind == "solve" {
                if converged != want["converged"].as_bool() {
                    wrong.push(format!(
                        "{name}: converged {converged:?}, want {}",
                        want["converged"]
                    ));
                }
                let mut want_state = want["state"].clone();
                if reference_follows_geometry(name) {
                    want_state["dimensions"]["d1"] = serde_json::json!(10.0);
                }
                if let Some(d) = first_difference(&state(&sketch), &want_state, "state") {
                    wrong.push(format!("{name}: after solve: {d}"));
                }
            } else if !want["returned"].is_null() && got != want["returned"] {
                wrong.push(format!(
                    "{name}: {kind} returned {got}, want {}",
                    want["returned"]
                ));
            }
        }
        let mut want_final = sc["final"].clone();
        if reference_follows_geometry(name) {
            want_final["constraints"][0]["value"] = serde_json::json!(10.0);
        }
        if let Some(d) = first_difference(&sketch.to_json(), &want_final, "final") {
            wrong.push(format!("{name}: the sketch written out: {d}"));
        }
        // the helpers the profile code rests on
        let facts = &sc["facts"];
        let bounds = sketch.bounds();
        let want: Vec<f64> = facts["bounds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();
        if bounds.iter().zip(&want).any(|(a, b)| !close(*a, *b)) {
            wrong.push(format!("{name}: bounds {bounds:?}, want {want:?}"));
        }
        for (id, want) in facts["polylines"].as_object().unwrap() {
            let poly: Vec<Value> = sketch
                .entity_polyline(id.parse().unwrap(), 12)
                .iter()
                .map(|p| serde_json::json!([p[0], p[1]]))
                .collect();
            if !same_json(&Value::Array(poly), want) {
                wrong.push(format!("{name}: polyline of entity {id} differs"));
            }
        }
        for (id, want) in facts["arc_angles"].as_object().unwrap() {
            let (a0, a1) = sketch.arc_angles(id.parse().unwrap()).unwrap();
            if !close(a0, want[0].as_f64().unwrap()) || !close(a1, want[1].as_f64().unwrap()) {
                wrong.push(format!("{name}: arc {id} runs {a0}..{a1}, want {want}"));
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
fn every_example_sketch_reads_writes_and_solves_as_the_python_sketch_did() {
    let fx = fixture();
    let examples = fx["examples"].as_array().unwrap();
    assert_eq!(examples.len(), 77);
    let mut wrong = Vec::new();
    for e in examples {
        let label = format!("{} feature {}", e["source"].as_str().unwrap(), e["feature"]);
        let original = &e["sketch"];
        let sketch = Sketch::from_json(original).unwrap();
        // what is written back: what the old code wrote (older files lack keys it adds)
        let expected = e.get("roundtrip").unwrap_or(original);
        if let Some(d) = first_difference(&sketch.to_json(), expected, "written") {
            wrong.push(format!("{label}: round trip: {d}"));
        }
        let mut solved = sketch.clone();
        let ok = solved.solve(&SolveOptions::default());
        check(&label, "as saved", ok, &solved, &e["as_saved"], &mut wrong);

        let mut knocked = Sketch::from_json(&e["knocked_input"]).unwrap();
        let ok = knocked.solve(&SolveOptions::default());
        check(
            &label,
            "knocked out of shape",
            ok,
            &knocked,
            &e["knocked"],
            &mut wrong,
        );
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

fn check(
    label: &str,
    what: &str,
    converged: bool,
    sketch: &Sketch,
    want: &Value,
    wrong: &mut Vec<String>,
) {
    if converged != want["converged"].as_bool().unwrap() {
        wrong.push(format!("{label}, {what}: converged {converged}"));
    }
    if let Some(d) = first_difference(&state(sketch), &want["state"], "state") {
        wrong.push(format!("{label}, {what}: {d}"));
    }
}
