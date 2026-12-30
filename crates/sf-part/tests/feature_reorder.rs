#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `feature.move` with `strict` (what the tree's drag and Move up/down send): a move that would
//! put a feature above what it is built from, below what is built from it, or stop a feature
//! that builds now from building is refused and the order is left as it was. A move that hurts
//! nothing is made and the part is rebuilt in the new order. Without `strict` the old way holds.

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

fn order(r: &CommandRegistry, s: &mut Session) -> Vec<String> {
    ok(&run(r, s, "document.info", json!({})))["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap().to_owned())
        .collect()
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["total_volume"]
        .as_f64()
        .unwrap()
}

/// Work Plane (z = 5), Sketch on it (a 20 x 10 rectangle), Extrude 4 of it, and a separate box.
fn part(r: &CommandRegistry, s: &mut Session) -> Vec<String> {
    let wp = ok(&run(
        r,
        s,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 5}),
    ))["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let sk = ok(&run(r, s, "sketch.new", json!({"plane": wp})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        r,
        s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [20, 10]}),
    ));
    ok(&run(
        r,
        s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 4}),
    ));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 3, "b": 3, "c": 3, "origin": [50, 0, 0], "operation": "new"}),
    ));
    order(r, s)
}

fn strict(r: &CommandRegistry, s: &mut Session, feature: &str, index: usize) -> Value {
    run(
        r,
        s,
        "feature.move",
        json!({"feature": feature, "index": index, "strict": true}),
    )
}

#[test]
fn a_feature_cannot_go_above_what_it_is_built_from_nor_below_what_is_built_from_it() {
    let (r, mut s) = setup();
    let names = part(&r, &mut s);
    assert_eq!(names.len(), 4, "{names:?}");
    let (sketch, extrude) = (names[1].clone(), names[2].clone());
    // the extrude above its sketch
    let up = strict(&r, &mut s, &extrude, 1);
    assert_eq!(up["ok"], json!(false), "{up}");
    assert_eq!(up["error"]["code"], json!("reorder_breaks"));
    let words = up["error"]["message"].as_str().unwrap();
    assert!(
        words.contains(&extrude) && words.contains(&sketch) && words.contains("built from"),
        "{words}"
    );
    assert!(up["error"]["details"]["feature"].as_i64().is_some());
    assert_eq!(order(&r, &mut s), names, "the order is as it was");
    // the sketch below its extrude
    let down = strict(&r, &mut s, &sketch, 2);
    assert_eq!(down["error"]["code"], json!("reorder_breaks"), "{down}");
    assert!(
        down["error"]["message"]
            .as_str()
            .unwrap()
            .contains("cannot go below")
    );
    assert_eq!(order(&r, &mut s), names);
    assert!((volume(&r, &mut s) - (20.0 * 10.0 * 4.0 + 27.0)).abs() < 1e-6);
}

/// The part, and a fillet of 1 on the top front edge of the extrude: the fillet holds a
/// reference to the extrude's edge, which `depends_on` does not list; only the build tells.
fn filleted(r: &CommandRegistry, s: &mut Session) -> Vec<String> {
    part(r, s);
    ok(&run(
        r,
        s,
        "feature.add_fillet",
        json!({"edges": [{"near": [10, 0, 9]}], "radius": 1}),
    ));
    order(r, s)
}

#[test]
fn a_move_that_stops_a_later_feature_from_building_is_put_back() {
    let (r, mut s) = setup();
    let names = filleted(&r, &mut s);
    assert_eq!(names.len(), 5, "{names:?}");
    let full = volume(&r, &mut s);
    // the extrude below the fillet of its edge
    let v = strict(&r, &mut s, &names[2], 4);
    assert_eq!(v["ok"], json!(false), "{v}");
    assert_eq!(v["error"]["code"], json!("reorder_breaks"));
    let words = v["error"]["message"].as_str().unwrap();
    assert!(
        words.contains("loses what") && words.contains(&names[4]),
        "{words}"
    );
    let broken = v["error"]["details"]["broken"].as_array().unwrap();
    assert!(
        broken.iter().any(|b| b["name"] == json!(names[4])),
        "the fillet is named: {broken:?}"
    );
    assert_eq!(order(&r, &mut s), names, "put back");
    assert!((volume(&r, &mut s) - full).abs() < 1e-6);
    // the fillet itself above the extrude: it does not build there
    let v = strict(&r, &mut s, &names[4], 0);
    assert_eq!(v["error"]["code"], json!("reorder_breaks"), "{v}");
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("does not build in that place"),
        "{v}"
    );
    assert_eq!(order(&r, &mut s), names);
    assert!(
        ok(&run(&r, &mut s, "part.rebuild", json!({})))["errors"]
            .as_array()
            .unwrap()
            .is_empty(),
        "and it all builds again"
    );
}

#[test]
fn a_move_that_hurts_nothing_is_made_and_the_part_rebuilt() {
    let (r, mut s) = setup();
    let names = part(&r, &mut s);
    // the separate box to the top
    let v = strict(&r, &mut s, &names[3], 0);
    let res = ok(&v);
    assert_eq!(res["index"], json!(0));
    assert_eq!(
        order(&r, &mut s),
        [
            names[3].clone(),
            names[0].clone(),
            names[1].clone(),
            names[2].clone()
        ]
    );
    assert!((volume(&r, &mut s) - (20.0 * 10.0 * 4.0 + 27.0)).abs() < 1e-6);
    // one undo puts it back
    run(&r, &mut s, "session.undo", json!({}));
    assert_eq!(order(&r, &mut s), names);
}

#[test]
fn without_strict_a_move_into_a_place_where_it_does_not_build_is_made_with_a_warning() {
    let (r, mut s) = setup();
    let names = part(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "feature.move",
        json!({"feature": names[2], "index": 0}),
    );
    ok(&v);
    assert_eq!(order(&r, &mut s)[0], names[2]);
    assert!(
        v["warnings"].as_array().is_some_and(|w| !w.is_empty()),
        "{v}"
    );
}
