#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A bend about a sketch line added after flanges on the edge that folds: the flanges ride on the
//! bend's leg (they move to its free end). The folded part is compared with the same part built the
//! other way round (bend first, flange on its end), and with numbers worked out here by hand: the
//! bend allowance BA = angle * (r + K t), quarter rings for the bends, boxes for the legs, and the
//! height and reach of the folded part from the radii and the legs.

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
const K: f64 = 0.4;

/// 100 x 50, 2 mm, r = 2, K = 0.4. Edge 1 is the right side (x = 100).
fn plate() -> (CommandRegistry, Session) {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.define",
        json!({"thickness": T, "radius": R, "k_factor": K, "material": "steel"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_sheet_base",
        json!({"points": [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]]}),
    ));
    (r, s)
}

fn id(v: &Value) -> i64 {
    let res = ok(v);
    assert_eq!(res["built"], json!(true), "{v}");
    res["feature"].as_i64().unwrap()
}

fn body(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "part.measure", json!({})))["bodies"][0].clone()
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

fn ba90() -> f64 {
    PI / 2.0 * (R + K * T)
}

/// a quarter ring of radii r and r + t, 50 long
fn quarter() -> f64 {
    50.0 * PI / 4.0 * ((R + T).powi(2) - R * R)
}

/// The part with a 10 mm flange on the right side, then a bend about x = 70, both up 90.
fn flange_then_bend() -> (CommandRegistry, Session, i64, i64) {
    let (r, mut s) = plate();
    let fl = id(&run(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"index": 1}, "length": 10}),
    ));
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({})))["sketch"].clone();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [70.0, -5.0], "to": [70.0, 60.0]}),
    ));
    let b = id(&run(
        &r,
        &mut s,
        "feature.add_bend",
        json!({"sketch_id": sk, "angle": 90}),
    ));
    (r, s, fl, b)
}

#[test]
fn a_flange_on_the_folded_edge_rides_on_the_bend_and_matches_the_part_built_the_other_way() {
    let (r, mut s, _, _) = flange_then_bend();
    let got = body(&r, &mut s);
    // by hand: the plate keeps 70 - BA/2, the bend's leg is 30 - BA/2, then the flange's 10
    let kept = 70.0 - ba90() / 2.0;
    let leg = 30.0 - ba90() / 2.0;
    let want = kept * 50.0 * T + 2.0 * quarter() + leg * 50.0 * T + 10.0 * 50.0 * T;
    assert!((f(&got["volume"]) - want).abs() < 1e-3, "{got} want {want}");
    // the leg stands at x = plate + r .. plate + r + t, up to t + r + leg; the flange turns back
    // over the plate, its outside r + t higher
    let max = &got["bbox"]["max"];
    assert!((f(&max[0]) - (kept + R + T)).abs() < 1e-6, "{got}");
    assert!((f(&max[2]) - (2.0 * (T + R) + leg)).abs() < 1e-6, "{got}");
    // the same part, the bend first and the flange put on its end
    let (r2, mut s2) = plate();
    let b = id(&run(
        &r2,
        &mut s2,
        "feature.add_bend",
        json!({"line": [[70.0, 0.0], [70.0, 50.0]], "angle": 90}),
    ));
    id(&run(
        &r2,
        &mut s2,
        "feature.add_flange",
        json!({"parent": b, "length": 10}),
    ));
    let other = body(&r2, &mut s2);
    assert!((f(&other["volume"]) - f(&got["volume"])).abs() < 1e-6);
    for k in ["min", "max"] {
        for i in 0..3 {
            assert!(
                (f(&other["bbox"][k][i]) - f(&got["bbox"][k][i])).abs() < 1e-6,
                "{other} {got}"
            );
        }
    }
    // the flat pattern keeps its length: the plate, the flange's bend and leg
    let p = ok(&run(&r, &mut s, "sheetmetal.flat_pattern", json!({}))).clone();
    assert!(
        (f(&p["area"]) - (100.0 * 50.0 + 50.0 * (ba90() + 10.0))).abs() < 1e-6,
        "{p}"
    );
    assert_eq!(p["bend_count"], json!(2));
}

#[test]
fn a_flange_on_part_of_the_edge_keeps_its_place_along_the_edge() {
    let (r, mut s) = plate();
    id(&run(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"index": 1}, "length": 10, "offset": 10, "width": 20}),
    ));
    id(&run(
        &r,
        &mut s,
        "feature.add_bend",
        json!({"line": [[70.0, 0.0], [70.0, 50.0]], "angle": 90}),
    ));
    let got = body(&r, &mut s);
    let kept = 70.0 - ba90() / 2.0;
    let leg = 30.0 - ba90() / 2.0;
    let want =
        kept * 50.0 * T + quarter() + leg * 50.0 * T + quarter() * 20.0 / 50.0 + 10.0 * 20.0 * T;
    assert!((f(&got["volume"]) - want).abs() < 1e-3, "{got} want {want}");
    assert!((f(&got["bbox"]["max"][2]) - (2.0 * (T + R) + leg)).abs() < 1e-6);
}

#[test]
fn undoing_the_bend_puts_the_flange_back_on_the_edge() {
    let (r, mut s) = plate();
    id(&run(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"index": 1}, "length": 10}),
    ));
    let before = body(&r, &mut s);
    id(&run(
        &r,
        &mut s,
        "feature.add_bend",
        json!({"line": [[70.0, 0.0], [70.0, 50.0]], "angle": 90}),
    ));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let back = body(&r, &mut s);
    assert!((f(&back["volume"]) - f(&before["volume"])).abs() < 1e-6);
    assert!((f(&back["bbox"]["max"][0]) - (100.0 + R + T)).abs() < 1e-6);
}

#[test]
fn what_cannot_ride_on_the_bend_is_refused_with_the_reason() {
    let bend = json!({"line": [[70.0, 0.0], [70.0, 50.0]], "angle": 90});
    // a flange with a relief on the edge
    let (r, mut s) = plate();
    id(&run(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"index": 1}, "length": 10, "offset": 10, "width": 20, "relief": "rectangular"}),
    ));
    let e = refused(&run(&r, &mut s, "feature.add_bend", bend.clone()));
    assert!(e.contains("bend relief"), "{e}");
    // a flange beside the strip (on the bottom edge)
    let (r, mut s) = plate();
    id(&run(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"index": 0}, "length": 10}),
    ));
    let e = refused(&run(&r, &mut s, "feature.add_bend", bend.clone()));
    assert!(e.contains("beside the strip"), "{e}");
    // a cut on the strip that folds
    let (r, mut s) = plate();
    id(&run(
        &r,
        &mut s,
        "feature.add_sheet_cut",
        json!({"points": [[80.0, 20.0], [90.0, 20.0], [90.0, 30.0], [80.0, 30.0]]}),
    ));
    let e = refused(&run(&r, &mut s, "feature.add_bend", bend.clone()));
    assert!(e.contains("lies on the part that folds"), "{e}");
    // a cut on the plate that stays is no trouble
    let (r, mut s) = plate();
    id(&run(
        &r,
        &mut s,
        "feature.add_sheet_cut",
        json!({"points": [[20.0, 20.0], [30.0, 20.0], [30.0, 30.0], [20.0, 30.0]]}),
    ));
    id(&run(&r, &mut s, "feature.add_bend", bend));
}
