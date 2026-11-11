#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The shape analysis (draft, curvature, smallest radius, wall thickness) as MCP tools: listed
//! with schemas and examples, kept by the read-only server (they only look), and an agent gets the
//! textbook numbers and plain-English errors through the real server.

mod common;

use common::Client;
use serde_json::json;

const TOOLS: [&str; 4] = [
    "inspect_draft",
    "inspect_curvature",
    "inspect_min_radius",
    "inspect_thickness",
];

#[test]
fn the_inspect_commands_are_read_tools_with_schemas_and_examples() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in TOOLS {
        assert!(names.contains(&t.to_owned()), "{t} is not listed");
    }
    assert_eq!(
        names.iter().filter(|n| n.starts_with("inspect_")).count(),
        TOOLS.len()
    );
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    for t in TOOLS {
        let name = t.replacen('_', ".", 1);
        let spec = specs.iter().find(|s| s["name"] == json!(name)).unwrap();
        assert_eq!(spec["kind"], "read", "{name} only looks");
        assert!(
            spec["description"].as_str().unwrap().contains("Example: {"),
            "{name} has no example"
        );
        assert!(spec["input_schema"]["properties"]["overlay"].is_object());
    }
    assert!(c.finish().success());
}

#[test]
fn a_read_only_server_keeps_them() {
    let mut c = Client::start(&["--read-only"]);
    let names = c.tool_names();
    for t in TOOLS {
        assert!(names.contains(&t.to_owned()), "{t}");
    }
    c.finish();
}

#[test]
fn an_agent_gets_the_textbook_numbers_and_leaves_the_history_alone() {
    let mut c = Client::start(&[]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 10}),
    );
    // the plate is 10 thick in z
    let t = c.ok("inspect_thickness", json!({"min_wall": 12}));
    assert!(
        (t["min_thickness"].as_f64().unwrap() - 10.0).abs() < 1e-6,
        "{t}"
    );
    assert_eq!(t["thin"]["count_faces"], json!(2));
    c.ok(
        "feature_add_fillet",
        json!({"edges": [{"near": [20, 0, 10]}], "radius": 3}),
    );
    let before = c.ok("session_history", json!({}));
    let r = c.ok("inspect_min_radius", json!({}));
    assert!(
        (r["min_radius"].as_f64().unwrap() - 3.0).abs() < 1e-5,
        "{r}"
    );
    let d = c.ok("inspect_draft", json!({"axis": "z"}));
    assert_eq!(d["highest_deg"].as_f64().unwrap().round(), 90.0);
    assert_eq!(d["lowest_deg"].as_f64().unwrap().round(), -90.0);
    let k = c.ok("inspect_curvature", json!({"mode": "radius"}));
    assert!(
        (k["ranges"]["radius"]["min"].as_f64().unwrap() - 3.0).abs() < 1e-4,
        "{k}"
    );
    assert_eq!(c.ok("session_history", json!({})), before);
    // plain-English errors
    let e = c.err("inspect_draft", json!({"axis": "q"}));
    assert_eq!(e["code"], "invalid_input");
    assert!(e["message"].as_str().unwrap().contains("not an axis"));
    let e = c.err("inspect_thickness", json!({"max_triangles": 4}));
    assert_eq!(e["code"], "too_big");
    assert!(c.finish().success());
}
