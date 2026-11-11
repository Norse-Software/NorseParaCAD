#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Face functions: delete (healing), move, replace, split. Volumes and boxes are worked out here
//! from the sizes of the boxes.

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

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * b.abs().max(1.0)
}

fn measure(r: &CommandRegistry, s: &mut Session) -> Vec<Value> {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .clone()
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    measure(r, s)
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum()
}

fn faces(r: &CommandRegistry, s: &mut Session) -> usize {
    measure(r, s)[0]["faces"].as_u64().unwrap() as usize
}

fn the_box(r: &CommandRegistry, s: &mut Session, a: f64, b: f64, c: f64) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": a, "b": b, "c": c}),
    ));
}

fn error_text(v: &Value) -> String {
    v.to_string()
}

#[test]
fn deleting_the_round_of_a_filleted_corner_heals_it_and_follows_the_radius() {
    let (r, mut s) = setup();
    the_box(&r, &mut s, 10.0, 10.0, 10.0);
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "rr", "expression": "2"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [{"near": [10, 10, 5]}], "radius": "rr"}),
    ));
    let cut = (1.0 - std::f64::consts::FRAC_PI_4) * 4.0 * 10.0;
    assert!(near(volume(&r, &mut s), 1000.0 - cut));
    let round = ok(&run(
        &r,
        &mut s,
        "model.faces",
        json!({"where": {"type": "cylinder"}}),
    ))["faces"][0]["index"]
        .as_i64()
        .unwrap();
    let v = run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "delete", "faces": [{"index": round}]}),
    );
    assert_eq!(ok(&v)["name"], json!("Delete Face"));
    assert!(near(volume(&r, &mut s), 1000.0), "{v}");
    assert_eq!(faces(&r, &mut s), 6);
    // a larger radius: the round is found again and still deleted
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "rr", "expression": "3"}),
    ));
    assert!(near(volume(&r, &mut s), 1000.0));
    assert_eq!(faces(&r, &mut s), 6);
}

#[test]
fn a_face_nothing_can_close_over_is_refused_in_plain_words() {
    let (r, mut s) = setup();
    the_box(&r, &mut s, 10.0, 10.0, 10.0);
    let v = run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "delete", "faces": [{"near": [5, 5, 10]}]}),
    );
    assert!(
        error_text(&v).contains("cannot be grown to close the gap"),
        "{v}"
    );
    assert!(near(volume(&r, &mut s), 1000.0));
}

#[test]
fn moving_the_top_of_a_box_up_or_down_changes_the_height() {
    let (r, mut s) = setup();
    the_box(&r, &mut s, 40.0, 30.0, 20.0);
    let v = run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "move", "faces": [{"near": [20, 15, 20]}], "distance": 5}),
    );
    assert!(near(volume(&r, &mut s), 40.0 * 30.0 * 25.0), "{v}");
    let id = ok(&v)["feature"].as_i64().unwrap();
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"distance": -4}}),
    ));
    assert!(near(volume(&r, &mut s), 40.0 * 30.0 * 16.0));
    let b = &measure(&r, &mut s)[0];
    assert!((b["bbox"]["max"][2].as_f64().unwrap() - 16.0).abs() < 1e-5);
    assert_eq!(b["faces"], json!(6));
}

#[test]
fn the_top_of_a_round_boss_moves_with_the_boss_wall() {
    let (r, mut s) = setup();
    the_box(&r, &mut s, 40.0, 30.0, 20.0);
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 5, "b": 10, "origin": [20, 15, 20]}),
    ));
    let before = volume(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "move", "faces": [{"near": [20, 15, 30]}], "distance": 3}),
    ));
    assert!(near(
        volume(&r, &mut s),
        before + std::f64::consts::PI * 25.0 * 3.0
    ));
}

/// Changed in wave 4 (the limit was lifted on purpose): a face beside a slanted face used to be
/// refused ("not at right angles"); now the slanted face runs on to meet it. A 3 mm chamfer on the
/// top right edge of a 40 x 30 x 20 box, the top moved up `d`: the section loses a triangle with
/// legs 3 + d, so the volume is 30 (40 (20 + d) - (3 + d)^2 / 2).
#[test]
fn a_face_beside_a_slanted_face_moves_and_the_slanted_face_runs_on() {
    let (r, mut s) = setup();
    the_box(&r, &mut s, 40.0, 30.0, 20.0);
    ok(&run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": [{"near": [40, 15, 20]}], "distance": 3}),
    ));
    let want = |d: f64| 30.0 * (40.0 * (20.0 + d) - (3.0 + d).powi(2) / 2.0);
    assert!(near(volume(&r, &mut s), want(0.0)));
    let v = run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "move", "faces": [{"near": [10, 15, 20]}], "distance": 2}),
    );
    ok(&v);
    assert!(near(volume(&r, &mut s), want(2.0)), "{v}");
    let id = v["result"]["feature"].as_i64().unwrap();
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"distance": -1.5}}),
    ));
    assert!(near(volume(&r, &mut s), want(-1.5)));
    assert_eq!(faces(&r, &mut s), 7);
}

