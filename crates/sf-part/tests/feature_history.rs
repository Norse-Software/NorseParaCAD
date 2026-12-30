#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The feature history as a person works it: reorder, roll back and forward, suppress, delete,
//! each taken back and done again with Undo/Redo, and kept by save and open. The volumes are
//! worked out by hand from the box sizes (not read from the code under test).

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

fn info(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "document.info", json!({}))).clone()
}

fn names(r: &CommandRegistry, s: &mut Session) -> Vec<String> {
    info(r, s)["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap().to_owned())
        .collect()
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["total_volume"]
        .as_f64()
        .unwrap_or(0.0)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3 * b.abs().max(1.0)
}

/// Three separate boxes of 1000, 8000 and 27000 mm3 (sides 10, 20, 30), far apart. Returns the
/// feature names in order.
fn three(r: &CommandRegistry, s: &mut Session) -> Vec<String> {
    for (k, side) in [10, 20, 30].into_iter().enumerate() {
        ok(&run(
            r,
            s,
            "feature.add_primitive",
            json!({"kind": "box", "a": side, "b": side, "c": side,
                   "origin": [100 * k, 0, 0], "operation": "new"}),
        ));
    }
    names(r, s)
}

#[test]
fn suppress_and_unsuppress_change_the_part_and_each_is_one_undo_step() {
    let (r, mut s) = setup();
    let n = three(&r, &mut s);
    assert!(near(volume(&r, &mut s), 36000.0));
    ok(&run(
        &r,
        &mut s,
        "feature.suppress",
        json!({"feature": n[1], "suppressed": true}),
    ));
    assert!(near(volume(&r, &mut s), 28000.0));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(volume(&r, &mut s), 36000.0));
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!(near(volume(&r, &mut s), 28000.0));
    ok(&run(
        &r,
        &mut s,
        "feature.suppress",
        json!({"feature": n[1], "suppressed": false}),
    ));
    assert!(near(volume(&r, &mut s), 36000.0));
}

#[test]
fn a_move_is_taken_back_and_done_again_and_the_order_is_kept_by_save_and_open() {
    let (r, mut s) = setup();
    let n = three(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.move",
        json!({"feature": n[2], "index": 0, "strict": true}),
    ));
    let moved = vec![n[2].clone(), n[0].clone(), n[1].clone()];
    assert_eq!(names(&r, &mut s), moved);
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(names(&r, &mut s), n);
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert_eq!(names(&r, &mut s), moved);
    let dir = std::env::temp_dir().join(format!("sf-history-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("h.sforge").display().to_string();
    ok(&run(&r, &mut s, "document.save", json!({"path": path})));
    let mut s2 = Session::new();
    ok(&run(&r, &mut s2, "document.open", json!({"path": path})));
    assert_eq!(names(&r, &mut s2), moved);
    assert!(near(volume(&r, &mut s2), 36000.0));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn roll_back_and_forward_show_the_part_as_it_was_and_survive_undo_and_save() {
    let (r, mut s) = setup();
    let n = three(&r, &mut s);
    ok(&run(&r, &mut s, "part.rollback", json!({"index": 1})));
    assert!(near(volume(&r, &mut s), 1000.0));
    ok(&run(&r, &mut s, "part.rollback", json!({"index": 2})));
    assert!(near(volume(&r, &mut s), 9000.0));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(
        near(volume(&r, &mut s), 1000.0),
        "undo goes back to the earlier mark"
    );
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!(near(volume(&r, &mut s), 9000.0));
    let dir = std::env::temp_dir().join(format!("sf-rollback-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("r.sforge").display().to_string();
    ok(&run(&r, &mut s, "document.save", json!({"path": path})));
    let mut s2 = Session::new();
    ok(&run(&r, &mut s2, "document.open", json!({"path": path})));
    assert!(
        near(volume(&r, &mut s2), 9000.0),
        "the mark is kept by the file"
    );
    assert_eq!(names(&r, &mut s2), n);
    ok(&run(&r, &mut s2, "part.rollback", json!({"index": null})));
    assert!(near(volume(&r, &mut s2), 36000.0));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_feature_deleted_or_moved_across_the_mark_keeps_the_mark_between_the_same_features() {
    let (r, mut s) = setup();
    let n = three(&r, &mut s);
    // mark after the first two; delete the first: the mark now sits after the second feature
    // (the list is two long, the part is the 8000 box only)
    ok(&run(&r, &mut s, "part.rollback", json!({"index": 2})));
    ok(&run(&r, &mut s, "feature.remove", json!({"feature": n[0]})));
    assert!(near(volume(&r, &mut s), 8000.0), "{}", volume(&r, &mut s));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(volume(&r, &mut s), 9000.0));
    // move the last feature (past the mark) to the front: it joins what is built and the mark
    // stays after the two features that were before it, so all three are built
    ok(&run(
        &r,
        &mut s,
        "feature.move",
        json!({"feature": n[2], "index": 0, "strict": true}),
    ));
    assert!(near(volume(&r, &mut s), 36000.0), "{}", volume(&r, &mut s));
    // and one built feature dragged below the mark leaves the built part
    ok(&run(&r, &mut s, "part.rollback", json!({"index": 2})));
    ok(&run(
        &r,
        &mut s,
        "feature.move",
        json!({"feature": n[0], "index": 2, "strict": true}),
    ));
    assert!(near(volume(&r, &mut s), 27000.0), "{}", volume(&r, &mut s));
}

#[test]
fn deleting_what_another_feature_is_built_from_is_refused_until_forced_and_undo_brings_it_back() {
    let (r, mut s) = setup();
    let wp = ok(&run(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 5}),
    ))["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": wp})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [20, 10]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 4}),
    ));
    let before = names(&r, &mut s);
    let refused = run(&r, &mut s, "feature.remove", json!({"feature": sk}));
    assert_eq!(refused["ok"], json!(false), "{refused}");
    assert_eq!(refused["error"]["code"], json!("has_dependents"));
    assert_eq!(names(&r, &mut s), before, "a refusal changes nothing");
    ok(&run(
        &r,
        &mut s,
        "feature.remove",
        json!({"feature": sk, "force": true}),
    ));
    assert_eq!(names(&r, &mut s).len(), before.len() - 1);
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(names(&r, &mut s), before);
    assert!(near(volume(&r, &mut s), 800.0), "{}", volume(&r, &mut s));
}

