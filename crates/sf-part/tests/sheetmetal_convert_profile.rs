#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Converting solids other than a box to sheet metal, called the way an agent calls it: bent
//! profiles (L, Z, C channel with lips, a flat plate) and a prism with a convex outline. The
//! expected volumes, sizes and flat areas are worked out here from the drawing of each section
//! (straight walls, quarter rings for the bends), not taken from the code. With K = 0.5 the flat
//! area times the thickness is the folded volume, which is checked too.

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

fn body(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "part.measure", json!({})))["bodies"][0].clone()
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    body(r, s)["volume"].as_f64().unwrap()
}

fn flat_area(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "sheetmetal.flat_pattern", json!({})))["area"]
        .as_f64()
        .unwrap()
}

const T: f64 = 2.0;

/// The cross-section of a quarter bend of inner radius 2 and thickness 2: a quarter of a ring.
fn quarter_ring() -> f64 {
    PI / 4.0 * (4.0 * 4.0 - 2.0 * 2.0)
}

/// The neutral length of a quarter bend with r = 2, t = 2, K = 0.5.
fn quarter_ba() -> f64 {
    PI / 2.0 * (2.0 + 0.5 * T)
}

/// A new part with the sheet defined (t = 2, r = 2, K = 0.5) and the boxes `[a, b, c, origin]`
/// joined into one body.
fn part_of_boxes(r: &CommandRegistry, s: &mut Session, boxes: &[[f64; 6]]) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(
        r,
        s,
        "sheetmetal.define",
        json!({"thickness": 2, "radius": 2, "k_factor": 0.5, "material": "steel"}),
    ));
    for b in boxes {
        ok(&run(
            r,
            s,
            "feature.add_primitive",
            json!({"kind": "box", "a": b[0], "b": b[1], "c": b[2], "origin": [b[3], b[4], b[5]]}),
        ));
    }
}

fn assert_bbox(b: &Value, lo: [f64; 3], hi: [f64; 3]) {
    for k in 0..3 {
        assert!(
            (b["bbox"]["min"][k].as_f64().unwrap() - lo[k]).abs() < 1e-4,
            "min {k}: {b}"
        );
        assert!(
            (b["bbox"]["max"][k].as_f64().unwrap() - hi[k]).abs() < 1e-4,
            "max {k}: {b}"
        );
    }
}

#[test]
fn an_l_profile_becomes_a_base_and_one_flange_with_the_same_outer_faces() {
    let (r, mut s) = setup();
    // floor 80 (x) by 40 (y) by 2, a wall at y 38..40 up to z = 30
    part_of_boxes(
        &r,
        &mut s,
        &[
            [80.0, 40.0, 2.0, 0.0, 0.0, 0.0],
            [80.0, 2.0, 30.0, 0.0, 38.0, 0.0],
        ],
    );
    let solid = volume(&r, &mut s);
    assert!((solid - 80.0 * (40.0 * 2.0 + 2.0 * 28.0)).abs() < 1e-3);
    let c = ok(&run(
        &r,
        &mut s,
        "feature.convert_to_sheet_metal",
        json!({}),
    ))
    .clone();
    assert_eq!(c["shape"], json!("profile"), "{c}");
    assert_eq!(c["axis"], json!("x"));
    assert_eq!(c["walls"], json!(2));
    assert_eq!(c["features"].as_array().unwrap().len(), 2, "{c}");
    // the base runs from the end cap (y = 0) to the inner corner (y = 38) less r tan 45 = 2
    let base = 38.0 - 2.0;
    // the wall's straight part runs from z = t + r = 4 to the top, 30
    let leg = 30.0 - 4.0;
    assert!(
        (c["flanges"][0]["leg"].as_f64().unwrap() - leg).abs() < 1e-9,
        "{c}"
    );
    assert_eq!(c["flanges"][0]["direction"], json!("up"));
    let b = body(&r, &mut s);
    assert_bbox(&b, [0.0, 0.0, 0.0], [80.0, 40.0, 30.0]);
    let want = 80.0 * (base * T + quarter_ring() + leg * T);
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    // only the sharp inner corner is gone: the solid less the corner square plus the rounded part
    // (r + t)^2 - quarter ring - r^2 = 16 - 3 pi - 4 less volume at the corner, by 80 long
    let rounding = 80.0 * ((4.0 * 4.0) - quarter_ring() - 2.0 * 2.0);
    assert!((solid - rounding - got).abs() < 1e-2, "{solid} {got}");
    // flat: base + bend allowance + leg, by the length; at K = 0.5 area * t is the volume
    let area = flat_area(&r, &mut s);
    let want_area = 80.0 * (base + quarter_ba() + leg);
    assert!((area - want_area).abs() < 1e-6, "{area} want {want_area}");
    assert!((area * T - got).abs() < 1e-2);
}

