#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Adaptive clearing over MCP: the operation kind and its new field are in the schema of the real
//! server, an agent adds one and reads the plan back, and the read-only server refuses it.

mod common;

use common::{Client, scratch};
use serde_json::json;

#[test]
fn an_agent_clears_a_pocket_adaptively_and_the_read_only_server_refuses_it() {
    let mut c = Client::start(&[]);
    let listed = c.ok("commands_list", json!({}));
    let add = listed["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == json!("cam.add_operation"))
        .unwrap()
        .clone();
    assert!(add["input_schema"]["properties"]["turn_radius"].is_object());
    assert!(add["description"].as_str().unwrap().contains("adaptive"));
    assert!(c.finish().success());

    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    assert!(names.contains(&"cam_toolpath".to_owned()));
    assert!(!names.contains(&"cam_add_operation".to_owned()));
    r.finish();

    let dir = scratch("mill-adaptive");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({"title": "Block"}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 60, "b": 50, "c": 10, "origin": [0, 0, -10]}),
    );
    let sk = c.ok("sketch_new", json!({"plane": "XY"}))["sketch"].clone();
    c.ok(
        "sketch_add_rectangle",
        json!({"sketch": sk, "corner1": [10, 10], "corner2": [34, 26]}),
    );
    c.ok("cam_setup", json!({"origin": "plane:XY", "stock_top": 0}));
    c.ok(
        "cam_add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 1}),
    );
    let made = c.ok(
        "cam_add_operation",
        json!({"kind": "adaptive", "sketch": sk, "depth": 2, "stepover": 1.0, "turn_radius": 2}),
    );
    let facts = &made["plan"]["facts"];
    assert_eq!(facts["entry"], "helix");
    assert!(
        facts["max_engagement"].as_f64().unwrap() <= 1.0 + 1e-9,
        "{facts}"
    );
    assert_eq!(facts["turn_radius"], 2.0);
    let e = c.err(
        "cam_set_operation",
        json!({"operation": "Adaptive 1", "turn_radius": -1}),
    );
    assert!(
        e["message"].as_str().unwrap().contains("turn_radius"),
        "{e}"
    );
    let post = c.ok("cam_post", json!({"dialect": "grbl"}));
    assert!(post["text"].as_str().unwrap().contains("G1 "));
    assert!(c.finish().success());
}