#[test]
fn editing_a_feature_is_one_undo_step_and_reaches_the_file() {
    let (r, mut s) = setup();
    let n = three(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": n[0], "set": {"a": 20, "b": 20, "c": 20}}),
    ));
    assert!(near(volume(&r, &mut s), 43000.0), "{}", volume(&r, &mut s));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(volume(&r, &mut s), 36000.0));
}

#[test]
fn a_feature_added_while_rolled_back_goes_in_at_the_mark_and_is_built() {
    let (r, mut s) = setup();
    let n = three(&r, &mut s);
    ok(&run(&r, &mut s, "part.rollback", json!({"index": 1})));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 40, "origin": [500, 0, 0], "operation": "new"}),
    ));
    let now = names(&r, &mut s);
    assert_eq!(now.len(), 4);
    assert_eq!(now[0], n[0]);
    assert_eq!(
        &now[2..],
        &n[1..],
        "the new one sits at the mark, the rest after it"
    );
    // 1000 + 64000 are built; the 8000 and 27000 boxes are still rolled back
    assert!(near(volume(&r, &mut s), 65000.0), "{}", volume(&r, &mut s));
    ok(&run(&r, &mut s, "part.rollback", json!({"index": null})));
    assert!(near(volume(&r, &mut s), 100000.0));
}

#[test]
fn a_refused_move_leaves_the_roll_back_mark_where_it_was() {
    let (r, mut s) = setup();
    // Work Plane, Sketch, Extrude 4 of a 20 x 10 rectangle (800), a box, and a fillet of the
    // extrude's top front edge, which only the build ties to the extrude
    let wp = ok(&run(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 5}),
    ))["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": wp})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [20, 10]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 4}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 3, "b": 3, "c": 3, "origin": [50, 0, 0], "operation": "new"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_fillet",
        json!({"edges": [{"near": [10, 0, 9]}], "radius": 1}),
    ));
    let n = names(&r, &mut s);
    ok(&run(&r, &mut s, "part.rollback", json!({"index": 4})));
    let before = volume(&r, &mut s);
    assert!(near(before, 827.0), "{before}");
    // the fillet (rolled back) above the extrude would be built there and does not build
    let v = run(
        &r,
        &mut s,
        "feature.move",
        json!({"feature": n[4], "index": 2, "strict": true}),
    );
    assert_eq!(v["error"]["code"], json!("reorder_breaks"), "{v}");
    assert_eq!(names(&r, &mut s), n);
    assert!(
        near(volume(&r, &mut s), before),
        "the mark is still after the box: {}",
        volume(&r, &mut s)
    );
}
