#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `anim.render`: frames traced into a folder, the camera of the track, the document left as it
//! was, and the picture of the first frame equal to a direct render of the same camera.

mod common;

use common::{Rig, w_track};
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
    /// The box of the pixels that are not see-through: (left, top, right, bottom), edges excluded
    /// at the right and bottom.
    fn bbox(&self) -> (u32, u32, u32, u32) {
        let (mut l, mut t, mut r, mut b) = (self.w, self.h, 0, 0);
        for y in 0..self.h {
            for x in 0..self.w {
                if self.rgba[((y * self.w + x) * 4 + 3) as usize] > 127 {
                    l = l.min(x);
                    r = r.max(x + 1);
                    t = t.min(y);
                    b = b.max(y + 1);
                }
            }
        }
        (l, t, r, b)
    }
}

const W: u32 = 320;
const H: u32 = 180;
const OPTIONS: fn() -> Value = || {
    json!({"width": W, "height": H, "samples": 1, "background": "transparent",
           "ground": false, "shadows": false, "seed": 7})
};

/// The camera at `deg` degrees round a vertical line through (0, 0): level, 100 mm away,
/// looking at (0, 0, 10), parallel, 80 mm tall.
fn orbit(deg: f64) -> Value {
    let a = deg.to_radians();
    json!({"eye": [100.0 * a.cos(), 100.0 * a.sin(), 10.0], "target": [0, 0, 10],
           "up": [0, 0, 1], "ortho_height": 80})
}

