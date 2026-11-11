#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a part is made of and how it looks, over MCP: the library, the density that makes a mass,
//! an appearance that changes no gram, what is refused, and that both are kept in the file.

mod common;

use common::{Client, scratch};
use serde_json::json;

fn mass(c: &mut Client) -> f64 {
    c.ok("part_measure", json!({}))["bodies"][0]["mass_g"]
        .as_f64()
        .unwrap()
}

#[test]
fn the_library_is_listed_and_a_material_gives_a_part_its_mass() {
    let dir = scratch("materials");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let list = c.ok("material_list", json!({}));
    let names: Vec<&str> = list["materials"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), 18);
    assert!(names.contains(&"Steel, Mild") && names.contains(&"Aluminium 6061"));
    assert_eq!(list["appearances"].as_array().unwrap().len(), 30);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    // nothing said: density 1, so grams are cubic centimetres
    assert!((mass(&mut c) - 24.0).abs() < 1e-9);
    let set = c.ok("part_set_material", json!({"material": "Steel, Mild"}));
    assert_eq!(set["density_g_per_cm3"], 7.85);
    assert!(
        (mass(&mut c) - 24.0 * 7.85).abs() < 1e-9,
        "{}",
        mass(&mut c)
    );
    // a name of its own with a density
    c.ok(
        "part_set_material",
        json!({"material": "Lead", "density": 11.34}),
    );
    assert!((mass(&mut c) - 24.0 * 11.34).abs() < 1e-9);
    // a material of the library with another density: the name stays, the density is the given one
    c.ok(
        "part_set_material",
        json!({"material": "ABS", "density": 1.2}),
    );
    assert!((mass(&mut c) - 24.0 * 1.2).abs() < 1e-9);
}

#[test]
fn what_cannot_be_set_is_refused_with_why_and_changes_nothing() {
    let dir = scratch("materials-refused");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
    );
    let e = c.err("part_set_material", json!({"material": "Unobtainium"}));
    assert_eq!(e["code"], "unknown_material");
    assert!(e["hint"].as_str().unwrap().contains("material.list"));
    assert_eq!(
        c.err(
            "part_set_material",
            json!({"material": "Steel, Mild", "density": -1})
        )["code"],
        "invalid_input"
    );
    assert_eq!(
        c.err("part_set_appearance", json!({"appearance": "shiny"}))["code"],
        "unknown_appearance"
    );
    assert_eq!(
        c.err("part_set_appearance", json!({"appearance": "#12345"}))["code"],
        "unknown_appearance"
    );
    assert!((mass(&mut c) - 1.0).abs() < 1e-9, "nothing changed");
}

#[test]
fn an_appearance_is_a_colour_or_a_name_or_the_materials_own_and_changes_no_mass() {
    let dir = scratch("appearance");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
    );
    c.ok("part_set_material", json!({"material": "Brass"}));
    let m = mass(&mut c);
    assert_eq!(
        c.ok("part_set_appearance", json!({"appearance": " #ABCDEF "}))["appearance"],
        "#abcdef"
    );
    assert_eq!(
        c.ok("part_set_appearance", json!({"appearance": "Copper"}))["appearance"],
        "Copper"
    );
    assert_eq!(
        c.ok("part_set_appearance", json!({"appearance": ""}))["appearance"],
        ""
    );
    assert_eq!(mass(&mut c), m);
}

#[test]
fn material_and_appearance_are_one_undo_step_each_and_are_kept_in_the_file() {
    let dir = scratch("materials-file");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
    );
    c.ok("part_set_material", json!({"material": "Steel, Mild"}));
    c.ok("part_set_appearance", json!({"appearance": "#336699"}));
    c.ok("session_undo", json!({}));
    assert_eq!(
        c.ok("document_info", json!({}))["features"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    c.ok("part_set_appearance", json!({"appearance": "#336699"}));
    c.ok("document_save", json!({"path": "steel"}));
    c.ok("document_open", json!({"path": "steel.sforge"}));
    assert!(
        (mass(&mut c) - 1.0 * 7.85).abs() < 1e-9,
        "the density came back"
    );
    // an undo takes back the appearance only
    c.ok("session_undo", json!({}));
    assert!((mass(&mut c) - 7.85).abs() < 1e-9);
}

#[test]
fn a_surface_appearance_given_to_the_whole_part_is_refused_with_the_right_command_named() {
    let dir = scratch("appearance-surface-name");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
    );
    // a name from appearance.list is for part.set_surface
    let listed = c.ok("appearance_list", json!({}));
    let name = listed["appearances"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .find(|n| *n == "Brushed steel")
        .expect("a surface appearance named Brushed steel");
    let e = c.err("part_set_appearance", json!({"appearance": name}));
    assert_eq!(e["code"], "unknown_appearance");
    assert!(
        e["message"].as_str().unwrap().contains("appearance.list"),
        "{e}"
    );
    let hint = e["hint"].as_str().unwrap();
    assert!(
        hint.contains("part.set_surface") && hint.contains("material.list"),
        "{hint}"
    );
    // and part.set_surface takes it
    c.ok(
        "part_set_surface",
        json!({"body": "*", "appearance": "Brushed steel"}),
    );
    // a name nobody knows still points at both lists
    let e = c.err("part_set_appearance", json!({"appearance": "shiny"}));
    let hint = e["hint"].as_str().unwrap();
    assert!(
        hint.contains("material.list") && hint.contains("appearance.list"),
        "{hint}"
    );
}
