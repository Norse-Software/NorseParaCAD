#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Emboss and engrave: closed loops of a sketch raised from, or sunk into, one face. Volumes are
//! worked out here from the sizes: a 10 x 5 loop engraved to depth d removes 50 d.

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
    (a - b).abs() < 1e-6 * b.abs().max(1.0)
}

fn bodies(r: &CommandRegistry, s: &mut Session) -> Vec<Value> {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .clone()
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    bodies(r, s)
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum()
}

fn sketch_rect(
    r: &CommandRegistry,
    s: &mut Session,
    plane: &str,
    c1: [f64; 2],
    c2: [f64; 2],
) -> i64 {
    let sk = ok(&run(r, s, "sketch.new", json!({"plane": plane})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        r,
        s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": c1, "corner2": c2}),
    ));
    sk
}

/// A 40 x 30 box of height `h` (a parameter, 20 to begin with).
fn the_box(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "param.set",
        json!({"name": "hgt", "expression": "20"}),
    ));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": "hgt"}),
    ));
}

const TOP: [f64; 3] = [20.0, 15.0, 20.0];
const BOX: f64 = 40.0 * 30.0 * 20.0;

#[test]
fn engraving_a_10_by_5_loop_to_depth_1_5_takes_75_out_of_the_top() {
    let (r, mut s) = setup();
    the_box(&r, &mut s);
    let sk = sketch_rect(&r, &mut s, "XY", [5.0, 5.0], [15.0, 10.0]);
    let v = run(
        &r,
        &mut s,
        "feature.add_emboss",
        json!({"sketch_id": sk, "face": {"near": TOP}, "depth": 1.5, "mode": "engrave"}),
    );
    assert_eq!(ok(&v)["name"], json!("Engrave"));
    assert!(near(volume(&r, &mut s), BOX - 50.0 * 1.5), "{v}");
    // nothing stands out: the top is still at 20 and the floor of the pocket is at 18.5
    let b = &bodies(&r, &mut s)[0];
    assert!((b["bbox"]["max"][2].as_f64().unwrap() - 20.0).abs() < 1e-5);
    assert_eq!(b["solids"], json!(1));
}

#[test]
fn embossing_the_same_loop_raises_it_by_the_depth() {
    let (r, mut s) = setup();
    the_box(&r, &mut s);
    let sk = sketch_rect(&r, &mut s, "XY", [5.0, 5.0], [15.0, 10.0]);
    ok(&run(
        &r,
        &mut s,
        "feature.add_emboss",
        json!({"sketch_id": sk, "face": {"near": TOP}, "depth": 2}),
    ));
    assert!(near(volume(&r, &mut s), BOX + 50.0 * 2.0));
    let b = &bodies(&r, &mut s)[0];
    assert!((b["bbox"]["max"][2].as_f64().unwrap() - 22.0).abs() < 1e-5);
}

#[test]
fn a_loop_with_a_hole_in_it_embosses_the_ring_only() {
    let (r, mut s) = setup();
    the_box(&r, &mut s);
    let sk = sketch_rect(&r, &mut s, "XY", [5.0, 5.0], [25.0, 25.0]);
    ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [15, 15], "radius": 4}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_emboss",
        json!({"sketch_id": sk, "face": {"near": TOP}, "depth": 1}),
    ));
    let ring = 20.0 * 20.0 - std::f64::consts::PI * 16.0;
    assert!(near(volume(&r, &mut s), BOX + ring));
}

