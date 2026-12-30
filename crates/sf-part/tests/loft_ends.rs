#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Loft end conditions: free, normal (square to the sketch) and tangent (along a direction), at
//! the start and at the end, through the commands. The numbers are worked out here: two equal
//! squares 30 apart with the top one moved 15 along x. Every level of such a loft is the same
//! square moved, so the volume is 20 x 20 x 30 whatever the ends (Cavalieri), and what the ends
//! change is how far the squares have moved near them: a free two-section loft is straight
//! (moved 0.5 per mm up), a normal end starts square (moved almost nothing in the first mm), a
//! tangent end along (1, 0, 1) starts moving 1 per mm.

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

fn sketch(r: &CommandRegistry, s: &mut Session, plane: &str) -> i64 {
    ok(&run(r, s, "sketch.new", json!({"plane": plane})))["sketch"]
        .as_i64()
        .unwrap()
}

fn high(r: &CommandRegistry, s: &mut Session, z: f64) -> i64 {
    let wp = ok(&run(
        r,
        s,
        "feature.add_workplane",
        json!({"base": "XY", "offset": z}),
    ))["name"]
        .as_str()
        .map(str::to_owned);
    let name = wp.unwrap_or_else(|| "Work Plane".to_owned());
    sketch(r, s, &name)
}

fn rect(r: &CommandRegistry, s: &mut Session, sk: i64, a: [f64; 2], b: [f64; 2]) {
    ok(&run(
        r,
        s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": a, "corner2": b}),
    ));
}

const SIDE: f64 = 20.0;
const HEIGHT: f64 = 30.0;
const SHIFT: f64 = 15.0;

/// The two squares, and the loft between them with these extra fields.
fn lofted(extra: Value) -> (CommandRegistry, Session, Value) {
    let (r, mut s) = setup();
    let a = sketch(&r, &mut s, "XY");
    rect(&r, &mut s, a, [0.0, 0.0], [SIDE, SIDE]);
    let b = high(&r, &mut s, HEIGHT);
    rect(&r, &mut s, b, [SHIFT, 0.0], [SHIFT + SIDE, SIDE]);
    let mut args = json!({"sections": [a, b]});
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    let v = run(&r, &mut s, "feature.add_loft", args);
    (r, s, v)
}

fn bodies(r: &CommandRegistry, s: &mut Session) -> Vec<Value> {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .clone()
}

/// The loft's volume, and the centre (x) of the slice of it 1 mm thick at the bottom and at the
/// top: a box is intersected with it, and the slice's centre of mass is read.
fn probe(extra: Value) -> (f64, f64, f64) {
    let (r, mut s, v) = lofted(extra.clone());
    assert_eq!(ok(&v)["built"], json!(true), "{extra}: {v}");
    let volume = bodies(&r, &mut s)[0]["volume"].as_f64().unwrap();
    let mut slice = |z: f64| {
        let id = ok(&run(
            &r,
            &mut s,
            "feature.add_primitive",
            json!({"kind": "box", "a": 200, "b": 200, "c": 1, "origin": [-100, -100, z],
                   "operation": "intersect"}),
        ))["feature"]
            .as_i64()
            .unwrap();
        let x = bodies(&r, &mut s)[0]["centre_of_mass"][0].as_f64().unwrap();
        run(&r, &mut s, "feature.remove", json!({"feature": id}));
        x
    };
    let bottom = slice(0.0);
    let top = slice(HEIGHT - 1.0);
    (volume, bottom, top)
}

/// The centre (x) of the slice of the loft 1 mm thick from height `z`.
fn centre_at(extra: Value, z: f64) -> f64 {
    let (r, mut s, v) = lofted(extra.clone());
    assert_eq!(ok(&v)["built"], json!(true), "{extra}: {v}");
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 200, "b": 200, "c": 1, "origin": [-100, -100, z],
               "operation": "intersect"}),
    ));
    bodies(&r, &mut s)[0]["centre_of_mass"][0].as_f64().unwrap()
}

/// A free two-section loft is straight: the slice from 0 to 1 is moved 0.25 on average.
#[test]
fn free_ends_give_the_straight_blend_of_two_sections() {
    let (volume, bottom, top) = probe(json!({}));
    assert!(
        (volume - SIDE * SIDE * HEIGHT).abs() < 1e-3 * volume,
        "{volume}"
    );
    let rate = SHIFT / HEIGHT;
    assert!(
        (bottom - (SIDE / 2.0 + 0.5 * rate)).abs() < 1e-3,
        "{bottom}"
    );
    assert!(
        (top - (SIDE / 2.0 + SHIFT - 0.5 * rate)).abs() < 1e-3,
        "{top}"
    );
}

