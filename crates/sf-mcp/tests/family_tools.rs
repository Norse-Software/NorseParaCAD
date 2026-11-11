#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The part family commands (F13.7) and the assembly's variant command as MCP tools: listed with
//! schemas and examples, reads in the read-only server and writes hidden from it, and an agent
//! makes a table, activates a variant and measures it (w x d x h) through the real server.

mod common;

use common::{Client, scratch};
use serde_json::json;

const TOOLS: [&str; 4] = [
    "part_family_set",
    "part_family_activate",
    "part_family_list",
    "assembly_set_variant",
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
    for f in ["columns", "rows", "activate"] {
        assert!(set["input_schema"]["properties"][f].is_object(), "{f}");
    }
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    for t in TOOLS {
        assert_eq!(
            names.contains(&t.to_owned()),
            t == "part_family_list",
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
