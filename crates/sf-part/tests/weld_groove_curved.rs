#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Weld preparations (grooves) along round and curved edges: the rim of a hole in a plate, the
//! end of a pipe and an elliptical hole. The plate taken out is worked out here, not read from the
//! program, and not by Pappus as the program does it:
//!
//! * the hole: each slice at depth `w` loses a ring from the hole's radius out to the radius plus
//!   the groove's width there, so the bevel is a cone frustum (`pi h / 3 (Ra^2 + Ra Rb + Rb^2)`)
//!   less the hole, and the root gap a plain ring;
//! * the pipe end: the integral over the wall of the height taken at each radius, `2 pi rho dz`;
//! * the ellipse: Steiner's formula for the band outside a convex curve, `P d + pi d^2`, at each
//!   depth, with the perimeter `P` from the integral of the ellipse's speed.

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

fn total(r: &CommandRegistry, s: &mut Session) -> f64 {
    bodies(r, s)
        .iter()
        .filter(|b| !b["name"].as_str().unwrap_or("").starts_with("Weld"))
        .map(|b| b["volume"].as_f64().unwrap())
        .sum()
}

fn first_error(r: &CommandRegistry, s: &mut Session) -> String {
    ok(&run(r, s, "part.rebuild", json!({})))["errors"][0]["message"]
        .as_str()
        .unwrap_or("")
        .to_owned()
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs().max(1e-12)
}

const T: f64 = 10.0;
const HOLE: f64 = 20.0;

/// A plate 100 x 100 x 10 with a hole of radius 20 through it in the middle.
fn holed_plate(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 100, "b": 100, "c": T}),
    ));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": HOLE, "b": T, "origin": [50, 50, 0], "operation": "cut"}),
    ));
}

fn hole_groove(bevel: f64, land: f64, gap: f64) -> Value {
    json!({
        "kind": "groove",
        "face": {"near": [5, 5, T]},
        "edges": [{"near": [50.0 + HOLE, 50, T]}],
        "bevel_angle": bevel,
        "root_face": land,
        "root_gap": gap,
    })
}

/// The plate a groove round a hole of radius `r0` takes out, by frustums.
fn hole_oracle(r0: f64, t: f64, bevel: f64, land: f64, gap: f64) -> f64 {
    let (d, tn, h) = (t - land, bevel.to_radians().tan(), gap / 2.0);
    let (ra, rb) = (r0 + h + d * tn, r0 + h);
    let frustum = PI * d / 3.0 * (ra * ra + ra * rb + rb * rb);
    let bevel_part = frustum - PI * r0 * r0 * d;
    let gap_part = PI * ((r0 + h).powi(2) - r0 * r0) * (t - d);
    bevel_part + gap_part
}

#[test]
fn a_groove_round_a_hole_takes_out_the_frustum_the_bevel_and_gap_make() {
    for (bevel, land, gap) in [(30.0, 2.0, 2.0), (45.0, 0.0, 0.0), (20.0, 4.0, 3.0)] {
        let (r, mut s) = setup();
        holed_plate(&r, &mut s);
        let before = total(&r, &mut s);
        let v = run(
            &r,
            &mut s,
            "feature.add_weld",
            hole_groove(bevel, land, gap),
        );
        assert_eq!(ok(&v)["built"], json!(true), "{v}");
        let want = hole_oracle(HOLE, T, bevel, land, gap);
        let got = before - total(&r, &mut s);
        assert!(
            rel(got, want) < 1e-7,
            "{bevel} {land} {gap}: {got} vs {want}"
        );
        let rep = ok(&run(&r, &mut s, "weld.report", json!({}))).clone();
        let w = &rep["welds"][0];
        assert!(
            rel(w["nominal_volume"].as_f64().unwrap(), want) < 1e-9,
            "{w}"
        );
        assert!(rel(w["volume"].as_f64().unwrap(), want) < 1e-7, "{w}");
        assert!(rel(w["length"].as_f64().unwrap(), 2.0 * PI * HOLE) < 1e-9);
        assert!((w["thickness"].as_f64().unwrap() - T).abs() < 1e-5, "{w}");
        assert_eq!(w["curved_edges"], json!(1));
        // the hole's rim at the top is now at radius 20 + gap/2 + (10 - land) tan(bevel)
        let b = &bodies(&r, &mut s)[0];
        assert!(
            (b["bbox"]["max"][2].as_f64().unwrap() - T).abs() < 1e-6,
            "{b}"
        );
    }
}