#[test]
fn normal_ends_leave_and_reach_the_sketches_square_to_them() {
    let (volume, bottom, top) = probe(json!({"start": "normal", "end": "normal"}));
    // every level is still the same square, moved: the volume does not change
    assert!(
        (volume - SIDE * SIDE * HEIGHT).abs() < 5e-3 * volume,
        "{volume}"
    );
    // the first and last millimetre hardly move (a straight loft moves 0.25 there)
    assert!((bottom - SIDE / 2.0).abs() < 0.08, "{bottom}");
    assert!((top - (SIDE / 2.0 + SHIFT)).abs() < 0.08, "{top}");
    // only the start: the top is reached the free way, so the top slice moves more than above
    let (_, b2, t2) = probe(json!({"start": "normal"}));
    assert!((b2 - SIDE / 2.0).abs() < 0.08, "{b2}");
    assert!(
        (SIDE / 2.0 + SHIFT) - t2 > 0.15,
        "the top is free: it does not arrive square ({t2})"
    );
}

#[test]
fn a_tangent_start_leaves_the_sketch_along_its_direction() {
    // along (1, 0, 1): 1 mm sideways for each mm up at the start, so the first slice is moved
    // about 0.5 on average, twice the straight loft's 0.25
    let (volume, bottom, _) = probe(json!({"start": "tangent", "start_direction": "1, 0, 1"}));
    assert!(
        (volume - SIDE * SIDE * HEIGHT).abs() < 5e-3 * volume,
        "{volume}"
    );
    let moved = bottom - SIDE / 2.0;
    assert!((moved - 0.5).abs() < 0.12, "{moved}");
    // the direction is turned to point at the next sketch: (-1, 0, -1) is the same tangent
    let (_, again, _) = probe(json!({"start": "tangent", "start_direction": "-1, 0, -1"}));
    assert!((again - bottom).abs() < 1e-6, "{again} {bottom}");
    // a heavier weight pulls the skin further along it before it turns
    let (_, heavy, _) = probe(json!({"start": "tangent", "start_direction": "1, 0, 1",
                                      "start_weight": 2}));
    assert!(heavy > SIDE / 2.0 + 0.3, "{heavy}");
    // further up the difference shows: the middle of the blend leaves along (1, 0, 1) with the
    // weight x half the gap as its pull (a quadratic Bezier, control point p0 + w gap / 2 along
    // the direction), so at 5 mm up the curve with w = 2 has gone about 5.3 sideways against
    // about 4.7 with w = 1 (worked out from x(t), z(t) of the two curves); the skin through the
    // guide sections follows that order
    let start = json!({"start": "tangent", "start_direction": "1, 0, 1"});
    let mut pulled = start.clone();
    pulled["start_weight"] = json!(2);
    let (light, strong) = (centre_at(start, 5.0), centre_at(pulled, 5.0));
    assert!(
        strong > light + 0.2,
        "weight 2 {strong} against weight 1 {light}"
    );
}

#[test]
fn end_conditions_that_cannot_work_are_refused_with_the_reason() {
    let reason = |extra: Value| -> String {
        let (r, mut s, v) = lofted(extra);
        if v["ok"] == json!(false) {
            return v["error"]["message"].as_str().unwrap().to_owned();
        }
        ok(&run(&r, &mut s, "part.rebuild", json!({})))["errors"][0]["message"]
            .as_str()
            .unwrap_or("")
            .to_owned()
    };
    // a tangent with no direction, or a word that is no direction
    assert!(reason(json!({"start": "tangent"})).contains("start_direction"));
    assert!(reason(json!({"end": "tangent", "end_direction": "up"})).contains("end_direction"));
    // a direction in the sketch's plane: the skin could not leave it
    let flat = reason(json!({"start": "tangent", "start_direction": "x"}));
    assert!(flat.contains("plane of the sketch"), "{flat}");
    // not with a straight loft
    assert!(reason(json!({"start": "normal", "ruled": true})).contains("straight"));
    // the weight must be above 0
    let w = reason(json!({"start": "normal", "start_weight": 0}));
    assert!(w.contains("start_weight"), "{w}");
}

#[test]
fn the_end_conditions_are_kept_in_the_file_and_left_out_when_free() {
    let (r, mut s, v) = lofted(json!({"start": "normal", "end": "tangent", "end_direction": "z"}));
    let id = ok(&v)["feature"].as_i64().unwrap();
    let got = ok(&run(&r, &mut s, "feature.get", json!({"feature": id}))).clone();
    let fields = if got["fields"].is_object() {
        got["fields"].clone()
    } else {
        got["feature"].clone()
    };
    assert_eq!(fields["start"], json!("normal"), "{got}");
    assert_eq!(fields["end"], json!("tangent"), "{got}");
    assert_eq!(fields["end_direction"], json!("z"), "{got}");
    // a free loft writes none of them
    let (r, mut s, v) = lofted(json!({}));
    let id = ok(&v)["feature"].as_i64().unwrap();
    let got = ok(&run(&r, &mut s, "feature.get", json!({"feature": id}))).to_string();
    assert!(
        !got.contains("\"start\"") && !got.contains("end_direction"),
        "{got}"
    );
}
