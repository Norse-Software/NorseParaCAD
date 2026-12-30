#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Fillet, chamfer and shell made through the commands: edges and faces are chosen by
//! number, by a point or by a description, and are found again when the part changes.
//! Volumes are worked out by hand: the material a round or a cut takes away from a
//! straight edge is (1 - pi/4) r^2 or d^2/2 times its length.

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
fn round_edge(radius: f64, length: f64) -> f64 {
    (1.0 - PI / 4.0) * radius * radius * length
}

fn upright() -> Value {
    json!({"where": {"direction": "z", "type": "line"}})
}

// ------------------------------------------------------------------ fillet and chamfer

#[test]
fn rounding_the_upright_edges_takes_the_material_a_round_takes() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [upright()], "radius": 3}),
    );
    assert_eq!(ok(&v)["type"], "fillet");
    assert_eq!(ok(&v)["references"], 4, "{v}");
    assert!(
        near(volume(&r, &mut s), BOX - 4.0 * round_edge(3.0, 20.0)),
        "{}",
        volume(&r, &mut s)
    );
}

#[test]
fn cutting_the_upright_edges_takes_the_material_a_cut_takes() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": [upright()], "distance": 2}),
    );
    assert_eq!(ok(&v)["references"], 4);
    assert!(near(volume(&r, &mut s), BOX - 4.0 * 2.0 * 2.0 / 2.0 * 20.0));
}

#[test]
fn edges_can_be_given_by_number_by_a_point_and_by_description() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    // the upright edge at the origin: by a point near it
    ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [{"near": [0.2, 0.1, 10]}], "radius": 2}),
    ));
    assert!(near(volume(&r, &mut s), BOX - round_edge(2.0, 20.0)));
    // and one by its number in the list the part had when the feature was made
    let list = ok(&run(
        &r,
        &mut s,
        "model.edges",
        json!({"where": {"near": [40, 30, 10], "within": 0.5}}),
    ))["edges"]
        .clone();
    let number = list[0]["index"].as_u64().unwrap();
    ok(&run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": [{"index": number}], "distance": 1}),
    ));
    assert!(near(
        volume(&r, &mut s),
        BOX - round_edge(2.0, 20.0) - 0.5 * 20.0
    ));
}

#[test]
fn every_edge_of_a_cylinder_is_a_rim() {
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
        "feature.add_fillet",
        json!({"edges": [{"where": {"type": "circle", "at": {"axis": "z", "value": 20}}}], "radius": 2}),
    );
    assert_eq!(ok(&v)["references"], 1);
    // the removed ring: the corner's area swept round the axis (Pappus), its centre of
    // area r^3 / 6A in from the rim's outer circle along the radius
    let (rad, rim) = (2.0, 10.0);
    let area = round_edge(rad, 1.0);
    let ring = 2.0 * PI * (area * (rim - rad) + rad.powi(3) / 6.0);
    assert!(near(volume(&r, &mut s), PI * 100.0 * 20.0 - ring));
}

#[test]
fn all_edges_rounds_the_whole_body_and_needs_no_edges() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"all_edges": true, "radius": 2}),
    );
    assert_eq!(ok(&v)["references"], 0, "{v}");
    let got = volume(&r, &mut s);
    assert!(got < BOX - 4.0 * round_edge(2.0, 20.0), "{got}");
    // all twelve edges: less than the sum along their lengths (corners), more than nothing
    let all_lengths = 4.0 * (40.0 + 30.0 + 20.0);
    assert!(got > BOX - round_edge(2.0, all_lengths) - 1.0, "{got}");
}

