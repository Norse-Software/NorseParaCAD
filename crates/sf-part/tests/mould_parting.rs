#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Moulds parted at a surface (a stepped line drawn in a sketch, a tilted face) and the runner
//! from the sprue to the gate. Volumes are worked out here from the box sizes: the block is the
//! part's box plus the margin, the cavity is the block above the parting surface less the part
//! above it.

mod common;

use std::f64::consts::PI;
use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0)
}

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

fn bodies(r: &CommandRegistry, s: &mut Session) -> Vec<Value> {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .clone()
}

fn volume_of(r: &CommandRegistry, s: &mut Session, name: &str) -> f64 {
    bodies(r, s)
        .iter()
        .find(|b| b["name"] == name)
        .unwrap_or_else(|| panic!("no body {name}"))["volume"]
        .as_f64()
        .unwrap()
}

fn first_error(r: &CommandRegistry, s: &mut Session) -> String {
    ok(&run(r, s, "part.rebuild", json!({})))["errors"][0]["message"]
        .as_str()
        .unwrap_or("")
        .to_owned()
}

/// A box 40 x 30 x 20 from the origin.
fn block(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    ));
}

fn sketch(r: &CommandRegistry, s: &mut Session, plane: &str) -> i64 {
    ok(&run(r, s, "sketch.new", json!({"plane": plane})))["sketch"]
        .as_i64()
        .unwrap()
}

fn lines(r: &CommandRegistry, s: &mut Session, sk: i64, pts: &[[f64; 2]]) {
    for w in pts.windows(2) {
        ok(&run(
            r,
            s,
            "sketch.add_line",
            json!({"sketch": sk, "from": w[0], "to": w[1]}),
        ));
    }
}

/// A step in the parting line, drawn on XZ (u = x, v = z): z = 10 up to x = 20, then z = 5.
fn stepped(r: &CommandRegistry, s: &mut Session, from: f64, to: f64) -> i64 {
    let sk = sketch(r, s, "XZ");
    lines(
        r,
        s,
        sk,
        &[[from, 10.0], [20.0, 10.0], [20.0, 5.0], [to, 5.0]],
    );
    sk
}

// the block is x -10..50, y -10..40, z -10..30 (margin 10)
const BLOCK: f64 = 60.0 * 50.0 * 40.0;
const PART: f64 = 40.0 * 30.0 * 20.0;

/// The cavity of the step: above z = 10 for x < 20, above z = 5 for x > 20, less the part there.
fn step_cavity() -> f64 {
    let above = 30.0 * 50.0 * (30.0 - 10.0) + 30.0 * 50.0 * (30.0 - 5.0);
    let part = 20.0 * 30.0 * (20.0 - 10.0) + 20.0 * 30.0 * (20.0 - 5.0);
    above - part
}

#[test]
fn a_stepped_parting_line_parts_the_block_at_the_step() {
    for (from, to) in [(-100.0, 100.0), (-5.0, 45.0)] {
        let (r, mut s) = setup();
        block(&r, &mut s);
        // drawn right across, or only part way: the ends are carried on straight
        let sk = stepped(&r, &mut s, from, to);
        let v = run(
            &r,
            &mut s,
            "feature.add_mould_split",
            json!({"parting": "sketch", "parting_sketch": sk, "margin": 10}),
        );
        assert_eq!(ok(&v)["built"], json!(true), "{v}");
        let cavity = step_cavity();
        let core = BLOCK - PART - cavity;
        assert!(
            near(volume_of(&r, &mut s, "Mould Cavity"), cavity),
            "{from}"
        );
        assert!(near(volume_of(&r, &mut s, "Mould Core"), core));
        let rep = ok(&run(&r, &mut s, "mould.report", json!({}))).clone();
        let m = &rep["moulds"][0];
        assert_eq!(m["parting"], json!("sketch"));
        // the draft report still works: the four walls of the part cross the parting line, the
        // top is in the cavity and the bottom in the core, both with full draft
        let problems = m["problem_faces"].as_array().unwrap();
        let crossing = problems.iter().filter(|p| p["side"] == "crosses").count();
        assert_eq!(crossing, 4, "{m}");
        assert_eq!(m["faces_ok"], json!(2), "{m}");
        assert!(near(m["worst_draft"].as_f64().unwrap(), 0.0));
    }
}

