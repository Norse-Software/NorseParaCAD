#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Shell on either side of the surface, with faces of their own thickness; found again
//! after the part changes. Volumes are the box formulas'.

mod common;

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

fn block(r: &CommandRegistry, s: &mut Session, height: Value) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": height}),
    ));
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["total_volume"]
        .as_f64()
        .unwrap()
}

fn top() -> Value {
    json!({"where": {"facing": "top"}})
}

fn bottom() -> Value {
    json!({"where": {"facing": "bottom"}})
}

#[test]
fn outward_adds_the_wall_outside_and_leaves_the_part_as_the_hollow() {
    let (r, mut s) = setup();
    block(&r, &mut s, json!(20));
    ok(&run(
        &r,
        &mut s,
        "feature.add_shell",
        json!({"faces": [top()], "thickness": 2, "direction": "outward"}),
    ));
    // the grown box (44 x 34, from z = -2 to the open top at 20) less the old one
    assert!(near(volume(&r, &mut s), 44.0 * 34.0 * 22.0 - 24000.0));
}

#[test]
fn both_puts_half_the_wall_each_side_of_the_surface() {
    let (r, mut s) = setup();
    block(&r, &mut s, json!(20));
    ok(&run(
        &r,
        &mut s,
        "feature.add_shell",
        json!({"faces": [top()], "thickness": 4, "direction": "both"}),
    ));
    let want = 44.0 * 34.0 * 22.0 - 36.0 * 26.0 * 18.0;
    assert!(near(volume(&r, &mut s), want), "{}", volume(&r, &mut s));
}

#[test]
fn a_chosen_face_gets_its_own_wall_and_is_found_again_when_the_part_grows() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "h", "expression": "20"}),
    ));
    block(&r, &mut s, json!("h"));
    let v = run(
        &r,
        &mut s,
        "feature.add_shell",
        json!({"faces": [top()], "thickness": 2,
               "thick_faces": [bottom()], "thick_thickness": 5}),
    );
    assert_eq!(ok(&v)["references"], 1, "{v}");
    // the inside is 36 x 26, from z = 5 to the open top
    assert!(near(volume(&r, &mut s), 24000.0 - 36.0 * 26.0 * 15.0));
    // the part grows: the floor is still the thick one
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "h", "expression": "35"}),
    ));
    assert!(
        near(volume(&r, &mut s), 40.0 * 30.0 * 35.0 - 36.0 * 26.0 * 30.0),
        "{}",
        volume(&r, &mut s)
    );
    // and the thickness of that face is edited
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 2, "set": {"thick_thickness": 8}}),
    ));
    assert!(near(
        volume(&r, &mut s),
        40.0 * 30.0 * 35.0 - 36.0 * 26.0 * 27.0
    ));
}

#[test]
fn faces_of_their_own_wall_cannot_be_combined_with_both_and_say_so() {
    let (r, mut s) = setup();
    block(&r, &mut s, json!(20));
    let v = run(
        &r,
        &mut s,
        "feature.add_shell",
        json!({"faces": [top()], "direction": "both", "thick_faces": [bottom()]}),
    );
    assert_eq!(v["ok"], json!(false));
    assert!(
        v["error"]["message"].as_str().unwrap().contains("both"),
        "{v}"
    );
}

#[test]
fn a_face_both_open_and_thick_is_refused_when_built() {
    let (r, mut s) = setup();
    block(&r, &mut s, json!(20));
    ok(&run(
        &r,
        &mut s,
        "feature.add_shell",
        json!({"faces": [top()], "thick_faces": [top()]}),
    ));
    let b = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    assert!(
        b["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("both open and given"),
        "{b}"
    );
}
