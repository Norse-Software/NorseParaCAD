#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wave 7, agent 7.1 through the commands: several cameras with cuts, a smooth camera path,
//! component tracks (place, shown, opacity) drawn by `anim.render`, the key editing commands,
//! `anim.timeline`, undo, save and the refusals.

mod common;

use common::Rig;
use serde_json::{Value, json};

struct Picture {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

fn decode(path: &std::path::Path) -> Picture {
    let bytes = std::fs::read(path).unwrap();
    let dec = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = dec.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    buf.truncate(info.buffer_size());
    Picture {
        w: info.width,
        h: info.height,
        rgba: buf,
    }
}

impl Picture {
    /// The runs of columns that hold a pixel that is not see-through: (first, one past last).
    fn column_runs(&self) -> Vec<(u32, u32)> {
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for x in 0..self.w {
            let any = (0..self.h).any(|y| self.rgba[((y * self.w + x) * 4 + 3) as usize] > 127);
            match runs.last_mut() {
                Some(r) if any && r.1 == x => r.1 = x + 1,
                _ if any => runs.push((x, x + 1)),
                _ => {}
            }
        }
        runs
    }
}

const W: u32 = 320;
const H: u32 = 180;

fn options() -> Value {
    json!({"width": W, "height": H, "samples": 1, "background": "transparent",
           "ground": false, "shadows": false, "seed": 7})
}

/// Seen from the front (from -y), parallel, 180 mm tall in a 180 pixel picture: one pixel is
/// one millimetre, and the middle column (160) is x = `x`.
fn front_at(x: f64) -> Value {
    json!({"eye": [x, -300.0, 10.0], "target": [x, 0.0, 10.0], "up": [0.0, 0.0, 1.0],
           "ortho_height": 180.0})
}

/// Seen from the right side (from +x), parallel, 180 mm tall.
fn side() -> Value {
    json!({"eye": [300.0, 0.0, 10.0], "target": [0.0, 0.0, 10.0], "up": [0.0, 0.0, 1.0],
           "ortho_height": 180.0})
}

/// A box 60 x 20 x 20: long in x, short in y, so the front and the side look different.
fn long_box(rig: &mut Rig) {
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 20, "c": 20}),
    );
}

fn direct(rig: &mut Rig, view: Value, name: &str) -> Vec<u8> {
    let mut args = options();
    args["view"] = view;
    args["path"] = json!(name);
    rig.ok("view.render_realistic", args);
    std::fs::read(rig.dir.join(name)).unwrap()
}