/// A round boss of radius 3 (5 tall) on a plate: its wall moved 1 out gives radius 4.
#[test]
fn moving_a_round_wall_changes_its_radius() {
    let (r, mut s) = setup();
    the_box(&r, &mut s, 40.0, 30.0, 10.0);
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 3, "b": 5, "origin": [20, 15, 10]}),
    ));
    let plate = 12000.0;
    let pi = std::f64::consts::PI;
    assert!(near(volume(&r, &mut s), plate + pi * 9.0 * 5.0));
    let v = run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "move", "faces": [{"near": [23, 15, 12.5]}], "distance": 1}),
    );
    ok(&v);
    assert!(near(volume(&r, &mut s), plate + pi * 16.0 * 5.0), "{v}");
    let id = v["result"]["feature"].as_i64().unwrap();
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"distance": -1}}),
    ));
    assert!(near(volume(&r, &mut s), plate + pi * 4.0 * 5.0));
}

/// The top of a 40 x 30 x 20 box turned about its left edge (x = 0): a positive angle lifts the
/// right side, adding the wedge 30 x 40^2 / 2 x tan(angle); a negative one takes it away.
#[test]
fn turning_the_top_about_its_edge_adds_or_takes_away_a_wedge() {
    let (r, mut s) = setup();
    the_box(&r, &mut s, 40.0, 30.0, 20.0);
    let wedge = |deg: f64| 30.0 * 40.0 * 40.0 / 2.0 * deg.to_radians().tan();
    let v = run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "rotate", "faces": [{"near": [20, 15, 20]}], "axis_edge": {"near": [0, 15, 20]}, "angle": 10}),
    );
    assert_eq!(ok(&v)["name"], json!("Rotate Face"), "{v}");
    assert!(near(volume(&r, &mut s), 24000.0 + wedge(10.0)), "{v}");
    let b = &measure(&r, &mut s)[0];
    let top = 20.0 + 40.0 * 10f64.to_radians().tan();
    assert!(
        (b["bbox"]["max"][2].as_f64().unwrap() - top).abs() < 1e-5,
        "{b}"
    );
    let id = v["result"]["feature"].as_i64().unwrap();
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"angle": -15}}),
    ));
    assert!(near(volume(&r, &mut s), 24000.0 - wedge(15.0)));
    // an edge that is not in the plane of the face is refused
    let w = run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "rotate", "faces": [{"near": [20, 15, 0]}], "axis_edge": {"near": [0, 0, 10]}, "angle": 5}),
    );
    assert!(
        error_text(&w).contains("must lie in the plane of the face"),
        "{w}"
    );
    let w = run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "rotate", "faces": [{"near": [20, 15, 0]}]}),
    );
    assert!(error_text(&w).contains("axis_edge"), "{w}");
}

/// The +x end of a 40 x 30 x 20 box put onto the round face of a drum of radius 50 standing on z
/// at x = -5, y = 15 (a separate body below the box): the end bulges to
/// x = -5 + sqrt(2500 - (y - 15)^2), so the box gains 20 (integral of that - 45 over y in 0..30).
#[test]
fn a_flat_face_replaced_by_a_round_face_follows_it() {
    let (r, mut s) = setup();
    the_box(&r, &mut s, 40.0, 30.0, 20.0);
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 50, "b": 10, "origin": [-5, 15, -30], "operation": "new"}),
    ));
    let v = run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "replace", "faces": [{"near": [40, 15, 10]}], "target_face": {"near": [45, 15, -25]}}),
    );
    ok(&v);
    let (rr, h): (f64, f64) = (50.0, 15.0);
    let arc = h * (rr * rr - h * h).sqrt() + rr * rr * (h / rr).asin();
    let want = 24000.0 + 20.0 * (arc - 45.0 * 30.0);
    let first = measure(&r, &mut s)[0]["volume"].as_f64().unwrap();
    assert!((first - want).abs() < 1e-4 * want, "{first} vs {want}: {v}");
}

