#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The sculpt commands as MCP tools: they are listed, they run through the real server, and a
//! sculpt made by an agent can be undone and saved with the document.

mod common;

use common::{Client, scratch};
use serde_json::json;

const TOOLS: [&str; 23] = [
    "sculpt_create",
    "sculpt_delete",
    "sculpt_list",
    "sculpt_layer_add",
    "sculpt_layer_remove",
    "sculpt_layer_rename",
    "sculpt_layer_set_weight",
    "sculpt_layer_set_visible",
    "sculpt_layer_set_mode",
    "sculpt_stroke",
    "sculpt_strokes",
    "sculpt_resize_frame",
    "sculpt_loose_list",
    "sculpt_loose_reattach",
    "sculpt_loose_delete",
    "sculpt_rebake",
    "sculpt_retarget",
    "sculpt_remesh",
    "sculpt_voxel_remesh",
    "sculpt_mesh",
    "sculpt_health",
    "sculpt_mask_set",
    "sculpt_heat",
];

#[test]
fn the_sculpt_commands_are_tools_with_schemas() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in TOOLS {
        assert!(names.contains(&t.to_owned()), "{t} is not listed");
    }
    // nothing else of the sculpt module is listed
    assert_eq!(
        names.iter().filter(|n| n.starts_with("sculpt_")).count(),
        TOOLS.len()
    );
    let listed = c.ok("commands_list", json!({}));
    let stroke = listed["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "sculpt.stroke")
        .unwrap();
    assert_eq!(stroke["kind"], "write");
    assert_eq!(stroke["tier"], "basic", "sculpting is for everyone");
    assert!(stroke["input_schema"]["properties"]["radius"].is_object());
    assert!(stroke["description"].as_str().unwrap().contains("Example:"));
    // the basic edition has it too
    assert!(c.finish().success());
    let mut basic = Client::start(&["--edition", "basic"]);
    assert!(basic.tool_names().contains(&"sculpt_stroke".to_owned()));
    basic.finish();
}

#[test]
fn an_agent_can_make_sculpt_undo_and_save_it_through_the_server() {
    let dir = scratch("sculpt");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    let made = c.ok(
        "sculpt_create",
        json!({"name": "block", "shape": "box", "width": 40, "depth": 40, "height": 40, "resolution": 10}),
    );
    assert_eq!(made["volume"].as_f64().unwrap().round(), 64000.0);
    c.ok("sculpt_layer_add", json!({"name": "dent"}));
    let cut = c.ok(
        "sculpt_stroke",
        json!({"layer": "dent", "centre": [0.5, 0.5, 1], "radius": 12, "depth": -5}),
    );
    assert!(cut["stroke"]["volume_change"].as_f64().unwrap() < -100.0);
    let health = c.ok("sculpt_health", json!({}));
    assert_eq!(health["health"]["watertight"], json!(true));
    // undo through the server takes the stroke back
    c.ok("session_undo", json!({}));
    let list = c.ok("sculpt_list", json!({}));
    assert_eq!(list["sculpts"][0]["layers"][0]["strokes"], json!(0));
    c.ok("session_redo", json!({}));
    let kept = c.ok("sculpt_list", json!({}));
    assert_eq!(kept["sculpts"][0]["layers"][0]["strokes"], json!(1));
    // a file on disk, then the same sculpt in another server
    c.ok("document_save", json!({"path": "block.sforge"}));
    let wrote = c.ok("sculpt_mesh", json!({"path": "block.stl"}));
    assert!(wrote["files"][0].as_str().unwrap().ends_with("block.stl"));
    assert!(dir.join("block.stl").exists());
    assert!(c.finish().success());

    let mut d = Client::start(&["--project", dir.to_str().unwrap()]);
    d.ok("document_open", json!({"path": "block.sforge"}));
    let again = d.ok("sculpt_list", json!({}));
    assert_eq!(again, kept);
    assert!(d.finish().success());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_read_only_server_still_looks_but_does_not_sculpt() {
    let mut c = Client::start(&["--read-only"]);
    let names = c.tool_names();
    assert!(names.contains(&"sculpt_list".to_owned()));
    assert!(names.contains(&"sculpt_health".to_owned()));
    assert!(!names.contains(&"sculpt_stroke".to_owned()));
    assert!(
        !names.contains(&"sculpt_mesh".to_owned()),
        "it can write a file"
    );
    c.finish();
}

#[test]
fn a_read_only_server_lists_the_heat_map_but_not_the_mask() {
    let mut c = Client::start(&["--read-only"]);
    let names = c.tool_names();
    assert!(names.contains(&"sculpt_heat".to_owned()));
    assert!(!names.contains(&"sculpt_mask_set".to_owned()));
    c.finish();
}

#[test]
fn an_agent_sculpts_a_body_of_a_part_with_brushes_masks_and_symmetry_and_sees_it_follow_the_part() {
    let dir = scratch("sculpt-body");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok("param_set", json!({"name": "w", "expression": 60}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": "w", "b": 40, "c": 10}),
    );
    let made = c.ok(
        "sculpt_create",
        json!({"name": "skin", "frame": {"kind": "body"}, "resolution": 16}),
    );
    assert_eq!(made["frame"]["shape"], "body");
    assert_eq!(made["volume"].as_f64().unwrap().round(), 24000.0);
    c.ok("sculpt_layer_add", json!({"name": "dents"}));
    let done = c.ok(
        "sculpt_stroke",
        json!({"layer": "dents", "at_point": [15, 20, 10], "radius": 6, "depth": 2,
               "brush": {"kind": "draw", "falloff": "linear"}, "symmetry": {"mirror": ["x"]}}),
    );
    assert_eq!(done["stroke"]["instances"], json!(2));
    c.ok(
        "sculpt_mask_set",
        json!({"layer": "dents", "action": "set", "point": [30, 20, 10], "radius": 8, "value": 0}),
    );
    // the masked middle is not touched by a smoothing stroke over it
    let smooth = c.ok(
        "sculpt_stroke",
        json!({"layer": "dents", "at_point": [30, 20, 10], "radius": 4, "brush": {"kind": "smooth"}}),
    );
    assert_eq!(smooth["stroke"]["affected_anchors"], json!(0));
    c.ok("param_set", json!({"name": "w", "expression": 90}));
    let heat = c.ok("sculpt_heat", json!({"threshold": 1.2}));
    assert!((heat["summary"]["max_ratio"].as_f64().unwrap() - 1.5).abs() < 1e-6);
    // the file keeps all of it
    c.ok("document_save", json!({"path": "body.sforge"}));
    let kept = c.ok("sculpt_list", json!({}));
    assert!(c.finish().success());
    let mut d = Client::start(&["--project", dir.to_str().unwrap()]);
    d.ok("document_open", json!({"path": "body.sforge"}));
    assert_eq!(d.ok("sculpt_list", json!({})), kept);
    assert!(d.finish().success());
    let _ = std::fs::remove_dir_all(&dir);
}