#[test]
fn two_cameras_and_a_cut_take_each_frame_from_the_camera_the_cut_says() {
    let mut rig = Rig::new("cut");
    long_box(&mut rig);
    rig.ok("anim.create", json!({"name": "c", "fps": 1, "duration": 2}));
    rig.ok(
        "anim.key_set",
        json!({"target": {"kind": "camera"}, "time": 0, "value": front_at(30.0)}),
    );
    rig.ok(
        "anim.key_set",
        json!({"target": {"kind": "named_camera", "name": "Side"}, "time": 0, "value": side()}),
    );
    let cut = rig.ok("anim.cut_set", json!({"time": 1, "camera": "Side"}));
    assert_eq!(cut["cuts"], json!([{"time": 1.0, "camera": "Side"}]));
    let mut args = options();
    args["directory"] = json!("frames");
    let r = rig.ok("anim.render", args);
    let active: Vec<Value> = r["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["active_camera"].clone())
        .collect();
    assert_eq!(active, vec![json!(null), json!("Side"), json!("Side")]);
    // frame 1 is the front camera's picture, frames 2 and 3 the side camera's, byte for byte
    let front = direct(&mut rig, front_at(30.0), "front.png");
    let side_pic = direct(&mut rig, side(), "side.png");
    assert_ne!(front, side_pic);
    let frame = |rig: &Rig, n: u32| {
        std::fs::read(rig.dir.join(format!("frames/frame_{n:04}.png"))).unwrap()
    };
    assert_eq!(frame(&rig, 1), front);
    assert_eq!(frame(&rig, 2), side_pic);
    assert_eq!(frame(&rig, 3), side_pic);
    // the front shows the box 60 wide, the side 20 wide (one pixel a millimetre)
    let width = |p: &Picture| {
        let runs = p.column_runs();
        assert_eq!(runs.len(), 1, "{runs:?}");
        runs[0].1 - runs[0].0
    };
    assert!(width(&decode(&rig.dir.join("front.png"))).abs_diff(60) <= 1);
    assert!(width(&decode(&rig.dir.join("side.png"))).abs_diff(20) <= 1);
    // evaluate and apply say which camera is seen
    let e = rig.ok("anim.evaluate", json!({"time": 1.5}));
    assert_eq!(e["active_camera"], json!("Side"));
    assert_eq!(e["camera"]["eye"], json!([300.0, 0.0, 10.0]));
    let e = rig.ok("anim.evaluate", json!({"time": 0.5}));
    assert_eq!(e["active_camera"], json!(null));
    // a cut back to the main camera, a rename that the cuts follow, and the timeline
    rig.ok("anim.cut_set", json!({"time": 1.5}));
    rig.ok("anim.camera_rename", json!({"from": "Side", "to": "Crane"}));
    let tl = rig.ok("anim.timeline", json!({}));
    assert_eq!(
        tl["camera_spans"],
        json!([
            {"from": 0.0, "to": 1.0, "camera": null, "label": "Camera"},
            {"from": 1.0, "to": 1.5, "camera": "Crane", "label": "Camera: Crane"},
            {"from": 1.5, "to": 2.0, "camera": null, "label": "Camera"},
        ])
    );
    assert_eq!(tl["rows"][1]["label"], json!("Camera: Crane"));
    assert_eq!(tl["frames"], json!(3));
    // removing the camera removes its cut
    let gone = rig.ok(
        "anim.track_remove",
        json!({"target": {"kind": "named_camera", "name": "Crane"}}),
    );
    assert_eq!(gone["cuts_removed"], json!(1));
    // and undo brings both back
    rig.s.undo().unwrap();
    let a = rig.ok("anim.get", json!({}));
    assert_eq!(a["cameras"], json!(["Crane"]));
    assert_eq!(a["cuts"].as_array().unwrap().len(), 2);
}

#[test]
fn a_smooth_camera_path_frame_is_the_picture_of_the_hermite_camera() {
    let mut rig = Rig::new("smooth-cam");
    long_box(&mut rig);
    // keys at x = 0, 40, 120 at 0, 1, 2 s; half way through the first second the smooth eye is
    // at h10*1*40 + h01*40 + h11*1*60 with m0 = 40, m1 = (120 - 0)/2 = 60:
    // 0.125*40 + 0.5*40 - 0.125*60 = 17.5 (a straight line: 20)
    rig.ok("anim.create", json!({"name": "s", "fps": 2, "duration": 2}));
    for (t, x) in [(0.0, 0.0), (1.0, 40.0), (2.0, 120.0)] {
        rig.ok(
            "anim.key_set",
            json!({"target": {"kind": "camera"}, "time": t, "value": front_at(x)}),
        );
    }
    let straight = rig.ok("anim.evaluate", json!({"time": 0.5}));
    assert_eq!(straight["camera"]["eye"][0], json!(20.0));
    let set = rig.ok(
        "anim.track_set",
        json!({"target": {"kind": "camera"}, "smooth": true}),
    );
    assert_eq!(set["smooth"], json!(true));
    assert_eq!(set["constant_speed"], json!(false));
    let e = rig.ok("anim.evaluate", json!({"time": 0.5}));
    assert_eq!(e["camera"]["eye"], json!([17.5, -300.0, 10.0]));
    assert_eq!(e["camera"]["target"], json!([17.5, 0.0, 10.0]));
    let mut args = options();
    args["directory"] = json!("f");
    args["to_frame"] = json!(2);
    rig.ok("anim.render", args);
    let want = direct(&mut rig, front_at(17.5), "mid.png");
    assert_eq!(
        std::fs::read(rig.dir.join("f/frame_0002.png")).unwrap(),
        want
    );
    // the box moves 17.5 pixels to the left between frame 1 and frame 2
    let (a, b) = (
        decode(&rig.dir.join("f/frame_0001.png")).column_runs(),
        decode(&rig.dir.join("f/frame_0002.png")).column_runs(),
    );
    let shift = f64::from(a[0].0) - f64::from(b[0].0);
    assert!((shift - 17.5).abs() <= 1.0, "{a:?} {b:?}");
    // constant speed: 120 mm in 2 s, so 30 mm at 0.5 s
    rig.ok(
        "anim.track_set",
        json!({"target": {"kind": "camera"}, "smooth": false, "constant_speed": true}),
    );
    let e = rig.ok("anim.evaluate", json!({"time": 0.5}));
    let x = e["camera"]["eye"][0].as_f64().unwrap();
    assert!((x - 30.0).abs() < 1e-9, "{x}");
    // the options are kept in the file
    rig.ok("document.save", json!({"path": "opts.sforge"}));
    let want = rig.ok("anim.get", json!({}));
    let mut other = Rig::new("smooth-cam2");
    other.s.project_dir = Some(rig.dir.clone());
    other.ok("document.open", json!({"path": "opts.sforge"}));
    assert_eq!(other.ok("anim.get", json!({})), want);
    assert_eq!(
        want["tracks"][0]["options"],
        json!({"constant_speed": true})
    );
}

/// Two 20 mm cubes: `a` at x = -50 and `b` at x = 30, and an exploded view `v` (to read the
/// places back with `explode.positions`).
fn two_cubes(rig: &mut Rig) {
    for file in ["a", "b"] {
        rig.ok("part.new", json!({}));
        rig.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": 20, "b": 20, "c": 20}),
        );
        rig.ok("document.save", json!({"path": file}));
    }
    rig.ok("assembly.new", json!({}));
    rig.ok(
        "assembly.place",
        json!({"path": "a.sforge", "position": [-50, 0, 0]}),
    );
    rig.ok(
        "assembly.place",
        json!({"path": "b.sforge", "position": [30, 0, 0]}),
    );
    rig.ok("explode.new", json!({"name": "v"}));
    rig.ok(
        "explode.add_step",
        json!({"explosion": "v", "components": ["b:1"], "direction": "x", "distance": 100}),
    );
}

