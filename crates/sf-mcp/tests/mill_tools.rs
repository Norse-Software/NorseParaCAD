#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Machining a part over MCP: the tools are listed with schemas and examples, the reads stay in
//! the read-only server and the writes do not, and an agent sets up a block, puts a tool in,
//! pockets a 40 x 30 rectangle, reads the plan (24 passes of a 0.5 mm stepover, 1680 mm round),
//! gets plain-English refusals, simulates and writes G-code through the real server.

mod common;

use common::{Client, scratch};
use serde_json::json;

const READS: [&str; 5] = [
    "cam_machining",
    "cam_tool_library",
    "cam_toolpath",
    "cam_post",
    "cam_simulate",
];
const WRITES: [&str; 7] = [
    "cam_setup",
    "cam_add_tool",
    "cam_remove_tool",
    "cam_add_operation",
    "cam_set_operation",
    "cam_remove_operation",
    "cam_set_post",
];

#[test]
fn the_machining_commands_are_tools_and_the_read_only_server_keeps_only_the_reads() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in READS
        .iter()
        .chain(&WRITES)
        .chain(&["cam_export_gcode", "cam_save_tool"])
    {
        assert!(names.contains(&(*t).to_owned()), "{t} is not listed");
    }
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    for t in READS.iter().chain(&WRITES) {
        let name = t.replacen('_', ".", 1);
        let spec = specs.iter().find(|s| s["name"] == json!(name)).unwrap();
        assert!(
            spec["description"].as_str().unwrap().contains("Example: {"),
            "{name}"
        );
        assert_eq!(spec["module"], json!("cam"));
    }
    let add = specs
        .iter()
        .find(|s| s["name"] == "cam.add_operation")
        .unwrap();
    for f in [
        "kind", "sketch", "tool", "depth", "stepdown", "stepover", "leave", "tabs", "peck",
    ] {
        assert!(add["input_schema"]["properties"][f].is_object(), "{f}");
    }
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    for t in READS {
        assert!(names.contains(&t.to_owned()), "{t} in the read-only server");
    }
    for t in WRITES {
        assert!(
            !names.contains(&t.to_owned()),
            "{t} is hidden from the read-only server"
        );
    }
    r.finish();
}

#[test]
fn an_agent_pockets_a_block_simulates_it_and_writes_the_program() {
    let dir = scratch("mill");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({"title": "Block"}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 60, "b": 50, "c": 10, "origin": [0, 0, -10]}),
    );
    let sk = c.ok("sketch_new", json!({"plane": "XY"}))["sketch"].clone();
    c.ok(
        "sketch_add_rectangle",
        json!({"sketch": sk, "corner1": [10, 10], "corner2": [50, 40]}),
    );
    c.ok(
        "cam_setup",
        json!({"origin": "plane:XY", "stock_top": 0, "wcs": 54}),
    );
    // plain words for what is wrong
    let e = c.err(
        "cam_add_operation",
        json!({"kind": "pocket", "sketch": sk, "depth": 5}),
    );
    assert!(e["message"].as_str().unwrap().contains("no tool T1"), "{e}");
    c.ok(
        "cam_add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 1}),
    );
    let made = c.ok(
        "cam_add_operation",
        json!({"kind": "pocket", "sketch": sk, "tool": 1, "depth": 5, "stepover": 0.5, "finish": false}),
    );
    assert_eq!(made["plan"]["facts"]["passes"], json!([24]));
    assert!((made["plan"]["facts"]["loop_length"].as_f64().unwrap() - 1680.0).abs() < 1e-6);
    let tp = c.ok("cam_toolpath", json!({}));
    assert!(
        tp["paths"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["kind"] == "rapid")
    );
    assert!(tp["totals"]["minutes"].as_f64().unwrap() > 0.0);
    let sim = c.ok("cam_simulate", json!({"cell": 0.5}));
    assert!(sim["removed_volume"].as_f64().unwrap() > 5000.0);
    let post = c.ok("cam_post", json!({"dialect": "linuxcnc"}));
    let text = post["text"].as_str().unwrap();
    assert!(text.contains("G17 G21 G90") && text.contains("G54") && text.contains("M2"));
    let out = c.ok("cam_export_gcode", json!({"path": "block.ngc"}));
    assert!(out["path"].as_str().unwrap().ends_with("block.ngc"));
    assert!(dir.join("block.ngc").exists());
    let e = c.err("cam_export_gcode", json!({"path": "../outside.nc"}));
    assert!(!e["code"].as_str().unwrap().is_empty());
    assert!(c.finish().success());
}
