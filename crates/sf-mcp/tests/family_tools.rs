#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The part family commands (F13.7) and the assembly's variant command as MCP tools: listed with
//! schemas and examples, reads in the read-only server and writes hidden from it, and an agent
//! makes a table, activates a variant and measures it (w x d x h) through the real server.

mod common;

use common::{Client, scratch};
use serde_json::json;

const TOOLS: [&str; 7] = [
    "part_family_set",
    "part_family_activate",
    "part_family_list",
    "assembly_set_variant",
    "assembly_family_set",
    "assembly_family_activate",
    "assembly_family_list",
];

#[test]
fn the_family_commands_are_tools_with_schemas_and_the_read_only_split() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in TOOLS {
        assert!(names.contains(&t.to_owned()), "{t} is not listed");
    }
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    for t in TOOLS {
        let name = t.replacen('_', ".", 1);
        let spec = specs.iter().find(|s| s["name"] == json!(name)).unwrap();
        assert!(
            spec["description"].as_str().unwrap().contains("Example: {"),
            "{name}"
        );
    }
    let set = specs
        .iter()
        .find(|s| s["name"] == "part.family_set")
        .unwrap();
    for f in ["columns", "features", "rows", "activate"] {
        assert!(set["input_schema"]["properties"][f].is_object(), "{f}");
    }
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    for t in TOOLS {
        assert_eq!(
            names.contains(&t.to_owned()),
            t.ends_with("_family_list"),
            "{t}"
        );
    }
    r.finish();
}

#[test]
fn an_agent_makes_a_table_and_the_wide_variant_measures_w_d_h() {
    let dir = scratch("family");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    for (n, v) in [("w", 20), ("d", 10), ("h", 5)] {
        c.ok("param_set", json!({"name": n, "expression": v}));
    }
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": "w", "b": "d", "c": "h"}),
    );
    let v = c.ok(
        "part_family_set",
        json!({"columns": ["w", "h"], "rows": [
            {"name": "small", "values": {"w": 10, "h": 5}},
            {"name": "wide", "values": {"w": 60, "h": 3}}], "activate": "wide"}),
    );
    assert_eq!(v["active"], "wide");
    let m = c.ok("part_measure", json!({}));
    assert!((m["bodies"][0]["volume"].as_f64().unwrap() - 60.0 * 10.0 * 3.0).abs() < 1e-6);
    let l = c.ok("part_family_list", json!({}));
    assert_eq!(l["variants"], json!(["small", "wide"]));
    c.finish();
}

#[test]
fn an_agent_makes_a_plate_with_and_without_a_hole_and_weighs_both_in_one_assembly() {
    use std::f64::consts::PI;
    let dir = scratch("family-features");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 10}),
    );
    let sk = c.ok("sketch_new", json!({"plane": "XY"}))["sketch"].clone();
    c.ok(
        "sketch_add_circle",
        json!({"sketch": sk, "center": [20, 15], "radius": 1}),
    );
    c.ok(
        "feature_add_hole",
        json!({"sketch_id": sk, "diameter": 8, "name": "Bolt hole"}),
    );
    let v = c.ok(
        "part_family_set",
        json!({"features": ["Bolt hole"], "rows": [
            {"name": "plain", "features": {"Bolt hole": false}, "material": "Steel, Mild"},
            {"name": "drilled", "features": {"Bolt hole": true}, "material": "Aluminium 6061"}]}),
    );
    assert_eq!(v["problems"], json!([]));
    c.ok("document_save", json!({"path": "plate.sforge"}));
    c.ok("assembly_new", json!({}));
    for (k, v) in ["plain", "drilled"].iter().enumerate() {
        c.ok(
            "assembly_place",
            json!({"path": "plate.sforge", "position": [100 * k, 0, 0]}),
        );
        c.ok(
            "assembly_set_variant",
            json!({"occurrence": format!("plate:{}", k + 1), "variant": v}),
        );
    }
    // 12 cm3 of steel at 7.85, and that less the hole at 2.70
    let steel = 12.0 * 7.85;
    let alu = (12.0 - PI * 0.16) * 2.70;
    let rows = c.ok("assembly_bom", json!({}))["rows"].clone();
    for (row, g) in rows.as_array().unwrap().iter().zip([steel, alu]) {
        assert!((row["mass_g"].as_f64().unwrap() - g).abs() < 1e-6, "{row}");
    }
    // and the assembly's own variants: with the drilled plate, and without it
    c.ok(
        "assembly_family_set",
        json!({"components": ["plate:2"], "rows": [
            {"name": "one", "components": {"plate:2": false}},
            {"name": "two", "components": {"plate:2": true}}], "activate": "one"}),
    );
    let mass = |c: &mut Client| {
        c.ok("assembly_measure", json!({}))["mass_g"]
            .as_f64()
            .unwrap()
    };
    assert!((mass(&mut c) - steel).abs() < 1e-6);
    c.ok("assembly_family_activate", json!({"variant": "two"}));
    assert!((mass(&mut c) - steel - alu).abs() < 1e-6);
    c.finish();
}
