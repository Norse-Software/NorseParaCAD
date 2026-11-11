#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Machining, wave 4, over MCP: `faces` is a field of the operation commands with the schema of a
//! pick, an agent contours a picked face with a helix and traces with a ramp, and gets plain
//! refusals for a face that cannot be machined or a sketch given with faces. The numbers are the
//! ones worked out by hand (a face 60 x 50 and a tool 6 mm: the loop 3 mm out is
//! 2 (60 + 50) + 2 pi 3 long; the helix is 5.5 / tan 3 degrees of way).

mod common;

use common::{Client, scratch};
use serde_json::json;
use std::f64::consts::TAU;

#[test]
fn an_agent_picks_a_face_for_a_contour_with_a_helix_and_traces_with_a_ramp() {
    let mut c = Client::start(&[]);
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    for n in ["cam.add_operation", "cam.set_operation"] {
        let s = specs.iter().find(|s| s["name"] == json!(n)).unwrap();
        for f in ["faces", "entry", "entry_angle", "helix_diameter", "sketch"] {
            assert!(s["input_schema"]["properties"][f].is_object(), "{n}: {f}");
        }
    }
    let preview = specs.iter().find(|s| s["name"] == "cam.toolpath").unwrap();
    assert!(preview["input_schema"].to_string().contains("faces"));
    assert!(c.finish().success());

    let dir = scratch("mill-wave4");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({"title": "Block"}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 60, "b": 50, "c": 10, "origin": [0, 0, -10]}),
    );
    c.ok("cam_setup", json!({"origin": "plane:XY", "stock_top": 0}));
    c.ok(
        "cam_add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 1}),
    );
    let made = c.ok(
        "cam_add_operation",
        json!({"kind": "contour", "faces": [{"near": [30, 25, 0]}], "depth": 5, "finish": false,
               "entry": "helix", "entry_angle": 3, "helix_diameter": 3}),
    );
    let facts = &made["plan"]["facts"];
    let want = 2.0 * (60.0 + 50.0) + TAU * 3.0;
    assert!(
        (facts["loop_length"].as_f64().unwrap() - want).abs() < 1e-6,
        "{facts}"
    );
    assert_eq!(facts["entries"][0]["kind"], "helix");
    assert!((facts["entries"][0]["radius"].as_f64().unwrap() - 1.5).abs() < 1e-12);
    assert!(made["operation"]["sketch"].is_null());
    assert_eq!(made["operation"]["faces"].as_array().unwrap().len(), 1);
    // a trace of the same face with a ramp: the path of a 2.5 mm drop at 3 degrees
    let t = c.ok(
        "cam_add_operation",
        json!({"kind": "trace", "faces": [{"near": [30, 25, 0]}], "depth": 2,
               "entry": "ramp", "entry_angle": 3}),
    );
    let tan3 = 3f64.to_radians().tan();
    assert_eq!(t["plan"]["facts"]["entries"][0]["kind"], "ramp");
    assert!(
        (t["plan"]["facts"]["entries"][0]["length"].as_f64().unwrap() - 2.5 / tan3).abs() < 1e-9
    );
    // plain refusals
    let e = c.err(
        "cam_add_operation",
        json!({"kind": "pocket", "faces": [{"near": [0, 25, -5]}], "depth": 2}),
    );
    assert!(e["message"].as_str().unwrap().contains("tilted 90"), "{e}");
    let e = c.err(
        "cam_add_operation",
        json!({"kind": "drill", "faces": [{"near": [30, 25, 0]}], "depth": 2}),
    );
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("picked faces can be machined by a pocket"),
        "{e}"
    );
    // the preview takes faces too, and nothing is kept by it
    let p = c.ok(
        "cam_toolpath",
        json!({"preview": {"kind": "pocket", "faces": [{"near": [30, 25, 0]}], "depth": 1}}),
    );
    assert_eq!(p["preview"], true);
    assert!(p["errors"].as_array().unwrap().is_empty());
    assert_eq!(
        c.ok("cam_machining", json!({}))["operations"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(c.finish().success());
}
