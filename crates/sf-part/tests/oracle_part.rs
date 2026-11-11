#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F4, first features): parts rebuilt, against the Python
//! reference.
//!
//! 294 scenarios (primitives, imported files and how bodies combine, extrusions in every extent,
//! which regions of a sketch are picked and how a moved pick is healed,
//! suppression and rollback, work planes, revolves, holes, and the errors each
//! gives) and the example parts. The reference's answer is compared: the error
//! of each failed feature, and for each body its volume, area, centre of mass,
//! box and counts of solids, faces and edges.

mod common;

use common::{facts, first_difference, fixture, model_of, root};
use sf_io::legacy;
use sf_part::rebuild;

#[test]
fn every_scenario_builds_what_the_python_app_built() {
    sf_kernel::init();
    let fx = fixture();
    let scenarios = fx["scenarios"].as_object().unwrap();
    assert_eq!(
        scenarios.len(),
        294,
        "the fixture changed size: read why before changing this"
    );
    let mut wrong = Vec::new();
    for (name, sc) in scenarios {
        // a scenario may be "saved" in a folder under oracle/, which relative
        // import paths are relative to
        let base = sc["input"]["base_dir"].as_str().map_or(String::new(), |d| {
            root().join("oracle").join(d).to_str().unwrap().to_owned()
        });
        let built = rebuild(&model_of(&sc["input"]), &base);
        let mut want = sc["facts"].clone();
        name_raw_kernel_errors(&mut want, &sc["input"]);
        let got = facts(&built);
        say_why_a_revolve_crossed_its_axis(&mut want, &got);
        if let Some(d) = first_difference(&got, &want, "facts") {
            wrong.push(format!("{name}: {d}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// A kernel failure the old program did not catch reached the user as the kernel's
/// own text, `Standard_Failure: …`, without saying which feature. Here it is said
/// (`Fillet2: …`), like every other error: the one deliberate difference.
fn name_raw_kernel_errors(want: &mut serde_json::Value, input: &serde_json::Value) {
    let features = input["features"].as_array().unwrap();
    for e in want["errors"].as_array_mut().unwrap() {
        let id = e[0].as_i64().unwrap();
        let text = e[1].as_str().unwrap().to_owned();
        if let Some(rest) = text.strip_prefix("Standard_Failure: ") {
            let f = features
                .iter()
                .find(|f| f["id"].as_i64() == Some(id))
                .unwrap();
            e[1] = serde_json::json!(format!("{}: {rest}", f["name"].as_str().unwrap()));
        }
    }
}

/// The old program said only "revolve failed (does the profile cross the axis?)" when a profile
/// lay on both sides of the axis. Here the program says that it does and how far on each side
/// (the second deliberate difference). The reference's text is swapped for ours only when ours
/// opens with that statement for the same feature, so a revolve that fails for another reason,
/// or a profile that is not across the axis, still has to match exactly.
fn say_why_a_revolve_crossed_its_axis(want: &mut serde_json::Value, got: &serde_json::Value) {
    for (e, g) in want["errors"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .zip(got["errors"].as_array().unwrap())
    {
        let old = e[1]
            .as_str()
            .unwrap()
            .ends_with(": revolve failed (does the profile cross the axis?)");
        let new = g[1]
            .as_str()
            .unwrap()
            .contains(": the profile lies on both sides of the axis (");
        if old && new && e[0] == g[0] {
            e[1] = g[1].clone();
        }
    }
}

#[test]
fn every_example_part_builds_what_the_python_app_built() {
    sf_kernel::init();
    let fx = fixture();
    let examples = fx["examples"].as_array().unwrap();
    assert_eq!(examples.len(), 30);
    let (mut compared, mut wrong) = (0, Vec::new());
    for e in examples {
        // features this version has not got are left out, and counted
        let types: Vec<&str> = e["types"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t.as_str().unwrap())
            .collect();
        if types
            .iter()
            .any(|t| !["sketch", "extrude", "primitive", "hole"].contains(t))
        {
            continue;
        }
        let source = e["source"].as_str().unwrap();
        let doc = legacy::read(&root().join("oracle").join(source))
            .unwrap()
            .document;
        let built = rebuild(&doc.model, "");
        compared += 1;
        if let Some(d) = first_difference(&facts(&built), &e["facts"], "facts") {
            wrong.push(format!("{source}: {d}"));
        }
    }
    assert_eq!(
        compared, 29,
        "one example uses a code feature, which comes later"
    );
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
