#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cuts through a sheet-metal part from drawn outlines (`feature.add_sheet_cut`), called the way an
//! agent calls them. The removed volume is worked out here by hand: area x thickness on the plate
//! and the legs, and in a bend area x thickness x (r + t/2) / (r + K t) (the material between the
//! radii r and r + t over the angle that the neutral line at r + K t gives the flat length); the
//! areas of the pieces of a diamond are triangles, and a circle drawn with n straight pieces has
//! the area n/2 r^2 sin(2 pi / n).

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
    (r, Session::new())
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn refused(v: &Value) -> String {
    assert_eq!(v["ok"], json!(false), "{v}");
    format!("{} {}", v["error"]["code"], v["error"]["message"])
}

const T: f64 = 2.0;
const R: f64 = 2.0;
const LEG: f64 = 20.0;

/// A 100 x 60 plate of 2 mm, r = 2, with a flange bent `angle` degrees `direction` on the bottom
/// edge (y = 0, outward is -y) with a straight leg of 20. Returns the flange's id.
fn part(k: f64, angle: f64, direction: &str) -> (CommandRegistry, Session, i64) {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.define",
        json!({"thickness": T, "radius": R, "k_factor": k, "material": "steel"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_sheet_base",
        json!({"points": [[0.0, 0.0], [100.0, 0.0], [100.0, 60.0], [0.0, 60.0]]}),
    ));
    let f = ok(&run(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"index": 0}, "length": LEG, "angle": angle, "direction": direction}),
    ))["feature"]
        .as_i64()
        .unwrap();
    (r, s, f)
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["bodies"][0]["volume"]
        .as_f64()
        .unwrap()
}

fn flat(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "sheetmetal.flat_pattern", json!({}))).clone()
}

/// the neutral length of a bend, worked out here
fn ba(angle: f64, k: f64) -> f64 {
    angle.to_radians() * (R + k * T)
}

/// how much more material a unit of flat area holds in a bend than on the plate
fn bend_factor(k: f64) -> f64 {
    (R + T / 2.0) / (R + k * T)
}

fn ngon_area(radius: f64, n: f64) -> f64 {
    n / 2.0 * radius * radius * (2.0 * PI / n).sin()
}

fn first_warning(v: &Value) -> String {
    v["warnings"]
        .as_array()
        .and_then(|w| w.first())
        .map(|w| w.to_string())
        .unwrap_or_default()
}

fn add_cut(r: &CommandRegistry, s: &mut Session, args: Value) -> Value {
    let v = run(r, s, "feature.add_sheet_cut", args);
    let res = ok(&v).clone();
    assert_eq!(res["built"], json!(true), "{v} {}", first_warning(&v));
    res
}

fn new_sketch(r: &CommandRegistry, s: &mut Session, args: Value) -> i64 {
    ok(&run(r, s, "sketch.new", args))["sketch"]
        .as_i64()
        .unwrap()
}

/// the corners of a polygon of the flat pattern's hole list
fn hole_box(h: &Value) -> ([f64; 2], [f64; 2]) {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in h["polygon"].as_array().unwrap() {
        for k in 0..2 {
            let c = p[k].as_f64().unwrap();
            lo[k] = lo[k].min(c);
            hi[k] = hi[k].max(c);
        }
    }
    (lo, hi)
}

fn holes(p: &Value) -> Vec<Value> {
    p["holes"].as_array().unwrap().clone()
}

// ------------------------------------------------------------------ on the plate

#[test]
fn a_rectangle_on_the_plate_takes_area_times_thickness_and_is_a_hole_in_the_flat_pattern() {
    let (r, mut s, _) = part(0.4, 90.0, "up");
    let before = volume(&r, &mut s);
    let area_before = flat(&r, &mut s)["area"].as_f64().unwrap();
    add_cut(
        &r,
        &mut s,
        json!({"points": [[40.0, 20.0], [60.0, 20.0], [60.0, 35.0], [40.0, 35.0]]}),
    );
    let got = before - volume(&r, &mut s);
    assert!((got - 20.0 * 15.0 * T).abs() < 1e-6, "{got}");
    let p = flat(&r, &mut s);
    assert!(
        (area_before - p["area"].as_f64().unwrap() - 300.0).abs() < 1e-9,
        "{p}"
    );
    let h = holes(&p);
    assert_eq!(h.len(), 1, "{p}");
    assert_eq!(hole_box(&h[0]), ([40.0, 20.0], [60.0, 35.0]));
}