fn box_part(rig: &mut Rig) {
    rig.ok("part.new", json!({}));
    rig.ok("param.set", json!({"name": "w", "expression": 40}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": "w", "b": "w", "c": 20}),
    );
}

#[test]
fn five_frames_of_an_orbit_give_five_files_that_move_as_the_camera_says() {
    let mut rig = Rig::new("orbit");
    box_part(&mut rig);
    // 1 frame a second for 4 seconds: five frames, at 0, 1, 2, 3 and 4 s, a key on each
    rig.ok(
        "anim.create",
        json!({"name": "orbit", "fps": 1, "duration": 4}),
    );
    let angles = [0.0, 30.0, 60.0, 90.0, 120.0];
    for (k, a) in angles.iter().enumerate() {
        rig.ok(
            "anim.key_set",
            json!({"target": {"kind": "camera"}, "time": k, "value": orbit(*a)}),
        );
    }
    let undo_depth = rig.s.history().0.len();
    let before = rig.s.entry(None).unwrap().1.doc.clone();
    let mut args = OPTIONS();
    args["directory"] = json!("frames");
    let r = rig.ok("anim.render", args.clone());
    let files = r["files"].as_array().unwrap();
    assert_eq!(files.len(), 5, "{r}");
    for (k, f) in files.iter().enumerate() {
        let want = rig
            .dir
            .join("frames")
            .join(format!("frame_{:04}.png", k + 1));
        assert_eq!(std::path::Path::new(f.as_str().unwrap()), want);
        assert!(want.exists());
    }
    assert!(r["seconds"].as_f64().unwrap() >= 0.0);
    assert_eq!(r["frame_count"], json!(5));
    assert_eq!(r["frames"][2]["time"], json!(2.0));
    // rendering leaves the document and its undo steps as they were
    assert_eq!(rig.s.entry(None).unwrap().1.doc, before);
    assert_eq!(rig.s.history().0.len(), undo_depth);

    // The box covers (0..40, 0..40) in x and y. The camera looks at (0, 0, 10) from the
    // direction (cos a, sin a); its right-hand side is (-sin a, cos a, 0). A parallel view 80 mm
    // tall in 180 pixels is 2.25 pixels a millimetre, and a box is as wide on the picture as
    // the projections of its corners say, round the projection of its centre (20, 20).
    let scale = f64::from(H) / 80.0;
    let mut centres = Vec::new();
    for (k, deg) in angles.iter().enumerate() {
        let p = decode(
            &rig.dir
                .join("frames")
                .join(format!("frame_{:04}.png", k + 1)),
        );
        assert_eq!((p.w, p.h), (W, H));
        let a = deg.to_radians();
        let across = |x: f64, y: f64| x * -a.sin() + y * a.cos();
        let xs: Vec<f64> = [(0.0, 0.0), (40.0, 0.0), (0.0, 40.0), (40.0, 40.0)]
            .iter()
            .map(|(x, y)| across(*x, *y))
            .collect();
        let want_l = f64::from(W) / 2.0 + scale * xs.iter().cloned().fold(f64::MAX, f64::min);
        let want_r = f64::from(W) / 2.0 + scale * xs.iter().cloned().fold(f64::MIN, f64::max);
        let (l, t, r, b) = p.bbox();
        assert!(
            (f64::from(l) - want_l).abs() <= 2.0,
            "frame {k}: left {l} vs {want_l}"
        );
        assert!(
            (f64::from(r) - want_r).abs() <= 2.0,
            "frame {k}: right {r} vs {want_r}"
        );
        // the box is 20 mm tall, level with the target's height 10: 10 mm above and below
        assert!(
            (f64::from(t) - (90.0 - 10.0 * scale)).abs() <= 2.0,
            "top {t}"
        );
        assert!(
            (f64::from(b) - (90.0 + 10.0 * scale)).abs() <= 2.0,
            "bottom {b}"
        );
        centres.push(f64::from(l + r) / 2.0);
    }
    // 20 * (cos a - sin a) mm to the right of the middle of the picture
    for (c, deg) in centres.iter().zip(angles) {
        let a = deg.to_radians();
        let want = f64::from(W) / 2.0 + scale * 20.0 * (a.cos() - a.sin());
        assert!((c - want).abs() <= 2.0, "{deg}: centre {c} vs {want}");
    }
    // the frames differ from each other
    let bytes: Vec<Vec<u8>> = (1..=5)
        .map(|k| std::fs::read(rig.dir.join(format!("frames/frame_{k:04}.png"))).unwrap())
        .collect();
    for i in 0..5 {
        for j in i + 1..5 {
            assert_ne!(bytes[i], bytes[j], "frames {i} and {j} are the same");
        }
    }

    // the first frame is what a direct render from the same camera gives, byte for byte
    let mut direct = OPTIONS();
    direct["view"] = orbit(0.0);
    direct["path"] = json!("direct.png");
    rig.ok("view.render_realistic", direct);
    assert_eq!(bytes[0], std::fs::read(rig.dir.join("direct.png")).unwrap());

    // files are not replaced unless asked
    let (code, msg) = rig.err("anim.render", args.clone());
    assert_eq!(code, "file_exists");
    assert!(msg.contains("frame_0001.png"), "{msg}");
    args["overwrite"] = json!(true);
    let again = rig.ok("anim.render", args);
    assert_eq!(again["files"], r["files"]);
    assert_eq!(
        bytes[3],
        std::fs::read(rig.dir.join("frames/frame_0004.png")).unwrap()
    );
}

#[test]
fn preview_and_ranges_choose_the_frames_and_keep_their_numbers() {
    let mut rig = Rig::new("range");
    box_part(&mut rig);
    // 11 frames: 0, 0.5, ... 5 s at 2 fps
    rig.ok("anim.create", json!({"name": "a", "fps": 2, "duration": 5}));
    rig.ok(
        "anim.key_set",
        json!({"target": {"kind": "camera"}, "time": 0, "value": orbit(0.0)}),
    );
    rig.ok(
        "anim.key_set",
        json!({"target": {"kind": "camera"}, "time": 5, "value": orbit(90.0)}),
    );
    let small = |dir: &str| {
        json!({"directory": dir, "width": 32, "height": 18, "samples": 1, "ground": false,
               "shadows": false})
    };
    let mut a = small("pre");
    a["preview"] = json!(true);
    let r = rig.ok("anim.render", a);
    let names: Vec<String> = r["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap().rsplit('/').next().unwrap().to_owned())
        .collect();
    assert_eq!(
        names,
        ["frame_0001.png", "frame_0006.png", "frame_0011.png"]
    );
    assert_eq!(r["frames"][1]["time"], json!(2.5));
    // the camera of frame 6 is half way (2.5 s of 5): the straight line between the two keys
    let c = &r["frames"][1]["camera"];
    let want = json!([100.0 * 0.5, 100.0 * 0.5]);
    assert!(
        (c["eye"][0].as_f64().unwrap() - want[0].as_f64().unwrap()).abs() < 1e-6,
        "{c}"
    );
    assert!(
        (c["eye"][1].as_f64().unwrap() - want[1].as_f64().unwrap()).abs() < 1e-6,
        "{c}"
    );

    let mut a = small("part");
    a["from_frame"] = json!(3);
    a["to_frame"] = json!(4);
    let r = rig.ok("anim.render", a);
    assert_eq!(r["files"].as_array().unwrap().len(), 2);
    assert!(r["files"][0].as_str().unwrap().ends_with("frame_0003.png"));
    assert!(!rig.dir.join("part/frame_0001.png").exists());
    // preview within a range: frame 6 only
    let mut a = small("both");
    a["from_frame"] = json!(2);
    a["to_frame"] = json!(8);
    a["preview"] = json!(true);
    let r = rig.ok("anim.render", a);
    assert_eq!(r["files"].as_array().unwrap().len(), 1);
    assert!(r["files"][0].as_str().unwrap().ends_with("frame_0006.png"));

    for (from, to) in [(0, 3), (5, 4), (1, 12)] {
        let mut a = small("bad");
        a["from_frame"] = json!(from);
        a["to_frame"] = json!(to);
        let (code, msg) = rig.err("anim.render", a);
        assert_eq!(code, "invalid_input");
        assert!(msg.contains("1 to 11"), "{msg}");
    }
    // an existing file anywhere in the range stops the whole call before the first picture
    std::fs::create_dir_all(rig.dir.join("late")).unwrap();
    std::fs::write(rig.dir.join("late/frame_0011.png"), b"mine").unwrap();
    let (code, msg) = rig.err("anim.render", small("late"));
    assert_eq!(code, "file_exists");
    assert!(msg.contains("frame_0011.png"), "{msg}");
    assert!(!rig.dir.join("late/frame_0001.png").exists());
    assert_eq!(
        std::fs::read(rig.dir.join("late/frame_0011.png")).unwrap(),
        b"mine"
    );
    // outside the project
    let (code, _) = rig.err("anim.render", small("../elsewhere-anim-test"));
    assert_eq!(code, "outside_project");
    assert!(!rig.dir.join("bad").exists());
}

#[test]
fn a_parameter_track_changes_the_picture_and_the_document_is_put_back() {
    let mut rig = Rig::new("param");
    box_part(&mut rig);
    rig.ok("anim.create", json!({"name": "a", "fps": 1, "duration": 2}));
    rig.ok(
        "anim.key_set",
        json!({"target": w_track(), "time": 0, "value": 20}),
    );
    rig.ok(
        "anim.key_set",
        json!({"target": w_track(), "time": 2, "value": 40}),
    );
    let mut args = OPTIONS();
    args["directory"] = json!("grow");
    // no camera track: the view given is used; a side view, 80 mm tall, along y
    args["view"] =
        json!({"eye": [20, -100, 10], "target": [20, 0, 10], "up": [0, 0, 1], "ortho_height": 80});
    let r = rig.ok("anim.render", args);
    assert_eq!(r["files"].as_array().unwrap().len(), 3);
    let scale = f64::from(H) / 80.0;
    // seen along y, the box is w wide: 20, 30 and 40 mm
    for (k, w) in [20.0, 30.0, 40.0].iter().enumerate() {
        let p = decode(&rig.dir.join(format!("grow/frame_{:04}.png", k + 1)));
        let (l, _, r, _) = p.bbox();
        let got = f64::from(r - l);
        assert!(
            (got - w * scale).abs() <= 2.0,
            "frame {k}: {got} px for {w} mm"
        );
    }
    // the parameter is where it was before
    assert!((rig.param("w") - 40.0).abs() < 1e-9);
    assert!(common::near(rig.volume(), 40.0 * 40.0 * 20.0));
}

#[test]
fn render_asks_for_what_it_needs() {
    let mut rig = Rig::new("needs");
    box_part(&mut rig);
    let (code, _) = rig.err("anim.render", json!({"directory": "x"}));
    assert_eq!(code, "no_animation");
    rig.ok("anim.create", json!({"name": "a", "fps": 1, "duration": 1}));
    // too large a picture is the picture command's error, and nothing is left half done
    let (code, _) = rig.err(
        "anim.render",
        json!({"directory": "big", "width": 100000, "height": 10}),
    );
    assert_eq!(code, "invalid_input");
    // far too many frames
    rig.ok("anim.set_timing", json!({"fps": 120, "duration": 100}));
    let (code, msg) = rig.err("anim.render", json!({"directory": "many"}));
    assert_eq!(code, "invalid_input");
    assert!(msg.contains("more than one call"), "{msg}");
    // the length that made it too many
    assert!(rig.ok("anim.get", json!({}))["frames"].as_u64().unwrap() > 2000);
}

// ---------------------------------------------------------------- exploded views in the pictures

impl Picture {
    /// The runs of columns that have a pixel that is not see-through: (first, last + 1) for each.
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

/// An assembly of two 20 mm cubes: `a` at x = -50 and `b` at x = 30, with an exploded view `v`
/// of one step that moves `b` 100 mm along +x.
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

/// Seen from the front (from -y, x to the right), parallel, 180 mm tall: the picture is 320 by
/// 180 pixels, so one pixel is one millimetre and the middle of the picture is x = 40.
fn front() -> Value {
    json!({"eye": [40, -300, 10], "target": [40, 0, 10], "up": [0, 0, 1], "ortho_height": 180})
}

#[test]
fn a_picture_of_an_exploded_view_shows_the_moved_cube_where_the_step_puts_it() {
    let mut rig = Rig::new("explode-pic");
    two_cubes(&mut rig);
    // pixel of an x: 160 + (x - 40) * (180 px / 180 mm)
    let pixel = |x: f64| 160.0 + (x - 40.0);
    let mut lefts = Vec::new();
    for (t, name) in [(0.0, "t0"), (0.5, "t5"), (1.0, "t1")] {
        let mut args = OPTIONS();
        args["view"] = front();
        args["path"] = json!(name);
        args["explode"] = json!({"view": "v", "t": t});
        let r = rig.ok("view.render_realistic", args);
        assert_eq!(r["explode"], json!({"view": "v", "t": t}));
        let p = decode(&rig.dir.join(format!("{name}.png")));
        let runs = p.column_runs();
        assert_eq!(runs.len(), 2, "t = {t}: {runs:?}");
        // the cube that stays: -50 to -30
        assert!(
            (f64::from(runs[0].0) - pixel(-50.0)).abs() <= 1.0
                && (f64::from(runs[0].1) - pixel(-30.0)).abs() <= 1.0,
            "t = {t}: {runs:?}"
        );
        // the moved one: 30 + 100 t to 50 + 100 t
        let want = pixel(30.0 + 100.0 * t);
        assert!(
            (f64::from(runs[1].0) - want).abs() <= 1.0,
            "t = {t}: left {} vs {want}",
            runs[1].0
        );
        assert!(
            (f64::from(runs[1].1) - (want + 20.0)).abs() <= 1.0,
            "t = {t}: right {} vs {}",
            runs[1].1,
            want + 20.0
        );
        lefts.push(f64::from(runs[1].0));
    }
    // 100 mm along x is 100 pixels, half way 50
    assert!((lefts[2] - lefts[0] - 100.0).abs() <= 1.0, "{lefts:?}");
    assert!((lefts[1] - lefts[0] - 50.0).abs() <= 1.0, "{lefts:?}");
    // without `explode` it is the assembled model, the same as t = 0 byte for byte
    let mut plain = OPTIONS();
    plain["view"] = front();
    plain["path"] = json!("plain");
    rig.ok("view.render_realistic", plain);
    assert_eq!(
        std::fs::read(rig.dir.join("plain.png")).unwrap(),
        std::fs::read(rig.dir.join("t0.png")).unwrap()
    );
    // the assembly itself is not moved by drawing it pulled apart
    let comps = rig.ok("explode.positions", json!({"explosion": "v", "t": 0}));
    assert_eq!(comps["components"][1]["position"], json!([30.0, 0.0, 0.0]));
}

#[test]
fn a_standard_view_of_an_exploded_view_is_framed_the_same_for_every_t() {
    let mut rig = Rig::new("explode-frame");
    two_cubes(&mut rig);
    let mut cams = Vec::new();
    for (t, name) in [(0.0, "f0"), (0.5, "f5"), (1.0, "f1")] {
        let mut args = OPTIONS();
        args["view"] = json!("front");
        args["path"] = json!(name);
        args["explode"] = json!({"view": "v", "t": t});
        let r = rig.ok("view.render_realistic", args);
        cams.push(r["camera"].clone());
        // the exploded model (-50 to 150 in x, 200 mm) fits the picture at every t
        let p = decode(&rig.dir.join(format!("{name}.png")));
        let (l, _, r_, _) = p.bbox();
        assert!(l >= 1 && r_ < W, "t = {t}: {l} {r_}");
    }
    assert_eq!(cams[0], cams[1]);
    assert_eq!(cams[0], cams[2]);
}

#[test]
fn the_frames_of_an_animation_with_an_exploded_view_track_draw_it() {
    let mut rig = Rig::new("explode-frames");
    two_cubes(&mut rig);
    // three frames at 0, 1 and 2 s; the view goes from 0 to 1, so t is 0, 0.5 and 1
    rig.ok("anim.create", json!({"name": "e", "fps": 1, "duration": 2}));
    let t = json!({"kind": "explode", "name": "v"});
    for (time, v) in [(0.0, 0.0), (2.0, 1.0)] {
        rig.ok(
            "anim.key_set",
            json!({"target": t, "time": time, "value": v, "easing": "linear"}),
        );
    }
    let mut args = OPTIONS();
    args["view"] = front();
    args["directory"] = json!("ex");
    let v = rig.run("anim.render", args);
    assert_eq!(v["ok"], json!(true), "{v}");
    // the warning that exploded views were not drawn is gone
    assert!(
        v["warnings"].as_array().is_none_or(|w| w.is_empty()),
        "{}",
        v["warnings"]
    );
    let pixel = |x: f64| 160.0 + (x - 40.0);
    for (k, u) in [0.0, 0.5, 1.0].into_iter().enumerate() {
        let p = decode(&rig.dir.join(format!("ex/frame_{:04}.png", k + 1)));
        let runs = p.column_runs();
        assert_eq!(runs.len(), 2, "frame {k}: {runs:?}");
        let want = pixel(30.0 + 100.0 * u);
        assert!(
            (f64::from(runs[1].0) - want).abs() <= 1.0,
            "frame {k}: {} vs {want}",
            runs[1].0
        );
    }
    // the assembly stands where it did
    let comps = rig.ok("explode.positions", json!({"explosion": "v", "t": 0}));
    assert_eq!(comps["components"][1]["moved"], json!(false));
    // two tracks of the kind: the first is drawn, and the answer says so
    rig.ok("explode.new", json!({"name": "w"}));
    rig.ok(
        "explode.add_step",
        json!({"explosion": "w", "components": ["a:1"], "direction": "-x", "distance": 10}),
    );
    rig.ok(
        "anim.key_set",
        json!({"target": {"kind": "explode", "name": "w"}, "time": 0, "value": 1}),
    );
    let mut args = OPTIONS();
    args["view"] = front();
    args["directory"] = json!("ex2");
    let v = rig.run("anim.render", args);
    assert_eq!(v["ok"], json!(true), "{v}");
    assert!(
        v["warnings"][0]
            .as_str()
            .unwrap()
            .contains("only the first"),
        "{v}"
    );
    // and it is the first that is drawn: at 0 s the view `v` is assembled, so `a` stands at -50
    // (the second would have pulled it 10 mm to the left)
    let runs = decode(&rig.dir.join("ex2/frame_0001.png")).column_runs();
    assert!(
        (f64::from(runs[0].0) - pixel(-50.0)).abs() <= 1.0,
        "{runs:?}"
    );
}

#[test]
fn an_exploded_picture_of_a_part_or_with_a_wrong_name_or_t_is_refused() {
    let mut rig = Rig::new("explode-bad");
    box_part(&mut rig);
    let mut args = OPTIONS();
    args["explode"] = json!({"view": "v"});
    let (_, msg) = rig.err("view.render_realistic", args);
    assert!(msg.contains("assembly") || msg.contains("part"), "{msg}");
    let mut rig = Rig::new("explode-bad2");
    two_cubes(&mut rig);
    let mut args = OPTIONS();
    args["explode"] = json!({"view": "nope"});
    let (_, msg) = rig.err("view.render_realistic", args);
    assert!(msg.contains("nope"), "{msg}");
    let mut args = OPTIONS();
    args["explode"] = json!({"view": "v", "t": 1.5});
    let (_, msg) = rig.err("view.render_realistic", args);
    assert!(msg.contains("0 to 1"), "{msg}");
    // t left out is fully exploded
    let mut a = OPTIONS();
    a["view"] = front();
    a["path"] = json!("whole");
    a["explode"] = json!({"view": "v"});
    rig.ok("view.render_realistic", a);
    let runs = decode(&rig.dir.join("whole.png")).column_runs();
    assert_eq!(runs.len(), 2);
    assert!((f64::from(runs[1].0) - 250.0).abs() <= 1.0, "{runs:?}");
}

#[test]
fn the_frames_are_lit_as_the_lighting_says_and_a_bad_one_is_refused() {
    let mut rig = Rig::new("lighting");
    box_part(&mut rig);
    rig.ok("anim.create", json!({"name": "a", "fps": 1, "duration": 1}));
    rig.ok(
        "anim.key_set",
        json!({"target": w_track(), "time": 0, "value": 40}),
    );
    rig.ok(
        "anim.key_set",
        json!({"target": w_track(), "time": 1, "value": 40}),
    );
    let render = |rig: &mut Rig, dir: &str, lighting: Option<Value>| {
        let mut args = OPTIONS();
        args["directory"] = json!(dir);
        args["view"] = orbit(0.0);
        if let Some(l) = lighting {
            args["lighting"] = l;
        }
        rig.ok("anim.render", args)
    };
    render(&mut rig, "plain", None);
    render(&mut rig, "bright", Some(json!({"exposure": 1})));
    render(&mut rig, "dim", Some(json!({"preset": "night"})));
    // the middle of the box seen along x: its front face. Exposure +1 doubles the blue channel
    // (the body's blue is 40 of 255, nowhere near white) in every frame: colours are display
    // values with no gamma step, so the byte doubles, to a rounding of 1 on each side
    for frame in 1..=2 {
        let at = |d: &str| {
            let p = decode(&rig.dir.join(format!("{d}/frame_{frame:04}.png")));
            let i = (((p.h / 2) * p.w + p.w / 2) * 4) as usize;
            [p.rgba[i], p.rgba[i + 1], p.rgba[i + 2], p.rgba[i + 3]]
        };
        let (plain, bright, dim) = (at("plain"), at("bright"), at("dim"));
        assert_eq!(plain[3], 255, "the middle is the box");
        assert!(plain[2] > 5, "frame {frame}: blue {}", plain[2]);
        assert!(
            (i32::from(bright[2]) - 2 * i32::from(plain[2])).abs() <= 2,
            "frame {frame}: blue {} with exposure +1, {} without",
            bright[2],
            plain[2]
        );
        // at night the same face is darker
        assert!(
            u32::from(dim[0]) + u32::from(dim[1]) < u32::from(plain[0]) + u32::from(plain[1]),
            "frame {frame}: {dim:?} against {plain:?}"
        );
    }
    // a lighting that is not allowed is refused in plain words, and no picture is written
    let mut args = OPTIONS();
    args["directory"] = json!("refused");
    args["lighting"] = json!({"preset": "disco"});
    let (code, message) = rig.err("anim.render", args);
    assert_eq!(code, "invalid_input");
    assert!(message.contains("lighting.preset"), "{message}");
    assert!(!rig.dir.join("refused/frame_0001.png").exists());
}

#[test]
fn a_camera_key_with_an_orbit_path_renders_and_swings_round_the_target() {
    let mut rig = Rig::new("orbit-path");
    box_part(&mut rig);
    // two keys 90 degrees apart, the first one orbiting; 1 frame a second, 2 seconds: the
    // middle frame is the eye at 45 degrees, still 100 mm out (a straight line would bring it
    // to 70.7 mm)
    rig.ok(
        "anim.create",
        json!({"name": "swing", "fps": 1, "duration": 2}),
    );
    let mut first = orbit(0.0);
    first["path"] = json!("orbit");
    rig.ok(
        "anim.key_set",
        json!({"target": {"kind": "camera"}, "time": 0, "value": first}),
    );
    rig.ok(
        "anim.key_set",
        json!({"target": {"kind": "camera"}, "time": 2, "value": orbit(90.0)}),
    );
    let mut args = OPTIONS();
    args["directory"] = json!("swing");
    let r = rig.ok("anim.render", args);
    assert_eq!(r["files"].as_array().unwrap().len(), 3, "{r}");
    // the middle frame is the picture of a camera at 45 degrees on the circle
    let mut direct = OPTIONS();
    direct["view"] = orbit(45.0);
    direct["path"] = json!("direct45.png");
    rig.ok("view.render_realistic", direct);
    // (the eyes differ in the last bits of a float, so a hair of an edge pixel may differ)
    let (got, want) = (
        decode(&rig.dir.join("swing/frame_0002.png")),
        decode(&rig.dir.join("direct45.png")),
    );
    assert_eq!(got.bbox(), want.bbox());
    let differing = got
        .rgba
        .chunks(4)
        .zip(want.rgba.chunks(4))
        .filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 8))
        .count();
    assert!(
        differing < (W * H / 200) as usize,
        "{differing} pixels differ"
    );
    // the eye is 100 mm from the axis, on the circle (a straight line would give 70.7 mm)
    let e = rig.ok("anim.evaluate", json!({"time": 1.0}));
    let eye = &e["camera"]["eye"];
    let out = (eye[0].as_f64().unwrap().powi(2) + eye[1].as_f64().unwrap().powi(2)).sqrt();
    assert!((out - 100.0).abs() < 1e-6, "{eye}");
}