#[test]
fn a_fillet_or_chamfer_without_edges_is_refused_with_how_to_say_them() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    for kind in ["fillet", "chamfer"] {
        let v = run(&r, &mut s, &format!("feature.add_{kind}"), json!({}));
        assert_eq!(code(&v), "invalid_input", "{v}");
        assert!(v["error"]["hint"].as_str().unwrap().contains("model.edges"));
    }
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "feature.add_fillet",
            json!({"edges": [{"where": {"length_min": 1000}}]})
        )),
        "no_match"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "feature.add_fillet",
            json!({"edges": [{"index": 99}]})
        )),
        "invalid_input"
    );
    // a misspelt field is an error, not a fillet of the default
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "feature.add_fillet",
            json!({"edge": [upright()]})
        )),
        "invalid_input"
    );
    // the stored references cannot be handed in
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "feature.add_fillet",
            json!({"all_edges": true, "refs": []})
        )),
        "invalid_input"
    );
    assert!(near(volume(&r, &mut s), BOX), "nothing was added");
}

#[test]
fn a_part_with_no_body_has_nothing_to_point_at() {
    let (r, mut s) = setup();
    let v = run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [upright()]}),
    );
    assert_eq!(code(&v), "no_body", "{v}");
}

#[test]
fn a_radius_that_does_not_fit_gives_a_feature_that_says_why() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [upright()], "radius": 30}),
    );
    assert_eq!(v["ok"], true, "{v}");
    assert!(
        v["warnings"][0]
            .as_str()
            .unwrap()
            .contains("does not build")
    );
    let b = run(&r, &mut s, "part.rebuild", json!({}));
    let msg = ok(&b)["errors"][0]["message"].as_str().unwrap();
    assert!(
        msg.starts_with("Fillet: fillet failed - radius 30.000"),
        "{msg}"
    );
    assert!(near(volume(&r, &mut s), BOX), "the body is as it was");
}

// ------------------------------------------------------------------ edges are remembered

#[test]
fn the_edges_follow_the_part_when_it_changes() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "w", "expression": "40"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": "w", "b": 30, "c": 20}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [upright()], "radius": 3}),
    ));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "w", "expression": "65"}),
    ));
    let b = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    assert_eq!(b["errors"], json!([]), "{b}");
    assert!(
        near(
            volume(&r, &mut s),
            65.0 * 30.0 * 20.0 - 4.0 * round_edge(3.0, 20.0)
        ),
        "{}",
        volume(&r, &mut s)
    );
    assert_eq!(b["log"], json!([]));
}

#[test]
fn a_feature_put_in_front_does_not_send_the_fillet_to_other_edges() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [upright()], "radius": 3}),
    ));
    // a hole through the middle, put in front of the fillet: every edge is numbered anew
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 5, "b": 30, "operation": "cut", "origin": [20, 15, -5], "index": 1}),
    ));
    let b = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    assert_eq!(b["errors"], json!([]), "{b}");
    let hole = PI * 25.0 * 20.0;
    assert!(
        near(volume(&r, &mut s), BOX - hole - 4.0 * round_edge(3.0, 20.0)),
        "{}",
        volume(&r, &mut s)
    );
}

#[test]
fn a_pick_is_made_against_the_part_as_it_is_at_the_place_the_feature_goes() {
    let upright_edges = |index: Option<usize>| {
        let mut args = json!({"edges": [upright()], "radius": 1});
        if let Some(i) = index {
            args["index"] = json!(i);
        }
        args
    };
    let with_hole = || {
        let (r, mut s) = setup();
        block(&r, &mut s);
        ok(&run(
            &r,
            &mut s,
            "feature.add_primitive",
            json!({"kind": "cylinder", "a": 5, "b": 30, "operation": "cut", "origin": [20, 15, -5]}),
        ));
        (r, s)
    };
    // the hole's seam is an upright line too, but it only exists after the hole
    let (r, mut s) = with_hole();
    let before = run(&r, &mut s, "feature.add_fillet", upright_edges(Some(1)));
    assert_eq!(ok(&before)["references"], 4);
    let (r, mut s) = with_hole();
    let after = run(&r, &mut s, "feature.add_fillet", upright_edges(None));
    assert_eq!(ok(&after)["references"], 5, "{after}");
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "feature.add_fillet",
            json!({"edges": [upright()], "index": 40})
        )),
        "invalid_input"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "feature.add_fillet",
            json!({"edges": [upright()], "index": 0})
        )),
        "no_body"
    );
}

