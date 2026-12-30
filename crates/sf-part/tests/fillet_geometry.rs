#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Fillets whose volumes follow from the geometry, worked out here and not taken from the
//! kernel: a box corner where three equal rounds meet (a sphere patch), and rounds on an edge
//! that is not a right angle (turning angle `phi`: the round takes `r^2 (tan(phi/2) - phi/2)`
//! of area, times the length). A corner round with a setback is not possible in the kernel
//! (no setback parameter in OpenCASCADE 7.9.3), so the equal-radius corner is the case that is
//! exact and testable.

mod common;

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

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["total_volume"]
        .as_f64()
        .unwrap()
}

fn block(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    ));
}

const BOX: f64 = 40.0 * 30.0 * 20.0;

/// What a round of radius `r` takes along an edge of length `len` where the two faces turn by
/// `phi` (a right angle is `PI / 2`: then this is `(1 - PI / 4) r^2 len`).
fn round_taken(r: f64, len: f64, phi: f64) -> f64 {
    r * r * ((phi / 2.0).tan() - phi / 2.0) * len
}

#[test]
fn three_equal_rounds_meeting_in_a_corner_end_in_a_sphere_patch() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let rad = 5.0;
    ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [{"near": [20, 0, 0]}, {"near": [0, 15, 0]}, {"near": [0, 0, 10]}],
               "radius": rad}),
    ));
    // each cylinder runs from the cube [0, r]^3 at the corner to the far end of its edge; inside
    // the cube the solid is the octant of the ball of radius r about (r, r, r): pi r^3 / 6
    let cylinders = (1.0 - PI / 4.0) * rad * rad * ((40.0 - rad) + (30.0 - rad) + (20.0 - rad));
    let corner = rad.powi(3) * (1.0 - PI / 6.0);
    let want = BOX - cylinders - corner;
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-4 * want, "{got} vs {want}");
    // a plain sum of three separate rounds (what a corner without the sphere patch would give)
    // is clearly different, so the test sees the corner
    let naive = BOX - (1.0 - PI / 4.0) * rad * rad * (40.0 + 30.0 + 20.0);
    assert!((got - naive).abs() > 1.0, "{got} vs {naive}");
}

#[test]
fn rounds_on_an_obtuse_edge_follow_the_turning_angle() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    // a 5 mm chamfer on the top front edge makes two 135 degree edges (turning angle 45 degrees)
    ok(&run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": [{"near": [20, 0, 20]}], "distance": 5}),
    ));
    let chamfered = BOX - 0.5 * 25.0 * 40.0;
    assert!((volume(&r, &mut s) - chamfered).abs() < 1e-6);
    let rad = 8.0;
    ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [{"near": [20, 5, 20]}, {"near": [20, 0, 15]}], "radius": rad}),
    ));
    let want = chamfered - 2.0 * round_taken(rad, 40.0, PI / 4.0);
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-4 * want, "{got} vs {want}");
    // far less than a right angle would take: the formula is the turning angle, not 90 degrees
    assert!(round_taken(rad, 40.0, PI / 4.0) < 0.11 * round_taken(rad, 40.0, PI / 2.0));
}

#[test]
fn a_fillet_between_two_faces_at_an_obtuse_angle_takes_the_same() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": [{"near": [20, 0, 20]}], "distance": 5}),
    ));
    let chamfered = BOX - 0.5 * 25.0 * 40.0;
    let rad = 8.0;
    // the top face and the chamfer face meet along y = 5, z = 20
    ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"kind": "face", "radius": rad,
               "face1": {"near": [20, 20, 20]}, "face2": {"near": [20, 2.5, 17.5]}}),
    ));
    let want = chamfered - round_taken(rad, 40.0, PI / 4.0);
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-4 * want, "{got} vs {want}");
}
