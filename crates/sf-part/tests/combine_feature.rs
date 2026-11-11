#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Combine between bodies: join, cut and intersect, with the tool bodies used up or kept.
//! Two blocks overlap in a 10 x 20 x 20 piece (4000), so the volumes are the set formulas'.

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
    run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    );
    run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 20, "b": 20, "c": 20, "origin": [30, 0, 0], "operation": "new"}),
    );
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn volumes(r: &CommandRegistry, s: &mut Session) -> Vec<f64> {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .collect()
}

fn combine(op: &str, keep: bool) -> (CommandRegistry, Session, Value) {
    let (r, mut s) = setup();
    let v = run(
        &r,
        &mut s,
        "feature.add_combine",
        json!({"target": "Solid1", "tools": ["Solid2"], "operation": op, "keep_tools": keep}),
    );
    ok(&v);
    (r, s, v)
}

#[test]
fn join_adds_the_volumes_less_the_overlap_and_uses_up_the_tool() {
    let (r, mut s, _) = combine("join", false);
    let v = volumes(&r, &mut s);
    assert_eq!(v.len(), 1);
    assert!(near(v[0], 24000.0 + 8000.0 - 4000.0), "{v:?}");
}

#[test]
fn cut_takes_the_overlap_out_of_the_target() {
    let (r, mut s, _) = combine("cut", false);
    let v = volumes(&r, &mut s);
    assert_eq!(v.len(), 1);
    assert!(near(v[0], 20000.0), "{v:?}");
}

#[test]
fn intersect_keeps_only_what_the_two_share() {
    let (r, mut s, _) = combine("intersect", false);
    let v = volumes(&r, &mut s);
    assert_eq!(v.len(), 1);
    assert!(near(v[0], 4000.0), "{v:?}");
}

#[test]
fn keeping_the_tool_leaves_it_as_a_body_of_its_own() {
    let (r, mut s, _) = combine("cut", true);
    let v = volumes(&r, &mut s);
    assert_eq!(v.len(), 2);
    assert!(near(v[0], 20000.0) && near(v[1], 8000.0), "{v:?}");
}

#[test]
fn the_combine_follows_the_parameters() {
    let (r, mut s) = setup();
    run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "x0", "expression": "30"}),
    );
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 2, "set": {"origin": ["x0", 0, 0]}}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_combine",
        json!({"target": "Solid1", "tools": ["Solid2"], "operation": "cut"}),
    ));
    assert!(near(volumes(&r, &mut s)[0], 24000.0 - 4000.0));
    // the tool slides in to x = 20..40: 20 x 20 x 20 overlap
    run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "x0", "expression": "20"}),
    );
    assert!(
        near(volumes(&r, &mut s)[0], 24000.0 - 8000.0),
        "{:?}",
        volumes(&r, &mut s)
    );
}

#[test]
fn wrong_names_and_empty_lists_say_what_is_wrong_in_plain_words() {
    let (r, mut s) = setup();
    let v = run(
        &r,
        &mut s,
        "feature.add_combine",
        json!({"target": "Solid1", "tools": []}),
    );
    assert_eq!(v["ok"], json!(false));
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("at least one body"),
        "{v}"
    );
    let v = run(
        &r,
        &mut s,
        "feature.add_combine",
        json!({"target": "Solid1", "tools": ["Solid1"]}),
    );
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("cannot also be a tool"),
        "{v}"
    );
    ok(&run(
        &r,
        &mut s,
        "feature.add_combine",
        json!({"target": "Solid1", "tools": ["Gear"]}),
    ));
    let b = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    let m = b["errors"][0]["message"].as_str().unwrap();
    assert!(
        m.contains("no tool body called `Gear`") && m.contains("Solid1, Solid2"),
        "{b}"
    );
}

#[test]
fn bodies_that_do_not_overlap_cannot_be_intersected() {
    let (r, mut s) = setup();
    run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 5, "b": 5, "c": 5, "origin": [100, 100, 100], "operation": "new"}),
    );
    ok(&run(
        &r,
        &mut s,
        "feature.add_combine",
        json!({"target": "Solid1", "tools": ["Solid3"], "operation": "intersect"}),
    ));
    let b = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    assert!(
        b["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("removed all material"),
        "{b}"
    );
}
