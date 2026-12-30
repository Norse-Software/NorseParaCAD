#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A bend about a line drawn across the plate, and the sheet rules table, called the way an agent
//! calls them. The volumes and boxes are worked out here from the bend geometry (a ring sector
//! for the bend, a box for the leg), not taken from the crate.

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

const PLATE: [[f64; 2]; 4] = [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]];

/// A 100 x 50 plate of 2 mm steel with a 2 mm radius and K = 0.4.
fn plate() -> (CommandRegistry, Session) {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.define",
        json!({"thickness": 2, "radius": 2, "k_factor": 0.4, "material": "steel"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_sheet_base",
        json!({"points": PLATE}),
    ));
    (r, s)
}

fn body(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "part.measure", json!({})))["bodies"][0].clone()
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    body(r, s)["volume"].as_f64().unwrap()
}

#[test]
fn a_bend_across_the_plate_folds_the_strip_and_keeps_the_flat_length() {
    let (r, mut s) = plate();
    let line = json!([[70.0, 0.0], [70.0, 50.0]]);
    ok(&run(
        &r,
        &mut s,
        "feature.add_bend",
        json!({"line": line, "angle": 90}),
    ));
    // by hand: the bend allowance of 90 degrees on r = 2, t = 2, K = 0.4 is pi/2 * 2.8
    let ba = PI / 2.0 * (2.0 + 0.4 * 2.0);
    let reach = 30.0; // from the line to the edge at x = 100
    let leg = reach - ba / 2.0;
    let edge_x = 100.0 - (reach + ba / 2.0);
    // plate + ring sector (a quarter of pi (R^2 - r^2)) + leg
    let want = edge_x * 50.0 * 2.0 + 50.0 * 0.25 * PI * (16.0 - 4.0) + leg * 2.0 * 50.0;
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-3, "{got} want {want}");
    // the box: the leg stands t + r + leg above the underside; the outside of the bend is R from the edge
    let b = body(&r, &mut s);
    let top = b["bbox"]["max"][2].as_f64().unwrap();
    assert!((top - (2.0 + 2.0 + leg)).abs() < 1e-6, "{top}");
    let right = b["bbox"]["max"][0].as_f64().unwrap();
    assert!((right - (edge_x + 4.0)).abs() < 1e-6, "{right}");
    // the flat pattern: the old outline again (100 long), one bend with that allowance
    let flat = ok(&run(&r, &mut s, "sheetmetal.flat_pattern", json!({}))).clone();
    assert!((flat["blank"]["width"].as_f64().unwrap() - 100.0).abs() < 1e-9);
    assert!((flat["blank"]["height"].as_f64().unwrap() - 50.0).abs() < 1e-9);
    let t = &flat["bend_table"][0];
    assert!((t["allowance"].as_f64().unwrap() - ba).abs() < 1e-9);
    // the bend line in the flat pattern is the line that was drawn
    let at = &flat["bend_lines"][0];
    assert!(
        (at["from"][0].as_f64().unwrap() - 70.0).abs() < 1e-9,
        "{at}"
    );
}

#[test]
fn the_far_side_option_folds_the_other_strip() {
    let (r, mut s) = plate();
    // the line at x = 30 is 30 from the left edge and 70 from the right one
    ok(&run(
        &r,
        &mut s,
        "feature.add_bend",
        json!({"line": [[30.0, 0.0], [30.0, 50.0]], "other_side": true, "angle": 90}),
    ));
    let ba = PI / 2.0 * 2.8;
    let edge_x = 100.0 - (70.0 + ba / 2.0);
    let b = body(&r, &mut s);
    let right = b["bbox"]["max"][0].as_f64().unwrap();
    assert!((right - (edge_x + 4.0)).abs() < 1e-6, "{right}");
    let left = b["bbox"]["min"][0].as_f64().unwrap();
    assert!(left.abs() < 1e-5, "{left}");
}

#[test]
fn a_down_bend_goes_below_and_an_acute_bend_is_a_smaller_sector() {
    let (r, mut s) = plate();
    ok(&run(
        &r,
        &mut s,
        "feature.add_bend",
        json!({"line": [[70.0, 0.0], [70.0, 50.0]], "angle": 60, "direction": "down"}),
    ));
    let ba = 60f64.to_radians() * 2.8;
    let leg = 30.0 - ba / 2.0;
    let edge_x = 100.0 - (30.0 + ba / 2.0);
    // a ring sector of 60 degrees: (60/360) pi (R^2 - r^2)
    let want = edge_x * 100.0 + 50.0 * (60.0 / 360.0) * PI * (16.0 - 4.0) + leg * 100.0;
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-3, "{got} want {want}");
    let low = body(&r, &mut s)["bbox"]["min"][2].as_f64().unwrap();
    assert!(low < -1.0, "a down bend goes below the plate: {low}");
}