#[test]
fn a_tilted_face_parts_the_block_when_it_is_grown_to_cover_it() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    // a helper body whose top is the plane z = 8 + 0.1 x, only 40 wide in y (the block is 50):
    // the face must be grown past its edges to cover the block
    let sk = sketch(&r, &mut s, "XZ");
    lines(
        &r,
        &mut s,
        sk,
        &[
            [-5.0, -60.0],
            [45.0, -60.0],
            [45.0, 8.0 + 4.5],
            [-5.0, 8.0 - 0.5],
            [-5.0, -60.0],
        ],
    );
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 40, "extent": "symmetric", "operation": "new", "body_name": "Helper"}),
    ));
    let v = run(
        &r,
        &mut s,
        "feature.add_mould_split",
        json!({
            "parting": "surface",
            "parting_face": {"near": [25, 5, 10.5]},
            "body_name": "Solid1",
            "margin": 10,
        }),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    // above the plane in the block: 50 x the integral of 30 - (8 + 0.1 x) over x -10..50;
    // the part above it: 30 x the integral of 20 - (8 + 0.1 x) over x 0..40
    let above = 50.0 * (22.0 * 60.0 - 0.05 * (50.0 * 50.0 - 10.0 * 10.0));
    let part = 30.0 * (12.0 * 40.0 - 0.05 * 40.0 * 40.0);
    let cavity = above - part;
    assert!(near(volume_of(&r, &mut s, "Mould Cavity"), cavity));
    assert!(near(
        volume_of(&r, &mut s, "Mould Core"),
        BLOCK - PART - cavity
    ));
}

/// A plane-parted mould at z = 10 with margin 20 and a runner drawn on the parting plane.
fn with_runner(r: &CommandRegistry, s: &mut Session, path: &[[f64; 2]], extra: Value) -> Value {
    block(r, s);
    ok(&run(
        r,
        s,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 10}),
    ));
    let sk = sketch(r, s, "Work Plane");
    lines(r, s, sk, path);
    let mut args = json!({"plane": "XY", "offset": 10, "margin": 20, "runner_sketch": sk});
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    run(r, s, "feature.add_mould_split", args)
}

// the block is x -20..60, y -20..50, z -20..40 with the plane at z = 10
const WIDE: f64 = 80.0 * 70.0;
const CAVITY: f64 = WIDE * 30.0 - 40.0 * 30.0 * 10.0;
const CORE: f64 = WIDE * 30.0 - 40.0 * 30.0 * 10.0;

#[test]
fn a_round_runner_takes_half_its_volume_from_each_half() {
    // straight, 16 long, and an L of 8 + 30: a mitred corner keeps the volume of the centre line
    for (path, length) in [
        (vec![[-18.0, 15.0], [-2.0, 15.0]], 16.0),
        (vec![[-10.0, 45.0], [-10.0, 15.0], [-2.0, 15.0]], 38.0),
    ] {
        let (r, mut s) = setup();
        let v = with_runner(&r, &mut s, &path, json!({"runner_size": 4}));
        assert_eq!(ok(&v)["built"], json!(true), "{v}");
        let cut = PI * 4.0 * 4.0 / 4.0 * length;
        assert!(near(
            volume_of(&r, &mut s, "Mould Cavity"),
            CAVITY - cut / 2.0
        ));
        assert!(near(volume_of(&r, &mut s, "Mould Core"), CORE - cut / 2.0));
        let rep = ok(&run(&r, &mut s, "mould.report", json!({}))).clone();
        let runner = &rep["moulds"][0]["runner"];
        assert!(near(runner["length"].as_f64().unwrap(), length));
        assert!(near(runner["nominal_volume"].as_f64().unwrap(), cut));
        assert!(near(runner["volume_core"].as_f64().unwrap(), cut / 2.0));
        assert!(near(runner["volume_cavity"].as_f64().unwrap(), cut / 2.0));
        // the part is not cut
        assert!(near(volume_of(&r, &mut s, "Solid1"), PART));
    }
}

#[test]
fn a_trapezoid_runner_is_cut_into_one_half_only() {
    for side in ["core", "cavity"] {
        let (r, mut s) = setup();
        let v = with_runner(
            &r,
            &mut s,
            &[[-18.0, 15.0], [-2.0, 15.0]],
            json!({"runner_shape": "trapezoid", "runner_size": 6, "runner_depth": 3, "runner_angle": 10, "runner_side": side}),
        );
        assert_eq!(ok(&v)["built"], json!(true), "{v}");
        // 6 wide at the plane, 3 deep, each wall 3 tan 10 in from the top corner
        let narrow = 6.0 - 2.0 * 3.0 * 10f64.to_radians().tan();
        let cut = 3.0 * (6.0 + narrow) / 2.0 * 16.0;
        let (c, k) = if side == "core" {
            (CAVITY, CORE - cut)
        } else {
            (CAVITY - cut, CORE)
        };
        assert!(near(volume_of(&r, &mut s, "Mould Cavity"), c), "{side}");
        assert!(near(volume_of(&r, &mut s, "Mould Core"), k), "{side}");
    }
}

