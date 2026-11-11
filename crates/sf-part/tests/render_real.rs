#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Realistic pictures and animation frames, asked for as an agent asks: the picture comes back
//! as a PNG (or a file), its pixels are decoded and checked against where the geometry must be
//! seen from the camera the answer reports.

use std::path::PathBuf;
use std::rc::Rc;

use base64::Engine;
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn setup(dir: &std::path::Path) -> (Rc<CommandRegistry>, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    let r = Rc::new(r);
    let mut s = Session::new();
    s.project_dir = Some(dir.to_path_buf());
    s.attach_registry(Rc::clone(&r));
    (r, s)
}

fn project(label: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sf-render-real-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn code(v: &Value) -> &str {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["code"].as_str().unwrap()
}

fn message(v: &Value) -> String {
    v["error"]["message"].as_str().unwrap().to_owned()
}

struct Picture {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

impl Picture {
    fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.w + x) * 4) as usize;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }

    /// The middle of what is not see-through, in pixels (centres at +0.5).
    fn centroid(&self) -> (f64, f64) {
        let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
        for y in 0..self.h {
            for x in 0..self.w {
                let a = f64::from(self.at(x, y)[3]) / 255.0;
                sx += a * (f64::from(x) + 0.5);
                sy += a * (f64::from(y) + 0.5);
                n += a;
            }
        }
        (sx / n, sy / n)
    }

    /// The first row from the top with something solid in it.
    fn top_row(&self) -> u32 {
        (0..self.h)
            .find(|y| (0..self.w).any(|x| self.at(x, *y)[3] > 128))
            .unwrap()
    }
}

fn decode(bytes: &[u8]) -> Picture {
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

fn picture_of(result: &Value) -> Picture {
    let b64 = result["image"]["data_base64"].as_str().unwrap();
    decode(
        &base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap(),
    )
}

fn block(r: &CommandRegistry, s: &mut Session) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 20}),
    ));
}

/// Looking straight down at the box's centre, 1 mm a pixel in a 64 x 48 picture.
fn top_camera() -> Value {
    json!({"eye": [20, 20, 100], "target": [20, 20, 20], "up": [0, 1, 0], "ortho_height": 48})
}

/// The pixel a point of the plane z = const is in, for `top_camera` (1 mm a pixel, the target
/// (20, 20) in the middle, X to the right, Y up).
fn top_pixel(x: f64, y: f64) -> (u32, u32) {
    (
        (x - 20.0 + 32.0).floor() as u32,
        (24.0 - (y - 20.0)).floor() as u32,
    )
}

#[test]
fn a_part_comes_back_as_a_png_with_statistics() {
    let dir = project("still");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 64, "height": 48, "samples": 2}),
    );
    let res = ok(&v);
    let p = picture_of(res);
    assert_eq!((p.w, p.h), (64, 48));
    assert_eq!(res["view"], "iso");
    assert_eq!(res["camera"]["projection"], "perspective");
    assert_eq!(res["bodies_drawn"].as_array().unwrap().len(), 1);
    let st = &res["stats"];
    assert!(st["rays"].as_u64().unwrap() > 64 * 48 * 2, "{st}");
    assert_eq!(st["primary_rays"].as_u64(), Some(64 * 48 * 2));
    assert!(st["seconds"].as_f64().unwrap() >= 0.0);
    assert!(st["triangles"].as_u64().unwrap() >= 12);
    // the middle is the box, opaque and not the sky's colour
    let mid = p.at(32, 24);
    assert_eq!(mid[3], 255);
    let corner = p.at(0, 0);
    assert_ne!(&mid[..3], &corner[..3]);
}

#[test]
fn a_parallel_camera_shows_the_box_at_its_size() {
    let dir = project("size");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 64, "height": 48, "samples": 1, "view": top_camera(),
               "background": "transparent", "ground": false}),
    );
    let res = ok(&v);
    assert_eq!(res["camera"]["projection"], "orthographic");
    assert_eq!(res["view"], "camera");
    let p = picture_of(res);
    // 40 mm across at 1 mm a pixel
    let solid = (0..64).filter(|x| p.at(*x, 24)[3] == 255).count();
    assert!((39..=41).contains(&solid), "{solid} pixels across");
    let solid = (0..48).filter(|y| p.at(32, *y)[3] == 255).count();
    assert!((39..=41).contains(&solid), "{solid} pixels down");
    assert_eq!(p.at(0, 0), [0, 0, 0, 0]);
    let (x, y) = top_pixel(5.0, 5.0);
    assert_eq!(p.at(x, y)[3], 255);
    let (x, y) = top_pixel(45.0, 20.0);
    assert_eq!(p.at(x, y)[3], 0);
    // a background colour given as #rrggbb fills what the box does not cover
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 64, "height": 48, "samples": 1, "view": top_camera(),
               "background": "#ff8000", "ground": false}),
    );
    assert_eq!(picture_of(ok(&v)).at(0, 0), [255, 128, 0, 255]);
}