fn place_of(rig: &mut Rig, k: usize) -> Value {
    rig.ok("explode.positions", json!({"explosion": "v", "t": 0}))["components"][k]["position"]
        .clone()
}

fn component(rig: &mut Rig, name: &str) -> Value {
    let v = rig.ok("assembly.visibility", json!({}));
    v["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == json!(name))
        .unwrap()
        .clone()
}

#[test]
fn component_tracks_move_hide_and_fade_components_in_the_frames() {
    let mut rig = Rig::new("parts");
    two_cubes(&mut rig);
    rig.ok("anim.create", json!({"name": "p", "fps": 1, "duration": 2}));
    let place = json!({"kind": "component_place", "name": "b:1"});
    for (t, x) in [(0.0, 30.0), (2.0, 130.0)] {
        rig.ok(
            "anim.key_set",
            json!({"target": place, "time": t, "value": {"position": [x, 0, 0]}}),
        );
    }
    let shown = json!({"kind": "component_visible", "name": "a:1"});
    rig.ok(
        "anim.key_set",
        json!({"target": shown, "time": 0, "value": 1}),
    );
    rig.ok(
        "anim.key_set",
        json!({"target": shown, "time": 1, "value": 0}),
    );
    // frames at 0, 1 and 2 s: b at x = 30, 80, 130; a shown only in the first
    let mut args = options();
    args["view"] = front_at(40.0);
    args["directory"] = json!("parts");
    let r = rig.run("anim.render", args);
    assert_eq!(r["ok"], json!(true), "{r}");
    let pixel = |x: f64| 160.0 + (x - 40.0);
    for (n, bx, a_shown) in [(1, 30.0, true), (2, 80.0, false), (3, 130.0, false)] {
        let runs = decode(&rig.dir.join(format!("parts/frame_{n:04}.png"))).column_runs();
        assert_eq!(
            runs.len(),
            if a_shown { 2 } else { 1 },
            "frame {n}: {runs:?}"
        );
        if a_shown {
            assert!(
                (f64::from(runs[0].0) - pixel(-50.0)).abs() <= 1.0,
                "{runs:?}"
            );
        }
        let b = runs.last().unwrap();
        assert!(
            (f64::from(b.0) - pixel(bx)).abs() <= 1.0
                && (f64::from(b.1) - pixel(bx + 20.0)).abs() <= 1.0,
            "frame {n}: {runs:?} against b at {bx}"
        );
    }
    // the assembly is as it was after drawing
    assert_eq!(place_of(&mut rig, 1), json!([30.0, 0.0, 0.0]));
    assert_eq!(component(&mut rig, "a:1")["visible"], json!(true));
    // apply at 1.5 s: b at 105 and turned, a hidden, b faded; one undo step puts it all back
    rig.ok(
        "anim.key_set",
        json!({"target": place, "time": 2, "value": {"position": [130, 0, 0], "axis": [0, 0, 1], "angle_deg": 90}}),
    );
    rig.ok(
        "anim.key_set",
        json!({"target": {"kind": "component_opacity", "name": "b:1"}, "time": 0, "value": 0.4}),
    );
    let applied = rig.ok("anim.apply", json!({"time": 1.5}));
    let v = applied["values"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["target"] == place)
        .unwrap()["value"]
        .clone();
    // 3/4 of the way: x = 30 + 75, 67.5 degrees about z
    assert_eq!(v["position"], json!([105.0, 0.0, 0.0]));
    assert!(
        (v["angle_deg"].as_f64().unwrap() - 67.5).abs() < 1e-9,
        "{v}"
    );
    assert_eq!(place_of(&mut rig, 1), json!([105.0, 0.0, 0.0]));
    assert_eq!(component(&mut rig, "a:1")["visible"], json!(false));
    assert_eq!(component(&mut rig, "b:1")["opacity"], json!(0.4));
    rig.s.undo().unwrap();
    assert_eq!(place_of(&mut rig, 1), json!([30.0, 0.0, 0.0]));
    assert_eq!(component(&mut rig, "a:1")["visible"], json!(true));
    assert_eq!(component(&mut rig, "b:1")["opacity"], json!(1.0));
    // a component that is not there is named with the ones that are
    let (code, message) = rig.err(
        "anim.key_set",
        json!({"target": {"kind": "component_visible", "name": "zz"}, "time": 0, "value": 1}),
    );
    assert_eq!(code, "unknown_target");
    assert!(message.contains("zz"), "{message}");
    // half shown is refused
    let (code, _) = rig.err(
        "anim.key_set",
        json!({"target": shown, "time": 0, "value": 0.5}),
    );
    assert_eq!(code, "invalid_input");
}

#[test]
fn the_key_editing_commands_work_as_one_undo_step_and_refuse_in_plain_words() {
    let mut rig = Rig::new("edit");
    rig.cube(20.0);
    rig.ok(
        "anim.create",
        json!({"name": "e", "fps": 10, "duration": 4}),
    );
    let w = json!({"kind": "parameter", "name": "w"});
    for (t, v) in [(0.0, 10.0), (2.0, 30.0)] {
        rig.ok("anim.key_set", json!({"target": w, "time": t, "value": v}));
    }
    rig.ok(
        "anim.key_set",
        json!({"target": {"kind": "camera"}, "time": 1, "value": front_at(0.0)}),
    );
    // copy
    let c = rig.ok("anim.key_copy", json!({"target": w, "from": 0, "to": 3}));
    assert_eq!(c["keys_on_track"], json!(3));
    let (code, message) = rig.err("anim.key_copy", json!({"target": w, "from": 0, "to": 2}));
    assert_eq!(code, "invalid_input");
    assert!(message.contains("replace"), "{message}");
    let c = rig.ok(
        "anim.key_copy",
        json!({"target": {"kind": "camera"}, "from": 1, "to": 1,
               "to_target": {"kind": "named_camera", "name": "B"}}),
    );
    assert_eq!(c["target"], json!({"kind": "named_camera", "name": "B"}));
    // easing: half way from 10 to 30 with ease_in is 10 + 20 * 0.25
    rig.ok(
        "anim.key_easing",
        json!({"target": w, "time": 0, "easing": "ease_in"}),
    );
    let e = rig.ok("anim.evaluate", json!({"time": 1}));
    let wv = e["values"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["target"] == w)
        .unwrap()["value"]
        .as_f64()
        .unwrap();
    assert!((wv - 15.0).abs() < 1e-12, "{wv}");
    // shift two keys on two tracks, then undo it in one step
    let before = rig.ok("anim.get", json!({}));
    rig.ok(
        "anim.keys_shift",
        json!({"keys": [{"target": w, "time": 2}, {"target": {"kind": "camera"}, "time": 1}], "by": 0.5}),
    );
    let after = rig.ok("anim.get", json!({}));
    assert_eq!(after["tracks"][0]["keys"][1]["time"], json!(2.5));
    assert_eq!(after["tracks"][1]["keys"][0]["time"], json!(1.5));
    rig.s.undo().unwrap();
    assert_eq!(rig.ok("anim.get", json!({})), before);
    // landing on a key that is not moved: nothing changes
    let (code, message) = rig.err(
        "anim.keys_shift",
        json!({"keys": [{"target": w, "time": 2}], "by": 1}),
    );
    assert_eq!(code, "invalid_input");
    assert!(message.contains("not moved"), "{message}");
    let (_, message) = rig.err(
        "anim.keys_shift",
        json!({"keys": [{"target": w, "time": 3}], "by": 2}),
    );
    assert!(message.contains("outside"), "{message}");
    assert_eq!(rig.ok("anim.get", json!({})), before);
    // remove several: the camera track goes
    let r = rig.ok(
        "anim.keys_remove",
        json!({"keys": [{"target": {"kind": "camera"}, "time": 1}, {"target": w, "time": 3}]}),
    );
    assert_eq!(r["tracks_removed"], json!(1));
    // track options and cuts that are not allowed
    let (_, message) = rig.err(
        "anim.track_set",
        json!({"target": w, "constant_speed": true}),
    );
    assert!(message.contains("Constant speed"), "{message}");
    let (_, message) = rig.err("anim.cut_set", json!({"time": 1, "camera": "Nope"}));
    assert!(
        message.contains("Nope") && message.contains('B'),
        "{message}"
    );
    // a component in a part document
    let (_, message) = rig.err(
        "anim.key_set",
        json!({"target": {"kind": "component_place", "name": "b:1"}, "time": 0,
               "value": {"position": [0, 0, 0]}}),
    );
    assert!(message.contains("assembly"), "{message}");
    // the timeline lists what is left
    let tl = rig.ok("anim.timeline", json!({}));
    let labels: Vec<&str> = tl["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels, vec!["Camera: B", "Parameter: w"]);
    assert_eq!(tl["rows"][1]["keys"][0]["easing"], json!("ease_in"));
    assert_eq!(tl["rows"][1]["keys"][1]["frame"], json!(21));
}
