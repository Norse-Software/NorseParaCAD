#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Adaptive parts: a plate whose length is the parameter `len` (a box `len` x 20 x 20, 50 long in
//! its file) is mated between two grounded walls (10 x 40 x 40 each), the first from x = 0 to 10,
//! the second placed at x = `w2`. The gap between them is `w2 - 10`, worked out here from where the
//! walls were put; made adaptive, the plate's length is the gap less the mates' offsets, and its
//! volume `len x 20 x 20`.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

const WALL_T: f64 = 10.0;
const FILE_LEN: f64 = 50.0;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

fn registry() -> CommandRegistry {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    r
}

fn project(name: &str) -> (CommandRegistry, Session, PathBuf) {
    let dir = std::env::temp_dir().join(format!("sf-adaptive-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    (registry(), s, dir)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn save_part(r: &CommandRegistry, s: &mut Session, file: &str) {
    let d = ok(&run(r, s, "document.save", json!({"path": file})))["doc"].clone();
    ok(&run(r, s, "document.close", json!({"doc": d})));
}

/// The two walls (the second at x = `w2`), the plate placed between them and the two mates
/// (`offset` on the second), not yet adaptive.
fn setup(name: &str, w2: f64, offset: f64) -> (CommandRegistry, Session, PathBuf) {
    let (r, mut s, dir) = project(name);
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": WALL_T, "b": 40, "c": 40}),
    ));
    save_part(&r, &mut s, "wall");
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "len", "expression": format!("{FILE_LEN}")}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": "len", "b": 20, "c": 20}),
    ));
    save_part(&r, &mut s, "plate");
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    for x in [0.0, w2] {
        ok(&run(
            &r,
            &mut s,
            "assembly.place",
            json!({"path": "wall.sforge", "position": [x, 0, 0], "grounded": true}),
        ));
    }
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "plate.sforge", "position": [20, 10, 10]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "name": "Left",
               "a": {"occurrence": "wall:1", "face": {"near": [WALL_T, 20, 20]}},
               "b": {"occurrence": "plate:1", "face": {"near": [0, 10, 10]}}}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "name": "Right", "offset": offset,
               "a": {"occurrence": "wall:2", "face": {"near": [0, 20, 20]}},
               "b": {"occurrence": "plate:1", "face": {"near": [FILE_LEN, 10, 10]}}}),
    ));
    (r, s, dir)
}

