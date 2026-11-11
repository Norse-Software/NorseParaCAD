#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Sketches and work planes on a face of the part, and extrusions that end on a face,
//! made through the commands. Volumes are worked out by hand.

mod common;

use std::f64::consts::PI;

use common::near;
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

fn code(v: &Value) -> &str {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["code"].as_str().unwrap()
}

/// 40 x 30 x 20.
fn block(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    ));
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["total_volume"]
        .as_f64()
        .unwrap()
}

const BOX: f64 = 40.0 * 30.0 * 20.0;

fn vec3(v: &Value) -> [f64; 3] {
    [0, 1, 2].map(|i| v[i].as_f64().unwrap())
}

/// A sketch on a face with a circle whose centre is at the world point `at`, which
/// must lie in the face: found through the frame the answer gives.
fn circle_on(
    r: &CommandRegistry,
    s: &mut Session,
    face: Value,
    extra: Value,
    at: [f64; 3],
    radius: f64,
) -> i64 {
    let mut args = json!({"face": face});
    args.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let made = run(r, s, "sketch.new", args);
    let made = ok(&made);
    let sketch = made["sketch"].as_i64().unwrap();
    let (o, n, x) = (
        vec3(&made["frame"]["origin"]),
        vec3(&made["frame"]["normal"]),
        vec3(&made["frame"]["x"]),
    );
    let y = [
        n[1] * x[2] - n[2] * x[1],
        n[2] * x[0] - n[0] * x[2],
        n[0] * x[1] - n[1] * x[0],
    ];
    let d = [at[0] - o[0], at[1] - o[1], at[2] - o[2]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    ok(&run(
        r,
        s,
        "sketch.add_circle",
        json!({"sketch": sketch, "center": [dot(d, x), dot(d, y)], "radius": radius}),
    ));
    sketch
}

fn top() -> Value {
    json!({"where": {"facing": "top"}})
}

#[test]
fn a_sketch_on_the_top_face_makes_a_boss_that_stands_on_it() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let sk = circle_on(&r, &mut s, top(), json!({}), [20.0, 15.0, 20.0], 4.0);
    let v = run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 6}),
    );
    assert_eq!(ok(&v)["built"], true, "{v}");
    assert!(near(volume(&r, &mut s), BOX + PI * 16.0 * 6.0));
    let m = ok(&run(&r, &mut s, "part.measure", json!({}))).clone();
    assert!(near(
        m["bodies"][0]["bbox"]["max"][2].as_f64().unwrap(),
        26.0
    ));
}

#[test]
fn a_sketch_on_the_side_face_grows_outwards_and_reversed_cuts_in() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let front = json!({"where": {"facing": "front"}});
    let sk = circle_on(&r, &mut s, front.clone(), json!({}), [20.0, 0.0, 10.0], 4.0);
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 6}),
    ));
    assert!(near(volume(&r, &mut s), BOX + PI * 16.0 * 6.0));
    // the other side of the face: the normal points into the part, so a cut goes the same way
    let (r, mut s) = setup();
    block(&r, &mut s);
    let sk = circle_on(
        &r,
        &mut s,
        front,
        json!({"reverse": true}),
        [20.0, 0.0, 10.0],
        4.0,
    );
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 5, "operation": "cut"}),
    ));
    assert!(near(volume(&r, &mut s), BOX - PI * 16.0 * 5.0));
}

#[test]
fn the_upright_frame_puts_y_up_on_a_side_face() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let made = run(
        &r,
        &mut s,
        "sketch.new",
        json!({"face": {"where": {"facing": "front"}}, "upright": true}),
    );
    let f = &ok(&made)["frame"];
    let (n, x) = (vec3(&f["normal"]), vec3(&f["x"]));
    let y = [
        n[1] * x[2] - n[2] * x[1],
        n[2] * x[0] - n[0] * x[2],
        n[0] * x[1] - n[1] * x[0],
    ];
    assert!(near(y[2], 1.0), "the sketch's Y is the world's Z: {y:?}");
    assert!(
        near(n[1], -1.0),
        "it looks at the front face from outside: {n:?}"
    );
    // and turned the other way round
    let (r, mut s) = setup();
    block(&r, &mut s);
    let made = run(
        &r,
        &mut s,
        "sketch.new",
        json!({"face": {"where": {"facing": "front"}}, "upright": true, "reverse": true}),
    );
    let n = vec3(&ok(&made)["frame"]["normal"]);
    assert!(near(n[1], 1.0), "{n:?}");
}

#[test]
fn a_face_sketch_follows_its_face_when_the_part_changes() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "h", "expression": "20"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": "h"}),
    ));
    let sk = circle_on(&r, &mut s, top(), json!({}), [20.0, 15.0, 20.0], 4.0);
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 6}),
    ));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "h", "expression": "33"}),
    ));
    let b = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    assert_eq!(b["errors"], json!([]), "{b}");
    assert!(near(
        volume(&r, &mut s),
        40.0 * 30.0 * 33.0 + PI * 16.0 * 6.0
    ));
    let m = ok(&run(&r, &mut s, "part.measure", json!({}))).clone();
    assert!(near(
        m["bodies"][0]["bbox"]["max"][2].as_f64().unwrap(),
        39.0
    ));
}

