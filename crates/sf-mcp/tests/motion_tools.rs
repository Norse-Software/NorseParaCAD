#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The motion study commands as MCP tools: listed with schemas and examples, the reads kept in
//! the read-only server and the writes hidden from it, and an agent drives a pin on a lever round
//! a fixed pin through the real server: its path is a circle of the hole spacing.

mod common;

use std::f64::consts::PI;

use common::{Client, scratch};
use serde_json::json;

const TOOLS: [&str; 5] = [
    "assembly_motion_set",
    "assembly_motion",
    "assembly_simulate",
    "assembly_motion_export",
    "assembly_motion_at",
];

#[test]
fn the_motion_commands_are_tools_with_schemas_and_the_read_only_split() {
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
        assert_eq!(spec["module"], json!("assembly"));
    }
    let set = specs
        .iter()
        .find(|s| s["name"] == "assembly.motion_set")
        .unwrap();
    let schema = serde_json::to_string(&set["input_schema"]).unwrap();
    for k in ["constant", "harmonic", "ramp", "smooth", "table", "points"] {
        assert!(schema.contains(&format!("\"{k}\"")), "{k}");
    }
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    for t in ["assembly_motion", "assembly_simulate"] {
        assert!(names.contains(&t.to_owned()), "{t} in the read-only server");
    }
    for t in ["assembly_motion_set", "assembly_motion_at"] {
        assert!(
            !names.contains(&t.to_owned()),
            "{t} is not in the read-only server"
        );
    }
    r.finish();
}

#[test]
fn an_agent_turns_a_lever_round_its_pin_and_reads_the_circle_its_end_draws() {
    let dir = scratch("motion-lever");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "cylinder", "a": 4, "b": 40}),
    );
    c.ok("document_save", json!({"path": "pin.sforge"}));
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 60, "b": 10, "c": 5}),
    );
    c.ok(
        "feature_add_primitive",
        json!({"kind": "cylinder", "a": 4, "b": 15, "operation": "cut", "origin": [5, 5, -5]}),
    );
    c.ok("document_save", json!({"path": "lever.sforge"}));
    c.ok("assembly_new", json!({}));
    c.ok("assembly_place", json!({"path": "pin.sforge"}));
    c.ok(
        "assembly_place",
        json!({"path": "lever.sforge", "position": [-5, -5, 10]}),
    );
    c.ok(
        "assembly_joint",
        json!({"kind": "revolute", "name": "Hinge",
               "a": {"occurrence": "pin:1", "face": {"where": {"type": "cylinder"}}},
               "b": {"occurrence": "lever:1", "face": {"where": {"type": "cylinder"}}}}),
    );
    c.ok(
        "assembly_motion_set",
        json!({"study": {"drivers": [{"joint": "Hinge", "law": {"kind": "constant", "rate": 90}}],
                         "duration": 2, "steps": 8,
                         "points": [{"occurrence": "lever:1", "point": [55, 5, 0], "name": "Tip"}]}}),
    );
    let t = c.ok("assembly_simulate", json!({}));
    assert!(t["failed"].is_null(), "{t}");
    // the tip is 50 from the pin's axis all the way round, and goes at 50 x pi/2 mm/s
    let pos = t["points"][0]["position"].as_array().unwrap();
    assert_eq!(pos.len(), 9);
    for p in pos {
        let (x, y) = (p[0].as_f64().unwrap(), p[1].as_f64().unwrap());
        assert!(((x * x + y * y).sqrt() - 50.0).abs() < 1e-4, "{p}");
    }
    let turns = t["joints"][0]["turn"].as_array().unwrap();
    assert!((turns[8].as_f64().unwrap() - 180.0).abs() < 1e-6);
    let speed = t["points"][0]["speed"][4].as_f64().unwrap();
    // central difference over two steps of 22.5 degrees: r w sin(phi) / phi exactly
    let phi = PI / 8.0;
    let want = 50.0 * PI / 2.0 * phi.sin() / phi;
    assert!((speed - want).abs() < 1e-3, "{speed} against {want}");
    let e = c.ok("assembly_motion_export", json!({"path": "lever.csv"}));
    assert_eq!(e["rows"], 9);
    assert!(dir.join("lever.csv").exists());
    c.ok("assembly_motion_at", json!({"time": 1}));
    let j = c.ok("assembly_joints", json!({}));
    assert!((j["joints"][0]["value"].as_f64().unwrap() - 90.0).abs() < 1e-6);
    c.finish();
}
