#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Edges of the part projected onto a sketch: where the shadow falls, that it follows
//! the part, and that it says so when it cannot.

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

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["total_volume"]
        .as_f64()
        .unwrap()
}

fn param(r: &CommandRegistry, s: &mut Session, name: &str, value: &str) {
    ok(&run(
        r,
        s,
        "param.set",
        json!({"name": name, "expression": value}),
    ));
}

fn top_edges() -> Value {
    json!({"where": {"at": {"axis": "z", "value": 20}, "type": "line"}})
}

/// A box w x 30 x 20 and a sketch on XY after it.
fn box_and_sketch(r: &CommandRegistry, s: &mut Session) -> i64 {
    param(r, s, "w", "40");
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": "w", "b": 30, "c": 20}),
    ));
    ok(&run(r, s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap()
}

fn info(r: &CommandRegistry, s: &mut Session, sk: i64) -> Value {
    ok(&run(r, s, "sketch.info", json!({"sketch": sk}))).clone()
}

#[test]
fn the_top_outline_of_a_box_is_a_closed_profile_that_follows_the_box() {
    let (r, mut s) = setup();
    let sk = box_and_sketch(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "sketch.project_edges",
        json!({"sketch": sk, "edges": [top_edges()]}),
    );
    assert_eq!(ok(&v)["projected"].as_array().unwrap().len(), 4, "{v}");
    assert_eq!(ok(&v)["entities"].as_array().unwrap().len(), 4);
    // the outline, pushed up from the floor as a new body: 40 x 30 x 5
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 5, "operation": "new"}),
    ));
    assert!(near(
        volume(&r, &mut s),
        40.0 * 30.0 * 20.0 + 40.0 * 30.0 * 5.0
    ));
    // widen the box: the shadow widens with it
    param(&r, &mut s, "w", "65");
    assert!(
        near(volume(&r, &mut s), 65.0 * 30.0 * 20.0 + 65.0 * 30.0 * 5.0),
        "{}",
        volume(&r, &mut s)
    );
    let i = info(&r, &mut s, sk);
    assert_eq!(i["projections"].as_array().unwrap().len(), 4);
    // the shadow is given to the solver, not worked out by it
    let pinned = i["points"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["fixed"] == true && p["origin"] == false)
        .count();
    // (the corner at the origin is welded to the sketch's own origin point)
    assert_eq!(pinned, 3, "{i}");
    // and so it is in what is saved, before any rebuild has put it there
    let saved = ok(&run(&r, &mut s, "feature.get", json!({"feature": sk}))).clone();
    let stored = saved["feature"]["sketch"]["points"]
        .as_array()
        .unwrap()
        .clone();
    let fixed = stored.iter().filter(|p| p["fixed"] == true).count();
    assert_eq!(fixed, 4, "{saved}");
    assert!(
        i["projections"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["stale"] == false)
    );
    let xs: Vec<f64> = i["points"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["origin"] == false)
        .map(|p| p["at"][0].as_f64().unwrap())
        .collect();
    assert!(xs.iter().any(|x| near(*x, 65.0)), "{xs:?}");
}

#[test]
fn a_round_edge_becomes_a_circle_that_changes_size_with_it() {
    let (r, mut s) = setup();
    param(&r, &mut s, "rad", "10");
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": "rad", "b": 20}),
    ));
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    let v = run(
        &r,
        &mut s,
        "sketch.project_edges",
        json!({"sketch": sk, "edges": [{"where": {"type": "circle", "at": {"axis": "z", "value": 20}}}]}),
    );
    assert_eq!(ok(&v)["projected"].as_array().unwrap().len(), 1, "{v}");
    let i = info(&r, &mut s, sk);
    let circle = i["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "circle")
        .unwrap()
        .clone();
    assert!(near(circle["radius"].as_f64().unwrap(), 10.0), "{circle}");
    param(&r, &mut s, "rad", "14");
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 5, "operation": "new"}),
    ));
    assert!(
        near(volume(&r, &mut s), PI * 196.0 * 20.0 + PI * 196.0 * 5.0),
        "{}",
        volume(&r, &mut s)
    );
}