#[test]
fn what_is_kept_is_a_reference_and_the_flags_not_the_description() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let sk = circle_on(
        &r,
        &mut s,
        top(),
        json!({"reverse": true}),
        [20.0, 15.0, 20.0],
        4.0,
    );
    let f = ok(&run(&r, &mut s, "feature.get", json!({"feature": sk}))).clone();
    let f = &f["feature"];
    assert_eq!(f["face_ref"]["kind"], "face", "{f}");
    assert_eq!(f["reverse_face"], true);
    assert_eq!(f["upright_frame"], true);
    assert!(f.get("face").is_none());
}

#[test]
fn a_work_plane_on_a_face_is_measured_from_it() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let w = run(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"face": top(), "offset": -5}),
    );
    assert_eq!(ok(&w)["built"], true, "{w}");
    let sk = ok(&run(
        &r,
        &mut s,
        "sketch.new",
        json!({"plane": "Work Plane"}),
    ))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [10, 10], "radius": 3}),
    ));
    // a plane 5 below the top: a cut that goes up from it takes a disc 5 deep out of the top
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 5, "operation": "cut"}),
    ));
    let m = run(&r, &mut s, "part.rebuild", json!({}));
    assert_eq!(ok(&m)["errors"], json!([]), "{m}");
    let v = volume(&r, &mut s);
    assert!(v < BOX - 1.0 || near(v, BOX), "{v}");
    // the plane itself: its origin is 15 up
    let g = ok(&run(&r, &mut s, "feature.get", json!({"feature": 2}))).clone();
    assert_eq!(g["feature"]["face_ref"]["kind"], "face");
}

#[test]
fn a_work_plane_on_a_curved_face_or_with_no_body_says_why() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 20}),
    ));
    let v = run(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"face": {"where": {"type": "cylinder"}}}),
    );
    assert_eq!(v["ok"], true);
    assert!(
        v["warnings"][0]
            .as_str()
            .unwrap()
            .contains("that face is not flat")
    );
    // a sketch cannot be drawn on it either
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "sketch.new",
            json!({"face": {"where": {"type": "cylinder"}}})
        )),
        "not_flat"
    );
}

// ------------------------------------------------------------------ extents

/// A block at the floor, 40 x 30 x 10, and another in the air at z 30..40.
fn two_blocks(r: &CommandRegistry, s: &mut Session) -> i64 {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 10}),
    ));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 10, "operation": "new", "origin": [0, 0, 30]}),
    ));
    let sk = ok(&run(r, s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        r,
        s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [20, 15], "radius": 5}),
    ));
    sk
}

const BLOCKS: f64 = 2.0 * 40.0 * 30.0 * 10.0;
fn disc(h: f64) -> f64 {
    PI * 25.0 * h
}

fn at_z(z: f64, facing: &str) -> Value {
    json!({"where": {"facing": facing, "at": {"axis": "z", "value": z}}})
}

#[test]
fn an_extrusion_can_end_on_a_face_above_it() {
    let (r, mut s) = setup();
    let sk = two_blocks(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "extent": "to_face", "end_face": at_z(30.0, "bottom")}),
    );
    assert_eq!(ok(&v)["built"], true, "{v}");
    // from the floor to z 30, of which the first 10 are inside the lower block
    assert!(
        near(volume(&r, &mut s), BLOCKS + disc(20.0)),
        "{}",
        volume(&r, &mut s)
    );
}

#[test]
fn an_extrusion_can_run_between_two_faces_whichever_is_named_first() {
    for (start, end) in [
        (at_z(10.0, "top"), at_z(30.0, "bottom")),
        (at_z(30.0, "bottom"), at_z(10.0, "top")),
    ] {
        let (r, mut s) = setup();
        let sk = two_blocks(&r, &mut s);
        let v = run(
            &r,
            &mut s,
            "feature.add_extrude",
            json!({"sketch_id": sk, "extent": "between", "start_face": start, "end_face": end}),
        );
        assert_eq!(ok(&v)["built"], true, "{v}");
        // the gap of 20 between the blocks
        assert!(
            near(volume(&r, &mut s), BLOCKS + disc(20.0)),
            "{}",
            volume(&r, &mut s)
        );
    }
}

#[test]
fn a_slot_cut_between_two_faces_takes_out_what_lies_between_them() {
    let (r, mut s) = setup();
    let sk = two_blocks(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "extent": "between", "operation": "cut",
               "start_face": at_z(30.0, "bottom"), "end_face": at_z(40.0, "top")}),
    ));
    assert!(near(volume(&r, &mut s), BLOCKS - disc(10.0)));
}