#[test]
fn the_filler_kept_as_a_bead_is_what_the_groove_took_out() {
    let (r, mut s) = setup();
    holed_plate(&r, &mut s);
    let before = total(&r, &mut s);
    let mut args = hole_groove(30.0, 2.0, 2.0);
    args["bead"] = json!(true);
    ok(&run(&r, &mut s, "feature.add_weld", args));
    let want = hole_oracle(HOLE, T, 30.0, 2.0, 2.0);
    assert!(rel(before - total(&r, &mut s), want) < 1e-7);
    assert!(rel(volume_of(&r, &mut s, "Weld Prep"), want) < 1e-7);
}

/// A tube standing on z = 0: outer radius 30, bore 22, 40 high.
fn tube(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 30, "b": 40, "origin": [0, 0, 0]}),
    ));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 22, "b": 40, "origin": [0, 0, 0], "operation": "cut"}),
    ));
}

#[test]
fn a_bevel_on_a_pipe_end_takes_out_the_height_the_section_gives_at_each_radius() {
    let (r, mut s) = setup();
    tube(&r, &mut s);
    let before = total(&r, &mut s);
    let (bevel, land, gap) = (37.5, 1.5, 2.0);
    // the groove opens in the pipe's outside; the end face is the top ring
    let v = run(
        &r,
        &mut s,
        "feature.add_weld",
        json!({
            "kind": "groove",
            "face": {"near": [30, 0, 20]},
            "edges": [{"near": [0, 30, 40]}],
            "bevel_angle": bevel,
            "root_face": land,
            "root_gap": gap,
        }),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    // at depth w into the wall (radius 30 - w) the end goes down by h + (d - w) tan for w < d,
    // by h past it: integral of 2 pi (30 - w) * height dw
    let (wall, h, tn): (f64, f64, f64) = (8.0, gap / 2.0, f64::to_radians(bevel).tan());
    let d = wall - land;
    let ring = PI * (30.0f64.powi(2) - 22.0f64.powi(2)) * h;
    let bevel_part = 2.0 * PI * tn * (30.0 * d * d / 2.0 - d.powi(3) / 6.0);
    let want = ring + bevel_part;
    let got = before - total(&r, &mut s);
    assert!(rel(got, want) < 1e-7, "{got} vs {want}");
    let rep = ok(&run(&r, &mut s, "weld.report", json!({}))).clone();
    assert!((rep["welds"][0]["thickness"].as_f64().unwrap() - wall).abs() < 1e-5);
    // the pipe now ends at 40 - h
    let b = &bodies(&r, &mut s)[0];
    assert!(
        (b["bbox"]["max"][2].as_f64().unwrap() - (40.0 - h)).abs() < 1e-6,
        "{b}"
    );
}

/// The perimeter of an ellipse with semi-axes a and b, by the integral of its speed.
fn perimeter(a: f64, b: f64) -> f64 {
    let n = 200_000;
    (0..n)
        .map(|i| {
            let t = 2.0 * PI * (i as f64 + 0.5) / n as f64;
            (a * a * t.sin().powi(2) + b * b * t.cos().powi(2)).sqrt() * 2.0 * PI / n as f64
        })
        .sum()
}

#[test]
fn a_groove_round_an_elliptical_hole_follows_steiners_formula_slice_by_slice() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 100, "b": 100, "c": T}),
    ));
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_ellipse",
        json!({"sketch": sk, "center": [50, 50], "major_radius": 20, "minor_radius": 12}),
    ));
    let e = run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": T, "operation": "cut"}),
    );
    assert_eq!(ok(&e)["built"], json!(true), "{e}");
    let before = total(&r, &mut s);
    let (bevel, land, gap) = (30.0, 2.0, 2.0);
    let v = run(
        &r,
        &mut s,
        "feature.add_weld",
        json!({
            "kind": "groove",
            "face": {"near": [5, 5, T]},
            "edges": [{"near": [70, 50, T]}],
            "bevel_angle": bevel,
            "root_face": land,
            "root_gap": gap,
        }),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    // the band outside the hole at depth w is delta(w) wide: P delta + pi delta^2
    let p = perimeter(20.0, 12.0);
    let (d, tn, h) = (T - land, f64::to_radians(bevel).tan(), gap / 2.0);
    let n = 20_000;
    let want: f64 = (0..n)
        .map(|i| {
            let w = T * (i as f64 + 0.5) / n as f64;
            let delta = h + (d - w).max(0.0) * tn;
            (p * delta + PI * delta * delta) * T / n as f64
        })
        .sum();
    let got = before - total(&r, &mut s);
    assert!(rel(got, want) < 1e-3, "{got} vs {want}");
    let rep = ok(&run(&r, &mut s, "weld.report", json!({}))).clone();
    let w = &rep["welds"][0];
    assert!(
        rel(w["nominal_volume"].as_f64().unwrap(), want) < 1e-3,
        "{w} vs {want}"
    );
    // the sketch's ellipse reaches the solid as a spline close to it, not as the exact curve
    assert!(rel(w["length"].as_f64().unwrap(), p) < 1e-3, "{w}");
}

