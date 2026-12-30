#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Through the real server: a closed shell is a wall, and a blend that leaves no body is told to
//! the agent with the reason.

mod common;

use common::{Client, scratch};
use serde_json::json;

#[test]
fn an_agent_gets_a_closed_wall_and_is_told_why_a_blend_cannot_be_made() {
    let dir = scratch("impossible");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let box_args = json!({"kind": "box", "a": 40, "b": 30, "c": 20});
    c.ok("part_new", json!({}));
    c.ok("feature_add_primitive", box_args.clone());
    c.ok("feature_add_shell", json!({"thickness": 2}));
    let got = c.ok("part_measure", json!({}))["total_volume"]
        .as_f64()
        .unwrap();
    let want = 24000.0 - 36.0 * 26.0 * 16.0;
    assert!((got - want).abs() < 1e-6 * want, "{got}");

    c.ok("part_new", json!({}));
    c.ok("feature_add_primitive", box_args);
    c.ok(
        "feature_add_fillet",
        json!({"all_edges": true, "radius": 10.5}),
    );
    let built = c.ok("part_rebuild", json!({}));
    let why = built["errors"][0]["message"].as_str().unwrap();
    assert!(why.contains("no solid is left"), "{built}");
    let got = c.ok("part_measure", json!({}))["total_volume"]
        .as_f64()
        .unwrap();
    assert!((got - 24000.0).abs() < 1e-6 * 24000.0, "{got}");
    assert!(c.finish().success());
}
