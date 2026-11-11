#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The sculpts of a part in the bridge's scene: the shape with normals and heat, the layers,
//! the loose offsets, the body a skin hangs on, picking with a ray, and a scene that follows the
//! session (a command, a rebuilt body, an undo) without anybody asking.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sf_bridge::{Bridge, Scene, Update, scene_of};
use sf_core::host::SessionHost;
use sf_mcp::start_session;

struct W {
    host: Arc<SessionHost>,
    doc: String,
    dir: PathBuf,
}

fn call(w: &SessionHost, name: &str, args: Value) -> Value {
    let r = w.call_as("gui", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

/// A part with a plate `w` wide (a parameter), 40 deep, 10 thick.
fn plate(label: &str) -> W {
    let dir = std::env::temp_dir().join(format!("sf-bridge-sculpt-{}-{label}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let host = Arc::new(start_session(Some(dir.clone())));
    call(&host, "part.new", json!({}));
    call(&host, "param.set", json!({"name": "w", "expression": 60}));
    call(
        &host,
        "feature.add_primitive",
        json!({"kind": "box", "a": "w", "b": 40, "c": 10}),
    );
    let doc = host
        .run(|s, _| s.active().map(str::to_owned))
        .flatten()
        .unwrap();
    W { host, doc, dir }
}

fn scene(w: &W) -> Scene {
    let d = w.doc.clone();
    w.host.run(move |s, _| scene_of(s, &d)).unwrap()
}

fn on_body(w: &W, resolution: u32) {
    call(
        &w.host,
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body", "body": "Solid1"}, "resolution": resolution}),
    );
    call(&w.host, "sculpt.layer_add", json!({"name": "dents"}));
}

#[test]
fn a_part_without_sculpts_has_none_in_its_scene() {
    let w = plate("none");
    let s = scene(&w);
    assert!(s.sculpts.is_empty());
    assert_eq!(s.bodies.len(), 1);
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn the_scene_carries_the_shape_normals_layers_and_the_body_of_a_sculpt() {
    let w = plate("body");
    on_body(&w, 16);
    call(
        &w.host,
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [30, 20, 10], "radius": 8, "depth": 2}),
    );
    call(
        &w.host,
        "sculpt.layer_add",
        json!({"name": "hidden", "visible": false, "mode": "free", "weight": 0.5}),
    );
    let s = scene(&w);
    assert_eq!(s.sculpts.len(), 1);
    let v = &s.sculpts[0];
    assert_eq!(v.name, "skin");
    assert_eq!(v.body.as_deref(), Some("Solid1"));
    assert_eq!(v.frame, "body");
    assert!(v.error.is_none(), "{:?}", v.error);
    let n = v.positions.len();
    assert!(n > 100);
    assert_eq!(v.normals.len(), n);
    assert_eq!(v.heat.len(), n);
    assert_eq!(v.anchors.len(), n);
    assert_eq!(v.params.len(), n);
    assert!(
        v.triangles
            .iter()
            .all(|t| t.iter().all(|&i| (i as usize) < n))
    );
    // the normals are unit vectors
    for nm in &v.normals {
        let l = nm.iter().map(|c| f64::from(*c).powi(2)).sum::<f64>().sqrt();
        assert!((l - 1.0).abs() < 1e-5);
    }
    // nothing is stretched yet
    assert!(v.heat.iter().all(|h| (*h - 1.0).abs() < 1e-6));
    // the volume agrees with the command's, and is the plate plus the bump
    let listed = call(&w.host, "sculpt.list", json!({}));
    let want = listed["sculpts"][0]["volume"].as_f64().unwrap();
    assert!((v.volume - want).abs() < 1e-6 * want, "{} {want}", v.volume);
    assert!(v.volume > 24000.0 + 50.0);
    // layers: name, mode, weight, visibility, counts
    assert_eq!(v.layers.len(), 2);
    assert_eq!(v.layers[0].name, "dents");
    assert_eq!(v.layers[0].mode, "keep_depth");
    assert!(v.layers[0].visible && v.layers[0].strokes == 1 && v.layers[0].offsets >= 6);
    assert_eq!(v.layers[1].mode, "free");
    assert!(!v.layers[1].visible);
    assert!((v.layers[1].weight - 0.5).abs() < 1e-12);
    // the plate itself is still a body of the scene
    assert_eq!(s.bodies.len(), 1);
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn a_ray_picks_the_point_on_the_evaluated_skin_with_its_anchor() {
    let w = plate("pick");
    on_body(&w, 24);
    call(
        &w.host,
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [30, 20, 10], "radius": 8, "depth": 3}),
    );
    let s = scene(&w);
    // straight down onto the top of the bump: the skin there is 3 mm above the plate
    let hit = s.pick_sculpt([30.0, 20.0, 50.0], [0.0, 0.0, -1.0]).unwrap();
    assert_eq!(hit.sculpt, "skin");
    assert_eq!(hit.index, 0);
    assert!((hit.point[0] - 30.0).abs() < 1e-4 && (hit.point[1] - 20.0).abs() < 1e-4);
    assert!(
        (hit.point[2] - 13.0).abs() < 0.3,
        "the bump is about 3 high at its centre: {:?}",
        hit.point
    );
    assert!((hit.distance - (50.0 - hit.point[2])).abs() < 1e-4);
    assert!(hit.normal[2] > 0.9, "{:?}", hit.normal);
    // far from the bump the ray meets the plain top
    let flat = s.pick_sculpt([5.0, 5.0, 50.0], [0.0, 0.0, -1.0]).unwrap();
    assert!((flat.point[2] - 10.0).abs() < 1e-6);
    // the anchor is a point of the skin near the hit, and the command can stroke there
    let v = &s.sculpts[0];
    let k = v.anchors.iter().position(|a| *a == hit.anchor).unwrap();
    let p = v.positions[k];
    let d = (0..3)
        .map(|i| (f64::from(p[i]) - hit.point[i]).powi(2))
        .sum::<f64>()
        .sqrt();
    assert!(d < 4.0, "the anchor is within a cell of the hit: {d}");
    assert_eq!(hit.param, v.params[k]);
    call(
        &w.host,
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": hit.point, "radius": 4, "depth": -1}),
    );
    // a ray that misses, and one from below meets the underside
    assert!(
        s.pick_sculpt([200.0, 20.0, 50.0], [0.0, 0.0, -1.0])
            .is_none()
    );
    let under = s.pick_sculpt([5.0, 5.0, -50.0], [0.0, 0.0, 1.0]).unwrap();
    assert!(under.point[2].abs() < 1e-6 && under.normal[2] < -0.9);
    // a ray that points away from the plate meets nothing: the plate is behind it
    assert!(s.pick_sculpt([5.0, 5.0, 50.0], [0.0, 0.0, 1.0]).is_none());
    // a zero direction is no ray
    assert!(s.pick_sculpt([0.0; 3], [0.0; 3]).is_none());
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn the_heat_of_a_box_sculpt_grows_when_the_frame_is_stretched() {
    let w = plate("heat");
    call(
        &w.host,
        "sculpt.create",
        json!({"name": "cube", "shape": "box", "width": 40, "depth": 40, "height": 40, "resolution": 8}),
    );
    call(&w.host, "sculpt.layer_add", json!({"name": "a"}));
    let before = scene(&w);
    assert_eq!(before.sculpts[0].frame, "box");
    assert!(before.sculpts[0].body.is_none());
    assert!(
        before.sculpts[0]
            .heat
            .iter()
            .all(|h| (*h - 1.0).abs() < 1e-6)
    );
    call(&w.host, "sculpt.resize_frame", json!({"width": 100}));
    let after = scene(&w);
    let max = after.sculpts[0].heat.iter().cloned().fold(0.0f32, f32::max);
    assert!((max - 2.5).abs() < 1e-4, "{max}");
    // the command says the same
    let h = call(&w.host, "sculpt.heat", json!({"threshold": 2.0}));
    assert!((h["summary"]["max_ratio"].as_f64().unwrap() - 2.5).abs() < 1e-9);
    assert_eq!(
        h["summary"]["anchors_above"].as_u64().unwrap() as usize,
        after.sculpts[0].heat.iter().filter(|h| **h > 2.0).count()
    );
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn loose_offsets_show_in_the_scene_when_a_face_vanishes() {
    let w = plate("loose");
    call(
        &w.host,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 5, "b": 10, "origin": ["w / 2", 20, 0], "operation": "cut"}),
    );
    on_body(&w, 20);
    call(
        &w.host,
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [35, 20, 5], "radius": 3, "depth": 1}),
    );
    assert!(scene(&w).sculpts[0].loose.is_empty());
    call(&w.host, "feature.suppress", json!({"feature": 2}));
    let s = scene(&w);
    let v = &s.sculpts[0];
    assert!(v.loose.len() >= 3, "{}", v.loose.len());
    assert!(v.loose.iter().all(|l| l.layer == "dents"));
    assert_eq!(v.layers[0].loose, v.loose.len());
    // the hole is gone: the skin is the plate with a closed top again, no vertex on the wall
    assert!(v.error.is_none());
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn the_bridge_sends_a_new_scene_when_a_sculpt_command_runs_a_body_is_rebuilt_or_undo() {
    let w = plate("live");
    let mut bridge_scene: Option<Scene> = None;
    let bridge = Bridge::start(Arc::clone(&w.host), || {});
    let mut until = |what: &str, ok: &dyn Fn(&Scene) -> bool| {
        let t = Instant::now();
        loop {
            if let Some(s) = &bridge_scene
                && ok(s)
            {
                return;
            }
            let left = Duration::from_secs(20).saturating_sub(t.elapsed());
            match bridge.updates.recv_timeout(left) {
                Ok(Update::Scene(s)) => bridge_scene = Some(s),
                Ok(_) => {}
                Err(_) => panic!("waited for {what}"),
            }
        }
    };
    until("the plate", &|s| !s.bodies.is_empty());
    on_body(&w, 12);
    until("the sculpt", &|s| s.sculpts.len() == 1);
    let revision = std::cell::Cell::new(0u64);
    until("a revision", &|s| {
        revision.set(s.sculpts[0].revision);
        true
    });
    let revision = revision.get();
    call(
        &w.host,
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [30, 20, 10], "radius": 8, "depth": 2}),
    );
    until("the stroke", &|s| s.sculpts[0].revision != revision);
    call(&w.host, "param.set", json!({"name": "w", "expression": 90}));
    until("the wider plate", &|s| {
        let x = s.sculpts[0]
            .positions
            .iter()
            .map(|p| p[0])
            .fold(0.0f32, f32::max);
        (x - 90.0).abs() < 1e-3
    });
    // undo takes the parameter back, and the skin with it
    let r = w.host.call_as("gui", "session.undo", json!({}));
    assert_eq!(r["ok"], json!(true), "{r}");
    until("the narrow plate again", &|s| {
        let x = s.sculpts[0]
            .positions
            .iter()
            .map(|p| p[0])
            .fold(0.0f32, f32::max);
        (x - 60.0).abs() < 1e-3
    });
    drop(bridge);
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[test]
fn the_masks_of_the_layers_are_in_the_scene_per_vertex() {
    let w = plate("mask");
    call(
        &w.host,
        "sculpt.create",
        json!({"name": "cube", "shape": "box", "width": 40, "depth": 40, "height": 20, "resolution": 10}),
    );
    call(&w.host, "sculpt.layer_add", json!({"name": "a"}));
    call(&w.host, "sculpt.layer_add", json!({"name": "b"}));
    assert!(scene(&w).sculpts[0].masks.is_empty());
    call(
        &w.host,
        "sculpt.mask_set",
        json!({"layer": "a", "action": "set", "point": [20, 20, 20], "radius": 6, "value": 0.25}),
    );
    let s = scene(&w);
    let v = &s.sculpts[0];
    assert_eq!(v.masks.len(), 1, "only the layer with a mask is listed");
    let m = &v.masks[0];
    assert_eq!(m.layer, "a");
    assert_eq!(m.values.len(), v.positions.len());
    let mut inside = 0;
    for (p, x) in v.positions.iter().zip(&m.values) {
        let d = ((f64::from(p[0]) - 20.0).powi(2)
            + (f64::from(p[1]) - 20.0).powi(2)
            + (f64::from(p[2]) - 20.0).powi(2))
        .sqrt();
        if d < 6.0 {
            assert!((x - 0.25).abs() < 1e-6, "{x} at {d}");
            inside += 1;
        } else {
            assert!((x - 1.0).abs() < 1e-6, "{x} at {d}");
        }
    }
    assert!(inside > 5);
    assert_eq!(v.layers[0].masked, inside);
    let _ = std::fs::remove_dir_all(&w.dir);
}