#[test]
fn a_root_face_as_thick_as_the_wall_of_a_round_edge_is_explained() {
    let (r, mut s) = setup();
    holed_plate(&r, &mut s);
    let v = run(&r, &mut s, "feature.add_weld", hole_groove(30.0, 10.0, 2.0));
    assert_eq!(ok(&v)["built"], json!(false), "{v}");
    let e = first_error(&r, &mut s);
    assert!(
        e.contains("root face (10) must be less than the plate thickness"),
        "{e}"
    );
}

#[test]
fn a_groove_round_a_rounded_corner_joins_the_straight_runs_and_the_quarter_ring() {
    let (r, mut s) = setup();
    // 60 x 40 x 10 with its upright corner at (60, 40) rounded with radius 8
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 60, "b": 40, "c": T}),
    ));
    let rr = 8.0;
    ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [{"near": [60, 40, 5]}], "radius": rr}),
    ));
    let before = total(&r, &mut s);
    let (bevel, land, gap) = (30.0, 2.0, 2.0);
    let c = rr * (1.0 - std::f64::consts::FRAC_1_SQRT_2);
    let v = run(
        &r,
        &mut s,
        "feature.add_weld",
        json!({
            "kind": "groove",
            "face": {"near": [30, 20, T]},
            "edges": [{"near": [60, 15, T]}, {"near": [60.0 - c, 40.0 - c, T]}, {"near": [25, 40, T]}],
            "bevel_angle": bevel,
            "root_face": land,
            "root_gap": gap,
        }),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    // straight runs of 32 and 52 lose the section; the round corner, convex, loses at depth w the
    // quarter ring between radius 8 - delta(w) and 8
    let (d, tn, h) = (T - land, f64::to_radians(bevel).tan(), gap / 2.0);
    let section = h * T + 0.5 * d * d * tn;
    let n = 20_000;
    let quarter: f64 = (0..n)
        .map(|i| {
            let w = T * (i as f64 + 0.5) / n as f64;
            let delta = h + (d - w).max(0.0) * tn;
            PI / 4.0 * (rr * rr - (rr - delta).powi(2)) * T / n as f64
        })
        .sum();
    let want = section * (32.0 + 52.0) + quarter;
    let got = before - total(&r, &mut s);
    assert!(rel(got, want) < 1e-6, "{got} vs {want}");
    let rep = ok(&run(&r, &mut s, "weld.report", json!({}))).clone();
    let w = &rep["welds"][0];
    assert_eq!(w["edges"], json!(3));
    assert_eq!(w["curved_edges"], json!(1));
    assert!(
        rel(w["nominal_volume"].as_f64().unwrap(), want) < 1e-6,
        "{w}"
    );
    assert!(rel(w["length"].as_f64().unwrap(), 84.0 + PI * rr / 2.0) < 1e-9);
}