#[test]
fn a_circle_and_an_l_shape_in_one_sketch_on_the_plate_are_two_holes() {
    let (r, mut s, _) = part(0.4, 90.0, "up");
    let before = volume(&r, &mut s);
    let sk = new_sketch(&r, &mut s, json!({}));
    ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [25.0, 30.0], "radius": 8.0}),
    ));
    // an L: not convex, but wholly on the plate
    ok(&run(
        &r,
        &mut s,
        "sketch.add_polyline",
        json!({"sketch": sk, "points": [[50.0, 10.0], [80.0, 10.0], [80.0, 20.0], [60.0, 20.0],
                                         [60.0, 45.0], [50.0, 45.0]], "closed": true}),
    ));
    add_cut(&r, &mut s, json!({"sketch_id": sk}));
    let l_area = 30.0 * 10.0 + 10.0 * 25.0;
    let want = (ngon_area(8.0, 96.0) + l_area) * T;
    let got = before - volume(&r, &mut s);
    assert!((got - want).abs() < 1e-4, "{got} want {want}");
    assert_eq!(holes(&flat(&r, &mut s)).len(), 2);
}

// ------------------------------------------------------------------ across a bend

/// A diamond (a square on its corner) of half-diagonal `d` centred on the middle of the bend zone
/// at x = 50: its tips reach `d - BA/2` into the plate and into the leg, and the rest is in the
/// bend. A tip of height `k` is a triangle of area `k^2`.
fn diamond_case(k: f64, direction: &str) {
    let (r, mut s, _) = part(k, 90.0, direction);
    let before = volume(&r, &mut s);
    let b = ba(90.0, k);
    let d = 6.0;
    let c = -b / 2.0;
    add_cut(
        &r,
        &mut s,
        json!({"points": [[50.0, c - d], [50.0 + d, c], [50.0, c + d], [50.0 - d, c]]}),
    );
    let tip = (d - b / 2.0).powi(2);
    let in_bend = 2.0 * d * d - 2.0 * tip;
    let want = 2.0 * tip * T + in_bend * T * bend_factor(k);
    let got = before - volume(&r, &mut s);
    // the walls in the bend are ruled between sections at most 2 degrees apart
    assert!(
        (got - want).abs() < 2e-3 * want,
        "{direction} K {k}: removed {got}, by hand {want}"
    );
    let p = flat(&r, &mut s);
    let h = holes(&p);
    assert_eq!(h.len(), 1);
    let (lo, hi) = hole_box(&h[0]);
    assert!(
        (lo[1] - (c - d)).abs() < 1e-9 && (hi[1] - (c + d)).abs() < 1e-9,
        "{lo:?} {hi:?}"
    );
    assert!((h[0]["area"].as_f64().unwrap() - 2.0 * d * d).abs() < 1e-9);
}

#[test]
fn a_diamond_across_an_up_bend_with_k_half_takes_area_times_thickness() {
    // K = 0.5: the neutral line is the middle, so the bend holds as much per flat area as the plate
    diamond_case(0.5, "up");
}

#[test]
fn a_diamond_across_an_up_bend_with_k_03_takes_more_in_the_bend() {
    diamond_case(0.3, "up");
}

#[test]
fn a_diamond_across_a_down_bend_follows_the_same_rule() {
    diamond_case(0.3, "down");
}

#[test]
fn a_circle_over_a_bend_of_120_degrees_takes_its_area_times_thickness_with_k_half() {
    let (r, mut s, _) = part(0.5, 120.0, "up");
    let before = volume(&r, &mut s);
    let b = ba(120.0, 0.5);
    let sk = new_sketch(&r, &mut s, json!({}));
    ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [30.0, -b / 2.0], "radius": 5.0}),
    ));
    add_cut(&r, &mut s, json!({"sketch_id": sk}));
    let want = ngon_area(5.0, 96.0) * T;
    let got = before - volume(&r, &mut s);
    assert!((got - want).abs() < 2e-3 * want, "{got} want {want}");
}