#[test]
fn the_parts_surfaces_are_drawn() {
    let dir = project("surfaces");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let args = json!({"width": 64, "height": 48, "samples": 1, "view": top_camera(),
                      "ground": false, "ambient_occlusion": false, "shadows": false});
    let plain = picture_of(ok(&run(&r, &mut s, "view.render_realistic", args.clone())));
    ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"colour": [230, 20, 20]}),
    ));
    let red = picture_of(ok(&run(&r, &mut s, "view.render_realistic", args.clone())));
    let (x, y) = top_pixel(20.0, 20.0);
    let c = red.at(x, y);
    assert!(
        c[0] > 120 && c[1] < 40 && c[2] < 40,
        "a red top looks {c:?}"
    );
    assert_ne!(plain.at(x, y), c);

    // a 2 x 2 checker, laid planar with a 40 mm tile: 20 mm texels from the origin
    let mut png_bytes = Vec::new();
    {
        let mut e = png::Encoder::new(&mut png_bytes, 2, 2);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().unwrap();
        w.write_image_data(&[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0])
            .unwrap();
    }
    std::fs::write(dir.join("chk.png"), &png_bytes).unwrap();
    ok(&run(
        &r,
        &mut s,
        "part.import_texture",
        json!({"path": "chk.png", "name": "chk"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "part.set_surface",
        json!({"texture": "chk", "projection": "planar", "scale_mm": 40, "colour": [255, 255, 255]}),
    ));
    let v = run(&r, &mut s, "view.render_realistic", args);
    let tex = picture_of(ok(&v));
    // texel (column, row) = (x / 20, y / 20): row 0 is red, green; row 1 blue, yellow
    for (x, y, want) in [
        (10.0, 10.0, [true, false, false]),
        (30.0, 10.0, [false, true, false]),
        (10.0, 30.0, [false, false, true]),
        (30.0, 30.0, [true, true, false]),
    ] {
        let (px, py) = top_pixel(x, y);
        let c = tex.at(px, py);
        for k in 0..3 {
            assert_eq!(c[k] > 100, want[k], "at ({x}, {y}) the texture shows {c:?}");
            // a texel's empty channels stay dark (a white highlight of the part's gloss may add
            // a little)
            assert!(c[k] > 100 || c[k] < 40, "at ({x}, {y}) {c:?}");
        }
    }
}

#[test]
fn a_picture_can_be_saved_in_the_project() {
    let dir = project("save");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let args = json!({"width": 48, "height": 32, "samples": 1, "path": "shots/hero"});
    std::fs::create_dir_all(dir.join("shots")).unwrap();
    let v = run(&r, &mut s, "view.render_realistic", args.clone());
    let res = ok(&v);
    let path = PathBuf::from(res["path"].as_str().unwrap());
    assert!(path.ends_with("shots/hero.png"), "{path:?}");
    assert!(res["image"].get("data_base64").is_none());
    let p = decode(&std::fs::read(&path).unwrap());
    assert_eq!((p.w, p.h), (48, 32));
    assert_eq!(
        res["bytes"].as_u64(),
        Some(std::fs::metadata(&path).unwrap().len())
    );
    let again = run(&r, &mut s, "view.render_realistic", args.clone());
    assert_eq!(code(&again), "file_exists");
    let mut over = args;
    over["overwrite"] = json!(true);
    ok(&run(&r, &mut s, "view.render_realistic", over));
    let out = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 8, "height": 8, "path": "../outside.png"}),
    );
    assert_eq!(code(&out), "outside_project");
}

