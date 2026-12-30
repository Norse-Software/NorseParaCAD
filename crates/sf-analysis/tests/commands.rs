#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The `analysis.*` commands as an agent gives them: listed with examples, the setup kept in
//! the document (undo, save and open), faces that follow a change and faces that are lost, the
//! material lookup and the errors.

mod common;

use common::{Rig, f, near};
use serde_json::json;
use sf_core::command::CommandKind;

const NAMES: [&str; 13] = [
    "analysis.materials",
    "analysis.material",
    "analysis.setup",
    "analysis.set_options",
    "analysis.set_body_material",
    "analysis.add_support",
    "analysis.add_load",
    "analysis.remove",
    "analysis.clear",
    "analysis.check",
    "analysis.report",
    "analysis.frequency",
    "analysis.stackup",
];

#[test]
fn the_commands_are_registered_with_examples_and_kinds() {
    let mut rig = Rig::new("list");
    let specs = rig.r.specs().to_vec();
    for n in NAMES {
        let spec = specs
            .iter()
            .find(|s| s.name == n)
            .unwrap_or_else(|| panic!("{n} is not registered"));
        assert!(
            spec.description.contains("Example: {"),
            "{n} has no example"
        );
        assert_eq!(spec.module, "analysis");
    }
    assert_eq!(
        specs.iter().filter(|s| s.module == "analysis").count(),
        NAMES.len()
    );
    let kind = |n: &str| specs.iter().find(|s| s.name == n).unwrap().kind;
    for n in [
        "analysis.materials",
        "analysis.material",
        "analysis.setup",
        "analysis.check",
    ] {
        assert_eq!(kind(n), CommandKind::Read, "{n}");
    }
    for n in [
        "analysis.set_body_material",
        "analysis.add_support",
        "analysis.add_load",
        "analysis.remove",
        "analysis.clear",
    ] {
        assert_eq!(kind(n), CommandKind::Write, "{n}");
    }
    assert!(
        specs
            .iter()
            .find(|s| s.name == "analysis.clear")
            .unwrap()
            .destructive
    );
    // the report writes files (F17.3)
    let report = specs.iter().find(|s| s.name == "analysis.report").unwrap();
    assert_eq!(report.kind, CommandKind::Session);
    assert!(report.writes_files);
    let list = rig.ok("analysis.materials", json!({}));
    assert_eq!(list["count"], json!(13));
    assert_eq!(list["disclaimer"], "Indicative result, not a certification");
    let s235 = &list["materials"][0];
    assert_eq!(s235["name"], "Steel S235");
    assert_eq!(f(&s235["youngs_modulus_mpa"]), 210_000.0);
    assert!(near(f(&s235["shear_modulus_mpa"]), 210_000.0 / 2.6, 1e-6));
}

#[test]
fn the_material_comes_from_the_part_unless_one_is_chosen() {
    let mut rig = Rig::new("material");
    rig.bar(100.0, 10.0, 5.0);
    let (code, msg) = rig.err("analysis.material", json!({}));
    assert_eq!(code, "no_material");
    assert!(msg.contains("no material"), "{msg}");
    rig.ok("part.set_material", json!({"material": "Steel, Mild"}));
    assert_eq!(rig.ok("analysis.material", json!({}))["name"], "Steel S235");
    rig.ok("part.set_material", json!({"material": "Oak"}));
    let (code, msg) = rig.err("analysis.material", json!({}));
    assert_eq!(code, "no_material");
    assert!(msg.contains("Oak"), "{msg}");
    rig.material("aluminium 6061-t6");
    let m = rig.ok("analysis.material", json!({}));
    assert_eq!(m["name"], "Aluminium 6061-T6");
    assert_eq!(
        rig.ok("analysis.setup", json!({}))["material"],
        "Aluminium 6061-T6"
    );
    // an empty name goes back to the part's own
    rig.ok("part.set_material", json!({"material": "PLA"}));
    rig.ok("analysis.set_options", json!({"material": ""}));
    assert_eq!(
        rig.ok("analysis.material", json!({}))["name"],
        "PLA (printed)"
    );
    let (code, _) = rig.err("analysis.set_options", json!({"material": "Unobtainium"}));
    assert_eq!(code, "unknown_material");
    let one = rig.ok("analysis.material", json!({"name": "Grey cast iron"}));
    assert_eq!(one["brittle"], json!(true));
}