#[test]
fn a_shadow_that_would_have_a_different_number_of_pieces_is_marked_stale_and_left() {
    let (r, mut s) = setup();
    param(&r, &mut s, "rad", "10");
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": "rad", "b": 20}),
    ));
    // the rim seen edge-on from the side: a row of short lines whose number depends on the size
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XZ"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.project_edges",
        json!({"sketch": sk, "edges": [{"where": {"type": "circle", "at": {"axis": "z", "value": 20}}}]}),
    ));
    let before = info(&r, &mut s, sk);
    assert_eq!(before["projections"][0]["stale"], false);
    let lines = before["projections"][0]["entities"]
        .as_array()
        .unwrap()
        .len();
    assert!(lines > 8, "{lines}");
    param(&r, &mut s, "rad", "30");
    let after = info(&r, &mut s, sk);
    assert_eq!(after["projections"][0]["stale"], true, "{after}");
    assert_eq!(
        after["projections"][0]["entities"]
            .as_array()
            .unwrap()
            .len(),
        lines
    );
    // a size that casts as many pieces moves them again
    param(&r, &mut s, "rad", "10");
    assert_eq!(info(&r, &mut s, sk)["projections"][0]["stale"], false);
}

#[test]
fn construction_shadows_are_guides_and_not_part_of_the_profile() {
    let (r, mut s) = setup();
    let sk = box_and_sketch(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "sketch.project_edges",
        json!({"sketch": sk, "edges": [top_edges()], "construction": true}),
    ));
    assert_eq!(info(&r, &mut s, sk)["closed_regions"], 0);
    assert!(
        info(&r, &mut s, sk)["projections"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["construction"] == true)
    );
    assert!(
        info(&r, &mut s, sk)["entities"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["construction"] == true)
    );
}

#[test]
fn what_cannot_be_projected_says_why() {
    let (r, mut s) = setup();
    // no body before the sketch
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "sketch.project_edges",
            json!({"sketch": sk, "edges": [{"index": 0}]})
        )),
        "no_body"
    );
    let (r, mut s) = setup();
    let sk = box_and_sketch(&r, &mut s);
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "sketch.project_edges",
            json!({"sketch": sk, "edges": []})
        )),
        "invalid_input"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "sketch.project_edges",
            json!({"sketch": sk, "edges": [{"where": {"length_min": 1000}}]})
        )),
        "no_match"
    );
    // upright edges seen from above are points
    let upright = json!({"where": {"direction": "z"}});
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "sketch.project_edges",
            json!({"sketch": sk, "edges": [upright]})
        )),
        "nothing_to_project"
    );
    // mixed with edges that do leave a shadow, they are left out and named
    let v = run(
        &r,
        &mut s,
        "sketch.project_edges",
        json!({"sketch": sk, "edges": [upright, top_edges()]}),
    );
    assert_eq!(ok(&v)["skipped_edges"].as_array().unwrap().len(), 4, "{v}");
    assert_eq!(ok(&v)["projected"].as_array().unwrap().len(), 4);
    // a feature that is not a sketch
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "sketch.project_edges",
            json!({"sketch": 1, "edges": [top_edges()]})
        )),
        "not_a_sketch"
    );
}

#[test]
fn a_shadow_taken_before_the_part_is_changed_in_front_still_finds_its_edge() {
    let (r, mut s) = setup();
    let sk = box_and_sketch(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "sketch.project_edges",
        json!({"sketch": sk, "edges": [top_edges()]}),
    ));
    // a hole put in front of the box's top edges does not move them, and the numbers of the
    // edges all change: the shadow still follows the same four
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 5, "b": 30, "operation": "cut", "origin": [20, 15, -5], "index": 1}),
    ));
    let i = info(&r, &mut s, sk);
    assert!(
        i["projections"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["stale"] == false),
        "{i}"
    );
    assert_eq!(i["closed_regions"], 1);
}

#[test]
fn every_arc_of_a_rounded_box_is_a_quarter_turn() {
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
        json!({"edges": [{"where": {"direction": "z", "type": "line"}}], "radius": 3}),
    ));
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.project_edges",
        json!({"sketch": sk, "edges": [{"where": {"type": "circle", "at": {"axis": "z", "value": 20}}}]}),
    ));
    let i = info(&r, &mut s, sk);
    let arcs: Vec<&Value> = i["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "arc")
        .collect();
    assert_eq!(arcs.len(), 4);
    for a in arcs {
        let sweep =
            (a["end_deg"].as_f64().unwrap() - a["start_deg"].as_f64().unwrap()).rem_euclid(360.0);
        assert!(near(sweep, 90.0), "{a}");
    }
}
