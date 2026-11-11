#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The sculpt commands on a real body of a part: create, stroke, rebuild with other
//! parameters, undo, save and open, loose offsets, remesh.

mod common;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

struct Rig {
    r: CommandRegistry,
    s: Session,
}

impl Rig {
    fn new() -> Rig {
        common::init();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_sculpt::commands::register(&mut r);
        sf_sculpt_brep::install();
        Rig {
            r,
            s: Session::new(),
        }
    }

    fn call(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.call(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    fn err(&mut self, name: &str, args: Value) -> Value {
        let v = self.call(name, args);
        assert_eq!(v["ok"], json!(false), "{name} should have failed: {v}");
        v["error"].clone()
    }

    /// A plate `w` wide (a parameter), 40 deep and 10 thick.
    fn plate() -> Rig {
        let mut rig = Rig::new();
        rig.ok("part.new", json!({"title": "Plate"}));
        rig.ok("param.set", json!({"name": "w", "expression": 60}));
        rig.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": "w", "b": 40, "c": 10}),
        );
        rig
    }

    fn body(&mut self, resolution: u32) -> Value {
        let v = self.ok(
            "sculpt.create",
            json!({"name": "skin", "frame": {"kind": "body"}, "resolution": resolution}),
        );
        self.ok("sculpt.layer_add", json!({"name": "dents"}));
        v
    }

    fn mesh(&mut self) -> Value {
        self.ok("sculpt.mesh", json!({"include_mesh": true}))
    }
}

fn volume(m: &Value) -> f64 {
    m["volume"].as_f64().unwrap()
}

#[test]
fn a_sculpt_is_made_on_a_body_and_its_volume_is_the_bodys() {
    let mut rig = Rig::plate();
    let made = rig.ok(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body", "body": "Solid1"}, "resolution": 12}),
    );
    assert_eq!(made["frame"]["shape"], "body");
    assert_eq!(made["frame"]["body"], "Solid1");
    assert!(made["triangles"].as_u64().unwrap() > 100);
    // the skin of a box lies on the box: exactly its volume
    let v = made["volume"].as_f64().unwrap();
    assert!((v - 60.0 * 40.0 * 10.0).abs() < 1e-6, "volume {v}");
    // the body can be named by its number as well
    let other = rig.ok(
        "sculpt.create",
        json!({"name": "again", "frame": {"kind": "body", "body": 0}, "resolution": 6}),
    );
    assert_eq!(other["frame"]["body"], "Solid1");
}

/// The change of volume a height field on the flat top (z = 10) makes: for every triangle of
/// the top face the area seen from above times the mean lift of its corners. Worked out here
/// from the points and triangles of the answer, not by the code under test.
fn top_lift_volume(m: &Value, top: f64) -> f64 {
    let pts: Vec<[f64; 3]> = serde_json::from_value(m["points"].clone()).unwrap();
    let tris: Vec<[usize; 3]> = serde_json::from_value(m["triangle_indices"].clone()).unwrap();
    let mut v = 0.0;
    for t in tris {
        let p = t.map(|i| pts[i]);
        // a triangle of the top face lies within the depth of the brush of the plane (the
        // vertical side triangles have no area seen from above, the bottom is far below)
        if p.iter().all(|q| q[2] >= top - 3.0) {
            let area = 0.5
                * ((p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                    - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]));
            v += area * ((p[0][2] + p[1][2] + p[2][2]) / 3.0 - top);
        }
    }
    v
}

#[test]
fn a_stroke_at_a_world_point_cuts_the_top_of_the_body_by_the_brush_volume() {
    let mut rig = Rig::plate();
    rig.body(24);
    let v0 = volume(&rig.mesh());
    let s = rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [30, 20, 10], "radius": 8, "depth": -2}),
    );
    assert_eq!(s["stroke"]["kind"], "draw");
    assert!(s["stroke"]["affected_anchors"].as_u64().unwrap() >= 6);
    let m = rig.mesh();
    let change = volume(&m) - v0;
    // exact for this skin: the lift of the corners times the area seen from above
    let exact = top_lift_volume(&m, 10.0);
    assert!((change - exact).abs() < 1e-6, "{change} against {exact}");
    // and near the continuum value: depth * pi R^2 / 3 for the (1 - t^2)^2 profile
    let ideal = -2.0 * std::f64::consts::PI * 64.0 / 3.0;
    assert!(
        (change - ideal).abs() < 0.08 * ideal.abs(),
        "{change} against {ideal}"
    );
    assert!(change < 0.0);
}

