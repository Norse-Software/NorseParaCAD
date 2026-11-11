#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The bottom switches (F16.10i, F16.10j) as MCP tools: listed with schemas and examples,
//! hidden from the read-only server, and an agent puts a box on an anti-warp raft with a
//! zero-gap interface, a chamfer with brim on another, exports the plate and undoes a step
//! through the real server.

mod common;

use common::{Client, scratch};
use serde_json::json;

const TOOLS: [&str; 2] = ["print_chamfer_brim", "print_raft"];

#[test]
fn the_bottom_commands_are_tools_with_schemas_and_examples_and_write() {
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
        assert_eq!(spec["kind"], "write");
        assert_eq!(spec["module"], json!("print"));
    }
    let raft = specs.iter().find(|s| s["name"] == "print.raft").unwrap();
    assert!(raft["input_schema"]["properties"]["type"].is_object());
    assert!(raft["input_schema"]["properties"]["cut_diameter"].is_object());
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    for t in TOOLS {
        assert!(!names.contains(&t.to_owned()), "{t}");
    }
    r.finish();
}

#[test]
fn an_agent_puts_a_box_on_a_raft_and_chamfers_another_and_exports_the_plate() {
    let dir = scratch("print-bottom");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 20, "b": 20, "c": 10}),
    );
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10, "operation": "new", "body_name": "Cube", "origin": [60, 0, 0]}),
    );
    let first = c.ok("print_list", json!({}))["bodies"][0]["body"]
        .as_str()
        .unwrap()
        .to_owned();
    let r = c.ok("print_raft", json!({"body": first, "type": "anti_warp"}));
    assert_eq!(r["rafts"][0]["type"], json!("anti_warp"));
    c.ok(
        "print_region_interface",
        json!({"body": first, "target": "raft", "slot": 2}),
    );
    let b = c.ok("print_chamfer_brim", json!({"body": "Cube"}));
    let w = b["worked_out"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["body"] == json!("Cube"))
        .unwrap();
    // a 10 x 10 box loses (10 + 10) 0.5^2 - 4 0.5^3 / 3 to the chamfer
    let loss = 20.0 * 0.25 - 4.0 / 3.0 * 0.125;
    assert!(
        (w["removed_mm3"].as_f64().unwrap() - loss).abs() < 1e-3,
        "{w}"
    );
    let e = c.ok("print_export", json!({"path": "bottom.3mf"}));
    let objects: Vec<String> = e["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["name"].as_str().unwrap().to_owned())
        .collect();
    for want in [
        first.clone(),
        format!("{first} - Raft"),
        format!("{first} - Raft interface"),
        "Cube".to_owned(),
        "Cube - Brim".to_owned(),
    ] {
        assert!(objects.contains(&want), "{want} not in {objects:?}");
    }
    // undo the chamfer with brim: the cube is whole again
    c.ok("session_undo", json!({}));
    let g = c.ok("print_get", json!({}));
    assert!(g["chamfer_brims"].as_array().unwrap().is_empty());
    assert_eq!(g["rafts"].as_array().unwrap().len(), 1);
    c.finish();
}