#[test]
fn wrong_bend_lines_are_refused_in_words() {
    let (r, mut s) = plate();
    let bad = |s: &mut Session, args: Value| refused(&run(&r, s, "feature.add_bend", args));
    let e = bad(&mut s, json!({"line": [[0.0, 10.0], [100.0, 40.0]]}));
    assert!(e.contains("parallel to an edge"), "{e}");
    let e = bad(&mut s, json!({"line": [[150.0, 0.0], [150.0, 50.0]]}));
    assert!(e.contains("inside the plate"), "{e}");
    // 99 from the right edge: the plate that is left would be a sliver the bend cannot cut out
    let e = bad(
        &mut s,
        json!({"line": [[1.0, 0.0], [1.0, 50.0]], "other_side": true}),
    );
    assert!(e.contains("too close"), "{e}");
    let e = bad(&mut s, json!({"line": [[99.0, 0.0], [99.0, 50.0]]}));
    assert!(e.contains("too close to the edge"), "{e}");
    let e = bad(
        &mut s,
        json!({"line": [[70.0, 0.0], [70.0, 50.0]], "angle": 200}),
    );
    assert!(e.contains("at most 180"), "{e}");
    let e = bad(&mut s, json!({"line": [[70.0, 0.0], [70.0, 0.0]]}));
    assert!(e.contains("no length"), "{e}");
    let e = bad(&mut s, json!({}));
    assert!(e.contains("either"), "{e}");
    // nothing was added by the refusals
    assert!((volume(&r, &mut s) - 100.0 * 50.0 * 2.0).abs() < 1e-6);
    // a flange beside the strip first: the bend is refused (since wave 5 a flange on the folded
    // edge itself rides on the bend instead, see sheet_bend_ride.rs)
    ok(&run(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"index": 0}, "length": 10}),
    ));
    let e = bad(&mut s, json!({"line": [[70.0, 0.0], [70.0, 50.0]]}));
    assert!(e.contains("add the bend before the flanges"), "{e}");
}

#[test]
fn the_sheet_can_be_defined_by_the_base_with_a_k_factor_from_the_rules_table() {
    let rows = [
        // (material, radius, thickness, K from the rules: below t, t to 3t, 3t and over)
        ("steel", 1.0, 2.0, 0.33),
        ("steel", 2.0, 2.0, 0.40),
        ("steel", 5.9, 2.0, 0.40),
        ("steel", 6.0, 2.0, 0.50),
        ("aluminium", 2.0, 2.0, 0.38),
        ("stainless", 1.0, 2.0, 0.35),
    ];
    for (m, rad, t, k) in rows {
        let (r, mut s) = setup();
        ok(&run(&r, &mut s, "part.new", json!({})));
        let out = run(
            &r,
            &mut s,
            "feature.add_sheet_base",
            json!({"points": PLATE, "thickness": t, "radius": rad, "material": m}),
        );
        ok(&out);
        let flat = ok(&run(&r, &mut s, "sheetmetal.flat_pattern", json!({}))).clone();
        assert!(
            (flat["sheet"]["k_factor"].as_f64().unwrap() - k).abs() < 1e-12,
            "{m} r{rad}: {flat}"
        );
    }
    // a K-factor given beats the table; the edge values of K are accepted, outside them refused
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    for k in [0.0, 0.5] {
        let (r2, mut s2) = setup();
        ok(&run(&r2, &mut s2, "part.new", json!({})));
        ok(&run(
            &r2,
            &mut s2,
            "feature.add_sheet_base",
            json!({"points": PLATE, "thickness": 2, "k_factor": k}),
        ));
    }
    for k in [-0.01, 0.51] {
        let e = refused(&run(
            &r,
            &mut s,
            "feature.add_sheet_base",
            json!({"points": PLATE, "thickness": 2, "k_factor": k}),
        ));
        assert!(e.contains("K-factor must be from 0 to 0.5"), "{e}");
    }
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_sheet_base",
        json!({"points": PLATE, "thickness": 2, "material": "cheese"}),
    ));
    assert!(
        e.contains("no material `cheese`") && e.contains("steel"),
        "{e}"
    );
    // nothing was defined by the failures
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_sheet_base",
        json!({"points": PLATE}),
    ));
    assert!(e.contains("not defined yet"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_sheet_base",
        json!({"points": PLATE, "material": "steel"}),
    ));
    assert!(e.contains("needs the thickness"), "{e}");
}

#[test]
fn the_flat_pattern_says_the_weight_of_the_blank() {
    let (r, mut s) = plate();
    let flat = ok(&run(&r, &mut s, "sheetmetal.flat_pattern", json!({}))).clone();
    // 100 x 50 x 2 mm of steel at 7850 kg/m3: 10 000 mm3 is 10 cm3, 78.5 g
    let w = flat["weight"].as_f64().unwrap();
    assert!((w - 0.0785).abs() < 1e-9, "{w}");
}

#[test]
fn a_point_at_a_corner_does_not_pick_an_edge_and_a_point_along_one_does() {
    let (r, mut s) = plate();
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"near": [0.0, 0.0, 1.0]}, "length": 10}),
    ));
    assert!(e.contains("at a corner"), "{e}");
    // 20 along the bottom edge (y = 0), 1 mm up from it: the bottom edge, which is edge 0
    ok(&run(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"near": [20.0, 1.0, 2.0]}, "length": 10}),
    ));
    let flat = ok(&run(&r, &mut s, "sheetmetal.flat_pattern", json!({}))).clone();
    // a flange on the edge y = 0 grows the blank downwards (towards negative y)
    assert!(flat["blank"]["min"][1].as_f64().unwrap() < -10.0, "{flat}");
    assert!((flat["blank"]["max"][1].as_f64().unwrap() - 50.0).abs() < 1e-9);
}
