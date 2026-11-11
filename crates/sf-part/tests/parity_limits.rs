#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The limits lifted in CAD parity wave 4: which feature made a face (face lineage) and a pattern
//! of the feature that made a picked face; bend part (a bar or plate bent about a sketch line);
//! fillet between two faces that do not touch. Every number is worked out here from the sizes.

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

const PI: f64 = std::f64::consts::PI;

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

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * b.abs().max(1.0)
}

fn bodies(r: &CommandRegistry, s: &mut Session) -> Vec<Value> {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .clone()
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    bodies(r, s)
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum()
}

fn bbox(r: &CommandRegistry, s: &mut Session) -> ([f64; 3], [f64; 3]) {
    let b = &bodies(r, s)[0]["bbox"];
    let v = |k: &str| [0, 1, 2].map(|i| b[k][i].as_f64().unwrap());
    (v("min"), v("max"))
}

fn errors(r: &CommandRegistry, s: &mut Session) -> String {
    run(r, s, "part.rebuild", json!({})).to_string()
}

fn param(r: &CommandRegistry, s: &mut Session, name: &str, value: &str) {
    ok(&run(
        r,
        s,
        "param.set",
        json!({"name": name, "expression": value}),
    ));
}

// ------------------------------------------------------------------ face lineage

/// A plate 60 x 20 x 10 with a round boss (radius `r`, 5 tall) on top at x = `bx`, y = 10.
fn plate_with_boss(r: &CommandRegistry, s: &mut Session) -> (i64, i64) {
    param(r, s, "rb", "3");
    param(r, s, "bx", "10");
    let plate = ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 60, "b": 20, "c": 10}),
    ))["feature"]
        .as_i64()
        .unwrap();
    let boss = ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": "rb", "b": 5, "origin": ["bx", 10, 10]}),
    ))["feature"]
        .as_i64()
        .unwrap();
    (plate, boss)
}

#[test]
fn every_face_knows_the_feature_that_made_it_and_the_one_that_last_changed_it() {
    let (r, mut s) = setup();
    let (plate, boss) = plate_with_boss(&r, &mut s);
    let v = ok(&run(
        &r,
        &mut s,
        "model.face_owner",
        json!({"faces": [{"near": [13, 10, 12.5]}, {"near": [10, 10, 15]}, {"near": [40, 10, 10]}, {"near": [30, 0, 5]}]}),
    ))
    .clone();
    let made = |i: usize| v["faces"][i]["made_by"]["id"].as_i64().unwrap();
    let changed = |i: usize| v["faces"][i]["changed_by"]["id"].as_i64().unwrap();
    // the boss wall and top: made by the boss
    assert_eq!((made(0), changed(0)), (boss, boss), "{v}");
    assert_eq!((made(1), changed(1)), (boss, boss), "{v}");
    // the plate's top: made by the plate, cut round the boss by the boss
    assert_eq!((made(2), changed(2)), (plate, boss), "{v}");
    // a side of the plate: made by the plate, never changed
    assert_eq!((made(3), changed(3)), (plate, plate), "{v}");
    assert_eq!(v["faces"][0]["can_pattern"], json!(true));
    assert_eq!(v["faces"][0]["made_by"]["type"], json!("primitive"));
}

#[test]
fn a_pattern_of_a_picked_face_copies_the_feature_that_made_it_and_follows_the_parameters() {
    let (r, mut s) = setup();
    plate_with_boss(&r, &mut s);
    let base = 60.0 * 20.0 * 10.0;
    let boss = |radius: f64| PI * radius * radius * 5.0;
    let v = run(
        &r,
        &mut s,
        "feature.add_pattern",
        json!({"faces": [{"near": [13, 10, 12.5]}], "count1": 3, "spacing1": 20, "dir1": "X"}),
    );
    ok(&v);
    assert_eq!(v["result"]["references"], json!(1), "{v}");
    assert!(near(volume(&r, &mut s), base + 3.0 * boss(3.0)), "{v}");
    let id = v["result"]["feature"].as_i64().unwrap();
    // the stored pattern names no feature: only the face
    let stored = ok(&run(&r, &mut s, "feature.get", json!({"feature": id})))["feature"].clone();
    assert!(
        stored["parents"].as_array().is_none_or(|p| p.is_empty()),
        "{stored}"
    );
    // a larger boss, moved along: the face is found again and the copies follow
    param(&r, &mut s, "rb", "4");
    assert!(near(volume(&r, &mut s), base + 3.0 * boss(4.0)));
    param(&r, &mut s, "bx", "8");
    assert!(near(volume(&r, &mut s), base + 3.0 * boss(4.0)));
    let (_, max) = bbox(&r, &mut s);
    assert!((max[2] - 15.0).abs() < 1e-6);
    // the last copy is 40 further on: its wall reaches 8 + 40 + 4
    let far = ok(&run(
        &r,
        &mut s,
        "model.faces",
        json!({"where": {"type": "cylinder"}}),
    ))["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["centre"][0].as_f64().unwrap())
        .fold(f64::MIN, f64::max);
    assert!((far - 48.0).abs() < 1e-6, "{far}");
    // the count can change
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"count1": 2}}),
    ));
    assert!(near(volume(&r, &mut s), base + 2.0 * boss(4.0)));
}

