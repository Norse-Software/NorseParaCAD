#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Emboss and engrave wrapped round a cylinder: the loops of a sketch on a plane parallel to the
//! axis are rolled onto the round face, so a width across the axis becomes the same length of arc.
//!
//! The formula, worked out here: a loop of area A (flat) rolled onto a cylinder of radius R covers
//! the area A of the surface (rolling does not stretch). Lifted by t, the slice at radius rho has
//! the area A rho / R, so the raised volume is the integral of A rho / R from R to R + t:
//! A t (1 + t / 2R). Sunk by t it is the integral from R - t to R: A t (1 - t / 2R).

use std::f64::consts::PI;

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

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1.0)
}

const R: f64 = 10.0;
const CYL: f64 = PI * R * R * 30.0;

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["bodies"][0]["volume"]
        .as_f64()
        .unwrap()
}

/// Whether the part has a face within 0.01 of the point (a box around curved faces is loose, so
/// the faces are asked instead).
fn face_at(r: &CommandRegistry, s: &mut Session, p: [f64; 3]) -> bool {
    let v = run(
        r,
        s,
        "model.faces",
        json!({"where": {"near": p, "within": 0.01}}),
    );
    v["ok"] == json!(true) && !v["result"]["faces"].as_array().unwrap().is_empty()
}

/// The point at radius `rho`, `deg` degrees round from the front (towards -y, where the sketch
/// is) towards +x, at height `z`.
fn round(rho: f64, deg: f64, z: f64) -> [f64; 3] {
    let a = deg.to_radians();
    [rho * a.sin(), -rho * a.cos(), z]
}

/// A cylinder of radius 10 and height 30 on the z axis, a work plane 20 in front of it (y = -20,
/// parallel to the axis), and on it a rectangle from u0 to u1 across and z 10 to 16 up. Returns
/// the sketch and the face of the cylinder's side.
fn cylinder_and_loop(r: &CommandRegistry, s: &mut Session, u0: f64, u1: f64) -> (i64, i64) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": R, "b": 30}),
    ));
    let side = ok(&run(
        r,
        s,
        "model.faces",
        json!({"where": {"type": "cylinder"}}),
    ))["faces"][0]["index"]
        .as_i64()
        .unwrap();
    ok(&run(
        r,
        s,
        "feature.add_workplane",
        json!({"base": "XZ", "offset": 20}),
    ));
    let sk = ok(&run(r, s, "sketch.new", json!({"plane": "Work Plane"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        r,
        s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [u0, 10.0], "corner2": [u1, 16.0]}),
    ));
    (sk, side)
}

fn wrap(r: &CommandRegistry, s: &mut Session, sk: i64, side: i64, mode: &str, depth: f64) -> Value {
    run(
        r,
        s,
        "feature.add_emboss",
        json!({"sketch_id": sk, "face": {"index": side}, "depth": depth, "mode": mode,
               "wrap": true}),
    )
}

#[test]
fn a_wrapped_engraving_takes_a_t_1_minus_t_over_2r() {
    let (r, mut s) = setup();
    // 10 wide (a whole radian of arc at R = 10) and 6 tall: far wider than a projection could
    // carry without squeezing it towards the sides
    let (sk, side) = cylinder_and_loop(&r, &mut s, -5.0, 5.0);
    let v = wrap(&r, &mut s, sk, side, "engrave", 1.0);
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let got = volume(&r, &mut s);
    let want = CYL - 60.0 * 1.0 * (1.0 - 1.0 / (2.0 * R));
    assert!(near(got, want, 1e-6), "{got} against {want}");
    // the floor of the groove at radius 9, in front and 28 degrees round (5 / 10 radians is 28.6)
    for deg in [0.0, 28.0, -28.0] {
        assert!(face_at(&r, &mut s, round(9.0, deg, 13.0)), "{deg}");
    }
    assert!(!face_at(&r, &mut s, round(9.0, 31.0, 13.0)));
    assert!(!face_at(&r, &mut s, round(9.0, 180.0, 13.0)));
}

#[test]
fn a_wrapped_emboss_adds_a_t_1_plus_t_over_2r_on_the_side_facing_the_sketch() {
    let (r, mut s) = setup();
    // half the circumference: 10 pi wide, from 90 degrees one way to 90 degrees the other
    let half = 5.0 * PI;
    let (sk, side) = cylinder_and_loop(&r, &mut s, -half, half);
    let v = wrap(&r, &mut s, sk, side, "emboss", 1.0);
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let got = volume(&r, &mut s);
    let want = CYL + 10.0 * PI * 6.0 * (1.0 + 1.0 / (2.0 * R));
    assert!(near(got, want, 1e-6), "{got} against {want}");
    // the relief wraps the front half (towards y = -20 where the sketch is): its outside, at
    // radius 11, is there in front and up to 89 degrees round either way, not at the back
    for deg in [0.0, 60.0, -60.0, 89.0, -89.0] {
        assert!(face_at(&r, &mut s, round(R + 1.0, deg, 13.0)), "{deg}");
    }
    for deg in [95.0, -95.0, 180.0] {
        assert!(!face_at(&r, &mut s, round(R + 1.0, deg, 13.0)), "{deg}");
    }
}

