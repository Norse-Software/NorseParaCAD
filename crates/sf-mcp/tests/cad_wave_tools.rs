#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Rib, emboss, the face functions and scale as MCP tools: listed with their schemas and examples,
//! hidden from the read-only server, and an agent uses them through the real server with the
//! volumes worked out here (scale 2, 1, 3 of a 10 cube is 6000; engraving a 10 x 5 loop to depth 2
//! takes 100 out of the 40 x 30 x 20 box; deleting the round of a filleted corner heals it).

mod common;

use common::{Client, scratch};
use serde_json::json;

const TOOLS: &[&str] = &[
    "feature_add_rib",
    "feature_add_emboss",
    "feature_add_face_edit",
    "feature_add_scale",
];

#[test]
fn the_new_features_are_tools_with_examples_and_hidden_from_the_read_only_server() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in TOOLS {
        assert!(names.contains(&(*t).to_owned()), "{t}");
    }
    let listed = c.ok("commands_list", json!({}));
    for cmd in [
        "feature.add_rib",
        "feature.add_emboss",
        "feature.add_face_edit",
        "feature.add_scale",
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
    let schema = serde_json::to_string(
        &listed["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == "feature.add_face_edit")
            .unwrap()["input_schema"],
    )
    .unwrap();
    for k in ["delete", "move", "replace", "split"] {
        assert!(schema.contains(&format!("\"{k}\"")), "{k}");
    }
    assert!(c.finish().success());
    let mut r = Client::start(&["--read-only"]);
    for t in TOOLS {
        assert!(!r.tool_names().contains(&(*t).to_owned()), "{t}");
    }
    r.finish();
}

#[test]
fn an_agent_scales_engraves_and_deletes_a_face_through_the_server() {
    let dir = scratch("cad-wave");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
    );
    // delete the round of a filleted corner
    c.ok(
        "feature_add_fillet",
        json!({"edges": [{"near": [10, 10, 5]}], "radius": 2}),
    );
    let round = c.ok("model_faces", json!({"where": {"type": "cylinder"}}))["faces"][0]["index"]
        .as_i64()
        .unwrap();
    let v = c.ok(
        "feature_add_face_edit",
        json!({"kind": "delete", "faces": [{"index": round}]}),
    );
    assert_eq!(v["built"], true, "{v}");
    let volume = |c: &mut Client| {
        c.ok("part_measure", json!({}))["bodies"][0]["volume"]
            .as_f64()
            .unwrap()
    };
    assert!((volume(&mut c) - 1000.0).abs() < 1e-6);
    // scale 2, 1, 3
    let v = c.ok(
        "feature_add_scale",
        json!({"mode": "axes", "sx": 2, "sy": 1, "sz": 3}),
    );
    assert_eq!(v["built"], true, "{v}");
    assert!((volume(&mut c) - 6000.0).abs() < 1e-3);
    // engrave a 10 x 5 loop on the top (z = 30) to depth 2
    let sk = c.ok("sketch_new", json!({"plane": "XY"}))["sketch"]
        .as_i64()
        .unwrap();
    c.ok(
        "sketch_add_rectangle",
        json!({"sketch": sk, "corner1": [2, 2], "corner2": [12, 7]}),
    );
    let v = c.ok(
        "feature_add_emboss",
        json!({"sketch_id": sk, "face": {"near": [10, 5, 30]}, "depth": 2, "mode": "engrave"}),
    );
    assert_eq!(v["built"], true, "{v}");
    assert!((volume(&mut c) - (6000.0 - 100.0)).abs() < 1e-3);
    assert!(c.finish().success());
}

