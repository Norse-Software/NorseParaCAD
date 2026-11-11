#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The surface feature (F13.6) as an MCP tool: listed with its schema and an example, hidden from
//! the read-only server, and an agent copies the faces of a box as a surface and stitches them
//! back into a solid of the box's volume through the real server.

mod common;

use common::{Client, scratch};
use serde_json::json;

#[test]
fn the_surface_feature_is_a_tool_and_an_agent_stitches_a_box_back_into_a_solid() {
    let mut c = Client::start(&[]);
    assert!(c.tool_names().contains(&"feature_add_surface".to_owned()));
    let listed = c.ok("commands_list", json!({}));
    let spec = listed["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "feature.add_surface")
        .unwrap()
        .clone();
    assert!(spec["description"].as_str().unwrap().contains("Example: {"));
    let schema = serde_json::to_string(&spec["input_schema"]).unwrap();
    for k in [
        "patch", "copy", "extend", "trim", "stitch", "thicken", "sweep",
    ] {
        assert!(schema.contains(&format!("\"{k}\"")), "{k}");
    }
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    assert!(!r.tool_names().contains(&"feature_add_surface".to_owned()));
    r.finish();

    let dir = scratch("surface");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    let faces: Vec<_> = (0..6).map(|i| json!({"index": i})).collect();
    let v = c.ok(
        "feature_add_surface",
        json!({"kind": "copy", "faces": faces, "body_name": "Skin"}),
    );
    assert_eq!(v["built"], true, "{v}");
    let v = c.ok(
        "feature_add_surface",
        json!({"kind": "stitch", "bodies": ["Skin"]}),
    );
    assert_eq!(v["built"], true, "{v}");
    let m = c.ok("part_measure", json!({}));
    let skin = m["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == "Skin")
        .unwrap()
        .clone();
    assert!(
        (skin["volume"].as_f64().unwrap() - 6000.0).abs() < 1e-6,
        "{skin}"
    );
    c.finish();
}