#[test]
fn the_skin_follows_the_body_when_its_parameter_changes() {
    let mut rig = Rig::plate();
    rig.body(24);
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [30, 20, 10], "radius": 8, "depth": 2}),
    );
    let m0 = rig.mesh();
    let bump0 = volume(&m0) - 24000.0;
    assert!(bump0 > 50.0);
    // the width goes from 60 to 90: no resize_frame, the part engine rebuilds
    rig.ok("param.set", json!({"name": "w", "expression": 90}));
    let m1 = rig.mesh();
    let bump1 = volume(&m1) - 36000.0;
    // the bump rides on the top face, now half as wide again: 1.5 times the volume
    assert!(
        (bump1 - 1.5 * bump0).abs() < 1e-6 * bump0.abs(),
        "{bump1} against {}",
        1.5 * bump0
    );
    let box_x = m1["bbox"]["max"][0].as_f64().unwrap();
    assert!((box_x - 90.0).abs() < 1e-9);
    // the refused resize
    let e = rig.err("sculpt.resize_frame", json!({"width": 50}));
    assert_eq!(e["code"], "not_for_a_body");
    // the heat map: the cells are 1.5 times as long along X
    let h = rig.ok("sculpt.heat", json!({"threshold": 1.2}));
    let max = h["summary"]["max_ratio"].as_f64().unwrap();
    assert!((max - 1.5).abs() < 1e-6, "{max}");
    assert!(h["summary"]["anchors_above"].as_u64().unwrap() > 10);
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-body-cmd-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn undo_and_redo_carry_a_sculpt_on_a_body() {
    let mut rig = Rig::plate();
    rig.ok(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body"}, "resolution": 10}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "dents"}));
    let m0 = rig.mesh();
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [30, 20, 10], "radius": 8, "depth": 2}),
    );
    let m1 = rig.mesh();
    assert!(volume(&m1) > volume(&m0) + 50.0);
    assert_eq!(rig.s.undo().unwrap(), "sculpt.stroke");
    assert_eq!(rig.mesh()["points"], m0["points"]);
    assert_eq!(rig.s.redo().unwrap(), "sculpt.stroke");
    assert_eq!(rig.mesh()["points"], m1["points"]);
    // undoing the creation removes the sculpt (and the next one is a new skin)
    for _ in 0..3 {
        rig.s.undo().unwrap();
    }
    assert_eq!(rig.ok("sculpt.list", json!({}))["count"], json!(0));
    for _ in 0..3 {
        rig.s.redo().unwrap();
    }
    assert_eq!(rig.mesh()["points"], m1["points"]);
}

#[test]
fn a_saved_sculpt_on_a_body_opens_again_and_follows_a_changed_parameter() {
    let dir = scratch("save");
    let mut rig = Rig::plate();
    rig.s.project_dir = Some(dir.clone());
    rig.body(14);
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [30, 20, 10], "radius": 8, "depth": 2,
               "brush": {"falloff": "linear"}}),
    );
    let before = rig.mesh();
    let list = rig.ok("sculpt.list", json!({}));
    rig.ok("document.save", json!({"path": "plate.sforge"}));

    let mut other = Rig::new();
    other.s.project_dir = Some(dir.clone());
    other.ok("document.open", json!({"path": "plate.sforge"}));
    assert_eq!(other.ok("sculpt.list", json!({})), list);
    let again = other.mesh();
    assert_eq!(again["points"], before["points"], "to the bit");
    assert_eq!(again["triangle_indices"], before["triangle_indices"]);
    // the file reopened can be rebuilt with another parameter: the skin follows
    let bump = volume(&again) - 24000.0;
    other.ok("param.set", json!({"name": "w", "expression": 120}));
    let wide = other.mesh();
    let bump_wide = volume(&wide) - 48000.0;
    assert!(
        (bump_wide - 2.0 * bump).abs() < 1e-6 * bump,
        "{bump_wide} against {}",
        2.0 * bump
    );
    // and it can be worked on
    other.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [60, 20, 10], "radius": 8, "depth": 1}),
    );
    // the document stores the sculpt as JSON that parses back to the same value
    let value = other.s.entry(None).unwrap().1.doc.extra["sculpt.json"].clone();
    let store: sf_sculpt::commands::store::Store = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(serde_json::to_value(&store).unwrap(), value);
    assert!(store.sculpts[0].sculpt.brep.is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A plate with a hole through it: the wall of the hole is a face that can vanish.
fn plate_with_hole() -> Rig {
    let mut rig = Rig::plate();
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 5, "b": 10, "origin": ["w / 2", 20, 0], "operation": "cut"}),
    );
    rig
}

