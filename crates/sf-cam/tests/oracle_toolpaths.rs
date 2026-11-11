#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F9, step 3): the toolpath, against the Python reference.
//!
//! 68 sheets of parts to cut: every kind of part on its own; a range of tools on a plate with
//! holes, and tools that just do and just do not go into a hole eight wide; which side of each
//! loop is cut; lead-ins; rotations; parts that hang over the edge, into the clamp margin or off
//! the sheet; thicknesses that do and do not match; two parts apart, touching, overlapping,
//! inside each other, interlocked, a disc by a corner; no parts; and the example nest. For each
//! pass: its order, side, error and wire (box, area, and every edge in the order the tool goes:
//! kind, ends, orientation, length), its leads, and the report's errors, warnings and message.

mod common;

use std::collections::HashMap;

use common::{first_difference, flats_of, pass_facts, passes_by_key, report_of, root};
use serde_json::{Value, json};
use sf_cam::Profile;

fn fixture() -> Value {
    let path = root().join("oracle/toolpaths.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("read oracle/toolpaths.json"))
        .expect("parse")
}

fn run(case: &Value, flats: &HashMap<String, Option<Profile>>) -> Value {
    let r = report_of(case, flats);
    json!({"passes": r.passes.iter().map(pass_facts).collect::<Vec<_>>(), "errors": r.errors, "warnings": r.warnings,
           "message": r.message(), "ok": r.ok(), "cuts": r.cuts().iter().map(|p| p.order).collect::<Vec<_>>()})
}

#[test]
fn every_sheet_is_cut_as_the_python_app_cut_it() {
    sf_kernel::init();
    let fx = fixture();
    let flats = flats_of(&fx);
    let cases = fx["cases"].as_object().unwrap();
    assert_eq!(
        cases.len(),
        68,
        "the fixture changed size: read why before changing this"
    );
    let (mut wrong, mut passes, mut errors) = (Vec::new(), 0, 0);
    for (name, case) in cases {
        let mut got = run(&case["input"], &flats);
        let mut want = case["result"].clone();
        passes_by_key(&mut got["passes"]);
        passes_by_key(&mut want["passes"]);
        passes += got["passes"].as_array().unwrap().len();
        errors += got["errors"].as_array().unwrap().len();
        if let Some(d) = first_difference(&got, &want, name, 1e-6) {
            wrong.push(d);
        }
    }
    assert!(passes >= 170, "{passes} passes");
    assert!(errors >= 20, "{errors} errors");
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(30)].join("\n")
    );
}
