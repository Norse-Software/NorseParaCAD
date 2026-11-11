#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The animation commands as an agent gives them: keys, evaluation, playing through the
//! ordinary commands, undo, save and load, and the errors.

mod common;

use common::{Rig, near, w_track};
use serde_json::{Value, json};

fn key(rig: &mut Rig, target: Value, time: f64, value: Value, easing: &str) -> Value {
    rig.ok(
        "anim.key_set",
        json!({"target": target, "time": time, "value": value, "easing": easing}),
    )
}

fn value_of(v: &Value, i: usize) -> f64 {
    v["values"][i]["value"].as_f64().unwrap()
}

#[test]
fn create_list_get_and_delete() {
    let mut rig = Rig::new("crud");
    rig.cube(60.0);
    assert_eq!(rig.ok("anim.list", json!({}))["count"], json!(0));
    let made = rig.ok("anim.create", json!({"name": "intro"}));
    // defaults: 30 fps, 5 seconds, so 151 frames
    assert_eq!(made["fps"], json!(30));
    assert_eq!(made["duration"], json!(5.0));
    assert_eq!(made["frames"], json!(151));
    rig.ok(
        "anim.create",
        json!({"name": "outro", "fps": 24, "duration": 2}),
    );
    let l = rig.ok("anim.list", json!({}));
    assert_eq!(l["count"], json!(2));
    assert_eq!(l["animations"][1]["frames"], json!(49));
    // two animations: the name is needed
    let (code, msg) = rig.err("anim.get", json!({}));
    assert_eq!(code, "ambiguous_animation");
    assert!(msg.contains("more than one"), "{msg}");
    let g = rig.ok("anim.get", json!({"animation": "outro"}));
    assert_eq!(g["tracks"], json!([]));
    let (code, _) = rig.err("anim.get", json!({"animation": "nope"}));
    assert_eq!(code, "unknown_animation");
    rig.ok("anim.delete", json!({"animation": "intro"}));
    assert_eq!(rig.ok("anim.list", json!({}))["count"], json!(1));
    // the only one needs no name
    assert_eq!(rig.ok("anim.get", json!({}))["name"], json!("outro"));
    rig.ok("anim.delete", json!({}));
    let (code, _) = rig.err("anim.get", json!({}));
    assert_eq!(code, "no_animation");
    // with none left the document carries no member at all
    assert!(
        !rig.s
            .entry(None)
            .unwrap()
            .1
            .doc
            .extra
            .contains_key("animation.json")
    );
}