#[test]
fn a_pattern_of_the_wall_of_a_hole_cuts_more_holes() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 60, "b": 20, "c": 10}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 2, "b": 10, "origin": [10, 10, 0], "operation": "cut"}),
    ));
    let one = 12000.0 - PI * 4.0 * 10.0;
    assert!(near(volume(&r, &mut s), one));
    ok(&run(
        &r,
        &mut s,
        "feature.add_pattern",
        json!({"faces": [{"near": [12, 10, 5]}], "count1": 4, "spacing1": 12, "dir1": "X"}),
    ));
    assert!(near(volume(&r, &mut s), 12000.0 - 4.0 * PI * 4.0 * 10.0));
}

#[test]
fn a_face_made_by_a_fillet_has_no_feature_of_its_own_to_copy_and_says_so() {
    let (r, mut s) = setup();
    plate_with_boss(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [{"near": [13, 10, 15]}], "radius": 1}),
    ));
    // the round of the fillet: halfway round its arc, on the +x side of the boss
    let k = 1.0 - std::f64::consts::FRAC_1_SQRT_2;
    let at = [13.0 - k, 10.0, 15.0 - k];
    let owner = ok(&run(
        &r,
        &mut s,
        "model.face_owner",
        json!({"faces": [{"near": at}]}),
    ))
    .clone();
    assert_eq!(
        owner["faces"][0]["made_by"]["type"],
        json!("fillet"),
        "{owner}"
    );
    assert_eq!(owner["faces"][0]["can_pattern"], json!(false));
    // the boss wall under the fillet was trimmed by it but still made by the boss
    let wall = ok(&run(
        &r,
        &mut s,
        "model.face_owner",
        json!({"faces": [{"near": [13, 10, 11]}]}),
    ))
    .clone();
    assert_eq!(
        wall["faces"][0]["made_by"]["type"],
        json!("primitive"),
        "{wall}"
    );
    assert_eq!(
        wall["faces"][0]["changed_by"]["type"],
        json!("fillet"),
        "{wall}"
    );
    let v = run(
        &r,
        &mut s,
        "feature.add_pattern",
        json!({"faces": [{"near": at}], "count1": 2, "spacing1": 20}),
    );
    let text = v.to_string();
    assert!(
        text.contains("was made by Fillet") && text.contains("no single feature to copy"),
        "{v}"
    );
    // nothing was copied
    let base = 12000.0 + PI * 9.0 * 5.0;
    assert!(volume(&r, &mut s) < base);
    assert!(errors(&r, &mut s).contains("no single feature to copy"));
}

// ------------------------------------------------------------------ bend part

/// A plate `ll` (100) x 20 x 10 and a sketch with one line across it at x = 50.
fn plate_and_line(r: &CommandRegistry, s: &mut Session, sketch: Value) -> i64 {
    param(r, s, "ll", "100");
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": "ll", "b": 20, "c": 10}),
    ));
    let sk = ok(&run(r, s, "sketch.new", sketch))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        r,
        s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [50, -5], "to": [50, 25]}),
    ));
    sk
}

#[test]
fn a_plate_bent_about_a_line_on_its_bottom_follows_pappus_and_the_parameters() {
    let (r, mut s) = setup();
    let sk = plate_and_line(&r, &mut s, json!({"plane": "XY"}));
    param(&r, &mut s, "rr", "20");
    let v = run(
        &r,
        &mut s,
        "feature.add_bend_body",
        json!({"sketch_id": sk, "radius": "rr", "angle": 90}),
    );
    assert_eq!(ok(&v)["name"], json!("Bend Part"), "{v}");
    // the bottom keeps its length; the section 20 x 10 has its middle 5 towards the axis
    let pappus = |radius: f64, deg: f64| {
        let a = deg.to_radians();
        20000.0 - 200.0 * radius * a + 200.0 * a * (radius - 5.0)
    };
    assert!(near(volume(&r, &mut s), pappus(20.0, 90.0)), "{v}");
    // the leg past the zone stands up from x = 50 + 20 - 10 .. 70, up to z = 20 + its length
    let (min, max) = bbox(&r, &mut s);
    let leg = 50.0 - 20.0 * PI / 2.0;
    assert!((max[0] - 70.0).abs() < 1e-5, "{max:?}");
    assert!((max[2] - (20.0 + leg)).abs() < 1e-5, "{max:?}");
    assert!(min[2].abs() < 1e-6);
    // radius and angle follow parameters
    param(&r, &mut s, "rr", "15");
    assert!(near(volume(&r, &mut s), pappus(15.0, 90.0)));
    let id = v["result"]["feature"].as_i64().unwrap();
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"angle": 45}}),
    ));
    assert!(near(volume(&r, &mut s), pappus(15.0, 45.0)));
    // a longer plate: the leg past the bend grows by as much, the bend stays where it is
    param(&r, &mut s, "ll", "120");
    let a = 45f64.to_radians();
    let want = 24000.0 - 200.0 * 15.0 * a + 200.0 * a * (15.0 - 5.0);
    assert!(near(volume(&r, &mut s), want));
    let (_, max) = bbox(&r, &mut s);
    // the leg's top corner: the zone ends at angle a, then 70 - 15a straight on, 10 thick
    let rest = 70.0 - 15.0 * a;
    let x_top = 50.0 + 15.0 * a.sin() + rest * a.cos();
    assert!((max[0] - x_top).abs() < 1e-4, "{max:?} vs {x_top}");
}