#[test]
fn offsets_on_a_face_that_vanishes_become_loose_and_can_be_reattached() {
    let mut rig = plate_with_hole();
    rig.body(20);
    // a stroke on the wall of the hole, at (35, 20, 5)
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [35, 20, 5], "radius": 3, "depth": 1}),
    );
    let loose = rig.ok("sculpt.loose_list", json!({}));
    assert_eq!(loose["total"], json!(0));
    let with_hole = rig.mesh();
    // the hole feature is left out: its wall is gone
    let features = rig.ok("feature.get", json!({"feature": 2}));
    assert!(features.is_object(), "{features}");
    rig.ok("feature.suppress", json!({"feature": 2}));
    let loose = rig.ok("sculpt.loose_list", json!({}));
    let n = loose["total"].as_u64().unwrap();
    assert!(n >= 3, "{loose}");
    // loose offsets are not part of the shape
    let without = rig.mesh();
    assert_ne!(without["points"], with_hole["points"]);
    let listed = rig.ok("sculpt.list", json!({}));
    assert_eq!(listed["sculpts"][0]["layers"][0]["loose"], json!(n));
    // re-attaching moves them onto the nearest live points
    let r = rig.ok("sculpt.loose_reattach", json!({}));
    assert_eq!(r["reattached"]["still_loose"], json!(0));
    assert_eq!(rig.ok("sculpt.loose_list", json!({}))["total"], json!(0));
    // putting the feature back finds the wall again
    rig.ok(
        "feature.suppress",
        json!({"feature": 2, "suppressed": false}),
    );
    let back = rig.ok("sculpt.list", json!({}));
    assert_eq!(back["sculpts"][0]["layers"][0]["loose"], json!(0));
}

#[test]
fn a_body_skin_can_be_remeshed_and_keeps_its_bump() {
    let mut rig = Rig::plate();
    rig.body(10);
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [30, 20, 10], "radius": 10, "depth": 3}),
    );
    let before = rig.mesh();
    let bump = volume(&before) - 24000.0;
    let old_vertices = before["vertices"].as_u64().unwrap();
    let done = rig.ok("sculpt.remesh", json!({"resolution": 20}));
    assert_eq!(done["previous_resolution"], json!(10));
    assert_eq!(done["resolution"], json!(20));
    let after = rig.mesh();
    assert!(after["vertices"].as_u64().unwrap() > 2 * old_vertices);
    let bump2 = volume(&after) - 24000.0;
    assert!(
        (bump2 - bump).abs() < 0.12 * bump,
        "bump {bump2} against {bump}"
    );
    // the new skin follows a rebuild too
    rig.ok("param.set", json!({"name": "w", "expression": 90}));
    let wide = rig.mesh();
    assert!((wide["bbox"]["max"][0].as_f64().unwrap() - 90.0).abs() < 1e-9);
    // and undo gives the old skin back
    rig.s.undo().unwrap();
    rig.s.undo().unwrap();
    assert_eq!(rig.mesh()["points"], before["points"]);
}

#[test]
fn a_body_that_is_not_there_and_contradicting_arguments_are_refused() {
    let mut rig = Rig::plate();
    let e = rig.err(
        "sculpt.create",
        json!({"name": "s", "frame": {"kind": "body", "body": "Nope"}}),
    );
    assert_eq!(e["code"], "unknown_body");
    assert!(e["hint"].as_str().unwrap().contains("Solid1"));
    let e = rig.err(
        "sculpt.create",
        json!({"name": "s", "frame": {"kind": "body", "body": 4}}),
    );
    assert_eq!(e["code"], "unknown_body");
    let e = rig.err(
        "sculpt.create",
        json!({"name": "s", "shape": "box", "width": 1, "depth": 1, "height": 1,
               "frame": {"kind": "body"}}),
    );
    assert_eq!(e["code"], "invalid_input");
    let e = rig.err("sculpt.create", json!({"name": "s"}));
    assert_eq!(e["code"], "invalid_input");
    let e = rig.err(
        "sculpt.create",
        json!({"name": "s", "frame": {"kind": "body"}, "width": 3}),
    );
    assert_eq!(e["code"], "invalid_input");
    // nothing was made
    assert_eq!(rig.ok("sculpt.list", json!({}))["count"], json!(0));
}