fn plate(v: &Value) -> Value {
    v["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == "plate:1")
        .unwrap()
        .clone()
}

/// The plate's x extent and its volume.
fn plate_x(r: &CommandRegistry, s: &mut Session) -> (f64, f64, f64) {
    let info = ok(&run(r, s, "assembly.info", json!({}))).clone();
    let p = plate(&info);
    let m = ok(&run(r, s, "assembly.measure", json!({}))).clone();
    let vol = m["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["occurrence"] == "plate:1")
        .and_then(|c| c["volume"].as_f64())
        .unwrap();
    (
        p["bbox"]["min"][0].as_f64().unwrap(),
        p["bbox"]["max"][0].as_f64().unwrap(),
        vol,
    )
}

fn adapt(r: &CommandRegistry, s: &mut Session, args: Value) -> Value {
    let mut a = json!({"occurrence": "plate:1", "parameter": "len"});
    for (k, v) in args.as_object().unwrap() {
        a[k] = v.clone();
    }
    ok(&run(r, s, "assembly.adaptive", a)).clone()
}

#[test]
fn the_plate_gets_as_long_as_the_gap_between_the_walls() {
    let w2 = 90.0;
    let (r, mut s, dir) = setup("gap", w2, 0.0);
    // rigid, the 50 mm plate cannot touch both walls 80 apart
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    assert_eq!(info["report"]["ok"], json!(false), "{info}");
    let out = adapt(&r, &mut s, json!({}));
    assert_eq!(out["report"]["ok"], json!(true), "{out}");
    let gap = w2 - WALL_T;
    assert!(near(out["values"]["len"].as_f64().unwrap(), gap), "{out}");
    let (lo, hi, vol) = plate_x(&r, &mut s);
    assert!(
        near(lo, WALL_T) && near(hi, w2),
        "the plate from {lo} to {hi}"
    );
    assert!(near(vol, gap * 20.0 * 20.0), "{vol}");
    // the part's file still says 50
    let file = sf_io::sforge::read(&dir.join("plate.sforge"), None).unwrap();
    let text = serde_json::to_string(&file.model["parameters"]).unwrap();
    assert!(text.contains("\"50"), "{text}");
    // undone, rigid again; redone, adapted
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let (lo, hi, _) = plate_x(&r, &mut s);
    assert!(near(hi - lo, FILE_LEN), "{lo} {hi}");
    ok(&run(&r, &mut s, "session.redo", json!({})));
    let (lo, hi, _) = plate_x(&r, &mut s);
    assert!(near(hi - lo, gap), "{lo} {hi}");
}

#[test]
fn an_offset_shortens_it_a_wall_moved_follows_and_it_keeps_after_save_and_open() {
    let (r, mut s, dir) = setup("offset", 90.0, 5.0);
    let out = adapt(&r, &mut s, json!({}));
    assert_eq!(out["report"]["ok"], json!(true), "{out}");
    let (lo, hi, _) = plate_x(&r, &mut s);
    assert!(near(lo, WALL_T) && near(hi, 85.0), "{lo} {hi}");
    // the second wall moved out to 130: the gap is 120, less the offset
    ok(&run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "wall:2", "position": [130, 0, 0]}),
    ));
    let (lo, hi, vol) = plate_x(&r, &mut s);
    let len = 130.0 - WALL_T - 5.0;
    assert!(near(lo, WALL_T) && near(hi, WALL_T + len), "{lo} {hi}");
    assert!(near(vol, len * 400.0), "{vol}");
    let d = ok(&run(&r, &mut s, "document.save", json!({"path": "frame"})))["doc"].clone();
    ok(&run(&r, &mut s, "document.close", json!({"doc": d})));
    ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": dir.join("frame.sforge").display().to_string()}),
    ));
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    assert_eq!(info["report"]["ok"], json!(true), "{info}");
    assert!(
        near(
            plate(&info)["adaptive"]["values"]["len"].as_f64().unwrap(),
            len
        ),
        "{info}"
    );
    let (lo, hi, _) = plate_x(&r, &mut s);
    assert!(near(hi - lo, len), "{lo} {hi}");
    // no longer adaptive: the file's 50 again, and the mates cannot both be met
    let out = ok(&run(
        &r,
        &mut s,
        "assembly.adaptive",
        json!({"occurrence": "plate:1", "off": true}),
    ))
    .clone();
    assert_eq!(out["report"]["ok"], json!(false), "{out}");
    assert!(plate(&out).get("adaptive").is_none(), "{out}");
    let (lo, hi, _) = plate_x(&r, &mut s);
    assert!(near(hi - lo, FILE_LEN), "{lo} {hi}");
}

#[test]
fn the_most_it_may_be_holds_and_the_constraints_say_they_are_not_met() {
    let (r, mut s, _) = setup("limit", 90.0, 0.0);
    let out = adapt(&r, &mut s, json!({"least": 20, "most": 60}));
    assert!(near(out["values"]["len"].as_f64().unwrap(), 60.0), "{out}");
    assert_eq!(out["report"]["ok"], json!(false), "{out}");
    let (lo, hi, _) = plate_x(&r, &mut s);
    assert!(near(hi - lo, 60.0), "{lo} {hi}");
}

#[test]
fn only_a_part_with_that_parameter_can_adapt() {
    let (r, mut s, _) = setup("refuse", 90.0, 0.0);
    let v = run(
        &r,
        &mut s,
        "assembly.adaptive",
        json!({"occurrence": "plate:1", "parameter": "width"}),
    );
    assert_eq!(v["error"]["code"], json!("unknown_parameter"), "{v}");
    assert!(v["error"]["hint"].as_str().unwrap().contains("len"), "{v}");
    let v = run(
        &r,
        &mut s,
        "assembly.adaptive",
        json!({"occurrence": "plate:1", "parameter": "len", "least": 70, "most": 60}),
    );
    assert_eq!(v["ok"], json!(false), "{v}");
    let v = run(
        &r,
        &mut s,
        "assembly.adaptive",
        json!({"occurrence": "plate:1", "parameter": "len", "off": true}),
    );
    assert_eq!(v["ok"], json!(false), "not adaptive yet: {v}");
}