#[test]
fn invalid_input_is_refused_in_english() {
    let mut rig = Rig::new("errors");
    rig.cube(60.0);
    for (args, word) in [
        (json!({"name": "a", "fps": 0}), "fps"),
        (json!({"name": "a", "fps": 121}), "fps"),
        (json!({"name": "a", "duration": 0}), "duration"),
        (json!({"name": "a", "duration": -2}), "duration"),
        (json!({"name": "a", "duration": 4000}), "duration"),
        (json!({"name": " "}), "name"),
    ] {
        let (code, msg) = rig.err("anim.create", args.clone());
        assert_eq!(code, "invalid_input", "{args}");
        assert!(msg.contains(word), "{msg}");
    }
    assert_eq!(rig.ok("anim.list", json!({}))["count"], json!(0));
    rig.ok(
        "anim.create",
        json!({"name": "a", "fps": 10, "duration": 4}),
    );
    let (code, _) = rig.err("anim.create", json!({"name": "a"}));
    assert_eq!(code, "animation_exists");

    // unknown target
    let (code, msg) = rig.err(
        "anim.key_set",
        json!({"target": {"kind": "parameter", "name": "nope"}, "time": 1, "value": 3}),
    );
    assert_eq!(code, "unknown_target");
    assert!(msg.contains("no parameter called `nope`"), "{msg}");
    let (code, _) = rig.err(
        "anim.key_set",
        json!({"target": {"kind": "sculpt_layer_weight", "layer": "x"}, "time": 1, "value": 0.5}),
    );
    assert!(!code.is_empty());
    let (code, _) = rig.err(
        "anim.key_set",
        json!({"target": {"kind": "light"}, "time": 1, "value": 0.5}),
    );
    assert_eq!(code, "invalid_input");
    // a part has no joints
    let (code, _) = rig.err(
        "anim.key_set",
        json!({"target": {"kind": "joint", "name": "H"}, "time": 1, "value": 0.5}),
    );
    assert!(!code.is_empty());

    // times outside 0..duration
    for t in [-0.5, 4.5, 1e9] {
        let (code, msg) = rig.err(
            "anim.key_set",
            json!({"target": w_track(), "time": t, "value": 3}),
        );
        assert_eq!(code, "invalid_input");
        assert!(msg.contains("outside the animation"), "{msg}");
    }
    let v = rig.run(
        "anim.key_set",
        json!({"target": w_track(), "time": 5, "value": 3}),
    );
    assert!(
        v["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("anim.set_timing"),
        "{v}"
    );
    // lengthening makes room for it
    rig.ok("anim.set_timing", json!({"duration": 6}));
    key(&mut rig, w_track(), 5.0, json!(3), "linear");

    // values of the wrong kind
    for value in [
        json!("big"),
        json!({"eye": [0, 0, 1]}),
        json!(null),
        json!([1]),
    ] {
        let (code, _) = rig.err(
            "anim.key_set",
            json!({"target": w_track(), "time": 1, "value": value}),
        );
        assert_eq!(code, "invalid_input");
    }
    for (value, word) in [
        (json!(5), "camera"),
        (json!({"eye": [1, 1, 1], "target": [1, 1, 1]}), "same point"),
        (
            json!({"eye": [1, 0, 0], "target": [0, 0, 0], "up": [0, 0, 0]}),
            "zero",
        ),
        (
            json!({"eye": [0, 0, 5], "target": [0, 0, 0], "up": [0, 0, 1]}),
            "line of sight",
        ),
        (
            json!({"eye": [1, 0, 0], "target": [0, 0, 0], "fov_deg": 200}),
            "fov_deg",
        ),
        (
            json!({"eye": [1, 0, 0], "target": [0, 0, 0], "bogus": 1}),
            "bogus",
        ),
    ] {
        let (code, msg) = rig.err(
            "anim.key_set",
            json!({"target": {"kind": "camera"}, "time": 1, "value": value}),
        );
        assert_eq!(code, "invalid_input");
        assert!(msg.contains(word), "{word}: {msg}");
    }
    let (code, _) = rig.err(
        "anim.key_set",
        json!({"target": w_track(), "time": 1, "value": 3, "easing": "bounce"}),
    );
    assert_eq!(code, "invalid_input");

    // timing
    let (code, msg) = rig.err("anim.set_timing", json!({}));
    assert_eq!(code, "invalid_input");
    assert!(msg.contains("fps"), "{msg}");
    let (_, msg) = rig.err("anim.set_timing", json!({"fps": 0}));
    assert!(msg.contains("fps"), "{msg}");
    let (_, msg) = rig.err("anim.set_timing", json!({"duration": 4}));
    assert!(msg.contains("key sits at 5"), "{msg}");
    assert_eq!(rig.ok("anim.get", json!({}))["duration"], json!(6.0));

    // removing what is not there
    let (_, msg) = rig.err("anim.key_remove", json!({"target": w_track(), "time": 2}));
    assert!(msg.contains("no key at 2"), "{msg}");
    let (_, msg) = rig.err("anim.track_remove", json!({"target": {"kind": "camera"}}));
    assert!(msg.contains("no track"), "{msg}");
    // evaluating outside
    for t in [-1.0, 6.5] {
        let (code, _) = rig.err("anim.evaluate", json!({"time": t}));
        assert_eq!(code, "invalid_input");
        let (code, _) = rig.err("anim.apply", json!({"time": t}));
        assert_eq!(code, "invalid_input");
    }
}

#[test]
fn two_keys_at_one_time_become_one_and_a_damaged_file_is_refused() {
    let mut rig = Rig::new("same");
    rig.cube(60.0);
    rig.ok("anim.create", json!({"name": "a", "duration": 4}));
    let first = key(&mut rig, w_track(), 2.0, json!(70), "linear");
    assert_eq!(first["replaced"], json!(false));
    let second = key(&mut rig, w_track(), 2.0, json!(90), "step");
    assert_eq!(second["replaced"], json!(true));
    assert_eq!(second["keys_on_track"], json!(1));
    let g = rig.ok("anim.get", json!({}));
    assert_eq!(g["tracks"][0]["keys"].as_array().unwrap().len(), 1);
    assert_eq!(g["tracks"][0]["keys"][0]["value"], json!(90.0));
    assert_eq!(g["tracks"][0]["keys"][0]["easing"], json!("step"));

    // a hand-made file with two keys at one time is not read
    key(&mut rig, w_track(), 3.0, json!(80), "linear");
    {
        let d = rig.s.document_mut(None).unwrap();
        let m = d.extra.get_mut("animation.json").unwrap();
        m["animations"][0]["tracks"][0]["keys"][1]["time"] = json!(2.0);
    }
    let (code, msg) = rig.err("anim.list", json!({}));
    assert_eq!(code, "bad_animation_data");
    assert!(msg.contains("same time"), "{msg}");
    // and neither is a newer layout
    {
        let d = rig.s.document_mut(None).unwrap();
        let m = d.extra.get_mut("animation.json").unwrap();
        m["animations"][0]["tracks"][0]["keys"][1]["time"] = json!(3.0);
        m["version"] = json!(99);
    }
    let (code, msg) = rig.err("anim.list", json!({}));
    assert_eq!(code, "bad_animation_data");
    assert!(msg.contains("newer"), "{msg}");
}

#[test]
fn evaluate_has_no_side_effects_and_follows_the_keys() {
    let mut rig = Rig::new("evaluate");
    rig.cube(60.0);
    rig.ok("anim.create", json!({"name": "a", "fps": 4, "duration": 2}));
    key(&mut rig, w_track(), 0.0, json!(60), "ease_in");
    key(&mut rig, w_track(), 2.0, json!(120), "linear");
    let before = rig.s.entry(None).unwrap().1.doc.clone();
    let history = rig.s.history().0.len();
    // 60 + 60 * (t/2)^2
    for (t, want) in [
        (0.0, 60.0),
        (0.5, 63.75),
        (1.0, 75.0),
        (1.5, 93.75),
        (2.0, 120.0),
    ] {
        let v = rig.ok("anim.evaluate", json!({"time": t}));
        assert!(near(value_of(&v, 0), want), "{t}: {v}");
        assert_eq!(v["values"][0]["target"], w_track());
    }
    assert_eq!(rig.s.entry(None).unwrap().1.doc, before);
    assert_eq!(rig.s.history().0.len(), history);
    assert!(near(rig.param("w"), 60.0));
}

#[test]
fn a_parameter_track_changes_the_volume_frame_by_frame() {
    let mut rig = Rig::new("volume");
    rig.cube(60.0);
    rig.ok(
        "anim.create",
        json!({"name": "grow", "fps": 4, "duration": 2}),
    );
    key(&mut rig, w_track(), 0.0, json!(60), "ease_in");
    key(&mut rig, w_track(), 2.0, json!(120), "linear");
    let frames = rig.ok("anim.get", json!({}))["frames"].as_u64().unwrap();
    assert_eq!(frames, 9);
    for n in 0..frames {
        let t = n as f64 / 4.0;
        let u = t / 2.0;
        let w = 60.0 + 60.0 * u * u;
        let a = rig.ok("anim.apply", json!({"time": t}));
        assert!(near(value_of(&a, 0), w), "{t}: {a}");
        assert!(near(rig.param("w"), w), "parameter at {t}");
        let v = rig.volume();
        assert!(
            (v - w * w * w).abs() < 1e-6 * w * w * w,
            "frame {n}: volume {v}, want {}",
            w * w * w
        );
    }
}

#[test]
fn apply_is_one_undo_step_and_undo_and_redo_carry_the_keys() {
    let mut rig = Rig::new("undo");
    rig.cube(60.0);
    rig.ok("anim.create", json!({"name": "a", "duration": 2}));
    key(&mut rig, w_track(), 0.0, json!(60), "linear");
    key(&mut rig, w_track(), 2.0, json!(100), "linear");
    rig.ok("anim.apply", json!({"time": 1}));
    assert!(near(rig.param("w"), 80.0));
    // one step puts the parameter and the rebuilt part back
    rig.s.undo().unwrap();
    assert!(near(rig.param("w"), 60.0));
    assert!(near(rig.volume(), 216000.0));
    rig.s.redo().unwrap();
    assert!(near(rig.param("w"), 80.0));
    assert!(near(rig.volume(), 512000.0));
    // undoing a key removes it, redoing brings it back
    rig.s.undo().unwrap();
    rig.s.undo().unwrap();
    assert_eq!(
        rig.ok("anim.get", json!({}))["tracks"][0]["keys"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    rig.s.redo().unwrap();
    assert_eq!(
        rig.ok("anim.get", json!({}))["tracks"][0]["keys"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // a failing apply (the parameter is gone) changes nothing
    rig.ok("param.remove", json!({"name": "w", "force": true}));
    let (code, _) = rig.err("anim.apply", json!({"time": 1}));
    assert_eq!(code, "unknown_target");
}

#[test]
fn a_saved_project_keeps_the_animation_and_an_old_file_opens_with_none() {
    let mut rig = Rig::new("save");
    rig.cube(60.0);
    rig.ok("document.save", json!({"path": "old.sforge"}));
    rig.ok(
        "anim.create",
        json!({"name": "a", "fps": 12, "duration": 3}),
    );
    key(&mut rig, w_track(), 0.0, json!(60.5), "ease_in_out");
    key(&mut rig, w_track(), 3.0, json!(0.1 + 0.2), "step");
    key(
        &mut rig,
        json!({"kind": "camera"}),
        1.0,
        json!({"eye": [100, 20, 30], "target": [30, 30, 30], "up": [0, 0, 2], "ortho_height": 77.7}),
        "linear",
    );
    let want = rig.ok("anim.get", json!({}));
    rig.ok("document.save", json!({"path": "new.sforge"}));

    let mut other = Rig::new("save2");
    other.s.project_dir = Some(rig.dir.clone());
    other.ok("document.open", json!({"path": "new.sforge"}));
    // to the bit, including the awkward 0.30000000000000004 and the normalised up
    assert_eq!(other.ok("anim.get", json!({})), want);
    assert_eq!(
        want["tracks"][1]["keys"][0]["value"]["up"],
        json!([0.0, 0.0, 1.0])
    );
    // and it plays the same
    let a = other.ok("anim.evaluate", json!({"time": 1.5}));
    let b = rig.ok("anim.evaluate", json!({"time": 1.5}));
    assert_eq!(a, b);
    // the file from before animations opens unchanged
    other.ok("document.open", json!({"path": "old.sforge"}));
    assert_eq!(other.ok("anim.list", json!({}))["count"], json!(0));
}

#[test]
fn the_camera_is_returned_not_applied_and_up_is_a_unit_vector_all_along() {
    let mut rig = Rig::new("camera");
    rig.cube(60.0);
    rig.ok(
        "anim.create",
        json!({"name": "a", "fps": 10, "duration": 1}),
    );
    let cam = json!({"kind": "camera"});
    key(
        &mut rig,
        cam.clone(),
        0.0,
        json!({"eye": [100, 0, 0], "target": [0, 0, 0], "up": [0, 0, 1], "fov_deg": 30}),
        "linear",
    );
    key(
        &mut rig,
        cam,
        1.0,
        json!({"eye": [0, 100, 0], "target": [10, 0, 0], "up": [1, 0, 3], "fov_deg": 50}),
        "linear",
    );
    for k in 0..=10 {
        let t = f64::from(k) / 10.0;
        let a = rig.ok("anim.apply", json!({"time": t}));
        let c = &a["camera"];
        assert!(
            near(c["eye"][0].as_f64().unwrap(), 100.0 * (1.0 - t)),
            "{c}"
        );
        assert!(near(c["eye"][1].as_f64().unwrap(), 100.0 * t), "{c}");
        assert!(near(c["target"][0].as_f64().unwrap(), 10.0 * t), "{c}");
        assert!(near(c["fov_deg"].as_f64().unwrap(), 30.0 + 20.0 * t), "{c}");
        let u: Vec<f64> = (0..3).map(|i| c["up"][i].as_f64().unwrap()).collect();
        assert!(
            near((u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt(), 1.0),
            "{u:?}"
        );
        // up is the mean of the two unit ups, made a unit vector again
        let s10 = 10.0_f64.sqrt();
        let m = [t / s10, 0.0, (1.0 - t) + t * 3.0 / s10];
        let ml = (m[0] * m[0] + m[2] * m[2]).sqrt();
        assert!(
            near(u[0], m[0] / ml) && near(u[1], 0.0) && near(u[2], m[2] / ml),
            "{u:?}"
        );
        // the evaluation hands out the same camera
        let e = rig.ok("anim.evaluate", json!({"time": t}));
        assert_eq!(&e["camera"], c);
    }
    // only a camera: nothing in the document changed, so there is no undo step for it
    assert!(!rig.s.history().0.last().unwrap().starts_with("anim.apply"));
}

#[test]
fn track_and_key_removal() {
    let mut rig = Rig::new("remove");
    rig.cube(60.0);
    rig.ok("anim.create", json!({"name": "a", "duration": 4}));
    key(&mut rig, w_track(), 1.0, json!(1), "linear");
    key(&mut rig, w_track(), 2.0, json!(2), "linear");
    let r = rig.ok("anim.key_remove", json!({"target": w_track(), "time": 1.0}));
    assert_eq!(r["keys_on_track"], json!(1));
    rig.ok("anim.key_remove", json!({"target": w_track(), "time": 2.0}));
    assert_eq!(rig.ok("anim.get", json!({}))["tracks"], json!([]));
    key(&mut rig, w_track(), 1.0, json!(1), "linear");
    let r = rig.ok("anim.track_remove", json!({"target": w_track()}));
    assert_eq!(r["tracks"], json!(0));
    assert_eq!(
        rig.ok("anim.list", json!({}))["animations"][0]["keys"],
        json!(0)
    );
}

#[test]
fn a_sculpt_layer_weight_track_sets_the_weight() {
    let mut rig = Rig::new("sculpt");
    rig.cube(40.0);
    rig.ok(
        "sculpt.create",
        json!({"name": "s", "shape": "box", "width": 40, "depth": 40, "height": 40, "resolution": 12}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "dent", "weight": 1.0}));
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "dent", "centre": [0.5, 0.5, 1], "radius": 6, "depth": -2}),
    );
    rig.ok("anim.create", json!({"name": "a", "fps": 2, "duration": 2}));
    let t = json!({"kind": "sculpt_layer_weight", "sculpt": "s", "layer": "dent"});
    key(&mut rig, t.clone(), 0.0, json!(0.0), "linear");
    key(&mut rig, t.clone(), 2.0, json!(1.0), "linear");
    let (code, _) = rig.err(
        "anim.key_set",
        json!({"target": {"kind": "sculpt_layer_weight", "sculpt": "s", "layer": "nope"}, "time": 1, "value": 1}),
    );
    assert_eq!(code, "unknown_target");
    let (code, _) = rig.err(
        "anim.key_set",
        json!({"target": {"kind": "sculpt_layer_weight", "sculpt": "zz", "layer": "dent"}, "time": 1, "value": 1}),
    );
    assert_eq!(code, "unknown_target");
    let weight = |rig: &mut Rig| {
        let l = rig.ok("sculpt.list", json!({}));
        (
            l["sculpts"][0]["layers"][0]["weight"].as_f64().unwrap(),
            l["sculpts"][0]["volume"].as_f64().unwrap(),
        )
    };
    let mut volumes = Vec::new();
    for time in [0.0, 0.5, 1.0, 1.5, 2.0] {
        rig.ok("anim.apply", json!({"time": time}));
        let (w, v) = weight(&mut rig);
        assert!(near(w, time / 2.0), "weight {w} at {time}");
        volumes.push(v);
    }
    // a dent of depth 2 on a flat face: the volume taken out grows in step with the weight
    let full = volumes[0] - volumes[4];
    assert!(full > 1.0, "{volumes:?}");
    for (k, v) in volumes.iter().enumerate() {
        let want = volumes[0] - full * (k as f64) / 4.0;
        assert!((v - want).abs() < 1e-6 * volumes[0], "{k}: {v} vs {want}");
    }
}

#[test]
fn a_joint_track_drives_the_joint_and_an_exploded_view_track_returns_positions() {
    let mut rig = Rig::new("joint");
    let mk = |rig: &mut Rig, file: &str, prim: Value, more: Option<Value>| {
        rig.ok("part.new", json!({}));
        rig.ok("feature.add_primitive", prim);
        if let Some(m) = more {
            rig.ok("feature.add_primitive", m);
        }
        rig.ok("document.save", json!({"path": file}));
    };
    mk(
        &mut rig,
        "pin",
        json!({"kind": "cylinder", "a": 4, "b": 40}),
        None,
    );
    mk(
        &mut rig,
        "lever",
        json!({"a": 60, "b": 10, "c": 5}),
        Some(
            json!({"kind": "cylinder", "a": 4, "b": 15, "operation": "cut", "origin": [5, 5, -5]}),
        ),
    );
    rig.ok("assembly.new", json!({}));
    rig.ok(
        "assembly.place",
        json!({"path": "pin.sforge", "position": [0, 0, 0]}),
    );
    rig.ok(
        "assembly.place",
        json!({"path": "lever.sforge", "position": [-3, 2, 10]}),
    );
    let cyl = json!({"where": {"type": "cylinder"}});
    rig.ok(
        "assembly.joint",
        json!({"kind": "revolute", "name": "Hinge",
               "a": {"occurrence": "pin:1", "face": cyl}, "b": {"occurrence": "lever:1", "face": cyl}}),
    );
    rig.ok("explode.new", json!({"name": "View1"}));
    rig.ok("explode.auto", json!({"explosion": "View1"}));

    rig.ok(
        "anim.create",
        json!({"name": "swing", "fps": 4, "duration": 2}),
    );
    let hinge = json!({"kind": "joint", "name": "Hinge"});
    key(&mut rig, hinge.clone(), 0.0, json!(0), "ease_out");
    key(&mut rig, hinge.clone(), 2.0, json!(90), "linear");
    let (code, _) = rig.err(
        "anim.key_set",
        json!({"target": {"kind": "joint", "name": "Nope"}, "time": 1, "value": 5}),
    );
    assert_eq!(code, "unknown_target");
    let view = json!({"kind": "explode", "name": "View1"});
    key(&mut rig, view.clone(), 0.0, json!(0), "linear");
    key(&mut rig, view.clone(), 2.0, json!(1), "linear");
    let (code, _) = rig.err(
        "anim.key_set",
        json!({"target": {"kind": "explode", "name": "Nope"}, "time": 1, "value": 0.5}),
    );
    assert_eq!(code, "unknown_target");
    let (_, msg) = rig.err(
        "anim.key_set",
        json!({"target": view, "time": 1, "value": 1.5}),
    );
    assert!(msg.contains("between 0 and 1"), "{msg}");

    for time in [0.0, 0.5, 1.0, 1.5, 2.0] {
        let u: f64 = time / 2.0;
        let angle = 90.0 * (1.0 - (1.0 - u) * (1.0 - u));
        let a = rig.ok("anim.apply", json!({"time": time}));
        assert!(near(value_of(&a, 0), angle), "{a}");
        let joints = rig.ok("assembly.joints", json!({}));
        let now = joints["joints"][0]["value"].as_f64().unwrap();
        assert!(
            (now - angle).abs() < 1e-6,
            "joint at {time}: {now} vs {angle}"
        );
        // the far end of the lever's centre line: 50 mm from the pin, turned by the angle
        let info = rig.ok("assembly.info", json!({}));
        let lever = info["occurrences"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["name"] == "lever:1")
            .unwrap();
        let rad = angle.to_radians();
        let (lo, hi) = (
            [0, 1].map(|k| lever["bbox"]["min"][k].as_f64().unwrap()),
            [0, 1].map(|k| lever["bbox"]["max"][k].as_f64().unwrap()),
        );
        // the lever is 60 x 10 with the pin at (5, 5) of it; its box turned about the pin
        let corners = [(-5.0, -5.0), (55.0, -5.0), (55.0, 5.0), (-5.0, 5.0)];
        let turned: Vec<(f64, f64)> = corners
            .iter()
            .map(|(x, y)| (x * rad.cos() - y * rad.sin(), x * rad.sin() + y * rad.cos()))
            .collect();
        let want_lo = [
            turned.iter().map(|p| p.0).fold(f64::MAX, f64::min),
            turned.iter().map(|p| p.1).fold(f64::MAX, f64::min),
        ];
        let want_hi = [
            turned.iter().map(|p| p.0).fold(f64::MIN, f64::max),
            turned.iter().map(|p| p.1).fold(f64::MIN, f64::max),
        ];
        for k in 0..2 {
            assert!(
                (lo[k] - want_lo[k]).abs() < 1e-3,
                "{time}: {lo:?} vs {want_lo:?}"
            );
            assert!(
                (hi[k] - want_hi[k]).abs() < 1e-3,
                "{time}: {hi:?} vs {want_hi:?}"
            );
        }
        // the exploded view comes back, not applied
        assert_eq!(a["explode"][0]["explosion"], json!("View1"));
        assert!(near(a["explode"][0]["t"].as_f64().unwrap(), u), "{a}");
        assert!(a["explode"][0]["positions"]["components"].is_array());
    }

    // drawing it: the joint turns in the pictures, the exploded view is drawn too, and the
    // assembly, and the assembly is back where it was
    let before = rig.ok("assembly.joints", json!({}))["joints"][0]["value"].clone();
    let v = rig.run(
        "anim.render",
        json!({"directory": "asm", "width": 32, "height": 18, "samples": 1, "preview": true}),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
    assert_eq!(v["result"]["files"].as_array().unwrap().len(), 2);
    // (the exploded view is drawn now: there is no warning that it is not)
    assert!(
        v["warnings"].as_array().is_none_or(|w| w.is_empty()),
        "{}",
        v["warnings"]
    );
    assert_eq!(
        rig.ok("assembly.joints", json!({}))["joints"][0]["value"],
        before
    );
}

fn keys_of(rig: &mut Rig) -> Vec<(f64, f64, String)> {
    rig.ok("anim.get", json!({}))["tracks"][0]["keys"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| {
            (
                k["time"].as_f64().unwrap(),
                k["value"].as_f64().unwrap(),
                k["easing"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn a_key_is_moved_keeping_value_and_easing_in_one_undo_step() {
    let mut rig = Rig::new("keymove");
    rig.cube(60.0);
    rig.ok(
        "anim.create",
        json!({"name": "a", "fps": 10, "duration": 2}),
    );
    key(&mut rig, w_track(), 0.0, json!(60), "linear");
    key(&mut rig, w_track(), 0.5, json!(70), "ease_in");
    key(&mut rig, w_track(), 2.0, json!(100), "step");
    let before = keys_of(&mut rig);
    rig.ok(
        "anim.key_move",
        json!({"target": w_track(), "from": 0.5, "to": 1.2}),
    );
    assert_eq!(
        keys_of(&mut rig),
        vec![
            (0.0, 60.0, "linear".to_owned()),
            (1.2, 70.0, "ease_in".to_owned()),
            (2.0, 100.0, "step".to_owned())
        ]
    );
    // one undo step takes it back, one redo moves it again
    rig.s.undo().unwrap();
    assert_eq!(keys_of(&mut rig), before);
    rig.s.redo().unwrap();
    assert_eq!(keys_of(&mut rig)[1].0, 1.2);
    // a key may pass its neighbour: the keys stay in order
    rig.ok(
        "anim.key_move",
        json!({"target": w_track(), "from": 1.2, "to": 1.9}),
    );
    rig.ok(
        "anim.key_move",
        json!({"target": w_track(), "from": 0.0, "to": 1.95}),
    );
    let k = keys_of(&mut rig);
    assert_eq!(
        k.iter().map(|x| x.0).collect::<Vec<_>>(),
        vec![1.9, 1.95, 2.0]
    );
    assert_eq!(k[1].1, 60.0);
    // moving to where it already is changes nothing
    rig.ok(
        "anim.key_move",
        json!({"target": w_track(), "from": 1.9, "to": 1.9}),
    );
}

#[test]
fn a_key_move_that_cannot_be_done_is_refused_and_changes_nothing() {
    let mut rig = Rig::new("keymove-err");
    rig.cube(60.0);
    rig.ok("anim.create", json!({"name": "a", "duration": 2}));
    key(&mut rig, w_track(), 0.0, json!(60), "linear");
    key(&mut rig, w_track(), 1.0, json!(70), "linear");
    let before = keys_of(&mut rig);
    for (from, to, word) in [
        (0.0, 1.0, "already has a key"),
        (0.0, 2.5, "outside"),
        (0.0, -0.1, "outside"),
        (0.4, 1.5, "no key at"),
    ] {
        let (code, msg) = rig.err(
            "anim.key_move",
            json!({"target": w_track(), "from": from, "to": to}),
        );
        assert_eq!(code, "invalid_input", "{msg}");
        assert!(msg.contains(word), "{msg}");
        assert_eq!(keys_of(&mut rig), before);
    }
    let (_, msg) = rig.err(
        "anim.key_move",
        json!({"target": {"kind": "joint", "name": "x"}, "from": 0, "to": 1}),
    );
    assert!(msg.contains("no track"), "{msg}");
    let (_, _) = rig.err(
        "anim.key_move",
        json!({"target": w_track(), "from": 0, "to": 1, "extra": 1}),
    );
}

#[test]
fn a_camera_key_can_orbit_and_the_path_is_kept_evaluated_and_checked() {
    let mut rig = Rig::new("orbit");
    rig.cube(60.0);
    rig.ok("anim.create", json!({"name": "spin", "duration": 2}));
    let cam = |eye: [f64; 3], path: Option<&str>| {
        let mut v = json!({"eye": eye, "target": [0, 0, 0], "up": [0, 0, 1], "fov_deg": 35});
        if let Some(p) = path {
            v["path"] = json!(p);
        }
        v
    };
    key(
        &mut rig,
        json!({"kind": "camera"}),
        0.0,
        cam([100.0, 0.0, 0.0], Some("orbit")),
        "linear",
    );
    key(
        &mut rig,
        json!({"kind": "camera"}),
        2.0,
        cam([0.0, 100.0, 0.0], None),
        "linear",
    );
    let g = rig.ok("anim.get", json!({}));
    let keys = &g["tracks"][0]["keys"];
    assert_eq!(keys[0]["value"]["path"], json!("orbit"));
    assert!(
        keys[1]["value"].get("path").is_none(),
        "straight is not written"
    );
    let e = rig.ok("anim.evaluate", json!({"time": 1.0}));
    let eye = &e["values"][0]["value"]["eye"];
    let h = 100.0 * 45.0_f64.to_radians().cos();
    assert!(
        near(eye[0].as_f64().unwrap(), h) && near(eye[1].as_f64().unwrap(), h),
        "{eye}"
    );
    // a path that is not one is refused
    let (code, _) = rig.err(
        "anim.key_set",
        json!({"target": {"kind": "camera"}, "time": 1.0, "value": cam([1.0, 2.0, 3.0], Some("spiral"))}),
    );
    assert_eq!(code, "invalid_input");
}