#[test]
fn retarget_replays_the_strokes_on_the_rebuilt_body_and_rebake_keeps_the_stretched_shape() {
    // 60 -> 90 wide: the bump stretches along X (volume 1.5 times). A retarget replays the
    // 8 mm brush on the wide plate, which gives the volume of the original bump again; a rebake
    // makes the stretched bump the truth, and a retarget then leaves it alone.
    let mut stretched = Rig::plate();
    stretched.body(24);
    stretched.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [30, 20, 10], "radius": 8, "depth": 2}),
    );
    let bump = volume(&stretched.mesh()) - 24000.0;
    stretched.ok("param.set", json!({"name": "w", "expression": 90}));
    let wide_bump = volume(&stretched.mesh()) - 36000.0;
    assert!((wide_bump - 1.5 * bump).abs() < 1e-6 * bump);

    let mut replayed = Rig::plate();
    replayed.body(24);
    replayed.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [30, 20, 10], "radius": 8, "depth": 2}),
    );
    replayed.ok("param.set", json!({"name": "w", "expression": 90}));
    let done = replayed.ok("sculpt.retarget", json!({}));
    assert!(done["retargeted_anchors"].as_u64().unwrap() >= 6);
    let again = volume(&replayed.mesh()) - 36000.0;
    // the brush is 8 mm round again on a skin whose cells are longer: the same bump to within
    // the coarser sampling of the wider cells, and not the stretched 1.5 times
    assert!(
        (again - bump).abs() < 0.15 * bump && again < 1.2 * bump,
        "replayed {again}, original {bump}, stretched {wide_bump}"
    );
    // the heat map starts again from the wide plate
    let h = replayed.ok("sculpt.heat", json!({}));
    assert!((h["summary"]["max_ratio"].as_f64().unwrap() - 1.0).abs() < 1e-9);

    let mut baked = Rig::plate();
    baked.body(24);
    baked.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [30, 20, 10], "radius": 8, "depth": 2}),
    );
    baked.ok("param.set", json!({"name": "w", "expression": 90}));
    let r = baked.ok("sculpt.rebake", json!({}));
    assert!(r["rebaked_anchors"].as_u64().unwrap() >= 6);
    let before = baked.mesh();
    baked.ok("sculpt.retarget", json!({}));
    assert_eq!(baked.mesh()["points"], before["points"]);
}

#[test]
fn a_plate_made_wider_is_as_hot_as_the_stretch_over_the_whole_of_a_flat_face() {
    // F14.4a: the heat of a point used to be the worst *edge* at it, so on the irregular grid of a
    // body the points whose triangles had no edge along X came out colder and the map was striped.
    // The plate is 60 wide (parameter w), 40 deep and 10 thick: made 120 or 90 wide, every point
    // of the top and of the long side is w_new / 60 hot, to the corners.
    for (w, resolution) in [(120.0, 24u32), (90.0, 16)] {
        let mut rig = Rig::plate();
        rig.body(resolution);
        rig.ok("param.set", json!({"name": "w", "expression": w}));
        let stretch = w / 60.0;
        let h = rig.ok("sculpt.heat", json!({"threshold": 0.5, "limit": 1_000_000}));
        let (mut top, mut long_side) = (0, 0);
        let mut lowest_top = f64::MAX;
        let mut highest_top: f64 = 0.0;
        for a in h["above"].as_array().unwrap() {
            let p: Vec<f64> = a["position"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_f64().unwrap())
                .collect();
            let r = a["ratio"].as_f64().unwrap();
            if (p[2] - 10.0).abs() < 1e-9 {
                top += 1;
                lowest_top = lowest_top.min(r);
                highest_top = highest_top.max(r);
            } else if p[1].abs() < 1e-9 || (p[1] - 40.0).abs() < 1e-9 {
                long_side += 1;
                assert!(
                    (r - stretch).abs() < 1e-9,
                    "long side {p:?}: {r} against {stretch}"
                );
            }
        }
        assert!(
            top > 100 && long_side > 100,
            "{top} on the top, {long_side} on the long sides"
        );
        assert!(
            (lowest_top - stretch).abs() < 1e-9 && (highest_top - stretch).abs() < 1e-9,
            "the top is between {lowest_top} and {highest_top}, wanted {stretch} everywhere"
        );
    }
}