#[test]
fn a_z_profile_bends_one_wall_up_and_the_other_down() {
    let (r, mut s) = setup();
    // along y: a floor x 0..50 (z 0..2), a wall up at x 0..2 to z = 30, a wall down at x 48..50 to
    // z = -28
    part_of_boxes(
        &r,
        &mut s,
        &[
            [50.0, 60.0, 2.0, 0.0, 0.0, 0.0],
            [2.0, 60.0, 30.0, 0.0, 0.0, 0.0],
            [2.0, 60.0, 30.0, 48.0, 0.0, -28.0],
        ],
    );
    let c = ok(&run(
        &r,
        &mut s,
        "feature.convert_to_sheet_metal",
        json!({"thickness": 2, "radius": 2, "material": "steel"}),
    ))
    .clone();
    assert_eq!(c["axis"], json!("y"), "{c}");
    assert_eq!(c["walls"], json!(3));
    let dirs: Vec<&str> = c["flanges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["direction"].as_str().unwrap())
        .collect();
    assert_eq!(dirs.len(), 2);
    assert!(dirs.contains(&"up") && dirs.contains(&"down"), "{c}");
    let b = body(&r, &mut s);
    assert_bbox(&b, [0.0, 0.0, -28.0], [50.0, 60.0, 30.0]);
    // base: x from 2 + 2 to 48 - 2; both legs 26
    let want = 60.0 * (42.0 * T + 2.0 * (quarter_ring() + 26.0 * T));
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
}

#[test]
fn a_channel_with_lips_puts_the_lips_on_the_walls_as_flanges_on_flanges() {
    let (r, mut s) = setup();
    // along x (80 long): floor y 0..60, walls at y 0..2 and 58..60 up to z = 30, lips 10 wide
    // inwards at the top (z 28..30)
    part_of_boxes(
        &r,
        &mut s,
        &[
            [80.0, 60.0, 2.0, 0.0, 0.0, 0.0],
            [80.0, 2.0, 30.0, 0.0, 0.0, 0.0],
            [80.0, 2.0, 30.0, 0.0, 58.0, 0.0],
            [80.0, 10.0, 2.0, 0.0, 0.0, 28.0],
            [80.0, 10.0, 2.0, 0.0, 50.0, 28.0],
        ],
    );
    let c = ok(&run(
        &r,
        &mut s,
        "feature.convert_to_sheet_metal",
        json!({}),
    ))
    .clone();
    assert_eq!(c["walls"], json!(5), "{c}");
    assert_eq!(c["features"].as_array().unwrap().len(), 5);
    let b = body(&r, &mut s);
    // a lip bent the wrong way would stick out past y = 0 or 60
    assert_bbox(&b, [0.0, 0.0, 0.0], [80.0, 60.0, 30.0]);
    // base 4..56 = 52; walls from z = 4 to 28 - 2 = 26: 22; lips from 2 + 2 = 4 to 10: 6
    let section = 52.0 * T + 2.0 * (quarter_ring() + 22.0 * T) + 2.0 * (quarter_ring() + 6.0 * T);
    let got = volume(&r, &mut s);
    assert!(
        (got - 80.0 * section).abs() < 1e-2,
        "{got} want {}",
        80.0 * section
    );
    let area = flat_area(&r, &mut s);
    let want_area = 80.0 * (52.0 + 4.0 * quarter_ba() + 44.0 + 12.0);
    assert!((area - want_area).abs() < 1e-6, "{area} want {want_area}");
    assert!((area * T - got).abs() < 1e-2);
    // undone in one step: the solid is back
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let back = volume(&r, &mut s);
    let solid = 80.0 * (60.0 * 2.0 + 2.0 * 2.0 * 28.0 + 2.0 * 8.0 * 2.0);
    assert!((back - solid).abs() < 1e-2, "{back} want {solid}");
}

#[test]
fn a_plate_of_the_sheet_thickness_becomes_a_base_alone() {
    let (r, mut s) = setup();
    part_of_boxes(&r, &mut s, &[[80.0, 40.0, 2.0, 5.0, 5.0, 10.0]]);
    let c = ok(&run(
        &r,
        &mut s,
        "feature.convert_to_sheet_metal",
        json!({}),
    ))
    .clone();
    assert_eq!(c["walls"], json!(1), "{c}");
    let b = body(&r, &mut s);
    assert_bbox(&b, [5.0, 5.0, 10.0], [85.0, 45.0, 12.0]);
    assert!((volume(&r, &mut s) - 80.0 * 40.0 * 2.0).abs() < 1e-3);
}

#[test]
fn the_thickness_of_a_profile_is_read_from_it_when_no_sheet_is_defined() {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    for b in [
        [80.0, 40.0, 3.0, 0.0, 0.0, 0.0],
        [80.0, 3.0, 30.0, 0.0, 37.0, 0.0],
    ] {
        ok(&run(
            &r,
            &mut s,
            "feature.add_primitive",
            json!({"kind": "box", "a": b[0], "b": b[1], "c": b[2], "origin": [b[3], b[4], b[5]]}),
        ));
    }
    let c = ok(&run(
        &r,
        &mut s,
        "feature.convert_to_sheet_metal",
        json!({"radius": 3}),
    ))
    .clone();
    assert!((c["thickness"].as_f64().unwrap() - 3.0).abs() < 1e-9, "{c}");
    assert_bbox(&body(&r, &mut s), [0.0, 0.0, 0.0], [80.0, 40.0, 30.0]);
}

#[test]
fn a_prism_with_a_convex_outline_becomes_a_tray_with_a_wall_on_every_side() {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    // a 100 x 60 outline with one corner cut off at 45 degrees (20 by 20), extruded 30 high
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_polyline",
        json!({"sketch": sk, "points": [[0, 0], [100, 0], [100, 40], [80, 60], [0, 60]], "closed": true}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 30}),
    ));
    let c = ok(&run(
        &r,
        &mut s,
        "feature.convert_to_sheet_metal",
        json!({"thickness": 2, "radius": 2, "corner_gap": 2}),
    ))
    .clone();
    assert_eq!(c["shape"], json!("prism"), "{c}");
    // a base, five walls and a seam at the three square corners; the two 135 degree corners have none
    assert_eq!(c["features"].as_array().unwrap().len(), 1 + 5 + 3, "{c}");
    assert_eq!(c["corners_not_square"], json!(2));
    // the floor is the outline moved in by r + t = 4 on every side: the 92 x 52 rectangle less the
    // corner triangle whose legs are 12 + 4 sqrt 2
    let q = 4.0 * 2f64.sqrt();
    let leg = 12.0 + q;
    let floor = 92.0 * 52.0 - leg * leg / 2.0;
    let perimeter = 92.0 + (40.0 - q) + leg * 2f64.sqrt() + (80.0 - q) + 52.0;
    // three seams of 2: every wall at a square corner loses 1 there, 6 in all
    let wall = quarter_ring() + 26.0 * T;
    let want = floor * T + (perimeter - 6.0) * wall;
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-1, "{got} want {want}");
    let b = body(&r, &mut s);
    assert_bbox(&b, [0.0, 0.0, 0.0], [100.0, 60.0, 30.0]);
}

