#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Look kept in a document (F14.3) and the realistic pictures: what a call leaves out is
//! taken from the Look (its light, sky, background, floor and camera), what the call gives wins,
//! and `look: false` leaves it out. The Look is written into the model here as `look.set`
//! (in `sf-sculpt`) writes it, so this crate is tested on its own. Where the box must be seen
//! is worked out by hand from the camera: looking straight down at (20, 20) with 48 mm of the
//! world top to bottom in a 64 x 48 picture is 1 mm a pixel, so the box's left side x = 0 is
//! 20 mm left of the middle column 32, at column 12.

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
    let r = Rc::new(r);
    let mut s = Session::new();
    s.project_dir = Some(dir.to_path_buf());
    s.attach_registry(Rc::clone(&r));
    (r, s)
}

fn project(label: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sf-render-look-{label}-{}", std::process::id()));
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

/// RGBA of a pixel of the PNG in an answer.
fn pixel(result: &Value, x: u32, y: u32) -> [u8; 4] {
    let b64 = result["image"]["data_base64"].as_str().unwrap();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    let i = ((y * info.width + x) * 4) as usize;
    [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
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

fn set_look(s: &mut Session, look: Value) {
    s.document_mut(None)
        .unwrap()
        .model
        .insert("look".into(), look);
}

fn used(res: &Value) -> Vec<String> {
    let mut v: Vec<String> = res["look"]["used"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_owned())
        .collect();
    v.sort();
    v
}

/// The Look of the first test: a low sun from the east, a white page without a floor, and a
/// camera straight down at the box.
fn full_look() -> Value {
    json!({
        "lighting": {"preset": "custom", "sun": {"azimuth_deg": 90.0, "elevation_deg": 30.0}},
        "background": "white",
        "ground": false,
        "camera": {"eye": [20.0, 20.0, 100.0], "target": [20.0, 20.0, 20.0], "up": [0.0, 1.0, 0.0],
                   "fov_deg": 35.0, "ortho_height": 48.0},
        "camera_name": "Top down",
    })
}

#[test]
fn a_documents_look_lights_frames_and_surrounds_its_picture() {
    let dir = project("full");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    set_look(&mut s, full_look());
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 64, "height": 48, "samples": 1}),
    );
    let res = ok(&v);
    assert_eq!(
        used(res),
        ["background", "camera", "ground", "lighting"],
        "{res}"
    );
    assert_eq!(res["look"]["camera_name"], "Top down");
    assert_eq!(res["view"], "look");
    assert_eq!(res["camera"]["eye"], json!([20.0, 20.0, 100.0]));
    assert_eq!(res["settings"]["ground"], json!(false));
    let sun = &res["lighting"]["sun"];
    assert_eq!(res["lighting"]["preset"], "custom");
    assert!(
        (sun["azimuth_deg"].as_f64().unwrap() - 90.0).abs() < 1e-6,
        "{sun}"
    );
    assert!(
        (sun["elevation_deg"].as_f64().unwrap() - 30.0).abs() < 1e-6,
        "{sun}"
    );
    // the box's left side is at column 12 (worked out at the top of the file): left of it the
    // white page, right of it the box; the corner is the page too (no floor)
    assert_eq!(pixel(res, 10, 24), [255, 255, 255, 255]);
    assert_ne!(&pixel(res, 14, 24)[..3], &[255, 255, 255]);
    assert_eq!(pixel(res, 0, 0), [255, 255, 255, 255]);
}

#[test]
fn what_the_call_gives_wins_and_look_false_leaves_the_look_out() {
    let dir = project("wins");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    set_look(&mut s, full_look());
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 32, "height": 24, "samples": 1, "view": "iso", "ground": true,
               "background": "sky", "lighting": {"preset": "night"}}),
    );
    let res = ok(&v);
    assert!(used(res).is_empty(), "{res}");
    assert_eq!(res["view"], "iso");
    assert_eq!(res["lighting"]["preset"], "night");
    assert_eq!(res["settings"]["ground"], json!(true));
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 32, "height": 24, "samples": 1, "look": false}),
    );
    let res = ok(&v);
    assert!(used(res).is_empty(), "{res}");
    assert_eq!(res["view"], "iso");
    assert_eq!(res["lighting"]["preset"], "daylight");
    assert_eq!(res["settings"]["ground"], json!(true));
    // `view: "look"` still asks for the Look's camera when other parts are given
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 32, "height": 24, "samples": 1, "view": "look", "lighting": {"preset": "studio"}}),
    );
    let res = ok(&v);
    assert_eq!(res["view"], "look");
    assert_eq!(used(res), ["background", "camera", "ground"]);
}

#[test]
fn the_looks_sky_stays_when_the_call_only_chooses_the_light() {
    let dir = project("sky");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    set_look(
        &mut s,
        json!({"environment": {"generated": "dusk", "intensity": 2.0, "rotation_deg": 30.0}}),
    );
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 32, "height": 24, "samples": 1, "lighting": {"preset": "studio"}}),
    );
    let res = ok(&v);
    assert_eq!(used(res), ["environment"]);
    assert_eq!(res["lighting"]["preset"], "studio");
    let env = &res["lighting"]["environment"];
    assert_eq!(env["intensity"], json!(2.0), "{res}");
    assert_eq!(env["rotation_deg"], json!(30.0), "{res}");
    // a light with its own sky keeps its own
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 32, "height": 24, "samples": 1,
               "lighting": {"environment": {"generated": "day", "intensity": 0.5}}}),
    );
    let res = ok(&v);
    assert!(used(res).is_empty(), "{res}");
    assert_eq!(res["lighting"]["environment"]["intensity"], json!(0.5));
}

#[test]
fn a_turntable_starts_from_the_looks_camera() {
    let dir = project("turn");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    let mut look = full_look();
    look["camera"] =
        json!({"eye": [200.0, -150.0, 120.0], "target": [20.0, 20.0, 10.0], "fov_deg": 30.0});
    set_look(&mut s, look);
    let v = run(
        &r,
        &mut s,
        "view.render_animation",
        json!({"kind": "turntable", "frames": 1, "width": 16, "height": 12, "directory": "spin"}),
    );
    let res = ok(&v);
    assert_eq!(res["view"], "look");
    assert_eq!(res["camera"]["eye"], json!([200.0, -150.0, 120.0]));
    assert_eq!(res["lighting"]["preset"], "custom");
    assert!(used(res).contains(&"camera".to_owned()));
}

#[test]
fn a_look_without_a_camera_or_one_that_cannot_be_read_is_said_so() {
    let dir = project("bad");
    let (r, mut s) = setup(&dir);
    block(&r, &mut s);
    set_look(&mut s, json!({"ground": false}));
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 16, "height": 12, "samples": 1, "view": "look"}),
    );
    assert_eq!(code(&v), "no_look_camera");
    // without `view` the standard iso view is used
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 16, "height": 12, "samples": 1}),
    );
    assert_eq!(ok(&v)["view"], "iso");
    set_look(&mut s, json!({"lighting": {"preset": 5}}));
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 16, "height": 12, "samples": 1}),
    );
    assert_eq!(code(&v), "bad_look");
    // the Look's preset is checked as a call's is
    set_look(&mut s, json!({"lighting": {"preset": "disco"}}));
    let v = run(
        &r,
        &mut s,
        "view.render_realistic",
        json!({"width": 16, "height": 12, "samples": 1}),
    );
    assert_eq!(code(&v), "invalid_input");
}