#[test]
fn bad_requests_are_refused_in_plain_words() {
    let dir = project("errors");
    let (r, mut s) = setup(&dir);
    ok(&run(&r, &mut s, "part.new", json!({})));
    let e = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 8, "height": 8}),
    );
    assert_eq!(code(&e), "nothing_to_draw");
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
    ));
    for (args, words) in [
        (json!({"width": 0}), "from 1 to 4096"),
        (json!({"height": 5000}), "5000"),
        (json!({"samples": 0}), "samples must be from 1 to 1024"),
        (
            json!({"background": "purple"}),
            "not sky, white, transparent",
        ),
        (
            json!({"view": {"eye": [0, 0, 1], "target": [0, 0, 0], "ortho_height": -2}}),
            "ortho_height must be above 0",
        ),
        (
            json!({"view": {"eye": [0, 0, 0], "target": [0, 0, 0]}}),
            "must not be the same point",
        ),
    ] {
        let e = run(&r, &mut s, "view.render_realistic", args.clone());
        assert_eq!(code(&e), "invalid_input", "{args}");
        assert!(message(&e).contains(words), "{args}: {}", message(&e));
    }
    let e = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"view": "current"}),
    );
    assert_eq!(code(&e), "no_window_camera");
    let e = run(
        &r,
        &mut s,
        "view.render_animation",
        json!({"kind": "turntable", "frames": 0, "directory": "f"}),
    );
    assert!(message(&e).contains("frames must be from 1 to 720"));
    let e = run(
        &r,
        &mut s,
        "view.render_animation",
        json!({"kind": "explode", "frames": 2, "width": 8, "height": 8, "directory": "f"}),
    );
    assert!(message(&e).contains("needs `explosion`"), "{}", message(&e));
    // a part has no exploded views: the assembly command says so
    let e = run(
        &r,
        &mut s,
        "view.render_animation",
        json!({"kind": "explode", "explosion": 1, "frames": 2, "width": 8, "height": 8, "directory": "f"}),
    );
    assert_eq!(e["ok"], json!(false));
}

#[test]
fn the_window_camera_is_used_when_the_front_end_gives_it() {
    let dir = project("current");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let cam = sf_render::Camera {
        eye: [20.0, 20.0, 100.0],
        target: [20.0, 20.0, 20.0],
        up: [0.0, 1.0, 0.0],
        projection: sf_render::Projection::Orthographic,
        ortho_height: 48.0,
        near: 0.0,
        far: 1.0,
    };
    s.ext::<sf_part::commands::render_real::WindowCamera>().0 = Some(cam);
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 64, "height": 48, "samples": 1, "view": "current",
               "background": "transparent", "ground": false}),
    );
    let res = ok(&v);
    assert_eq!(res["view"], "current");
    assert_eq!(res["camera"]["ortho_height"], json!(48.0));
    let p = picture_of(res);
    let solid = (0..64).filter(|x| p.at(*x, 24)[3] == 255).count();
    assert!((39..=41).contains(&solid), "{solid}");
}

/// An L seen from above: a bar 40 x 10 along X and an arm 10 x 20 at its +X end going +Y.
fn l_shape(r: &CommandRegistry, s: &mut Session) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 10, "c": 10}),
    ));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 10, "origin": [30, 10, 0]}),
    ));
}

#[test]
fn a_turntable_takes_what_is_on_one_side_to_the_other_after_half_a_turn() {
    let dir = project("turntable");
    let (r, mut s) = setup(&dir);
    l_shape(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "view.render_animation",
        json!({"kind": "turntable", "frames": 4, "width": 64, "height": 48, "view": "top",
               "perspective": false, "background": "transparent", "ground": false,
               "shadows": false, "directory": "spin"}),
    );
    let res = ok(&v);
    let files: Vec<String> = res["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(files.len(), 4);
    for (k, f) in files.iter().enumerate() {
        assert!(f.ends_with(&format!("spin/frame_{:04}.png", k + 1)), "{f}");
    }
    assert_eq!(res["angles_deg"], json!([0.0, 90.0, 180.0, 270.0]));
    let h = res["camera"]["ortho_height"].as_f64().unwrap();
    let px_per_mm = 48.0 / h;
    let first = decode(&std::fs::read(&files[0]).unwrap());
    let half = decode(&std::fs::read(&files[2]).unwrap());
    // the L's area centre is (25, 10), its box's centre (20, 15): 5 mm right of and 5 mm below
    // the middle of the picture (rows go down), and after half a turn as far left and above
    let (cx, cy) = (32.0, 24.0);
    let want = 5.0 * px_per_mm;
    let a = first.centroid();
    let b = half.centroid();
    // (the edges fall between pixel centres: a few tenths of a pixel either way)
    assert!(
        (a.0 - cx - want).abs() < 0.6 && (a.1 - cy - want).abs() < 0.6,
        "frame 1: {a:?}, {want}"
    );
    assert!(
        (b.0 - cx + want).abs() < 0.6 && (b.1 - cy + want).abs() < 0.6,
        "frame 3: {b:?}, {want}"
    );
    // a quarter turn: the picture's up is now -X and its right +Y, so the offset (+5, -5) mm is
    // 5 mm to the left and 5 mm down
    let q = decode(&std::fs::read(&files[1]).unwrap()).centroid();
    assert!(
        (q.0 - cx + want).abs() < 0.6 && (q.1 - cy - want).abs() < 0.6,
        "frame 2: {q:?}"
    );
    // existing frames are not overwritten
    let again = run(
        &r,
        &mut s,
        "view.render_animation",
        json!({"kind": "turntable", "frames": 2, "width": 8, "height": 8, "directory": "spin"}),
    );
    assert_eq!(code(&again), "file_exists");
}

fn make_part(r: &CommandRegistry, s: &mut Session, file: &str, primitive: Value) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(r, s, "feature.add_primitive", primitive));
    ok(&run(r, s, "document.save", json!({"path": file})));
}

