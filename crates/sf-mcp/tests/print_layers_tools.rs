#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The layer preview commands as MCP tools: listed with schemas and examples, the reads kept in
//! the read-only server and the write hidden from it, and an agent reads the layer table of a
//! box and one layer's section through the real server (the numbers from the box's sizes).

mod common;

use common::{Client, scratch};
use serde_json::json;

const TOOLS: [&str; 3] = ["print_layers", "print_layer_section", "print_layers_set"];

#[test]
fn the_layer_commands_are_tools_with_schemas_examples_and_the_read_only_split() {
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
        assert_eq!(spec["module"], json!("print"));
        let kind = if t == "print_layers_set" {
            "write"
        } else {
            "read"
        };
        assert_eq!(spec["kind"], kind, "{name}");
    }
    let sec = specs
        .iter()
        .find(|s| s["name"] == "print.layer_section")
        .unwrap();
    for f in ["layer", "layer_height", "first_layer_height", "plate"] {
        assert!(sec["input_schema"]["properties"][f].is_object(), "{f}");
    }
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    for t in TOOLS {
        assert_eq!(
            names.contains(&t.to_owned()),
            t != "print_layers_set",
            "{t} in the read-only server"
        );
    }
    r.finish();
}

#[test]
fn an_agent_reads_the_layer_table_and_a_section_and_keeps_the_settings() {
    let dir = scratch("print-layers");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    c.ok("print_place", json!({"at": [100, 100]}));
    let t = c.ok("print_layers", json!({"layer_height": 0.2}));
    assert_eq!(t["count"], json!(100));
    assert_eq!(t["tops"][0], json!(0.2));
    let s = c.ok("print_layer_section", json!({"layer": 50}));
    let body = &s["pieces"][0];
    assert_eq!(body["kind"], json!("body"));
    assert!((body["area_mm2"].as_f64().unwrap() - 1200.0).abs() < 1e-6);
    c.ok(
        "print_layers_set",
        json!({"layer_height": 0.1, "first_layer_height": 0.3}),
    );
    let t = c.ok("print_layers", json!({}));
    assert_eq!(
        t["count"],
        json!(1 + ((20.0f64 - 0.3) / 0.1 - 1e-6).ceil() as u64)
    );
    c.ok("session_undo", json!({}));
    assert_eq!(c.ok("print_layers", json!({}))["count"], json!(100));
    assert!(c.finish().success());
}
