#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Writing a part as a STEP file: the file is a STEP file, another document brings it back as the
//! same volume, the refusals say why, and nothing is written outside the project folder.

mod common;

use common::{Client, scratch};
use serde_json::json;

fn volume(c: &mut Client) -> f64 {
    c.ok("part_measure", json!({}))["bodies"][0]["volume"]
        .as_f64()
        .unwrap()
}

#[test]
fn a_part_is_written_as_step_and_comes_back_as_the_same_solid() {
    let dir = scratch("step-export");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    // nothing to write yet
    c.ok("part_new", json!({}));
    assert_eq!(
        c.err("part_export_step", json!({"path": "none"}))["code"],
        "nothing_to_export"
    );
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    let out = c.ok("part_export_step", json!({"path": "block"}));
    let file = dir.join("block.step");
    assert_eq!(out["path"], file.to_str().unwrap(), "`.step` is added");
    assert_eq!(out["bodies"], 1);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.starts_with("ISO-10303-21;"), "a STEP file");
    assert!(text.contains("MANIFOLD_SOLID_BREP"), "with a solid in it");
    // it does not replace what is there unless asked, and `.stp` is left as it is
    assert_eq!(
        c.err("part_export_step", json!({"path": "block.step"}))["code"],
        "file_exists"
    );
    c.ok(
        "part_export_step",
        json!({"path": "block.step", "overwrite": true}),
    );
    c.ok("part_export_step", json!({"path": "other.stp"}));
    assert!(dir.join("other.stp").exists() && !dir.join("other.stp.step").exists());
    // and outside the project folder nothing is written
    let outside = std::env::temp_dir().join("sf-step-outside.step");
    let _ = std::fs::remove_file(&outside);
    assert_eq!(
        c.err(
            "part_export_step",
            json!({"path": outside.to_str().unwrap()})
        )["code"],
        "outside_project"
    );
    assert!(!outside.exists());
    // another part brings it in: the same volume
    c.ok("part_new", json!({}));
    c.ok("feature_add_import", json!({"path": "block.step"}));
    assert!(
        (volume(&mut c) - 40.0 * 30.0 * 20.0).abs() < 1e-3,
        "{}",
        volume(&mut c)
    );
}

#[test]
fn several_bodies_go_in_one_file_or_one_by_name() {
    let dir = scratch("step-bodies");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
    );
    c.ok(
        "feature_add_primitive",
        json!({"kind": "sphere", "a": 5, "operation": "new", "body_name": "Ball"}),
    );
    let all = c.ok("part_export_step", json!({"path": "both"}));
    assert_eq!(all["bodies"], 2);
    let one = c.ok("part_export_step", json!({"path": "ball", "body": "Ball"}));
    assert_eq!(one["bodies"], 1);
    assert!(
        std::fs::metadata(dir.join("ball.step")).unwrap().len()
            < std::fs::metadata(dir.join("both.step")).unwrap().len()
    );
    assert_eq!(
        c.err("part_export_step", json!({"path": "x", "body": "Nope"}))["code"],
        "nothing_to_export"
    );
    // the file has both solids in it, and the one by name has one (the importer takes the first
    // solid of a file as a body, so the count is read from the file)
    let solids = |name: &str| {
        std::fs::read_to_string(dir.join(name))
            .unwrap()
            .matches("MANIFOLD_SOLID_BREP")
            .count()
    };
    assert_eq!((solids("both.step"), solids("ball.step")), (2, 1));
}
