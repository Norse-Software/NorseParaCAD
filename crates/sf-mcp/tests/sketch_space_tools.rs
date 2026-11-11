#![allow(clippy::unwrap_used, clippy::expect_used)]
//! 3D sketches and conic curves as MCP tools, through the real server: listed with their schemas
//! and examples, the drawing ones hidden from a read-only server, and used by an agent. A 2 x 2
//! square swept along the space polyline (0,0,0)-(0,0,10)-(10,0,10) (10 + 10 long) fills 4 x 20;
//! a parabola y = x^2 / 8 closed at y = 4.5 (x = +-6) is (4/3) 6 4.5 = 36 in area.

mod common;

use common::Client;
use serde_json::json;

const WRITE_TOOLS: &[&str] = &[
    "sketch_new_space",
    "sketch_add_space_point",
    "sketch_add_space_line",
    "sketch_add_space_polyline",
    "sketch_add_space_arc",
    "sketch_add_space_spline",
    "sketch_constrain_space",
    "sketch_set_space_dimension",
    "sketch_move_space_point",
    "sketch_remove_space_entity",
    "sketch_remove_space_constraint",
    "sketch_add_parabola",
    "sketch_add_hyperbola",
];

#[test]
fn the_tools_are_listed_and_the_drawing_ones_are_hidden_from_a_read_only_server() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in WRITE_TOOLS.iter().chain(&["sketch_space_info"]) {
        assert!(names.contains(&(*t).to_owned()), "{t}");
    }
    let listed = c.ok("commands_list", json!({}));
    for cmd in [
        "sketch.new_space",
        "sketch.add_space_polyline",
        "sketch.constrain_space",
        "sketch.add_parabola",
        "sketch.add_hyperbola",
    ] {
        let spec = listed["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == cmd)
            .unwrap_or_else(|| panic!("{cmd}"))
            .clone();
        assert!(
            spec["description"].as_str().unwrap().contains("Example: {"),
            "{cmd}"
        );
        assert!(spec["input_schema"].is_object(), "{cmd}");
    }
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    assert!(names.contains(&"sketch_space_info".to_owned()));
    for t in WRITE_TOOLS {
        assert!(!names.contains(&(*t).to_owned()), "{t}");
    }
    r.finish();
}

#[test]
fn an_agent_sweeps_a_square_along_a_space_path_and_extrudes_a_parabola() {
    let mut c = Client::start(&[]);
    c.ok("part_new", json!({}));
    let sq = c.ok("sketch_new", json!({"plane": "XY"}))["sketch"]
        .as_i64()
        .unwrap();
    c.ok(
        "sketch_add_rectangle",
        json!({"sketch": sq, "corner1": [-1, -1], "corner2": [1, 1]}),
    );
    let path = c.ok("sketch_new_space", json!({"name": "Path"}))["sketch"]
        .as_i64()
        .unwrap();
    let drawn = c.ok(
        "sketch_add_space_polyline",
        json!({"sketch": path, "points": [[0, 0, 0], [0, 0, 10], [10, 0, 10]]}),
    );
    assert!((drawn["path_length"].as_f64().unwrap() - 20.0).abs() < 1e-9);
    // a plain-English refusal
    let e = c.err(
        "sketch_constrain_space",
        json!({"sketch": path, "kind": "parallel_axis", "entities": [drawn["entities"][0]]}),
    );
    assert!(e.to_string().contains("needs `axis`"), "{e}");
    c.ok(
        "feature_add_sweep",
        json!({"sketch_id": sq, "path_id": path}),
    );
    let v: f64 = c.ok("part_measure", json!({}))["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum();
    assert!((v - 80.0).abs() < 0.8, "{v}");
    // a parabola closed by a line, extruded 1 deep as a new body
    let pb = c.ok("sketch_new", json!({"plane": "XY"}))["sketch"]
        .as_i64()
        .unwrap();
    c.ok(
        "sketch_add_parabola",
        json!({"sketch": pb, "vertex": [50, 0], "focus": [50, 2], "start": -6, "end": 6}),
    );
    c.ok(
        "sketch_add_line",
        json!({"sketch": pb, "from": [44, 4.5], "to": [56, 4.5]}),
    );
    c.ok(
        "feature_add_extrude",
        json!({"sketch_id": pb, "distance": 1, "operation": "new"}),
    );
    let mut vols: Vec<f64> = c.ok("part_measure", json!({}))["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .collect();
    vols.sort_by(f64::total_cmp);
    assert!((vols[0] - 36.0).abs() < 1e-5, "{vols:?}");
    assert!(c.finish().success());
}