#[test]
fn edges_that_cannot_be_found_any_more_are_said_so_and_the_rest_is_still_done() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": [upright()], "distance": 1}),
    ));
    // a sphere in place of the box: none of the edges is anywhere
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 1, "set": {"kind": "sphere", "a": 10}}),
    ));
    let b = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    assert_eq!(b["ok"], false, "{b}");
    let log = b["log"].as_array().unwrap();
    assert!(
        log.iter()
            .any(|l| l.as_str().unwrap().contains("could not be found")),
        "{log:?}"
    );
}

// ------------------------------------------------------------------ editing

#[test]
fn the_radius_and_the_edges_can_be_changed_afterwards() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let id = ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [{"near": [0, 0, 10]}], "radius": 2}),
    ))["feature"]
        .clone();
    assert!(near(volume(&r, &mut s), BOX - round_edge(2.0, 20.0)));
    // only the radius: the same edge
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"radius": 4}}),
    ));
    assert!(near(volume(&r, &mut s), BOX - round_edge(4.0, 20.0)));
    // other edges
    let u = run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"edges": [upright()]}}),
    );
    ok(&u);
    assert!(near(volume(&r, &mut s), BOX - 4.0 * round_edge(4.0, 20.0)));
    let got = ok(&run(&r, &mut s, "feature.get", json!({"feature": id}))).clone();
    assert_eq!(got["feature"]["refs"].as_array().unwrap().len(), 4, "{got}");
    assert!(
        got["feature"].get("edges").is_none(),
        "only references are kept"
    );
    // a pick that fits nothing leaves the feature as it was
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "feature.update",
            json!({"feature": id, "set": {"edges": [{"where": {"length_min": 1000}}]}})
        )),
        "no_match"
    );
    assert!(near(volume(&r, &mut s), BOX - 4.0 * round_edge(4.0, 20.0)));
    // faces are not edges
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "feature.update",
            json!({"feature": id, "set": {"faces": []}})
        )),
        "invalid_input"
    );
}

// ------------------------------------------------------------------ shell

#[test]
fn a_shell_open_at_the_top_leaves_the_walls_and_the_floor() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "feature.add_shell",
        json!({"faces": [{"where": {"facing": "top"}}], "thickness": 2}),
    );
    assert_eq!(ok(&v)["references"], 1);
    let cavity = (40.0 - 4.0) * (30.0 - 4.0) * (20.0 - 2.0);
    assert!(
        near(volume(&r, &mut s), BOX - cavity),
        "{}",
        volume(&r, &mut s)
    );
}

#[test]
fn a_shell_with_no_open_face_is_a_wall_round_a_closed_hollow() {
    // the old program gave the hollow in place of the wall
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_shell",
        json!({"thickness": 2}),
    ));
    assert!(near(
        volume(&r, &mut s),
        40.0 * 30.0 * 20.0 - 36.0 * 26.0 * 16.0
    ));
}

#[test]
fn a_shell_follows_the_part_and_a_wall_of_nothing_says_so() {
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
    ok(&run(
        &r,
        &mut s,
        "feature.add_shell",
        json!({"faces": [{"where": {"facing": "top"}}], "thickness": 2}),
    ));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "h", "expression": "35"}),
    ));
    let cavity = 36.0 * 26.0 * 33.0;
    assert!(near(volume(&r, &mut s), 40.0 * 30.0 * 35.0 - cavity));
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 2, "set": {"thickness": 0}}),
    ));
    let b = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    assert_eq!(
        b["errors"][0]["message"], "Shell: shell thickness is zero",
        "{b}"
    );
}

#[test]
fn a_shell_can_be_changed_to_open_other_faces() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_shell",
        json!({"faces": [{"where": {"facing": "top"}}], "thickness": 2}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 2, "set": {"faces": [{"where": {"facing": "top"}}, {"where": {"facing": "bottom"}}]}}),
    ));
    let cavity = 36.0 * 26.0 * 20.0;
    assert!(
        near(volume(&r, &mut s), BOX - cavity),
        "{}",
        volume(&r, &mut s)
    );
}

