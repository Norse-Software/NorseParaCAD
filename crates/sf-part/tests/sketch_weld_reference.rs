#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Tester feedback, 3 Nov 2026: a centre rectangle drawn on the origin with `weld` is held
//! there (2 degrees of freedom: width and height; none once both are dimensioned), and a
//! dimension given with `reference_if_over` that would over-constrain the sketch becomes a
//! reference dimension instead of a conflict. The counts are worked out here by hand.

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
    assert_eq!(r.call(&mut s, "part.new", json!({})).0["ok"], json!(true));
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn dof(v: &Value) -> u64 {
    v["result"]["status"]["degrees_of_freedom"]
        .as_u64()
        .unwrap()
}

fn new_sketch(r: &CommandRegistry, s: &mut Session) -> i64 {
    ok(&run(r, s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap()
}

/// The four corners of the rectangle just drawn, in the order of its lines.
fn corners(v: &Value) -> Vec<u64> {
    v["result"]["points"]
        .as_array()
        .unwrap()
        .iter()
        .take(4)
        .map(|p| p.as_u64().unwrap())
        .collect()
}

#[test]
fn a_welded_centre_rectangle_on_the_origin_leaves_width_and_height_and_then_nothing() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    // as before, without weld: centre (2) + width and height (2) are free
    let loose = run(
        &r,
        &mut s,
        "sketch.add_rectangle_center",
        json!({"sketch": sk, "center": [100, 100], "corner": [110, 105]}),
    );
    assert_eq!(dof(&loose), 4);
    let sk = new_sketch(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "sketch.add_rectangle_center",
        json!({"sketch": sk, "center": [0, 0], "corner": [20, 10], "weld": true}),
    );
    assert_eq!(dof(&v), 2, "{v}");
    let c = corners(&v);
    let w = run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance", "points": [c[0], c[1]], "value": 50,
               "reference_if_over": true}),
    );
    assert_eq!(dof(&w), 1);
    assert_eq!(w["result"]["driving"], json!(true));
    assert!(w["result"]["made_reference"].is_null());
    let h = run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance", "points": [c[1], c[2]], "value": 30,
               "reference_if_over": true}),
    );
    assert_eq!(dof(&h), 0);
    assert_eq!(h["result"]["status"]["fully_constrained"], json!(true));
    // a third one on the top side would fight the width: it reports 50 instead
    let top = run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance", "points": [c[2], c[3]], "value": 70,
               "reference_if_over": true}),
    );
    let res = ok(&top);
    assert_eq!(res["made_reference"], json!(true));
    assert_eq!(res["driving"], json!(false));
    assert_eq!(res["status"]["solved"], json!(true));
    assert!(
        res["status"]["conflicting_constraints"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk}))).clone();
    let made = info["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|k| k["id"] == res["constraint"])
        .unwrap()
        .clone();
    assert!(
        (made["value"].as_f64().unwrap() - 50.0).abs() < 1e-6,
        "{made}"
    );
    // without the flag the same dimension conflicts, as an agent asked for it
    let fight = run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance", "points": [c[3], c[0]], "value": 40}),
    );
    assert_eq!(fight["result"]["driving"], json!(true));
    assert!(
        !fight["result"]["status"]["conflicting_constraints"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn weld_ties_a_circle_a_rectangle_corner_an_arc_and_a_polygon_to_the_origin() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let circle = run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [0, 0], "radius": 5, "weld": true}),
    );
    // only the radius is free
    assert_eq!(dof(&circle), 1);
    let sk = new_sketch(&r, &mut s);
    let rect = run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [30, 20], "weld": true}),
    );
    // 3 free corners (6) - 4 = 2
    assert_eq!(dof(&rect), 2);
    let sk = new_sketch(&r, &mut s);
    let arc = run(
        &r,
        &mut s,
        "sketch.add_arc",
        json!({"sketch": sk, "center": [0, 0], "radius": 10, "start_deg": 0, "end_deg": 90,
               "weld": true}),
    );
    // two free ends (4) and the radius (1) - two ends on the radius (2) = 3
    assert_eq!(dof(&arc), 3);
    let sk = new_sketch(&r, &mut s);
    let poly = run(
        &r,
        &mut s,
        "sketch.add_polygon",
        json!({"sketch": sk, "center": [0, 0], "radius": 10, "sides": 6, "weld": true}),
    );
    // size and turn
    assert_eq!(dof(&poly), 2);
}
