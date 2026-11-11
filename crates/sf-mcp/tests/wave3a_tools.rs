#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wave 3A through the real MCP server: the corner tool lists its relief fields, an agent cuts a
//! square corner relief between two flanges, and prepares the rim of a hole for welding. The
//! volumes are worked out here (box and ring sector for the relief, cone frustum for the groove).

mod common;

use std::f64::consts::PI;

use common::Client;
use serde_json::json;

#[test]
fn an_agent_cuts_a_corner_relief_and_prepares_a_round_edge_for_welding() {
    let mut c = Client::start(&[]);
    let listed = c.ok("commands_list", json!({}));
    let corner = listed["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "feature.add_corner")
        .unwrap()
        .clone();
    for f in ["relief", "relief_size"] {
        assert!(corner["input_schema"]["properties"][f].is_object(), "{f}");
    }

    // a corner relief of 3 between two flanges of leg 10 (t = r = 2, K = 0.4)
    c.ok("part_new", json!({}));
    c.ok(
        "sheetmetal_define",
        json!({"thickness": 2, "radius": 2, "k_factor": 0.4, "material": "steel"}),
    );
    c.ok(
        "feature_add_sheet_base",
        json!({"points": [[0, 0], [100, 0], [100, 50], [0, 50]]}),
    );
    let mut ids = Vec::new();
    for edge in [0, 1] {
        let f = c.ok(
            "feature_add_flange",
            json!({"edge": {"index": edge}, "length": 10}),
        );
        ids.push(f["feature"].as_i64().unwrap());
    }
    let volume = |c: &mut Client| {
        c.ok("part_measure", json!({}))["bodies"][0]["volume"]
            .as_f64()
            .unwrap()
    };
    let before = volume(&mut c);
    c.ok(
        "feature_add_corner",
        json!({"flange1": ids[0], "flange2": ids[1], "relief": "square", "relief_size": 3}),
    );
    let ba = PI / 2.0 * 2.8;
    let a: f64 = 3.0;
    let sector = a / ba * PI / 2.0 / 2.0 * (16.0 - 4.0);
    let removed = a * a * 2.0 + 2.0 * a * sector;
    assert!((before - volume(&mut c) - removed).abs() < 1e-6);

    // a groove round a hole of radius 20 in a plate 10 thick: bevel 30, root face 2, gap 2
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"a": 100, "b": 100, "c": 10}),
    );
    c.ok(
        "feature_add_primitive",
        json!({"kind": "cylinder", "a": 20, "b": 10, "origin": [50, 50, 0], "operation": "cut"}),
    );
    let before = volume(&mut c);
    c.ok(
        "feature_add_weld",
        json!({"kind": "groove", "face": {"near": [5, 5, 10]}, "edges": [{"near": [70, 50, 10]}],
               "bevel_angle": 30, "root_face": 2, "root_gap": 2}),
    );
    let (d, tn, h, r0) = (8.0, 30f64.to_radians().tan(), 1.0, 20.0);
    let (ra, rb) = (r0 + h + d * tn, r0 + h);
    let want = PI * d / 3.0 * (ra * ra + ra * rb + rb * rb) - PI * r0 * r0 * d
        + PI * (rb * rb - r0 * r0) * 2.0;
    let got = before - volume(&mut c);
    assert!((got - want).abs() < 1e-6 * want, "{got} vs {want}");
    c.finish();
}