/// The round side of a cylinder (radius 10, 20 tall) split by the plane z = 8 and by a line of a
/// sketch on the XZ plane carried across it: more faces, the same volume.
#[test]
fn a_round_face_is_split_by_a_plane_or_a_sketch() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 20}),
    ));
    let pi = std::f64::consts::PI;
    let vol = pi * 100.0 * 20.0;
    let before = faces(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "split", "faces": [{"near": [10, 0, 10]}], "by": "plane", "plane": "XY", "offset": 8}),
    );
    ok(&v);
    let after = faces(&r, &mut s);
    assert!(after > before, "{before} -> {after}: {v}");
    assert!(near(volume(&r, &mut s), vol));
    // the lower band is 8 tall: its area is 2 pi r 8
    let bands = ok(&run(
        &r,
        &mut s,
        "model.faces",
        json!({"where": {"type": "cylinder"}}),
    ))["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["area"].as_f64().unwrap())
        .collect::<Vec<_>>();
    assert!(
        bands.iter().any(|a| near(*a, 2.0 * pi * 10.0 * 8.0)),
        "{bands:?}"
    );
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XZ"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [-20, 14], "to": [20, 14]}),
    ));
    let w = run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "split", "faces": [{"near": [10, 0, 15]}], "sketch_id": sk}),
    );
    ok(&w);
    assert!(faces(&r, &mut s) > after, "{w}");
    assert!(near(volume(&r, &mut s), vol));
}

#[test]
fn replacing_the_lower_step_by_the_plane_of_the_upper_one_fills_the_step() {
    let (r, mut s) = setup();
    the_box(&r, &mut s, 40.0, 30.0, 10.0);
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 20, "b": 30, "c": 10, "origin": [0, 0, 10]}),
    ));
    assert!(near(volume(&r, &mut s), 12000.0 + 6000.0));
    let v = run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "replace", "faces": [{"near": [30, 15, 10]}], "target_face": {"near": [10, 15, 20]}}),
    );
    assert_eq!(ok(&v)["name"], json!("Replace Face"));
    assert!(near(volume(&r, &mut s), 40.0 * 30.0 * 20.0), "{v}");
    assert_eq!(faces(&r, &mut s), 6);
    // a target that does not lie over the face (seen along its normal) is refused; changed in
    // wave 4: any non-parallel target used to be refused as "not parallel"
    let bad = run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "replace", "faces": [{"near": [20, 15, 20]}], "target_face": {"near": [0, 15, 10]}}),
    );
    assert!(error_text(&bad).contains("does not lie over"), "{bad}");
}

#[test]
fn splitting_the_top_by_a_plane_or_a_sketch_makes_more_faces_and_keeps_the_volume() {
    let (r, mut s) = setup();
    the_box(&r, &mut s, 40.0, 30.0, 20.0);
    let v = run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "split", "faces": [{"near": [20, 15, 20]}], "by": "plane", "plane": "YZ", "offset": 15}),
    );
    assert_eq!(ok(&v)["name"], json!("Split Face"));
    assert_eq!(faces(&r, &mut s), 7, "{v}");
    assert!(near(volume(&r, &mut s), 24000.0));
    // a second split of the other piece, by a line drawn in a sketch on the XY plane
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [-5, 10], "to": [50, 10]}),
    ));
    let w = run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "split", "faces": [{"near": [30, 15, 20]}], "sketch_id": sk}),
    );
    ok(&w);
    assert_eq!(faces(&r, &mut s), 8, "{w}");
    assert!(near(volume(&r, &mut s), 24000.0));
}

#[test]
fn a_plane_that_misses_the_face_splits_nothing() {
    let (r, mut s) = setup();
    the_box(&r, &mut s, 40.0, 30.0, 20.0);
    let v = run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "split", "faces": [{"near": [20, 15, 20]}], "by": "plane", "plane": "YZ", "offset": 90}),
    );
    assert!(error_text(&v).contains("does not cross the face"), "{v}");
}

#[test]
fn a_split_needs_its_sketch_or_plane_and_a_replace_needs_its_target() {
    let (r, mut s) = setup();
    the_box(&r, &mut s, 40.0, 30.0, 20.0);
    let v = run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "split", "faces": [{"near": [20, 15, 20]}]}),
    );
    assert_eq!(v["ok"], json!(false), "{v}");
    let v = run(
        &r,
        &mut s,
        "feature.add_face_edit",
        json!({"kind": "replace", "faces": [{"near": [20, 15, 20]}]}),
    );
    assert!(error_text(&v).contains("target_face"), "{v}");
}
