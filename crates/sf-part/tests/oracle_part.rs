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
        if let Some(problem) = no_longer_a_wrong_shape(name, &got) {
            wrong.extend(problem.map(|p| format!("{name}: {p}")));
            continue;
        }
        say_why_a_revolve_crossed_its_axis(&mut want, &got);
        say_where_a_sketch_is_open(&mut want, &got);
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

/// Five scenarios where the reference recorded a wrong shape as built, which is now put right
/// (`docs/KERNEL-MEASURED.md`): the fifth deliberate difference. A shell with no face open gave
/// the cavity in place of the wall round it, and a sweep and a loft that enclose nothing gave a
/// body of volume 0. A shell whose openings are all gone gave the cavity too, and is refused.
/// These are held to the answers by formula instead. `Some(None)`: as expected.
fn no_longer_a_wrong_shape(name: &str, got: &serde_json::Value) -> Option<Option<String>> {
    let ball = |r: f64| 4.0 / 3.0 * std::f64::consts::PI * r * r * r;
    let errors = got["errors"].as_array().unwrap();
    let bodies = got["bodies"].as_array().unwrap();
    let (wall, refused) = match name {
        "shell_closed" => (Some(24000.0 - 36.0 * 26.0 * 16.0), ""),
        "shell_a_sphere_open_nowhere" => (Some(ball(10.0) - ball(9.0)), ""),
        "shell_whose_faces_are_gone" => {
            // the opening was picked on a box and the body is a ball now: said, not guessed,
            // and the ball stays as it was
            let right = errors.len() == 1
                && errors[0][1]
                    .as_str()
                    .unwrap()
                    .contains("open faces no longer exist")
                && bodies.len() == 1
                && (bodies[0]["volume"].as_f64().unwrap() - ball(10.0)).abs() < 1e-6 * ball(10.0);
            return Some((!right).then(|| format!("{got}")));
        }
        "sweep_whole_sketch_as_its_own_path_gives_nothing" => (None, "sweep failed"),
        "loft_sections_in_one_plane" => (None, "loft failed"),
        _ => return None,
    };
    let right = match wall {
        Some(want) => {
            errors.is_empty()
                && bodies.len() == 1
                && (bodies[0]["volume"].as_f64().unwrap() - want).abs() < 1e-6 * want
        }
        None => {
            errors.len() == 1
                && errors[0][1].as_str().unwrap().contains(refused)
                && bodies.is_empty()
        }
    };
    Some((!right).then(|| format!("{got}")))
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

/// The old program said only "sketch 'S' has no closed profile". Here the sentence goes on to say
/// where the sketch is open, ": 2 ends do not meet, 14.1 mm apart at (0, 0)" (`profile.open` in
/// `docs/STUDY-MODELLING-ERRORS.md`, the P2 error work), so the person knows which gap to close:
/// the third deliberate difference. The reference's text is swapped for ours only when ours is
/// that same sentence followed by ": " and the place, for the same feature.
///
/// A fourth difference rides on it. When a feature picked a region of a sketch that still exists
/// but no longer closes anywhere, the old program said "the profiles it used no longer exist -
/// reselect them". That sends the person to pick again, and there is nothing to pick: the sketch
/// has to be closed first. Here the feature names the sketch and the gap instead. The swap is made
/// only when ours is "<the same feature>: sketch '...' has no closed profile: ... at (...)"; a pick
/// in a sketch that is gone (`a_pick_in_a_sketch_that_is_missing`) still has to say "reselect".
fn say_where_a_sketch_is_open(want: &mut serde_json::Value, got: &serde_json::Value) {
    let opens_with_a_gap = |text: &str, sentence: &str| {
        text.strip_prefix(sentence)
            .is_some_and(|gap| gap.starts_with(": ") && gap.contains(" at ("))
    };
    for (e, g) in want["errors"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .zip(got["errors"].as_array().unwrap())
    {
        if e[0] != g[0] {
            continue;
        }
        let (old, new) = (e[1].as_str().unwrap(), g[1].as_str().unwrap());
        let gap_added = old.ends_with(" has no closed profile") && opens_with_a_gap(new, old);
        let pick_in_open_sketch = old
            .strip_suffix(": the profiles it used no longer exist - reselect them")
            .is_some_and(|feature| {
                new.strip_prefix(feature)
                    .and_then(|rest| rest.strip_prefix(": sketch '"))
                    .and_then(|rest| rest.split_once("' has no closed profile"))
                    .is_some_and(|(_, gap)| opens_with_a_gap(gap, ""))
            });
        if gap_added || pick_in_open_sketch {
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
