#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Corner reliefs on the folded part and in the flat pattern, called the way an agent calls them.
//! The volume taken out is worked out here: the plate part is `a^2 t` (square) or `pi a^2 / 4 * t`
//! (round, an exact quarter cylinder), and each flange loses a strip `a - g/2` wide that runs `a`
//! across its flat blank: through the bend that is a ring sector of the angle `a / BA * 90`
//! degrees (radii r and r + t), past the bend a box of `(a - BA) t`.

use std::f64::consts::PI;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

const T: f64 = 2.0;
const RAD: f64 = 2.0;
const K: f64 = 0.4;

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

/// A 100 x 50 plate with 90 degree flanges of leg 10 on the bottom and right edges, bent `dir`.
fn two_flanges(dir: &str) -> (CommandRegistry, Session, i64, i64) {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.define",
        json!({"thickness": T, "radius": RAD, "k_factor": K, "material": "steel"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_sheet_base",
        json!({"points": [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]]}),
    ));
    let mut ids = Vec::new();
    for edge in [0, 1] {
        ids.push(
            ok(&run(
                &r,
                &mut s,
                "feature.add_flange",
                json!({"edge": {"index": edge}, "length": 10, "direction": dir}),
            ))["feature"]
                .as_i64()
                .unwrap(),
        );
    }
    (r, s, ids[0], ids[1])
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["bodies"][0]["volume"]
        .as_f64()
        .unwrap()
}

fn flat_area(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "sheetmetal.flat_pattern", json!({})))["area"]
        .as_f64()
        .unwrap()
}

fn ba() -> f64 {
    PI / 2.0 * (RAD + K * T)
}

/// What one flange loses: a strip `w` wide running `a` across its flat blank.
fn flange_part(w: f64, a: f64) -> f64 {
    let phi = a.min(ba()) / ba() * PI / 2.0;
    let sector = phi / 2.0 * ((RAD + T).powi(2) - RAD * RAD);
    w * (sector + (a - ba()).max(0.0) * T)
}

#[test]
fn a_square_corner_relief_takes_its_squares_out_of_the_plate_the_bends_and_the_legs() {
    // 3 stops inside the bend zone (ba = 4.398), 7 runs into the legs
    for (dir, a) in [("up", 3.0), ("up", 7.0), ("down", 3.0), ("down", 7.0)] {
        let (r, mut s, f1, f2) = two_flanges(dir);
        let before = volume(&r, &mut s);
        let area_before = flat_area(&r, &mut s);
        ok(&run(
            &r,
            &mut s,
            "feature.add_corner",
            json!({"flange1": f1, "flange2": f2, "relief": "square", "relief_size": a}),
        ));
        let removed = a * a * T + 2.0 * flange_part(a, a);
        let got = before - volume(&r, &mut s);
        assert!(
            (got - removed).abs() < 1e-6 * removed.max(1.0),
            "{dir} {a}: removed {got} want {removed}"
        );
        let flat = flat_area(&r, &mut s);
        assert!(
            (area_before - flat - 3.0 * a * a).abs() < 1e-9,
            "{dir} {a}: {flat}"
        );
    }
}

#[test]
fn a_round_corner_relief_is_a_true_quarter_cylinder_in_the_plate() {
    let (r, mut s, f1, f2) = two_flanges("up");
    let before = volume(&r, &mut s);
    let a = 3.5;
    ok(&run(
        &r,
        &mut s,
        "feature.add_corner",
        json!({"flange1": f1, "flange2": f2, "relief": "round", "relief_size": a}),
    ));
    let removed = PI * a * a / 4.0 * T + 2.0 * flange_part(a, a);
    let got = before - volume(&r, &mut s);
    assert!((got - removed).abs() < 1e-6, "removed {got} want {removed}");
    // the round part is not the square: a^2 (1 - pi/4) t more stays
    assert!((got - (a * a * T + 2.0 * flange_part(a, a))).abs() > 1.0);
}

#[test]
fn an_open_corner_with_a_relief_cuts_the_seam_and_then_the_relief_beside_it() {
    let (r, mut s, f1, f2) = two_flanges("up");
    let before = volume(&r, &mut s);
    let (a, g) = (5.0, 2.0);
    ok(&run(
        &r,
        &mut s,
        "feature.add_corner",
        json!({"flange1": f1, "flange2": f2, "kind": "open", "gap": g,
               "relief": "square", "relief_size": a}),
    ));
    let cross = PI / 4.0 * ((RAD + T).powi(2) - RAD * RAD) + 10.0 * T;
    let seam = g * cross;
    let removed = seam + a * a * T + 2.0 * flange_part(a - g / 2.0, a);
    let got = before - volume(&r, &mut s);
    assert!((got - removed).abs() < 1e-6, "removed {got} want {removed}");
    // undo takes the corner and its relief away together; redo brings both back
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!((volume(&r, &mut s) - before).abs() < 1e-6);
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!((before - volume(&r, &mut s) - removed).abs() < 1e-6);
}

#[test]
fn the_relief_size_follows_a_parameter_and_a_wrong_relief_is_explained() {
    let (r, mut s, f1, f2) = two_flanges("up");
    let before = volume(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "rel", "expression": "3"}),
    ));
    let c = ok(&run(
        &r,
        &mut s,
        "feature.add_corner",
        json!({"flange1": f1, "flange2": f2, "relief": "square", "relief_size": "rel"}),
    ))["feature"]
        .as_i64()
        .unwrap();
    let want = |a: f64| a * a * T + 2.0 * flange_part(a, a);
    assert!((before - volume(&r, &mut s) - want(3.0)).abs() < 1e-6);
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "rel", "expression": "6"}),
    ));
    assert!((before - volume(&r, &mut s) - want(6.0)).abs() < 1e-6);
    let _ = c;
    // a relief longer than the 14.4 mm blank, and a kind that does not exist
    let (r, mut s, f1, f2) = two_flanges("up");
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_corner",
        json!({"flange1": f1, "flange2": f2, "relief": "square", "relief_size": 15}),
    ));
    assert!(e.contains("shorter than the flat blank"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_corner",
        json!({"flange1": f1, "flange2": f2, "relief": "teardrop"}),
    ));
    assert!(e.contains("none`, `square` or `round"), "{e}");
    // with no size the relief is the thickness
    let before = volume(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_corner",
        json!({"flange1": f1, "flange2": f2, "relief": "square"}),
    ));
    assert!((before - volume(&r, &mut s) - want(T)).abs() < 1e-6);
}