#[test]
fn mistakes_with_the_surface_or_the_runner_are_said_in_plain_english() {
    // a parting line in a plane that does not hold the pull
    let (r, mut s) = setup();
    block(&r, &mut s);
    let sk = sketch(&r, &mut s, "XY");
    lines(&r, &mut s, sk, &[[-50.0, 10.0], [90.0, 10.0]]);
    let v = run(
        &r,
        &mut s,
        "feature.add_mould_split",
        json!({"parting": "sketch", "parting_sketch": sk}),
    );
    assert_eq!(ok(&v)["built"], json!(false));
    assert!(first_error(&r, &mut s).contains("holds the pull direction"));

    // a closed parting line
    let (r, mut s) = setup();
    block(&r, &mut s);
    let sk = sketch(&r, &mut s, "XZ");
    lines(
        &r,
        &mut s,
        sk,
        &[
            [-5.0, 5.0],
            [45.0, 5.0],
            [45.0, 15.0],
            [-5.0, 15.0],
            [-5.0, 5.0],
        ],
    );
    let v = run(
        &r,
        &mut s,
        "feature.add_mould_split",
        json!({"parting": "sketch", "parting_sketch": sk}),
    );
    assert_eq!(ok(&v)["built"], json!(false));
    assert!(
        first_error(&r, &mut s).contains("closed loop"),
        "{}",
        first_error(&r, &mut s)
    );

    // no surface named
    let (r, mut s) = setup();
    block(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "feature.add_mould_split",
        json!({"parting": "surface"}),
    );
    assert_eq!(v["ok"], json!(false), "{v}");
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("surface_body")
    );

    // a runner whose walls meet, and one that is nowhere near the block
    let (r, mut s) = setup();
    with_runner(
        &r,
        &mut s,
        &[[-18.0, 15.0], [-2.0, 15.0]],
        json!({"runner_shape": "trapezoid", "runner_size": 6, "runner_depth": 20}),
    );
    assert!(first_error(&r, &mut s).contains("the walls meet"));
    let (r, mut s) = setup();
    with_runner(&r, &mut s, &[[500.0, 15.0], [520.0, 15.0]], json!({}));
    assert!(first_error(&r, &mut s).contains("does not reach the mould block"));
}

#[test]
fn a_parting_surface_that_does_not_cover_the_block_is_refused() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    // a small box high above, whose top and one side are copied as a surface body of two faces
    // (two faces are not grown): it covers 20 x 20 of the 60 x 50 block
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 20, "b": 20, "c": 10, "origin": [0, 0, 100], "operation": "new", "body_name": "High"}),
    ));
    let v = run(
        &r,
        &mut s,
        "feature.add_surface",
        json!({"kind": "copy", "faces": [{"near": [10, 10, 110]}, {"near": [20, 10, 105]}]}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let sheet = bodies(&r, &mut s)
        .iter()
        .map(|b| b["name"].as_str().unwrap().to_owned())
        .find(|n| n != "Solid1" && n != "High")
        .unwrap();
    let v = run(
        &r,
        &mut s,
        "feature.add_mould_split",
        json!({"parting": "surface", "surface_body": sheet, "body_name": "Solid1"}),
    );
    assert_eq!(ok(&v)["built"], json!(false), "{v}");
    let e = first_error(&r, &mut s);
    assert!(
        e.contains("does not reach across the whole mould block"),
        "{e}"
    );
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-mould-parting-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_stepped_mould_with_a_runner_survives_undo_redo_saving_and_a_bigger_part() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "h", "expression": "20"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": "h"}),
    ));
    let sk = stepped(&r, &mut s, -100.0, 100.0);
    ok(&run(
        &r,
        &mut s,
        "feature.add_mould_split",
        json!({"parting": "sketch", "parting_sketch": sk, "margin": 10}),
    ));
    let cavity = step_cavity();
    assert!(near(volume_of(&r, &mut s, "Mould Cavity"), cavity));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(
        bodies(&r, &mut s)
            .iter()
            .all(|b| b["name"] != "Mould Cavity")
    );
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!(near(volume_of(&r, &mut s, "Mould Cavity"), cavity));

    let dir = temp_dir("step");
    s.project_dir = Some(dir.clone());
    ok(&run(&r, &mut s, "document.save", json!({"path": "step"})));
    let mut t = Session::new();
    t.project_dir = Some(dir);
    ok(&run(
        &r,
        &mut t,
        "document.open",
        json!({"path": "step.sforge"}),
    ));
    assert!(near(volume_of(&r, &mut t, "Mould Cavity"), cavity));
    // the part 4 taller: the block grows by 4 at the top, and the part above the step by 4
    ok(&run(
        &r,
        &mut t,
        "param.set",
        json!({"name": "h", "expression": "24"}),
    ));
    let taller = cavity + 60.0 * 50.0 * 4.0 - 40.0 * 30.0 * 4.0;
    assert!(near(volume_of(&r, &mut t, "Mould Cavity"), taller));
}

#[test]
fn a_stepped_parting_gives_one_solid_in_each_half_not_two_that_share_a_face() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let sk = stepped(&r, &mut s, -100.0, 100.0);
    let v = run(
        &r,
        &mut s,
        "feature.add_mould_split",
        json!({"parting": "sketch", "parting_sketch": sk, "margin": 10}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let measured = ok(&run(&r, &mut s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .clone();
    for name in ["Mould Cavity", "Mould Core"] {
        let b = measured.iter().find(|b| b["name"] == name).unwrap();
        assert_eq!(b["solids"], json!(1), "{name}: {b}");
    }
    // fusing the pieces loses nothing
    let cavity = step_cavity();
    assert!(near(volume_of(&r, &mut s, "Mould Cavity"), cavity));
    assert!(near(
        volume_of(&r, &mut s, "Mould Core"),
        BLOCK - PART - cavity
    ));
}
