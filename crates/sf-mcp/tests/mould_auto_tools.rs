#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Gates that run to the part and cooling channels that move clear of the sprue, through the real
//! MCP server: the tool's schema and description say so, and an agent builds a mould whose gate
//! length and channel places are worked out here (8 from the runner end to the wall; the sprue's
//! radius, a channel diameter of steel and the channel's radius from the sprue's axis).

mod common;

use common::{Client, scratch};
use serde_json::json;

#[test]
fn the_mould_tool_says_a_zero_gate_length_runs_to_the_part_and_channels_move_clear() {
    let mut c = Client::start(&[]);
    let listed = c.ok("commands_list", json!({}));
    let spec = listed["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "feature.add_mould_split")
        .unwrap()
        .clone();
    let text = spec["description"].as_str().unwrap();
    assert!(
        text.contains("`gate_length` (0, the default, runs each gate"),
        "{text}"
    );
    assert!(text.contains("moved sideways clear of it"), "{text}");
    let field = spec["input_schema"]["properties"]["gate_length"]["description"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(field.contains("0 (the default) or empty"), "{spec}");
    let report = listed["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "mould.report")
        .unwrap()["description"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(report.contains("wall-thickness rule"), "{report}");
    assert!(c.finish().success());
}

#[test]
fn an_agent_leaves_the_gate_length_to_the_part_and_the_channels_step_round_the_sprue() {
    let dir = scratch("mould-auto");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok("feature_add_primitive", json!({"a": 40, "b": 30, "c": 20}));
    c.ok("feature_add_workplane", json!({"base": "XY", "offset": 10}));
    let sk = c.ok("sketch_new", json!({"plane": "Work Plane"}))["sketch"]
        .as_i64()
        .unwrap();
    c.ok(
        "sketch_add_line",
        json!({"sketch": sk, "from": [-18, 15], "to": [-8, 15]}),
    );
    let v = c.ok(
        "feature_add_mould_split",
        json!({"plane": "XY", "offset": 10, "margin": 20, "runner_sketch": sk,
               "runner_size": 4, "gate_style": "edge", "gate_width": 4, "gate_depth": 1.5,
               "sprue_diameter": 6, "sprue_at": [20, 17, 30],
               "cooling_diameter": 4, "cooling_count": 1}),
    );
    assert_eq!(v["built"], true, "{v}");
    let rep = c.ok("mould_report", json!({}))["moulds"][0].clone();
    assert!((rep["gates"]["lengths"][0].as_f64().unwrap() - 8.0).abs() < 1e-7);
    assert_eq!(rep["gates"]["reaches_part"], json!([true]));
    // the cavity channel, planned at y = 15, must keep its axis 3 + 4 + 2 = 9 from the sprue's
    // at y = 17: it goes to y = 8
    let m = &rep["cooling"]["moved"][0];
    assert_eq!(m["avoids"], json!(["the sprue"]), "{rep}");
    assert!((m["to"].as_f64().unwrap() - 8.0).abs() < 1e-6, "{m}");
    assert_eq!(rep["cooling"]["moved"].as_array().unwrap().len(), 1);
    // a refusal an agent can act on: no part along the gate's axis
    c.ok("part_new", json!({}));
    c.ok("feature_add_primitive", json!({"a": 40, "b": 30, "c": 20}));
    c.ok("feature_add_workplane", json!({"base": "XY", "offset": 10}));
    let sk = c.ok("sketch_new", json!({"plane": "Work Plane"}))["sketch"]
        .as_i64()
        .unwrap();
    c.ok(
        "sketch_add_line",
        json!({"sketch": sk, "from": [-8, 15], "to": [-18, 15]}),
    );
    let v = c.ok(
        "feature_add_mould_split",
        json!({"plane": "XY", "offset": 10, "margin": 20, "runner_sketch": sk,
               "gate_style": "edge"}),
    );
    assert_eq!(v["built"], false, "{v}");
    assert!(
        v.to_string().contains("gate 1 (at the end of the runner)"),
        "{v}"
    );
    assert!(c.finish().success());
}
