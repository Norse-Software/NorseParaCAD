#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Full round and fillet between faces, made through the commands. The volumes are worked
//! out here: a full round across a gap `w` takes a strip `w` wide and `w/2` deep less a half
//! disc of radius `w/2` along the length; a fillet between two faces takes (1 - pi/4) r^2 L.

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

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["total_volume"]
        .as_f64()
        .unwrap()
}

fn at(p: [f64; 3]) -> Value {
    json!({"near": p})
}

/// What a full round takes from a strip `w` wide and `len` long.
fn corners(w: f64, len: f64) -> f64 {
    len * (w * w / 2.0 - PI * w * w / 8.0)
}

fn wall(r: &CommandRegistry, s: &mut Session, height: Value) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 10, "b": 30, "c": height}),
    ));
}

#[test]
fn a_full_round_takes_the_top_of_a_wall_down_to_a_half_round_of_half_the_wall() {
    let (r, mut s) = setup();
    wall(&r, &mut s, json!(20));
    let v = run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"kind": "full_round", "side_face1": at([0.0, 15.0, 10.0]),
               "middle_face": at([5.0, 15.0, 20.0]), "side_face2": at([10.0, 15.0, 10.0])}),
    );
    ok(&v);
    let want = 6000.0 - corners(10.0, 30.0);
    assert!(
        near(volume(&r, &mut s), want),
        "{} vs {want}",
        volume(&r, &mut s)
    );
    // the highest point is still the top, and it is a line, not a face: the round is exactly half
    let m = ok(&run(&r, &mut s, "part.measure", json!({}))).clone();
    assert!(
        (m["bodies"][0]["bbox"]["max"][2].as_f64().unwrap() - 20.0).abs() < 1e-6,
        "{m}"
    );
}

#[test]
fn the_full_round_follows_the_wall_when_it_changes_and_sees_a_groove_as_a_groove() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "h", "expression": "20"}),
    ));
    wall(&r, &mut s, json!("h"));
    ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"kind": "full_round", "side_face1": at([0.0, 15.0, 10.0]),
               "middle_face": at([5.0, 15.0, 20.0]), "side_face2": at([10.0, 15.0, 10.0])}),
    ));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "h", "expression": "35"}),
    ));
    let want = 10.0 * 30.0 * 35.0 - corners(10.0, 30.0);
    assert!(near(volume(&r, &mut s), want), "{}", volume(&r, &mut s));

    // a slot 10 wide in a block: its floor rounded all the way across adds the same corners
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 30, "b": 30, "c": 20}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 10, "b": 30, "c": 20, "origin": [10, 0, 5], "operation": "cut"}),
    ));
    let before = volume(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"kind": "full_round", "side_face1": at([10.0, 15.0, 10.0]),
               "middle_face": at([15.0, 15.0, 5.0]), "side_face2": at([20.0, 15.0, 10.0])}),
    ));
    let after = volume(&r, &mut s);
    assert!(
        near(after, before + corners(10.0, 30.0)),
        "{before} -> {after}"
    );
}

#[test]
fn faces_that_are_not_opposite_are_refused_in_plain_words() {
    let (r, mut s) = setup();
    wall(&r, &mut s, json!(20));
    ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        // the front and the back, both facing the same way once the middle is the top
        json!({"kind": "full_round", "side_face1": at([0.0, 15.0, 10.0]),
               "middle_face": at([5.0, 15.0, 20.0]), "side_face2": at([5.0, 0.0, 10.0])}),
    ));
    let b = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    assert!(
        b["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("parallel planes"),
        "{b}"
    );
}

#[test]
fn a_kind_without_its_faces_is_refused_when_added() {
    let (r, mut s) = setup();
    wall(&r, &mut s, json!(20));
    let v = run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"kind": "full_round"}),
    );
    assert_eq!(v["ok"], json!(false));
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("side_face1"),
        "{v}"
    );
    let v = run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"kind": "face", "face1": at([5.0, 15.0, 20.0])}),
    );
    assert!(
        v["error"]["message"].as_str().unwrap().contains("face2"),
        "{v}"
    );
}

#[test]
fn a_fillet_between_two_faces_rounds_the_edge_they_share() {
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
        "feature.add_fillet",
        json!({"kind": "face", "radius": 3, "face1": at([20.0, 15.0, 20.0]),
               "face2": at([20.0, 0.0, 10.0])}),
    ));
    let want = 24000.0 - (1.0 - PI / 4.0) * 9.0 * 40.0;
    let b = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    assert!(near(volume(&r, &mut s), want), "{} {b}", volume(&r, &mut s));
}

#[test]
fn faces_that_are_apart_are_refused_for_a_face_fillet() {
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
        "feature.add_fillet",
        json!({"kind": "face", "radius": 3, "face1": at([20.0, 15.0, 20.0]),
               "face2": at([20.0, 15.0, 0.0])}),
    ));
    let b = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    assert!(
        b["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("do not meet along an edge"),
        "{b}"
    );
}
