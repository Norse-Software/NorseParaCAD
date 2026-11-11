#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The heat map (F14.2): the stretch ratio of the skin against the frame the layers were made
//! on, as the summary and the list of the hottest points of `sculpt.heat`.

mod cmd_common;

use cmd_common::{Rig, close, num};
use serde_json::{Value, json};

fn cube() -> Rig {
    let mut rig = Rig::new();
    rig.ok(
        "sculpt.create",
        json!({"name": "cube", "shape": "box", "width": 40, "depth": 40, "height": 20, "resolution": 8}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "a"}));
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "centre": [0.5, 0.5, 1], "radius": 8, "depth": 2}),
    );
    rig
}

fn summary(v: &Value) -> (f64, f64, u64) {
    let s = &v["summary"];
    (
        num(&s["max_ratio"]),
        num(&s["mean_ratio"]),
        s["anchors_above"].as_u64().unwrap(),
    )
}

#[test]
fn an_unstretched_sculpt_is_cold_everywhere() {
    let mut rig = cube();
    let h = rig.ok("sculpt.heat", json!({}));
    let (max, mean, above) = summary(&h);
    close(max, 1.0, 1e-12, "max");
    close(mean, 1.0, 1e-12, "mean");
    assert_eq!(above, 0);
    assert_eq!(h["above"], json!([]));
    assert_eq!(h["truncated"], json!(false));
    assert_eq!(h["summary"]["anchors"], json!(6 * 8 * 8 + 2));
}

#[test]
fn a_wider_frame_heats_the_skin_by_the_ratio_of_the_widths() {
    let mut rig = cube();
    rig.ok("sculpt.resize_frame", json!({"width": 100}));
    let h = rig.ok("sculpt.heat", json!({"threshold": 2.0}));
    let (max, mean, above) = summary(&h);
    // an edge along X is 100 / 40 = 2.5 times as long as when the layers were made
    close(max, 2.5, 1e-9, "max");
    assert!(mean > 1.0 && mean < 2.5);
    // the points above: everything with an edge along X (every point of the box, but the
    // anchors at the middle of the faces of constant x have edges along X as well); counted here
    // from the list of all points
    let all = rig.ok("sculpt.heat", json!({"threshold": 1.0001, "limit": 100000}));
    let list = all["above"].as_array().unwrap();
    assert_eq!(
        list.len() as u64,
        all["summary"]["anchors_above"].as_u64().unwrap()
    );
    assert!(above as usize <= list.len() && above > 0);
    // hottest first, each with an anchor and a position inside the grown box
    let ratios: Vec<f64> = list.iter().map(|e| num(&e["ratio"])).collect();
    assert!(ratios.windows(2).all(|w| w[0] >= w[1]));
    for e in list {
        let p: Vec<f64> = e["position"].as_array().unwrap().iter().map(num).collect();
        assert!((-1e-9..=100.0 + 1e-9).contains(&p[0]) && (-1e-9..=40.0 + 1e-9).contains(&p[1]));
        assert_eq!(e["anchor"].as_array().unwrap().len(), 3);
    }
    // the limit cuts the list and says so
    let few = rig.ok("sculpt.heat", json!({"threshold": 1.0001, "limit": 5}));
    assert_eq!(few["above"].as_array().unwrap().len(), 5);
    assert_eq!(few["truncated"], json!(true));
    close(
        num(&few["above"][0]["ratio"]),
        2.5,
        1e-9,
        "the hottest first",
    );
    // a threshold above the maximum lists nothing
    let none = rig.ok("sculpt.heat", json!({"threshold": 3.0}));
    assert_eq!(summary(&none).2, 0);
}

#[test]
fn the_reference_is_the_frame_the_layers_were_made_on_until_everything_is_rebaked() {
    let mut rig = cube();
    rig.ok("sculpt.resize_frame", json!({"width": 100}));
    // a second change is measured against the first frame, not against the one before it
    rig.ok("sculpt.resize_frame", json!({"width": 60}));
    close(
        summary(&rig.ok("sculpt.heat", json!({}))).0,
        1.5,
        1e-9,
        "60 / 40",
    );
    // a re-bake of a ball leaves the reference alone
    rig.ok(
        "sculpt.rebake",
        json!({"centre": [0.5, 0.5, 1], "radius": 5}),
    );
    close(
        summary(&rig.ok("sculpt.heat", json!({}))).0,
        1.5,
        1e-9,
        "ball",
    );
    // a re-bake of everything makes the frame as it is the reference
    rig.ok("sculpt.rebake", json!({}));
    let (max, _, above) = summary(&rig.ok("sculpt.heat", json!({})));
    close(max, 1.0, 1e-12, "after the re-bake");
    assert_eq!(above, 0);
    // and it goes on from there
    rig.ok("sculpt.resize_frame", json!({"width": 120}));
    close(
        summary(&rig.ok("sculpt.heat", json!({}))).0,
        2.0,
        1e-9,
        "120 / 60",
    );
    // a retarget of everything does the same
    rig.ok("sculpt.retarget", json!({}));
    close(
        summary(&rig.ok("sculpt.heat", json!({}))).0,
        1.0,
        1e-12,
        "retarget",
    );
    // undo brings the old reference back with the old state
    rig.undo();
    close(
        summary(&rig.ok("sculpt.heat", json!({}))).0,
        2.0,
        1e-9,
        "undone",
    );
}

#[test]
fn points_on_a_removed_face_are_not_listed_and_bad_input_is_refused() {
    let mut rig = cube();
    rig.ok("sculpt.resize_frame", json!({"removed_faces": ["max_z"]}));
    let h = rig.ok("sculpt.heat", json!({}));
    // the frame has no top, and the other faces did not stretch
    close(summary(&h).0, 1.0, 1e-12, "no stretch");
    assert!(h["summary"]["anchors"].as_u64().unwrap() < 6 * 8 * 8 + 2);
    rig.err("sculpt.heat", json!({"threshold": 0}));
    rig.err("sculpt.heat", json!({"threshold": -1}));
    rig.err("sculpt.heat", json!({"sculpt": "nope"}));
}

#[test]
fn a_narrower_frame_is_hot_too_by_the_ratio_the_other_way_round() {
    let mut rig = cube();
    // 40 -> 20: the edges along X are half as long, which counts as a stretch of 2
    rig.ok("sculpt.resize_frame", json!({"width": 20}));
    let (max, mean, above) = summary(&rig.ok("sculpt.heat", json!({"threshold": 1.9})));
    close(max, 2.0, 1e-9, "max");
    assert!(mean > 1.0);
    assert!(above > 0);
    // and 40 -> 10 is 4
    let mut rig = cube();
    rig.ok("sculpt.resize_frame", json!({"width": 10}));
    close(
        summary(&rig.ok("sculpt.heat", json!({}))).0,
        4.0,
        1e-9,
        "quarter",
    );
}
