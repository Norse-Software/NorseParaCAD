#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Welds, frames, plastic-part features and the mould split as MCP tools: listed with schemas and
//! examples, hidden from the read-only server (the reports stay), and an agent uses them through the
//! real server with the volumes worked out here (a fillet bead is a^2 / 2 * L, a frame of four
//! mitred hollow sections is the section times the centre lines, a boss is a tube, the halves of a
//! mould are the block less the part).

mod common;

use common::{Client, scratch};
use serde_json::json;

const WRITE: &[&str] = &[
    "feature_add_weld",
    "feature_add_frame",
    "feature_add_plastic",
    "feature_add_mould_split",
];
const READ: &[&str] = &[
    "weld_report",
    "frame_profiles",
    "frame_cut_list",
    "plastic_report",
    "mould_report",
];

#[test]
fn the_tools_are_listed_with_examples_and_the_writers_hidden_from_the_read_only_server() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in WRITE.iter().chain(READ) {
        assert!(names.contains(&(*t).to_owned()), "{t}");
    }
    let listed = c.ok("commands_list", json!({}));
    for cmd in [
        "feature.add_weld",
        "feature.add_frame",
        "feature.add_plastic",
        "feature.add_mould_split",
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
    for t in WRITE {
        assert!(!names.contains(&(*t).to_owned()), "{t}");
    }
    for t in READ {
        assert!(
            names.contains(&(*t).to_owned()),
            "{t} is a report and stays"
        );
    }
    r.finish();
}

#[test]
fn an_agent_welds_frames_moulds_and_builds_a_boss_through_the_server() {
    let dir = scratch("build-tools");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let total = |c: &mut Client| -> f64 {
        c.ok("part_measure", json!({}))["bodies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["volume"].as_f64().unwrap())
            .sum()
    };
    // a tee and its fillet weld: 4 x 4 / 2 x 40 = 320
    c.ok("part_new", json!({}));
    c.ok("feature_add_primitive", json!({"a": 60, "b": 40, "c": 6}));
    c.ok(
        "feature_add_primitive",
        json!({"a": 6, "b": 40, "c": 30, "origin": [27, 0, 6]}),
    );
    let before = total(&mut c);
    let v = c.ok(
        "feature_add_weld",
        json!({"face1": {"near": [33, 20, 20]}, "face2": {"near": [50, 20, 6]},
               "edges": [{"near": [33, 20, 6]}], "leg": 4}),
    );
    assert_eq!(v["built"], true, "{v}");
    assert!((total(&mut c) - before - 320.0).abs() < 1e-6);
    let rep = c.ok("weld_report", json!({}));
    assert!((rep["welds"][0]["volume"].as_f64().unwrap() - 320.0).abs() < 1e-6);
    // a plain-English refusal
    let e = c.err(
        "feature_add_weld",
        json!({"edges": [{"near": [33, 20, 6]}]}),
    );
    assert!(e["message"].as_str().unwrap().contains("face1"), "{e}");

    // a rectangular frame of 40 x 40 x 4 sections: 576 mm2 times the 3200 of centre lines
    c.ok("part_new", json!({}));
    let sk = c.ok("sketch_new", json!({"plane": "XY"}))["sketch"]
        .as_i64()
        .unwrap();
    c.ok(
        "sketch_add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [1000, 600]}),
    );
    let v = c.ok("feature_add_frame", json!({"sketch_id": sk}));
    assert_eq!(v["built"], true, "{v}");
    assert!((total(&mut c) - 576.0 * 3200.0).abs() < 1e-6 * 576.0 * 3200.0);
    let list = c.ok("frame_cut_list", json!({}));
    assert_eq!(list["pieces"], 4);
    assert!((list["total_length"].as_f64().unwrap() - (2.0 * 1040.0 + 2.0 * 640.0)).abs() < 1e-3);
    let profiles = c.ok("frame_profiles", json!({"profile": "channel"}));
    assert_eq!(profiles["profiles"][0]["profile"], "upn");

    // a boss on a floor, then a mould split
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"a": 80, "b": 60, "c": 4, "origin": [-40, -30, -4]}),
    );
    let sk = c.ok("sketch_new", json!({"plane": "XY"}))["sketch"]
        .as_i64()
        .unwrap();
    c.ok("sketch_add_point", json!({"sketch": sk, "at": [0, 0]}));
    let v = c.ok(
        "feature_add_plastic",
        json!({"kind": "boss", "sketch_id": sk, "outer_diameter": 10, "hole_diameter": 4, "height": 12}),
    );
    assert_eq!(v["built"], true, "{v}");
    let want = 80.0 * 60.0 * 4.0 + std::f64::consts::PI * 21.0 * 12.0;
    assert!((total(&mut c) - want).abs() < 1e-6);
    let rep = c.ok("plastic_report", json!({}));
    assert!((rep["features"][0]["wall"].as_f64().unwrap() - 3.0).abs() < 1e-9);

    c.ok("part_new", json!({}));
    c.ok("feature_add_primitive", json!({"a": 40, "b": 30, "c": 20}));
    let v = c.ok(
        "feature_add_mould_split",
        json!({"offset": 12, "margin": 10, "keep_part": false}),
    );
    assert_eq!(v["built"], true, "{v}");
    let t = total(&mut c);
    assert!(
        (t - (60.0 * 50.0 * 40.0 - 40.0 * 30.0 * 20.0)).abs() < 1e-6 * t,
        "{t} {v}"
    );
    let rep = c.ok("mould_report", json!({}));
    assert_eq!(rep["moulds"][0]["faces_low_draft"], 4);
    assert!(c.finish().success());
}