#[test]
fn bending_the_other_side_or_the_other_way_mirrors_the_bend() {
    let (r, mut s) = setup();
    let sk = plate_and_line(&r, &mut s, json!({"plane": "XY"}));
    ok(&run(
        &r,
        &mut s,
        "feature.add_bend_body",
        json!({"sketch_id": sk, "radius": 20, "angle": 90, "flip": true}),
    ));
    // bent down from the bottom: the section's middle is 5 away from the axis side, outside
    let a = PI / 2.0;
    let want = 20000.0 - 200.0 * 20.0 * a + 200.0 * a * (20.0 + 5.0);
    assert!(near(volume(&r, &mut s), want));
    let (min, _) = bbox(&r, &mut s);
    let leg = 50.0 - 20.0 * a;
    assert!((min[2] + 20.0 + leg).abs() < 1e-5, "{min:?}");
}

#[test]
fn a_bend_that_cannot_be_made_says_why_in_plain_words() {
    let (r, mut s) = setup();
    let sk = plate_and_line(&r, &mut s, json!({"plane": "XY"}));
    // the axis inside the plate: radius 5 on the bottom, the plate is 10 thick
    let v = run(
        &r,
        &mut s,
        "feature.add_bend_body",
        json!({"sketch_id": sk, "radius": 5, "angle": 90}),
    );
    assert!(
        v.to_string().contains("smaller than the body is thick"),
        "{v}"
    );
    let id = v["result"]["feature"].as_i64().unwrap();
    ok(&run(&r, &mut s, "feature.remove", json!({"feature": id})));
    // too long a zone
    let v = run(
        &r,
        &mut s,
        "feature.add_bend_body",
        json!({"sketch_id": sk, "radius": 40, "angle": 180}),
    );
    assert!(v.to_string().contains("runs past the end"), "{v}");
    let id = v["result"]["feature"].as_i64().unwrap();
    ok(&run(&r, &mut s, "feature.remove", json!({"feature": id})));
    // a hole in the zone
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 3, "b": 10, "origin": [55, 10, 0], "operation": "cut"}),
    ));
    let v = run(
        &r,
        &mut s,
        "feature.add_bend_body",
        json!({"sketch_id": sk, "radius": 20, "angle": 90}),
    );
    assert!(v.to_string().contains("same cross-section"), "{v}");
    // no sketch
    let v = run(&r, &mut s, "feature.add_bend_body", json!({"radius": 20}));
    assert_eq!(v["ok"], json!(false));
    assert!(v.to_string().contains("sketch_id"), "{v}");
}

// ------------------------------------------------------------------ fillet between faces apart

/// A 40 x 30 x 20 box with a chamfer of 4 on its top right edge: the top and the right side no
/// longer touch. A fillet of radius r between them takes the chamfer away and rounds the corner as
/// if it had been sharp: 24000 - (1 - pi / 4) r^2 x 30, for any r.
#[test]
fn a_fillet_between_faces_with_a_chamfer_between_them_rounds_across_it() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": [{"near": [40, 15, 20]}], "distance": 4}),
    ));
    param(&r, &mut s, "rf", "6");
    let v = run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"kind": "face", "face1": {"near": [10, 15, 20]}, "face2": {"near": [40, 15, 5]}, "radius": "rf"}),
    );
    ok(&v);
    let want = |rad: f64| 24000.0 - (1.0 - PI / 4.0) * rad * rad * 30.0;
    assert!(near(volume(&r, &mut s), want(6.0)), "{v}");
    // a radius smaller than the chamfer: the corner is filled out to the round
    param(&r, &mut s, "rf", "2");
    assert!(near(volume(&r, &mut s), want(2.0)));
    // seven faces: top, side, the round and four others; the chamfer is gone
    let b = &bodies(&r, &mut s)[0];
    assert_eq!(b["faces"], json!(7), "{b}");
}

#[test]
fn a_fillet_between_faces_with_nothing_touching_both_is_refused_in_plain_words() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    ));
    // the top and the bottom: every side touches both, but they are opposite; the left and the
    // right side of a box have the top, bottom, front and back between them
    let v = run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"kind": "face", "face1": {"near": [0, 15, 10]}, "face2": {"near": [40, 15, 10]}, "radius": 2}),
    );
    let text = v.to_string();
    assert!(
        text.contains("can be taken away to let them meet")
            || text.contains("no face between them"),
        "{v}"
    );
}
