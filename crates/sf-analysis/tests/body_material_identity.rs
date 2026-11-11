#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The material of a body follows the body, not its name: the body is known by the feature that
//! made it, so renaming the body (the `body_name` of that feature) keeps the material. Files
//! written before that, with the materials by name, still load and are matched by name.

mod common;

use common::*;
use serde_json::{Value, json};

/// A part with a base bar and a second body called `Lid`; returns the id of the second feature.
fn two_bodies(label: &str) -> (Rig, Value) {
    let mut rig = Rig::new(label);
    rig.bar(10.0, 10.0, 50.0);
    let v = rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 10.0, "b": 10.0, "c": 5.0, "origin": [0.0, 0.0, 60.0],
               "operation": "new", "body_name": "Lid"}),
    );
    let id = v["feature"].clone();
    assert!(id.is_i64() || id.is_u64(), "{v}");
    rig.material("Steel S235");
    (rig, id)
}

fn used(setup: &Value, body: &str) -> Value {
    setup["body_materials_used"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == body)
        .unwrap_or_else(|| panic!("body {body} in {setup}"))
        .clone()
}

#[test]
fn a_renamed_body_keeps_its_material() {
    let (mut rig, feature) = two_bodies("body-id-rename");
    let v = rig.ok(
        "analysis.set_body_material",
        json!({"body": "Lid", "material": "Aluminium 6061-T6"}),
    );
    assert_eq!(v["body_materials"]["Lid"], "Aluminium 6061-T6");
    // the file keeps it under the maker of the body, not under the name
    let stored = rig.s.entry(None).unwrap().1.doc.extra["analysis.json"].clone();
    assert!(stored.get("body_materials").is_none(), "{stored}");
    assert_eq!(
        stored["body_materials_by_origin"]
            .as_object()
            .unwrap()
            .len(),
        1,
        "{stored}"
    );
    // rename the body
    rig.ok(
        "feature.update",
        json!({"feature": feature, "set": {"body_name": "Cover"}}),
    );
    let v = rig.ok("analysis.setup", json!({}));
    assert_eq!(v["body_materials"]["Cover"], "Aluminium 6061-T6", "{v}");
    assert!(v["body_materials"].get("Lid").is_none(), "{v}");
    assert_eq!(used(&v, "Cover")["material_used"], "Aluminium 6061-T6");
    assert_eq!(used(&v, "Cover")["own_material"], "Aluminium 6061-T6");
    assert_eq!(used(&v, "Solid1")["material_used"], "Steel S235");
    assert_eq!(v["body_materials_unknown"], json!([]));
    let m = rig.ok("analysis.material", json!({"body": "Cover"}));
    assert_eq!(m["name"], "Aluminium 6061-T6");
    // the new name takes the material away again
    let v = rig.ok(
        "analysis.set_body_material",
        json!({"body": "Cover", "material": ""}),
    );
    assert!(v["body_materials"].as_object().unwrap().is_empty(), "{v}");
    assert_eq!(used(&v, "Cover")["material_used"], "Steel S235");
}

#[test]
fn a_body_that_took_the_old_name_does_not_get_the_material_of_the_renamed_one() {
    let (mut rig, feature) = two_bodies("body-id-name-reuse");
    rig.ok(
        "analysis.set_body_material",
        json!({"body": "Lid", "material": "Brass"}),
    );
    rig.ok(
        "feature.update",
        json!({"feature": feature, "set": {"body_name": "Cover"}}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 10.0, "b": 10.0, "c": 5.0, "origin": [0.0, 0.0, 80.0],
               "operation": "new", "body_name": "Lid"}),
    );
    let v = rig.ok("analysis.setup", json!({}));
    assert_eq!(used(&v, "Cover")["own_material"], "Brass");
    assert!(used(&v, "Lid")["own_material"].is_null(), "{v}");
}

#[test]
fn an_old_setup_with_the_materials_by_name_still_loads_and_moves_to_the_identity_on_the_next_change()
 {
    let (mut rig, feature) = two_bodies("body-id-old-file");
    // the file as an older build wrote it: only `body_materials`, keyed by name
    rig.s.document_mut(None).unwrap().extra.insert(
        "analysis.json".into(),
        json!({"version": 1, "material": "Steel S235",
               "body_materials": {"Lid": "Aluminium 6061-T6", "Gone": "Brass"}}),
    );
    let v = rig.ok("analysis.setup", json!({}));
    assert_eq!(v["body_materials"]["Lid"], "Aluminium 6061-T6", "{v}");
    assert_eq!(used(&v, "Lid")["material_used"], "Aluminium 6061-T6");
    assert_eq!(v["body_materials_unknown"], json!(["Gone"]));
    let m = rig.ok("analysis.material", json!({"body": "Lid"}));
    assert_eq!(m["name"], "Aluminium 6061-T6");
    // a change of a body material moves the old entries to the identity ...
    rig.ok(
        "analysis.set_body_material",
        json!({"body": "Solid1", "material": "Brass"}),
    );
    let stored = rig.s.entry(None).unwrap().1.doc.extra["analysis.json"].clone();
    assert_eq!(
        stored["body_materials_by_origin"]
            .as_object()
            .unwrap()
            .len(),
        2,
        "{stored}"
    );
    assert_eq!(
        stored["body_materials"],
        json!({"Gone": "Brass"}),
        "{stored}"
    );
    // ... so a rename after that keeps the material
    rig.ok(
        "feature.update",
        json!({"feature": feature, "set": {"body_name": "Cover"}}),
    );
    let v = rig.ok("analysis.setup", json!({}));
    assert_eq!(
        used(&v, "Cover")["own_material"],
        "Aluminium 6061-T6",
        "{v}"
    );
    assert_eq!(used(&v, "Solid1")["own_material"], "Brass");
}