#[test]
fn a_slot_across_a_bend_of_120_degrees_is_cut_through_the_whole_bend() {
    // the slot has corners only on the plate and the leg: the bend gets sections of its own
    let (r, mut s, _) = part(0.5, 120.0, "up");
    let before = volume(&r, &mut s);
    let b = ba(120.0, 0.5);
    add_cut(
        &r,
        &mut s,
        json!({"points": [[45.0, 3.0], [45.0, -(b + 3.0)], [55.0, -(b + 3.0)], [55.0, 3.0]]}),
    );
    let want = 10.0 * (b + 6.0) * T;
    let got = before - volume(&r, &mut s);
    assert!((got - want).abs() < 1e-3 * want, "{got} want {want}");
}

// ------------------------------------------------------------------ on a leg

#[test]
fn a_circle_drawn_on_the_face_of_a_leg_goes_into_that_flange_s_flat_blank() {
    let (r, mut s, _) = part(0.4, 90.0, "up");
    let before = volume(&r, &mut s);
    // the inner face of the standing leg is the plane y = -r = -2; the sketch's x runs along -x
    // from x = 100 and its y up from z = t + r = 4 (the frame sketch.new reports)
    let v = ok(&run(
        &r,
        &mut s,
        "sketch.new",
        json!({"face": {"near": [50.0, -2.0, 14.0]}}),
    ))
    .clone();
    assert_eq!(v["frame"]["origin"], json!([100.0, -2.0, 4.0]), "{v}");
    assert_eq!(v["frame"]["x"], json!([-1.0, 0.0, 0.0]), "{v}");
    let sk = v["sketch"].as_i64().unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [50.0, 10.0], "radius": 4.0}),
    ));
    add_cut(&r, &mut s, json!({"sketch_id": sk}));
    let got = before - volume(&r, &mut s);
    let want = ngon_area(4.0, 96.0) * T;
    assert!((got - want).abs() < 1e-4, "{got} want {want}");
    // 10 up the leg is BA + 10 out from the edge in the flat pattern
    let p = flat(&r, &mut s);
    let (lo, hi) = hole_box(&holes(&p)[0]);
    let y = -(ba(90.0, 0.4) + 10.0);
    assert!(
        (lo[0] - 46.0).abs() < 1e-6 && (hi[0] - 54.0).abs() < 1e-6,
        "{lo:?} {hi:?}"
    );
    assert!(
        (lo[1] - (y - 4.0)).abs() < 1e-6 && (hi[1] - (y + 4.0)).abs() < 1e-6,
        "{lo:?} {hi:?}"
    );
}

// ------------------------------------------------------------------ refused

#[test]
fn a_cut_that_reaches_past_the_blank_or_meets_another_cut_is_refused() {
    let (r, mut s, _) = part(0.4, 90.0, "up");
    // past the right side of the plate: a notch, not a hole
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_sheet_cut",
        json!({"points": [[90.0, 20.0], [110.0, 20.0], [110.0, 30.0], [90.0, 30.0]]}),
    ));
    assert!(e.contains("not wholly inside the flat blank"), "{e}");
    // past the free end of the leg
    let end = -(ba(90.0, 0.4) + LEG);
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_sheet_cut",
        json!({"points": [[40.0, end - 1.0], [50.0, end - 1.0], [50.0, end + 5.0], [40.0, end + 5.0]]}),
    ));
    assert!(e.contains("not wholly inside the flat blank"), "{e}");
    add_cut(
        &r,
        &mut s,
        json!({"points": [[40.0, 20.0], [60.0, 20.0], [60.0, 35.0], [40.0, 35.0]]}),
    );
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_sheet_cut",
        json!({"points": [[55.0, 30.0], [70.0, 30.0], [70.0, 40.0], [55.0, 40.0]]}),
    ));
    assert!(e.contains("overlaps"), "{e}");
}

