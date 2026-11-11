#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A big model: a plate of fifteen thousand faces. The session builds it, the bridge meshes it
//! and the viewport's ray picks in it, each within a time a person can work with. The numbers are
//! printed (run with `--nocapture`) and go in the roadmap; the limits here are loose enough for a
//! slow machine, and tight enough to catch a step that has become quadratic.

use std::time::Instant;

use serde_json::json;
use sf_bridge::scene_of;

use sf_viewport::ray_hit;

/// Boxes in a grid, apart from each other, joined into one body: 6 faces each.
const SCRIPT: &str = r#"
let parts = [];
for i in 0..50 {
    for j in 0..50 {
        parts.push(box(8, 8, 8).move(i * 10, j * 10, 0));
    }
}
result(union(parts));
"#;

#[test]
fn a_model_of_fifteen_thousand_faces_builds_meshes_and_picks_in_time() {
    let host = start_session_with_scripts();
    let call = |name: &str, args: serde_json::Value| host.call_as("big", name, args);
    assert_eq!(call("part.new", json!({"title": "Big"}))["ok"], json!(true));
    let t = Instant::now();
    let r = call(
        "feature.add_code",
        json!({"name": "Grid", "source": SCRIPT}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let built = t.elapsed();
    let m = call("part.measure", json!({}));
    let faces = m["result"]["bodies"][0]["faces"].as_u64().unwrap();
    assert!(faces >= 15_000, "{faces} faces");

    let doc = call("document.list", json!({}))["result"]["active"]
        .as_str()
        .unwrap()
        .to_owned();
    let t = Instant::now();
    let scene = host.run(move |s, _| scene_of(s, &doc)).unwrap();
    let meshed = t.elapsed();
    let body = &scene.bodies[0];
    let triangles: usize = body
        .faces
        .iter()
        .flatten()
        .map(|f| f.indices.len() / 3)
        .sum();
    assert!(triangles >= 30_000, "{triangles} triangles");

    // a ray down through one of the boxes, the way the pointer picks
    let t = Instant::now();
    let mut hits = 0;
    for k in 0..50 {
        let x = 4.0 + (k as f64) * 10.0;
        if ray_hit(&scene.bodies, [x, 4.0, 100.0], [0.0, 0.0, -1.0]).is_some() {
            hits += 1;
        }
    }
    let picked = t.elapsed() / 50;
    assert_eq!(hits, 50);
    eprintln!(
        "BIG faces={faces} triangles={triangles} built={built:?} meshed={meshed:?} scene_took={:?} pick={picked:?}",
        scene.took
    );
    assert!(built.as_secs() < 20, "building took {built:?}");
    assert!(meshed.as_secs() < 5, "meshing took {meshed:?}");
    assert!(picked.as_millis() < 20, "a pick took {picked:?}");
}

fn start_session_with_scripts() -> sf_core::host::SessionHost {
    sf_mcp::start_session_with(None, true)
}