#[test]
fn resizing_the_frame_of_a_body_says_which_commands_change_it() {
    let mut rig = Rig::plate();
    rig.body(12);
    let steps = rig.s.history().0.len();
    let e = rig.err("sculpt.resize_frame", json!({"width": 50}));
    assert_eq!(e["code"], "not_for_a_body");
    let message = e["message"].as_str().unwrap();
    assert!(message.contains("follows the body"), "{message}");
    let hint = e["hint"].as_str().unwrap();
    assert!(
        hint.contains("param.set") && hint.contains("feature.update"),
        "{hint}"
    );
    // and the route it names works: the plate is 50 wide afterwards, as a sculpt on it shows
    rig.ok("param.set", json!({"name": "w", "expression": 50}));
    let m = rig.mesh();
    let x = m["bbox"]["max"][0].as_f64().unwrap();
    assert!((x - 50.0).abs() < 1e-9, "{x}");
    // the refusal was no step
    assert_eq!(rig.s.history().0.len(), steps + 1);
}

/// F14.5b: the saved skin includes the state of a remesh (the finer triangulation, the carried
/// layers), and reopening it follows a body made 20 % wider with the layer depth kept.
#[test]
fn a_remeshed_body_skin_survives_save_and_open_and_follows_a_wider_body() {
    let dir = scratch("remesh-save");
    let mut rig = Rig::plate();
    rig.s.project_dir = Some(dir.clone());
    rig.body(8);
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [30, 20, 10], "radius": 10, "depth": 3}),
    );
    rig.ok("sculpt.remesh", json!({"resolution": 16}));
    let before = rig.mesh();
    let list = rig.ok("sculpt.list", json!({}));
    rig.ok("document.save", json!({"path": "remeshed.sforge"}));

    let mut other = Rig::new();
    other.s.project_dir = Some(dir.clone());
    other.ok("document.open", json!({"path": "remeshed.sforge"}));
    assert_eq!(other.ok("sculpt.list", json!({})), list);
    let again = other.mesh();
    assert_eq!(again["points"], before["points"], "to the bit");
    assert_eq!(again["triangle_indices"], before["triangle_indices"]);
    assert_eq!(again["vertices"], before["vertices"]);
    // independent of the file: the skin is the plate (60 x 40 x 10 = 24000) plus a bump
    let bump = volume(&again) - 24000.0;
    assert!(bump > 100.0 && bump < 400.0, "{bump}");
    assert!((again["bbox"]["max"][0].as_f64().unwrap() - 60.0).abs() < 1e-9);
    // the finer grid is the saved one: a fresh resolution 8 skin would have far fewer points
    let coarse = Rig::plate().body(8);
    assert!(again["vertices"].as_u64().unwrap() > coarse["anchors"].as_u64().unwrap());
    // 20 % wider: x is 1.2 times for every point, the lift of the bump is kept (depth along z)
    let pts = before["points"].as_array().unwrap();
    other.ok("param.set", json!({"name": "w", "expression": 72}));
    let wide = other.mesh();
    // 72 x 40 x 10 plus the same bump, 1.2 times as wide
    let bump_wide = volume(&wide) - 28800.0;
    assert!(
        (bump_wide - 1.2 * bump).abs() < 1e-6 * bump,
        "{bump_wide} {bump}"
    );
    assert!((wide["bbox"]["max"][0].as_f64().unwrap() - 72.0).abs() < 1e-9);
    let wp = wide["points"].as_array().unwrap();
    assert_eq!(pts.len(), wp.len());
    for (b, w) in pts.iter().zip(wp) {
        let (b, w) = (b.as_array().unwrap(), w.as_array().unwrap());
        let f = |v: &Vec<Value>, k: usize| v[k].as_f64().unwrap();
        assert!((f(w, 0) - 1.2 * f(b, 0)).abs() < 1e-6, "{b:?} -> {w:?}");
        assert!((f(w, 1) - f(b, 1)).abs() < 1e-6 && (f(w, 2) - f(b, 2)).abs() < 1e-6);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