/// Wave 4: which feature made a face, a pattern of the feature that made a picked face, a face
/// turned about its edge, a plate bent about a sketch line and a fillet across a chamfer, all
/// through the real server; the volumes are worked out here.
#[test]
fn an_agent_patterns_a_face_turns_a_face_bends_a_plate_and_rounds_across_a_chamfer() {
    let pi = std::f64::consts::PI;
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in ["feature_add_bend_body", "model_face_owner"] {
        assert!(names.contains(&t.to_owned()), "{t}");
    }
    let volume = |c: &mut Client| -> f64 {
        c.ok("part_measure", json!({}))["bodies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["volume"].as_f64().unwrap())
            .sum()
    };
    // a plate with a boss; the boss wall was made by the boss
    c.ok("part_new", json!({}));
    c.ok("feature_add_primitive", json!({"a": 60, "b": 20, "c": 10}));
    let boss = c.ok(
        "feature_add_primitive",
        json!({"kind": "cylinder", "a": 3, "b": 5, "origin": [10, 10, 10]}),
    )["feature"]
        .as_i64()
        .unwrap();
    let owner = c.ok(
        "model_face_owner",
        json!({"faces": [{"near": [13, 10, 12.5]}]}),
    );
    assert_eq!(owner["faces"][0]["made_by"]["id"], json!(boss), "{owner}");
    let v = c.ok(
        "feature_add_pattern",
        json!({"faces": [{"near": [13, 10, 12.5]}], "count1": 3, "spacing1": 20}),
    );
    assert_eq!(v["built"], true, "{v}");
    assert!((volume(&mut c) - (12000.0 + 3.0 * pi * 45.0)).abs() < 1e-3);
    // a box whose top is turned 10 degrees about its front edge
    c.ok("part_new", json!({}));
    c.ok("feature_add_primitive", json!({"a": 40, "b": 30, "c": 20}));
    let v = c.ok(
        "feature_add_face_edit",
        json!({"kind": "rotate", "faces": [{"near": [20, 15, 20]}], "axis_edge": {"near": [20, 0, 20]}, "angle": 10}),
    );
    assert_eq!(v["built"], true, "{v}");
    let wedge = 40.0 * 30.0 * 30.0 / 2.0 * 10f64.to_radians().tan();
    assert!((volume(&mut c) - (24000.0 + wedge)).abs() < 1e-3);
    // a plate bent 90 degrees about a line on its bottom
    c.ok("part_new", json!({}));
    c.ok("feature_add_primitive", json!({"a": 100, "b": 20, "c": 10}));
    let sk = c.ok("sketch_new", json!({"plane": "XY"}))["sketch"]
        .as_i64()
        .unwrap();
    c.ok(
        "sketch_add_line",
        json!({"sketch": sk, "from": [50, -5], "to": [50, 25]}),
    );
    let v = c.ok(
        "feature_add_bend_body",
        json!({"sketch_id": sk, "radius": 20, "angle": 90}),
    );
    assert_eq!(v["built"], true, "{v}");
    let a = pi / 2.0;
    let want = 20000.0 - 200.0 * 20.0 * a + 200.0 * a * 15.0;
    assert!((volume(&mut c) - want).abs() < 1e-3);
    // a round across a chamfer
    c.ok("part_new", json!({}));
    c.ok("feature_add_primitive", json!({"a": 40, "b": 30, "c": 20}));
    c.ok(
        "feature_add_chamfer",
        json!({"edges": [{"near": [40, 15, 20]}], "distance": 4}),
    );
    let v = c.ok(
        "feature_add_fillet",
        json!({"kind": "face", "face1": {"near": [10, 15, 20]}, "face2": {"near": [40, 15, 5]}, "radius": 6}),
    );
    assert_eq!(v["built"], true, "{v}");
    assert!((volume(&mut c) - (24000.0 - (1.0 - pi / 4.0) * 36.0 * 30.0)).abs() < 1e-3);
    assert!(c.finish().success());
    // the bend is a change: not on the read-only server; asking who made a face is
    let mut r = Client::start(&["--read-only"]);
    let names = r.tool_names();
    assert!(!names.contains(&"feature_add_bend_body".to_owned()));
    assert!(names.contains(&"model_face_owner".to_owned()));
    r.finish();
}
