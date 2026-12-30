#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The animation commands as MCP tools: they are listed with schemas, run through the real
//! server, and an animation made by an agent can be undone and saved with the document.

mod common;

use common::{Client, scratch};
use serde_json::json;

const TOOLS: [&str; 21] = [
    "anim_create",
    "anim_delete",
    "anim_list",
    "anim_get",
    "anim_set_timing",
    "anim_key_set",
    "anim_key_remove",
    "anim_key_move",
    "anim_track_remove",
    "anim_evaluate",
    "anim_apply",
    "anim_render",
    "anim_key_copy",
    "anim_key_easing",
    "anim_keys_shift",
    "anim_keys_remove",
    "anim_track_set",
    "anim_cut_set",
    "anim_cut_remove",
    "anim_camera_rename",
    "anim_timeline",
];

#[test]
fn the_animation_commands_are_tools_with_schemas() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in TOOLS {
        assert!(names.contains(&t.to_owned()), "{t} is not listed");
    }
    assert_eq!(
        names.iter().filter(|n| n.starts_with("anim_")).count(),
        TOOLS.len()
    );
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    for t in TOOLS {
        let name = t.replacen('_', ".", 1);
        let spec = specs.iter().find(|s| s["name"] == json!(name)).unwrap();
        assert!(
            spec["description"].as_str().unwrap().contains("Example: {"),
            "{name} has no example"
        );
        assert!(spec["input_schema"].is_object());
    }
    let key = specs.iter().find(|s| s["name"] == "anim.key_set").unwrap();
    assert_eq!(key["kind"], "write");
    assert!(key["input_schema"]["properties"]["target"].is_object());
    assert!(key["input_schema"]["properties"]["easing"].is_object());
    let render = specs.iter().find(|s| s["name"] == "anim.render").unwrap();
    assert_eq!(render["writes_files"], json!(true));
    assert!(c.finish().success());
}

#[test]
fn a_read_only_server_lists_but_does_not_play() {
    let mut c = Client::start(&["--read-only"]);
    let names = c.tool_names();
    for t in ["anim_list", "anim_get", "anim_evaluate", "anim_timeline"] {
        assert!(names.contains(&t.to_owned()), "{t}");
    }
    for t in [
        "anim_create",
        "anim_key_set",
        "anim_apply",
        "anim_render",
        "anim_key_copy",
        "anim_keys_shift",
        "anim_keys_remove",
        "anim_track_set",
        "anim_cut_set",
    ] {
        assert!(!names.contains(&t.to_owned()), "{t}");
    }
    c.finish();
}

#[test]
fn an_agent_animates_a_parameter_undoes_and_saves_it_through_the_server() {
    let dir = scratch("anim");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok("param_set", json!({"name": "w", "expression": 10}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": "w", "b": "w", "c": "w"}),
    );
    c.ok(
        "anim_create",
        json!({"name": "grow", "fps": 2, "duration": 2}),
    );
    let target = json!({"kind": "parameter", "name": "w"});
    c.ok(
        "anim_key_set",
        json!({"target": target, "time": 0, "value": 10}),
    );
    c.ok(
        "anim_key_set",
        json!({"target": target, "time": 2, "value": 30}),
    );
    let e = c.ok("anim_evaluate", json!({"time": 1}));
    assert_eq!(e["values"][0]["value"].as_f64().unwrap(), 20.0);
    c.ok("anim_apply", json!({"time": 1}));
    let m = c.ok("part_measure", json!({}));
    assert!((m["total_volume"].as_f64().unwrap() - 8000.0).abs() < 1e-6);
    c.ok("session_undo", json!({}));
    let m = c.ok("part_measure", json!({}));
    assert!((m["total_volume"].as_f64().unwrap() - 1000.0).abs() < 1e-6);
    c.ok("document_save", json!({"path": "grow.sforge"}));
    assert!(c.finish().success());

    let mut d = Client::start(&["--project", dir.to_str().unwrap()]);
    d.ok("document_open", json!({"path": "grow.sforge"}));
    let got = d.ok("anim_get", json!({}));
    assert_eq!(got["frames"], json!(5));
    assert_eq!(got["tracks"][0]["keys"].as_array().unwrap().len(), 2);
    assert!(d.finish().success());
    let _ = std::fs::remove_dir_all(&dir);
}