// ------------------------------------------------------------------ several bodies

#[test]
fn the_body_that_holds_the_edges_is_the_one_that_is_changed() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 20, "b": 20, "c": 10, "operation": "new", "origin": [60, 0, 0]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [{"where": {"direction": "z", "near": [60, 0, 5], "within": 1}}], "radius": 2}),
    ));
    let m = ok(&run(&r, &mut s, "part.measure", json!({}))).clone();
    let volumes: Vec<f64> = m["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .collect();
    assert!(near(volumes[0], BOX), "{volumes:?}");
    assert!(
        near(volumes[1], 4000.0 - round_edge(2.0, 10.0)),
        "{volumes:?}"
    );
}

// ------------------------------------------------------------------ keeping up with the part

fn stored_centre(r: &CommandRegistry, s: &mut Session, feature: i64) -> Vec<f64> {
    let f = ok(&run(r, s, "feature.get", json!({"feature": feature}))).clone();
    f["feature"]["refs"][0]["centre"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_f64().unwrap())
        .collect()
}

#[test]
fn what_a_reference_found_is_written_back_so_the_next_change_starts_from_there() {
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
    let id = ok(&run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": [{"near": [20, 0, 20]}], "distance": 1}),
    ))["feature"]
        .as_i64()
        .unwrap();
    assert!(near(stored_centre(&r, &mut s, id)[2], 20.0));
    // the box grows: the edge is where the top now is, and the reference says so
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "h", "expression": "24"}),
    ));
    assert!(
        near(stored_centre(&r, &mut s, id)[2], 24.0),
        "{:?}",
        stored_centre(&r, &mut s, id)
    );
    // and again, from there
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "h", "expression": "28"}),
    ));
    assert!(near(stored_centre(&r, &mut s, id)[2], 28.0));
    // the same by editing the box directly
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 1, "set": {"c": "31"}}),
    ));
    assert!(near(stored_centre(&r, &mut s, id)[2], 31.0));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "h", "expression": "31"}),
    ));
    // nothing changed on the way that the feature itself would call a change
    let b = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    assert_eq!(b["log"], json!([]));
}

#[test]
fn a_reference_that_was_lost_is_not_moved_to_whatever_was_nearest() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    let id = ok(&run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": [{"near": [20, 0, 20]}], "distance": 1}),
    ))["feature"]
        .as_i64()
        .unwrap();
    let before = stored_centre(&r, &mut s, id);
    // a sphere in place of the box: nothing is where the edge was
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 1, "set": {"kind": "sphere", "a": 10}}),
    ));
    assert_eq!(stored_centre(&r, &mut s, id), before);
}

#[test]
fn a_reference_that_is_not_sure_is_said_in_the_answers_not_only_in_the_log() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": [{"near": [20, 0, 20]}], "distance": 1}),
    ));
    let u = run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 1, "set": {"kind": "sphere", "a": 10}}),
    );
    // the chamfer is a feature that was not touched, so the note comes with the rebuild
    let b = run(&r, &mut s, "part.rebuild", json!({}));
    let said = |v: &Value| {
        v["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str().unwrap().contains("could not be found"))
    };
    assert!(said(&b), "{b}");
    let p = run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "x", "expression": "1"}),
    );
    assert!(said(&p), "{p}");
    let _ = u;
    // and the feature that was just changed says its own
    let (r, mut s) = setup();
    block(&r, &mut s);
    let c = run(
        &r,
        &mut s,
        "feature.add_chamfer",
        json!({"edges": [{"near": [20, 0, 20]}], "distance": 1}),
    );
    assert!(c["warnings"].as_array().unwrap().is_empty(), "{c}");
    let id = ok(&c)["feature"].as_i64().unwrap();
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": 1, "set": {"kind": "sphere", "a": 10}}),
    ));
    let e = run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"distance": 2}}),
    );
    assert!(said(&e), "{e}");
}