#[test]
fn the_unrolled_width_is_the_arc_length_a_quarter_turn_reaches_the_side() {
    let (r, mut s) = setup();
    // from the facing line 5 pi across, a quarter of the circumference: the relief runs from the
    // front (y = -11) round to one side (x = +-11) and stops there, at y = 0
    let (sk, side) = cylinder_and_loop(&r, &mut s, 0.0, 5.0 * PI);
    let v = wrap(&r, &mut s, sk, side, "emboss", 1.0);
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let got = volume(&r, &mut s);
    let want = CYL + 5.0 * PI * 6.0 * 1.05;
    assert!(near(got, want, 1e-6), "{got} against {want}");
    // one side only, the quarter from the front to 90 degrees round, whichever way the sketch's
    // first axis runs: the outside at radius 11 is at 45 and 89 degrees on that side only
    let plus = face_at(&r, &mut s, round(R + 1.0, 45.0, 13.0));
    let minus = face_at(&r, &mut s, round(R + 1.0, -45.0, 13.0));
    assert!(plus != minus, "{plus} {minus}");
    let way = if plus { 1.0 } else { -1.0 };
    assert!(face_at(&r, &mut s, round(R + 1.0, way * 89.0, 13.0)));
    assert!(!face_at(&r, &mut s, round(R + 1.0, way * 95.0, 13.0)));
    assert!(!face_at(&r, &mut s, round(R + 1.0, -way * 5.0, 13.0)));
}

#[test]
fn wrapped_and_projected_differ_as_the_formulas_say() {
    // the same 4 x 6 loop engraved 1 deep: rolled, 24 x (1 - 1/20) = 22.8; projected, the
    // dent between radius 9 and 10 over x -2..2 (an integral of sqrt(r^2 - x^2)) is a little more
    // than 24
    let (r, mut s) = setup();
    let (sk, side) = cylinder_and_loop(&r, &mut s, -2.0, 2.0);
    ok(&wrap(&r, &mut s, sk, side, "engrave", 1.0));
    let rolled = CYL - volume(&r, &mut s);
    assert!(near(rolled, 22.8, 1e-6), "{rolled}");
    let (r, mut s) = setup();
    let (sk, side) = cylinder_and_loop(&r, &mut s, -2.0, 2.0);
    ok(&run(
        &r,
        &mut s,
        "feature.add_emboss",
        json!({"sketch_id": sk, "face": {"index": side}, "depth": 1, "mode": "engrave"}),
    ));
    let projected = CYL - volume(&r, &mut s);
    assert!(projected > 24.0 && projected < 26.0, "{projected}");
}

#[test]
fn a_ring_wraps_with_its_hole_and_the_wrap_is_kept_and_edited() {
    let (r, mut s) = setup();
    let (sk, side) = cylinder_and_loop(&r, &mut s, -5.0, 5.0);
    // a circle of radius 2 in the middle of the 10 x 6 loop: the ring is 60 - 4 pi
    ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [0, 13], "radius": 2}),
    ));
    let v = wrap(&r, &mut s, sk, side, "emboss", 0.5);
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let id = ok(&v)["feature"].clone();
    let area = 60.0 - 4.0 * PI;
    let got = volume(&r, &mut s);
    let relief = area * 0.5 * (1.0 + 0.5 / (2.0 * R));
    // (part.measure integrates a round face by a fixed rule; bounded by the rolled circle, a
    // B-spline, that rule is off by under a part in a thousand of the relief, which is all the
    // slack given here: the loops of straight lines above match to a part in a million)
    assert!(
        (got - (CYL + relief)).abs() < 2e-3 * relief,
        "{got} against {}",
        CYL + relief
    );
    let stored = ok(&run(&r, &mut s, "feature.get", json!({"feature": id}))).clone();
    assert_eq!(stored["feature"]["wrap"], json!(true), "{stored}");
    // edited to engrave 0.5: the other formula
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"mode": "engrave"}}),
    ));
    let got = volume(&r, &mut s);
    let relief = area * 0.5 * (1.0 - 0.5 / (2.0 * R));
    assert!(
        (got - (CYL - relief)).abs() < 2e-3 * relief,
        "{got} against {}",
        CYL - relief
    );
}

#[test]
fn plain_errors_for_a_flat_face_a_slanted_sketch_and_a_loop_wider_than_the_cylinder() {
    // a flat face: wrapping needs a round one
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    ));
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [5, 5], "corner2": [15, 10]}),
    ));
    let v = run(
        &r,
        &mut s,
        "feature.add_emboss",
        json!({"sketch_id": sk, "face": {"near": [20, 15, 20]}, "depth": 1, "wrap": true}),
    );
    assert!(v.to_string().contains("needs a round"), "{v}");

    // a sketch square to the axis (on XY, the cylinder standing on z)
    let (r, mut s) = setup();
    let (_, side) = cylinder_and_loop(&r, &mut s, -2.0, 2.0);
    let flat = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": flat, "corner1": [-2, -2], "corner2": [2, 2]}),
    ));
    let v = wrap(&r, &mut s, flat, side, "emboss", 1.0);
    assert!(
        v.to_string().contains("parallel to the cylinder's axis"),
        "{v}"
    );

    // 70 across is more than the circumference of 62.8
    let (r, mut s) = setup();
    let (sk, side) = cylinder_and_loop(&r, &mut s, -35.0, 35.0);
    let v = wrap(&r, &mut s, sk, side, "emboss", 1.0);
    assert!(v.to_string().contains("less than a turn"), "{v}");
}