#[test]
fn an_l_over_the_bend_is_cut_in_three_pieces_and_a_u_that_falls_apart_is_refused() {
    let k = 0.4;
    let (r, mut s, _) = part(k, 90.0, "up");
    let before = volume(&r, &mut s);
    // an L: its foot is in the plate, its stem runs over the bend into the leg
    add_cut(
        &r,
        &mut s,
        json!({"points": [[40.0, -10.0], [50.0, -10.0], [50.0, 5.0], [70.0, 5.0], [70.0, 10.0], [40.0, 10.0]]}),
    );
    let b = ba(90.0, k);
    let plate = 10.0 * 5.0 + 30.0 * 5.0;
    let leg = 10.0 * (10.0 - b);
    let want = (plate + leg) * T + 10.0 * b * T * bend_factor(k);
    let got = before - volume(&r, &mut s);
    assert!((got - want).abs() < 2e-3 * want, "{got} want {want}");
    // a U with its two arms over the bend: in the bend it is two pieces side by side
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_sheet_cut",
        json!({"points": [[10.0, -10.0], [30.0, -10.0], [30.0, 10.0], [26.0, 10.0], [26.0, -6.0],
                          [14.0, -6.0], [14.0, 10.0], [10.0, 10.0]]}),
    ));
    assert!(e.contains("split it"), "{e}");
    // a comb: one bar in the bend, two teeth into the plate, which fall apart there
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_sheet_cut",
        json!({"points": [[10.0, -3.0], [30.0, -3.0], [30.0, 10.0], [26.0, 10.0], [26.0, 0.0],
                          [14.0, 0.0], [14.0, 10.0], [10.0, 10.0]]}),
    ));
    assert!(e.contains("falls apart"), "{e}");
}

#[test]
fn a_hole_near_the_free_end_of_the_leg_stays_inside_the_leg() {
    let k = 0.4;
    let (r, mut s, _) = part(k, 90.0, "up");
    let before = volume(&r, &mut s);
    let b = ba(90.0, k);
    // 15 to 19.5 up the 20 mm leg: only half a millimetre is left above it
    add_cut(
        &r,
        &mut s,
        json!({"points": [[60.0, -(b + 15.0)], [60.0, -(b + 19.5)], [75.0, -(b + 19.5)], [75.0, -(b + 15.0)]]}),
    );
    let got = before - volume(&r, &mut s);
    assert!((got - 15.0 * 4.5 * T).abs() < 1e-6, "{got}");
    // the leg still stands t + r + 20 above the underside
    let top = ok(&run(&r, &mut s, "part.measure", json!({})))["bodies"][0]["bbox"]["max"][2]
        .as_f64()
        .unwrap();
    assert!((top - (T + R + LEG)).abs() < 1e-6, "{top}");
}

#[test]
fn a_sketch_on_a_plane_that_is_neither_the_base_nor_a_leg_is_refused() {
    let (r, mut s, _) = part(0.4, 90.0, "up");
    let sk = new_sketch(&r, &mut s, json!({"plane": "YZ"}));
    ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [30.0, 1.0], "radius": 0.5}),
    ));
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_sheet_cut",
        json!({"sketch_id": sk}),
    ));
    assert!(e.contains("parallel to the base"), "{e}");
}

#[test]
fn a_sheet_cut_is_undone_and_survives_save_and_open() {
    let (r, mut s, _) = part(0.4, 90.0, "up");
    let before = volume(&r, &mut s);
    add_cut(
        &r,
        &mut s,
        json!({"points": [[40.0, 20.0], [60.0, 20.0], [60.0, 35.0], [40.0, 35.0]]}),
    );
    let cut = volume(&r, &mut s);
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!((volume(&r, &mut s) - before).abs() < 1e-6);
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!((volume(&r, &mut s) - cut).abs() < 1e-6);
    let dir = std::env::temp_dir().join(format!("sf-sheet-cut-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    s.project_dir = Some(dir.clone());
    ok(&run(&r, &mut s, "document.save", json!({"path": "c"})));
    let (r2, mut s2) = setup();
    s2.project_dir = Some(dir.clone());
    ok(&run(
        &r2,
        &mut s2,
        "document.open",
        json!({"path": "c.sforge"}),
    ));
    assert!((volume(&r2, &mut s2) - cut).abs() < 1e-6);
    assert_eq!(holes(&flat(&r2, &mut s2)).len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