#[test]
fn an_exploded_frame_shows_the_post_higher_by_the_step() {
    let dir = project("explode");
    let (r, mut s) = setup(&dir);
    make_part(&r, &mut s, "plate", json!({"a": 40, "b": 40, "c": 10}));
    make_part(&r, &mut s, "post", json!({"a": 6, "b": 6, "c": 30}));
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "plate.sforge"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "post.sforge", "position": [17, 17, 10]}),
    ));
    let ex = ok(&run(&r, &mut s, "explode.new", json!({"name": "Up"})))["explosion"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "explode.add_step",
        json!({"explosion": ex, "components": ["post:1"], "direction": "z", "distance": 25}),
    ));
    // the still picture of the assembly works too
    let still = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 32, "height": 24, "samples": 1}),
    );
    assert_eq!(ok(&still)["bodies_drawn"].as_array().unwrap().len(), 2);
    let v = run(
        &r,
        &mut s,
        "view.render_animation",
        json!({"kind": "explode", "explosion": "Up", "frames": 3, "width": 64, "height": 96,
               "view": "front", "perspective": false, "background": "transparent",
               "ground": false, "shadows": false, "directory": "boom"}),
    );
    let res = ok(&v);
    assert_eq!(res["t"], json!([0.0, 0.5, 1.0]));
    let files = res["files"].as_array().unwrap();
    assert_eq!(files.len(), 3);
    let h = res["camera"]["ortho_height"].as_f64().unwrap();
    let px_per_mm = 96.0 / h;
    let frame = |k: usize| decode(&std::fs::read(files[k].as_str().unwrap()).unwrap());
    let (t0, t_half, t1) = (frame(0).top_row(), frame(1).top_row(), frame(2).top_row());
    // the post's top goes from z = 40 to z = 65: that many rows up
    let shift = 25.0 * px_per_mm;
    assert!(
        (f64::from(t0) - f64::from(t1) - shift).abs() <= 1.0,
        "top rows {t0} -> {t1}, want a rise of {shift}"
    );
    assert!(
        (f64::from(t0) - f64::from(t_half) - shift / 2.0).abs() <= 1.0,
        "half way: {t0} -> {t_half}"
    );
    // the plate stays: its bottom row is the same in every frame
    let bottom = |p: &Picture| {
        (0..p.h)
            .rev()
            .find(|y| (0..p.w).any(|x| p.at(x, *y)[3] > 128))
            .unwrap()
    };
    assert_eq!(bottom(&frame(0)), bottom(&frame(2)));
}

/// A box part saved as `file`, in the colour its appearance says.
fn make_coloured(r: &CommandRegistry, s: &mut Session, file: &str, colour: &str) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 20}),
    ));
    ok(&run(
        r,
        s,
        "part.set_appearance",
        json!({"appearance": colour}),
    ));
    ok(&run(r, s, "document.save", json!({"path": file})));
}

#[test]
fn an_assembly_is_drawn_in_the_colour_each_of_its_parts_says() {
    let dir = project("asm-colours");
    let (r, mut s) = setup(&dir);
    make_coloured(&r, &mut s, "red", "#d02020");
    make_coloured(&r, &mut s, "blue", "#2030d0");
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "red.sforge"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "blue.sforge", "position": [60, 0, 0]}),
    ));
    // straight down at the two boxes, 1 mm a pixel: the red one is 20 mm in from the left of the
    // middle, the blue one 30 mm to the right of it
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 100, "height": 48, "samples": 1, "background": "white", "ground": false,
               "shadows": false, "reflections": false, "ambient_occlusion": false,
               "view": {"eye": [50, 20, 200], "target": [50, 20, 0], "up": [0, 1, 0],
                        "ortho_height": 48}}),
    );
    let p = picture_of(ok(&v));
    let [r1, g1, b1, _] = p.at(20, 24);
    assert!(
        r1 > 100 && g1 < 70 && b1 < 70,
        "the red part: {r1} {g1} {b1}"
    );
    let [r2, g2, b2, _] = p.at(80, 24);
    assert!(
        b2 > 100 && r2 < 70 && g2 < 80,
        "the blue part: {r2} {g2} {b2}"
    );
}
