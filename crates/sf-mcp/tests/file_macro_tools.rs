#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Pack and Go, references, read-only documents, revisions and macros as MCP tools: listed with
//! their schemas, kept from the read-only server where they change something, and used through
//! the real server. Volumes are worked out here.

mod common;

use common::{Client, scratch};
use serde_json::json;

const TOOLS: &[&str] = &[
    "document_references",
    "document_update_references",
    "document_replace_reference",
    "document_pack",
    "document_save_copy",
    "document_set_read_only",
    "document_set_state",
    "document_history",
    "document_set_user_name",
    "document_revision_save",
    "document_revision_list",
    "document_revision_open",
    "document_revision_restore",
    "macro_record_start",
    "macro_record_stop",
    "macro_save",
    "macro_play",
    "macro_list",
    "macro_get",
    "macro_rename",
    "macro_delete",
    "macro_set_variable",
    "macro_clear_variable",
    "macro_status",
];

#[test]
fn the_tools_are_listed_and_the_read_only_server_keeps_back_those_that_change_something() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in TOOLS {
        assert!(names.contains(&(*t).to_owned()), "{t}");
    }
    let listed = c.ok("commands_list", json!({}));
    for cmd in [
        "document.pack",
        "macro.play",
        "document.revision_restore",
        "macro.set_variable",
    ] {
        let spec = listed["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == cmd)
            .unwrap();
        assert!(spec["input_schema"].is_object(), "{cmd}");
        assert!(!spec["description"].as_str().unwrap().is_empty());
    }
    let play = listed["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "macro.play")
        .unwrap();
    assert_eq!(
        (play["destructive"].clone(), play["writes_files"].clone()),
        (json!(true), json!(true))
    );
    assert!(c.finish().success());

    let mut r = Client::start(&["--read-only"]);
    for t in [
        "document_pack",
        "macro_play",
        "document_set_read_only",
        "document_save_copy",
        "document_revision_save",
        "macro_save",
        "macro_delete",
        "document_set_state",
    ] {
        let e = r.err(t, json!({}));
        assert_eq!(e["code"], "read_only", "{t}: {e}");
    }
    // looking is allowed
    r.ok("macro_list", json!({}));
    r.ok("macro_status", json!({}));
    r.finish();
}

#[test]
fn an_agent_packs_an_assembly_reads_a_log_and_records_and_plays_a_macro() {
    let dir = scratch("file-macro");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    // two parts and an assembly of them
    for (name, a, b, h) in [("plate", 40.0, 30.0, 5.0), ("post", 6.0, 6.0, 25.0)] {
        c.ok("part_new", json!({}));
        c.ok("feature_add_primitive", json!({"a": a, "b": b, "c": h}));
        c.ok("document_save", json!({"path": name}));
    }
    c.ok("assembly_new", json!({}));
    c.ok("assembly_place", json!({"path": "plate.sforge"}));
    c.ok(
        "assembly_place",
        json!({"path": "post.sforge", "position": [60, 0, 0]}),
    );
    c.ok("document_save", json!({"path": "frame"}));
    let refs = c.ok("document_references", json!({}));
    assert_eq!(refs["references"].as_array().unwrap().len(), 2);
    assert_eq!(refs["missing"], 0);
    // the packed folder opens with the same volume
    let packed = c.ok("document_pack", json!({"to_folder": "out"}));
    assert_eq!(packed["count"], 3, "{packed}");
    c.ok("document_open", json!({"path": "out/frame.sforge"}));
    let want = 40.0 * 30.0 * 5.0 + 6.0 * 6.0 * 25.0;
    let v = c.ok("assembly_measure", json!({}))["volume"]
        .as_f64()
        .unwrap();
    assert!((v - want).abs() < 1e-6, "{v} vs {want}");
    // a plain message when something is missing
    std::fs::remove_file(dir.join("post.sforge")).unwrap();
    c.ok("document_open", json!({"path": "frame.sforge"}));
    let e = c.err("document_pack", json!({"to_folder": "out2"}));
    assert_eq!(e["code"], "missing_references");
    assert!(
        e["message"].as_str().unwrap().contains("post.sforge"),
        "{e}"
    );
    assert!(e["hint"].as_str().unwrap().contains("allow_missing"));
    // the log of changes says what was done
    c.ok("document_set_user_name", json!({"name": "Agent Smith"}));
    c.ok(
        "assembly_place",
        json!({"path": "plate.sforge", "position": [0, 60, 0]}),
    );
    let log = c.ok("document_history", json!({}));
    let last = log["entries"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(
        (last["c"].clone(), last["u"].clone()),
        (json!("assembly.place"), json!("Agent Smith")),
        "{log}"
    );

    // a macro: sketch, rectangle, extrude, recorded and played in a fresh part
    c.ok("part_new", json!({}));
    c.ok("macro_record_start", json!({}));
    let sk = c.ok("sketch_new", json!({"plane": "XY"}))["sketch"].clone();
    c.ok(
        "sketch_add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [20, 10]}),
    );
    c.ok(
        "feature_add_extrude",
        json!({"sketch_id": sk, "distance": 5}),
    );
    c.ok("part_measure", json!({}));
    let stopped = c.ok("macro_record_stop", json!({"name": "slab"}));
    assert_eq!(
        stopped["steps"], 3,
        "the measurement is not a step: {stopped}"
    );
    c.ok("part_new", json!({}));
    let played = c.ok("macro_play", json!({"macro": "slab"}));
    assert_eq!(played["played"], 3);
    let vol = c.ok("part_measure", json!({}))["total_volume"]
        .as_f64()
        .unwrap();
    assert!((vol - 1000.0).abs() < 1e-6, "20 x 10 x 5 = {vol}");
    c.ok("session_undo", json!({}));
    let vol = c.ok("part_measure", json!({}))["total_volume"]
        .as_f64()
        .unwrap();
    assert!(vol.abs() < 1e-6, "one undo takes the whole macro back");
    assert!(c.finish().success());
}