#[test]
fn the_setup_is_kept_in_the_document_undone_and_saved() {
    let mut rig = Rig::new("store");
    rig.bar(100.0, 10.0, 5.0);
    rig.material("Steel S235");
    let s1 = rig.support([0.0, 5.0, 2.5], "fixed");
    assert_eq!(s1, "S1");
    let l1 = rig.force([100.0, 5.0, 2.5], 100.0, [0.0, 0.0, -1.0]);
    assert_eq!(l1, "L1");
    let l2 = rig.ok(
        "analysis.add_load",
        json!({"kind": "moment", "point": [100, 5, 2.5], "vector": [0, 1000, 0]}),
    )["id"]
        .clone();
    assert_eq!(l2, "L2");
    let setup = rig.ok("analysis.setup", json!({}));
    assert_eq!(setup["supports"][0]["resolved"], json!(true));
    assert_eq!(setup["loads"][0]["resolved"], json!(true));
    assert_eq!(setup["loads"][0]["vector"], json!([0.0, 0.0, -100.0]));
    assert!(setup["loads"][1].get("resolved").is_none());
    assert_eq!(setup["lost"], json!([]));
    assert_eq!(
        setup["disclaimer"],
        "Indicative result, not a certification"
    );
    // undo takes the moment away, redo puts it back
    rig.ok("session.undo", json!({}));
    assert_eq!(
        rig.ok("analysis.setup", json!({}))["loads"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    rig.ok("session.redo", json!({}));
    assert_eq!(
        rig.ok("analysis.setup", json!({}))["loads"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    rig.ok("analysis.remove", json!({"id": "L2"}));
    let (code, msg) = rig.err("analysis.remove", json!({"id": "L9"}));
    assert_eq!(code, "unknown_id");
    assert!(msg.contains("L9"));
    let before = rig.check();
    // saved and opened again: the setup is there, and the same check comes out
    rig.ok("document.save", json!({"path": "beam.sforge"}));
    rig.ok("document.close", json!({}));
    rig.ok("document.open", json!({"path": "beam.sforge"}));
    let setup = rig.ok("analysis.setup", json!({}));
    assert_eq!(setup["supports"].as_array().unwrap().len(), 1);
    assert_eq!(setup["material"], "Steel S235");
    let after = rig.check();
    assert_eq!(
        before["beam"]["max_sigma_mpa"],
        after["beam"]["max_sigma_mpa"]
    );
    // a new id is one past the largest, never reused while others are there
    assert_eq!(rig.support([100.0, 5.0, 2.5], "pinned"), "S2");
    // cleared: no member, and undo brings it back
    rig.ok("analysis.clear", json!({}));
    let empty = rig.ok("analysis.setup", json!({}));
    assert!(empty["supports"].as_array().unwrap().is_empty());
    assert!(empty["material"].is_null());
    rig.ok("session.undo", json!({}));
    assert_eq!(
        rig.ok("analysis.setup", json!({}))["supports"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn a_face_follows_the_part_and_a_lost_face_is_named() {
    let mut rig = Rig::new("follow");
    rig.ok("part.new", json!({}));
    rig.ok("param.set", json!({"name": "len", "expression": 100}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": "len", "b": 10, "c": 5}),
    );
    let boss = rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 2, "b": 4, "origin": [90, 5, 5]}),
    )["feature"]
        .clone();
    rig.material("Steel S235");
    rig.support([0.0, 5.0, 2.5], "fixed");
    // a force on the end face, and one on the round side of the boss
    rig.force([100.0, 5.0, 2.5], 10.0, [0.0, 0.0, -1.0]);
    rig.force([92.0, 5.0, 7.0], 10.0, [1.0, 0.0, 0.0]);
    assert!(near(f(&rig.check()["beam"]["span_mm"]), 100.0, 1e-6));
    // longer: the end face moves with it
    rig.ok("param.set", json!({"name": "len", "expression": 150}));
    let r = rig.check();
    assert!(
        near(f(&r["beam"]["span_mm"]), 150.0, 1e-6),
        "{}",
        r["beam"]["span_mm"]
    );
    // the boss goes: no round face is left, so its face is lost, and the answer says which
    // load lost it
    rig.ok("feature.remove", json!({"feature": boss}));
    let setup = rig.ok("analysis.setup", json!({}));
    assert_eq!(setup["lost"], json!(["L2"]));
    assert_eq!(setup["loads"][1]["resolved"], json!(false));
    let (code, msg) = rig.err("analysis.check", json!({}));
    assert_eq!(code, "lost_face");
    assert!(msg.contains("load L2"), "{msg}");
    assert!(!msg.contains("L1"), "{msg}");
    rig.ok("analysis.remove", json!({"id": "L2"}));
    rig.check();
}

#[test]
fn what_is_missing_is_said() {
    let mut rig = Rig::new("missing");
    rig.bar(100.0, 10.0, 5.0);
    rig.material("Steel S235");
    let (code, _) = rig.err("analysis.check", json!({}));
    assert_eq!(code, "no_support");
    rig.support([0.0, 5.0, 2.5], "fixed");
    let (code, _) = rig.err("analysis.check", json!({}));
    assert_eq!(code, "no_load");
    let (code, _) = rig.err(
        "analysis.add_load",
        json!({"kind": "force", "face": {"near": [100, 5, 2.5]}}),
    );
    assert_eq!(code, "invalid_input");
    let (code, _) = rig.err(
        "analysis.add_load",
        json!({"kind": "force", "vector": [0, 0, -1]}),
    );
    assert_eq!(code, "invalid_input");
    let (code, _) = rig.err(
        "analysis.add_load",
        json!({"kind": "pressure", "point": [1, 2, 3], "pressure": 1}),
    );
    assert_eq!(code, "invalid_input");
    let (code, _) = rig.err(
        "analysis.add_support",
        json!({"face": {"where": {"type": "plane"}}}),
    );
    assert_eq!(code, "ambiguous_pick");
    let (code, _) = rig.err("analysis.set_options", json!({"buckling_k": 0}));
    assert_eq!(code, "invalid_input");
}