#[test]
fn on_a_round_face_the_relief_follows_the_surface() {
    let (r, mut s) = setup();
    // a cylinder of radius 10 and height 30 about the z axis
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 30}),
    ));
    let side = ok(&run(
        &r,
        &mut s,
        "model.faces",
        json!({"where": {"type": "cylinder"}}),
    ))["faces"][0]["index"]
        .as_i64()
        .unwrap();
    // a work plane in front of the cylinder (y = -20), a loop 4 wide (x -2..2) and 6 tall (z 10..16)
    ok(&run(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"base": "XZ", "offset": 20}),
    ));
    let sk = sketch_rect(&r, &mut s, "Work Plane", [-2.0, 10.0], [2.0, 16.0]);
    let cyl = std::f64::consts::PI * 100.0 * 30.0;
    let v = run(
        &r,
        &mut s,
        "feature.add_emboss",
        json!({"sketch_id": sk, "face": {"index": side}, "depth": 1, "mode": "engrave"}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    // between radius 9 and 10 over x -2..2: the integral of sqrt(r^2 - x^2) from -2 to 2 is
    // x*sqrt(r^2-x^2)/2 + r^2*asin(x/r)/2 taken at the ends
    let area = |rad: f64| {
        let x: f64 = 2.0;
        2.0 * (x * (rad * rad - x * x).sqrt() / 2.0 + rad * rad * (x / rad).asin() / 2.0)
    };
    let removed = 6.0 * (area(10.0) - area(9.0));
    let got = volume(&r, &mut s);
    assert!(
        (got - (cyl - removed)).abs() < 1e-4,
        "{got} vs {}",
        cyl - removed
    );
    // one dent only, and a little more than the flat 4 x 6 x 1 of a flat face
    assert!(removed > 24.0 && removed < 26.0, "{removed}");
}

#[test]
fn the_face_is_found_again_when_the_box_grows() {
    let (r, mut s) = setup();
    the_box(&r, &mut s);
    let sk = sketch_rect(&r, &mut s, "XY", [5.0, 5.0], [15.0, 10.0]);
    ok(&run(
        &r,
        &mut s,
        "feature.add_emboss",
        json!({"sketch_id": sk, "face": {"near": TOP}, "depth": 1.5, "mode": "engrave"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "hgt", "expression": "26"}),
    ));
    let want = 40.0 * 30.0 * 26.0 - 75.0;
    assert!(near(volume(&r, &mut s), want), "{}", volume(&r, &mut s));
}

#[test]
fn plain_errors_for_a_loop_that_misses_the_face_and_a_depth_that_is_not_positive() {
    let (r, mut s) = setup();
    the_box(&r, &mut s);
    // a loop far outside the top face
    let far = sketch_rect(&r, &mut s, "XY", [100.0, 100.0], [110.0, 105.0]);
    let v = run(
        &r,
        &mut s,
        "feature.add_emboss",
        json!({"sketch_id": far, "face": {"near": TOP}, "depth": 1}),
    );
    assert!(v.to_string().contains("does not lie over the face"), "{v}");
    let sk = sketch_rect(&r, &mut s, "XY", [5.0, 5.0], [15.0, 10.0]);
    let v = run(
        &r,
        &mut s,
        "feature.add_emboss",
        json!({"sketch_id": sk, "face": {"near": TOP}, "depth": 0}),
    );
    assert!(v.to_string().contains("depth must be positive"), "{v}");
    let v = run(&r, &mut s, "feature.add_emboss", json!({"sketch_id": sk}));
    assert_eq!(v["ok"], json!(false), "{v}");
    assert!(v.to_string().contains("which face"), "{v}");
}

#[test]
fn with_two_bodies_only_the_one_that_owns_the_face_is_changed() {
    let (r, mut s) = setup();
    the_box(&r, &mut s);
    // a second box of 10 x 10 x 10 apart from the first, its top at z = 10
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 10, "b": 10, "c": 10, "origin": [100, 0, 0], "operation": "new"}),
    ));
    let sk = sketch_rect(&r, &mut s, "XY", [102.0, 2.0], [108.0, 6.0]);
    ok(&run(
        &r,
        &mut s,
        "feature.add_emboss",
        json!({"sketch_id": sk, "face": {"near": [105, 5, 10]}, "depth": 1, "mode": "engrave"}),
    ));
    let mut v: Vec<f64> = bodies(&r, &mut s)
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .collect();
    v.sort_by(f64::total_cmp);
    assert!(near(v[0], 1000.0 - 24.0) && near(v[1], BOX), "{v:?}");
}