#[test]
fn shapes_that_are_not_bent_sheet_are_refused_with_the_reason_and_left_alone() {
    let (r, mut s) = setup();
    // a cylinder with a flange: curved faces
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 20, "b": 40, "origin": [0, 0, 0]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 60, "c": 2, "origin": [-30, -30, 0]}),
    ));
    let before = volume(&r, &mut s);
    let e = refused(&run(
        &r,
        &mut s,
        "feature.convert_to_sheet_metal",
        json!({"thickness": 2}),
    ));
    assert!(e.contains("curved faces"), "{e}");
    assert!((volume(&r, &mut s) - before).abs() < 1e-6);
    // an L of 2 mm called a 3 mm sheet
    let (r, mut s) = setup();
    part_of_boxes(
        &r,
        &mut s,
        &[
            [80.0, 40.0, 2.0, 0.0, 0.0, 0.0],
            [80.0, 2.0, 30.0, 0.0, 38.0, 0.0],
        ],
    );
    let e = refused(&run(
        &r,
        &mut s,
        "feature.convert_to_sheet_metal",
        json!({"thickness": 3}),
    ));
    assert!(e.contains("not a strip 3 mm thick"), "{e}");
    // an L standing on its end (extruded along z): no wall lies flat and the outline is not convex
    let (r, mut s) = setup();
    part_of_boxes(
        &r,
        &mut s,
        &[
            [40.0, 2.0, 50.0, 0.0, 0.0, 0.0],
            [2.0, 30.0, 50.0, 0.0, 0.0, 0.0],
        ],
    );
    let e = refused(&run(
        &r,
        &mut s,
        "feature.convert_to_sheet_metal",
        json!({}),
    ));
    assert!(e.contains("cannot_convert"), "{e}");
    // a wall too short for the bends
    let (r, mut s) = setup();
    part_of_boxes(
        &r,
        &mut s,
        &[
            [80.0, 40.0, 2.0, 0.0, 0.0, 0.0],
            [80.0, 2.0, 5.0, 0.0, 38.0, 0.0],
        ],
    );
    let e = refused(&run(
        &r,
        &mut s,
        "feature.convert_to_sheet_metal",
        json!({"radius": 4}),
    ));
    assert!(e.contains("too short for bends"), "{e}");
    // nothing was added or suppressed: the solid is still the part
    let solid = 80.0 * (40.0 * 2.0 + 2.0 * 3.0);
    assert!((volume(&r, &mut s) - solid).abs() < 1e-3);
}