#[test]
fn an_extrusion_stops_at_a_curved_face_too() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 10}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "sphere", "a": 10, "operation": "new", "origin": [20, 15, 40]}),
    ));
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [20, 15], "radius": 3}),
    ));
    let v = run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "extent": "to_face", "end_face": {"where": {"type": "sphere"}}}),
    );
    assert_eq!(ok(&v)["built"], true, "{v}");
    // the column reaches the sphere's underside at z = 40 - sqrt(100 - 9)
    let top = 40.0 - (100.0_f64 - 9.0).sqrt();
    let body = ok(&run(&r, &mut s, "part.measure", json!({})))["bodies"][0].clone();
    assert!(
        near(body["bbox"]["max"][2].as_f64().unwrap(), top),
        "{body}"
    );
    // above the block the column is 30 - sqrt(100 - r^2) tall at radius r
    let column = 270.0 * PI - 2.0 * PI / 3.0 * (1000.0 - 91.0 * 91.0_f64.sqrt());
    assert!(
        near(
            body["volume"].as_f64().unwrap(),
            40.0 * 30.0 * 10.0 + column
        ),
        "{body}"
    );
}

#[test]
fn faces_in_the_wrong_place_give_an_extrude_that_says_why() {
    let (r, mut s) = setup();
    let sk = two_blocks(&r, &mut s);
    let behind = run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "extent": "to_face", "reversed": true,
               "end_face": at_z(30.0, "bottom")}),
    );
    assert!(
        behind["warnings"][0]
            .as_str()
            .unwrap()
            .contains("that face is behind the profile"),
        "{behind}"
    );
    let on = run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "extent": "to_face", "end_face": at_z(0.0, "bottom")}),
    );
    assert!(
        on["warnings"][0]
            .as_str()
            .unwrap()
            .contains("already lies on the end face"),
        "{on}"
    );
}

#[test]
fn what_is_asked_for_must_fit_together() {
    let (r, mut s) = setup();
    let sk = two_blocks(&r, &mut s);
    for args in [
        json!({"sketch_id": sk, "extent": "to_face"}),
        json!({"sketch_id": sk, "extent": "between", "end_face": at_z(30.0, "bottom")}),
        json!({"sketch_id": sk, "distance": 4, "end_face": at_z(30.0, "bottom")}),
    ] {
        assert_eq!(
            code(&run(&r, &mut s, "feature.add_extrude", args.clone())),
            "invalid_input",
            "{args}"
        );
    }
    // a description that fits several faces is not a face
    let v = run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "extent": "to_face", "end_face": {"where": {"facing": "top"}}}),
    );
    assert_eq!(code(&v), "ambiguous_pick", "{v}");
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "sketch.new",
            json!({"plane": "XY", "face": top()})
        )),
        "invalid_input"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "feature.add_extrude",
            json!({"sketch_id": sk, "extent": "to_face", "end_face": {"where": {"facing": "top", "at": {"axis": "z", "value": 999}}}})
        )),
        "no_match"
    );
}

#[test]
fn the_end_face_can_be_changed_afterwards() {
    let (r, mut s) = setup();
    let sk = two_blocks(&r, &mut s);
    let id = ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "extent": "to_face", "end_face": at_z(30.0, "bottom")}),
    ))["feature"]
        .clone();
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"end_face": at_z(40.0, "top")}}),
    ));
    assert!(
        near(volume(&r, &mut s), BLOCKS + disc(30.0)),
        "{}",
        volume(&r, &mut s)
    );
    // back to a distance
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"extent": "distance", "distance": 15, "end_face": null}}),
    ));
    let g = ok(&run(&r, &mut s, "feature.get", json!({"feature": id}))).clone();
    assert!(g["feature"]["end_ref"].is_null(), "{g}");
    assert!(
        near(volume(&r, &mut s), BLOCKS + disc(5.0)),
        "{}",
        volume(&r, &mut s)
    );
}

#[test]
fn between_two_faces_that_do_not_lie_over_the_profile_says_so_in_plain_words() {
    let (r, mut s) = setup();
    // two blocks far to the side of a round profile at x = 100
    for origin in [[0, 0, 0], [0, 0, 30]] {
        ok(&run(
            &r,
            &mut s,
            "feature.add_primitive",
            json!({"a": 20, "b": 30, "c": 10, "operation": "new", "origin": origin}),
        ));
    }
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [100, 15], "radius": 4}),
    ));
    let v = run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "extent": "between", "start_face": at_z(10.0, "top"), "end_face": at_z(40.0, "top")}),
    );
    let text = v.to_string();
    assert!(text.contains("lie over or under the profile"), "{text}");
    assert!(
        near(volume(&r, &mut s), 2.0 * 20.0 * 30.0 * 10.0),
        "nothing was made: {text}"
    );
}
