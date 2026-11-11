#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Pictures under a sketch: placed by a corner and a size, fitted into a box, set to a scale by a
//! known distance, hidden, removed, kept inside the part (undo, redo, save, reopen), and never
//! part of a profile. The numbers are worked out here from the picture's pixel size.

use base64::Engine as _;
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    let mut s = Session::new();
    r.call(&mut s, "part.new", json!({}));
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9 * b.abs().max(1.0)
}

fn dir(label: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sf-underlay-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A grey picture of the given size, written to a PNG file.
fn png_file(d: &std::path::Path, name: &str, w: u32, h: u32) -> Vec<u8> {
    let path = d.join(name);
    let mut enc = png::Encoder::new(std::fs::File::create(&path).unwrap(), w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().unwrap();
    let data: Vec<u8> = (0..w * h * 3).map(|i| (i % 251) as u8).collect();
    writer.write_image_data(&data).unwrap();
    writer.finish().unwrap();
    std::fs::read(path).unwrap()
}

fn new_sketch(r: &CommandRegistry, s: &mut Session) -> i64 {
    ok(&run(r, s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap()
}

fn underlays(r: &CommandRegistry, s: &mut Session, sk: i64) -> Vec<Value> {
    ok(&run(r, s, "sketch.info", json!({"sketch": sk})))["underlays"]
        .as_array()
        .unwrap()
        .clone()
}

fn add(r: &CommandRegistry, s: &mut Session, sk: i64, args: Value) -> Value {
    let mut a = args;
    a["sketch"] = json!(sk);
    run(r, s, "sketch.add_underlay", a)
}

#[test]
fn a_picture_is_placed_by_corner_and_width_and_keeps_its_shape() {
    let d = dir("place");
    let (r, mut s) = setup();
    s.project_dir = Some(d.clone());
    png_file(&d, "plan.png", 400, 200);
    let sk = new_sketch(&r, &mut s);
    let made = add(
        &r,
        &mut s,
        sk,
        json!({"path": "plan.png", "corner": [10, 20], "width": 80}),
    );
    let p = &ok(&made)["picture"];
    assert_eq!(p["pixels"], json!([400, 200]));
    assert_eq!(p["format"], json!("png"));
    // twice as wide as high
    assert!(near(p["height"].as_f64().unwrap(), 40.0));
    assert_eq!(p["corner"], json!([10.0, 20.0]));
    assert!(near(p["opacity"].as_f64().unwrap(), 0.5));
    assert_eq!(p["name"], json!("plan.png"));
    // sketch.info lists it without the bytes
    let u = underlays(&r, &mut s, sk);
    assert_eq!(u.len(), 1);
    assert!(u[0].get("data_base64").is_none());
}

#[test]
fn two_corners_fit_the_picture_into_the_box_and_a_known_distance_sets_the_scale() {
    let d = dir("fit");
    let (r, mut s) = setup();
    s.project_dir = Some(d.clone());
    png_file(&d, "plan.png", 400, 200);
    let sk = new_sketch(&r, &mut s);
    // a box 100 wide and 30 high: the height limits (aspect 2 gives 60 x 30)
    let made = add(
        &r,
        &mut s,
        sk,
        json!({"path": "plan.png", "corner": [110, 40], "corner2": [10, 10]}),
    );
    let p = ok(&made)["picture"].clone();
    assert!(near(p["width"].as_f64().unwrap(), 60.0) && near(p["height"].as_f64().unwrap(), 30.0));
    assert_eq!(p["corner"], json!([10.0, 10.0]));
    let id = ok(&made)["underlay"].as_u64().unwrap();
    // two places 60 mm apart on the drawing are really 15 mm: scale 1/4 about the first place
    let r2 = run(
        &r,
        &mut s,
        "sketch.scale_underlay",
        json!({"sketch": sk, "underlay": id, "from": [20, 20], "to": [80, 20], "distance": 15}),
    );
    let q = &ok(&r2)["picture"];
    assert!(near(ok(&r2)["factor"].as_f64().unwrap(), 0.25));
    assert!(near(q["width"].as_f64().unwrap(), 15.0) && near(q["height"].as_f64().unwrap(), 7.5));
    // the corner (10, 10) moves towards (20, 20): 20 + (10 - 20) / 4
    assert!(
        near(q["corner"][0].as_f64().unwrap(), 17.5)
            && near(q["corner"][1].as_f64().unwrap(), 17.5)
    );
    // the first place stays where it is on the picture: its relative position is unchanged
    let rel_before = (20.0 - 10.0) / 60.0;
    let rel_after = (20.0 - q["corner"][0].as_f64().unwrap()) / q["width"].as_f64().unwrap();
    assert!(
        (rel_before - rel_after).abs() < 1e-9,
        "{rel_before} {rel_after}"
    );
}

#[test]
fn opacity_visibility_size_and_removal_and_bad_requests() {
    let d = dir("set");
    let (r, mut s) = setup();
    s.project_dir = Some(d.clone());
    png_file(&d, "a.png", 300, 100);
    let sk = new_sketch(&r, &mut s);
    let id = ok(&add(&r, &mut s, sk, json!({"path": "a.png", "width": 60})))["underlay"]
        .as_u64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.set_underlay",
        json!({"sketch": sk, "underlay": id, "opacity": 0.25, "visible": false, "height": 10}),
    ));
    let u = &underlays(&r, &mut s, sk)[0];
    assert!(near(u["opacity"].as_f64().unwrap(), 0.25));
    assert_eq!(u["visible"], json!(false));
    // only the height was given: the width follows the shape (3 to 1)
    assert!(near(u["height"].as_f64().unwrap(), 10.0) && near(u["width"].as_f64().unwrap(), 30.0));
    for bad in [
        (
            "sketch.set_underlay",
            json!({"sketch": sk, "underlay": id, "opacity": 1.5}),
        ),
        (
            "sketch.set_underlay",
            json!({"sketch": sk, "underlay": 99, "opacity": 0.5}),
        ),
        (
            "sketch.scale_underlay",
            json!({"sketch": sk, "underlay": id, "from": [1, 1], "to": [1, 1], "distance": 5}),
        ),
        (
            "sketch.scale_underlay",
            json!({"sketch": sk, "underlay": id, "from": [1, 1], "to": [4, 1], "distance": 0}),
        ),
        (
            "sketch.add_underlay",
            json!({"sketch": sk, "path": "missing.png"}),
        ),
        (
            "sketch.add_underlay",
            json!({"sketch": sk, "path": "a.png", "width": -3}),
        ),
        (
            "sketch.add_underlay",
            json!({"sketch": sk, "path": "a.png", "corner2": [5, 5], "width": 3}),
        ),
    ] {
        assert_eq!(
            run(&r, &mut s, bad.0, bad.1.clone())["ok"],
            json!(false),
            "{}",
            bad.1
        );
    }
    // a text file is not a picture
    std::fs::write(d.join("note.txt"), "not a picture").unwrap();
    assert_eq!(
        add(&r, &mut s, sk, json!({"path": "note.txt"}))["ok"],
        json!(false)
    );
    ok(&run(
        &r,
        &mut s,
        "sketch.remove_underlay",
        json!({"sketch": sk, "underlay": id}),
    ));
    assert!(underlays(&r, &mut s, sk).is_empty());
}

#[test]
fn a_jpeg_is_read_by_its_header() {
    let d = dir("jpeg");
    let (r, mut s) = setup();
    s.project_dir = Some(d.clone());
    // just enough of a JPEG for the header to be read: 64 x 48 pixels
    let mut b = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
    b.extend_from_slice(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
    b.extend_from_slice(&[0xFF, 0xC4, 0x00, 0x04, 0x01, 0x02]);
    b.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 8, 0, 48, 0, 64]);
    b.extend_from_slice(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    b.extend_from_slice(&[0xFF, 0xD9]);
    std::fs::write(d.join("photo.jpg"), &b).unwrap();
    let sk = new_sketch(&r, &mut s);
    let made = add(&r, &mut s, sk, json!({"path": "photo.jpg", "width": 64}));
    let p = &ok(&made)["picture"];
    assert_eq!(p["format"], json!("jpeg"));
    assert_eq!(p["pixels"], json!([64, 48]));
    assert!(near(p["height"].as_f64().unwrap(), 48.0));
}

#[test]
fn the_picture_is_never_part_of_a_profile_and_is_kept_with_the_part() {
    let d = dir("keep");
    let (r, mut s) = setup();
    s.project_dir = Some(d.clone());
    let bytes = png_file(&d, "plan.png", 40, 20);
    let sk = new_sketch(&r, &mut s);
    ok(&add(
        &r,
        &mut s,
        sk,
        json!({"path": "plan.png", "corner": [0, 0], "width": 200}),
    ));
    // alone it makes no region at all
    let none = ok(&run(&r, &mut s, "part.regions", json!({"sketch": sk})))["regions"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(none, 0);
    ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [10, 5]}),
    ));
    let regions = ok(&run(&r, &mut s, "part.regions", json!({"sketch": sk})))["regions"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(regions.len(), 1);
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 2}),
    ));
    let v: f64 = ok(&run(&r, &mut s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum();
    assert!(near(v, 100.0), "{v}");
    // the bytes come back as they went in
    let got = run(
        &r,
        &mut s,
        "sketch.underlay_data",
        json!({"sketch": sk, "underlay": 1}),
    );
    let data = base64::engine::general_purpose::STANDARD
        .decode(ok(&got)["data_base64"].as_str().unwrap())
        .unwrap();
    assert_eq!(data, bytes);
    // remove the file: the part does not need it
    std::fs::remove_file(d.join("plan.png")).unwrap();
    ok(&run(&r, &mut s, "document.save", json!({"path": "keep"})));
    let opened = run(&r, &mut s, "document.open", json!({"path": "keep.sforge"}));
    let doc = ok(&opened)["doc"].as_str().unwrap().to_owned();
    let again = run(
        &r,
        &mut s,
        "sketch.underlay_data",
        json!({"doc": doc, "sketch": sk, "underlay": 1}),
    );
    assert_eq!(
        base64::engine::general_purpose::STANDARD
            .decode(ok(&again)["data_base64"].as_str().unwrap())
            .unwrap(),
        bytes
    );
    let info = ok(&run(
        &r,
        &mut s,
        "sketch.info",
        json!({"doc": doc, "sketch": sk}),
    ))
    .clone();
    assert!(near(info["underlays"][0]["width"].as_f64().unwrap(), 200.0));
}

#[test]
fn undo_and_redo_take_a_picture_away_and_bring_it_back() {
    let d = dir("undo");
    let (r, mut s) = setup();
    s.project_dir = Some(d.clone());
    png_file(&d, "plan.png", 40, 20);
    let sk = new_sketch(&r, &mut s);
    ok(&add(&r, &mut s, sk, json!({"path": "plan.png"})));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(underlays(&r, &mut s, sk).is_empty());
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert_eq!(underlays(&r, &mut s, sk).len(), 1);
    // reading the bytes is no step of its own: one undo still takes the picture away
    let _ = run(
        &r,
        &mut s,
        "sketch.underlay_data",
        json!({"sketch": sk, "underlay": 1}),
    );
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(underlays(&r, &mut s, sk).is_empty());
}
