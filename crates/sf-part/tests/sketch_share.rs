#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wave 1.3: points lined up while drawing (`horizontal` / `vertical` given two points), and one
//! sketch shared by several features (`sketch.info` says who uses it in `used_by`).
//! The numbers are worked out here: a 20 x 10 rectangle extruded 5 mm is 1000 mm^3, revolved a
//! full turn about the Y axis (x from 0 to 20, y from 0 to 10: a cylinder r 20, h 10) is
//! pi * 20^2 * 10.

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
    let made = r.call(&mut s, "part.new", json!({})).0;
    assert_eq!(made["ok"], json!(true));
    (r, s)
}

fn call(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: Value) -> Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    v["result"].clone()
}

fn new_sketch(r: &CommandRegistry, s: &mut Session) -> i64 {
    ok(call(r, s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap()
}

fn point(info: &Value, id: u64) -> [f64; 2] {
    let p = info["points"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == json!(id))
        .unwrap();
    [p["at"][0].as_f64().unwrap(), p["at"][1].as_f64().unwrap()]
}

#[test]
fn two_points_are_held_level_and_upright_by_sketch_constrain() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let a = ok(call(
        &r,
        &mut s,
        "sketch.add_point",
        json!({"sketch": sk, "at": [3, 4]}),
    ))["points"][0]
        .as_u64()
        .unwrap();
    let b = ok(call(
        &r,
        &mut s,
        "sketch.add_point",
        json!({"sketch": sk, "at": [10, 6]}),
    ))["points"][0]
        .as_u64()
        .unwrap();
    let before = ok(call(&r, &mut s, "sketch.info", json!({"sketch": sk})));
    let dof = before["status"]["degrees_of_freedom"].as_u64().unwrap();
    assert_eq!(dof, 4);
    ok(call(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "horizontal", "points": [a, b]}),
    ));
    let info = ok(call(&r, &mut s, "sketch.info", json!({"sketch": sk})));
    let (pa, pb) = (point(&info, a), point(&info, b));
    assert!((pa[1] - pb[1]).abs() < 1e-9, "{pa:?} {pb:?}");
    assert_eq!(info["status"]["degrees_of_freedom"], json!(3));
    ok(call(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "vertical", "points": [a, b]}),
    ));
    let info = ok(call(&r, &mut s, "sketch.info", json!({"sketch": sk})));
    let (pa, pb) = (point(&info, a), point(&info, b));
    assert!((pa[0] - pb[0]).abs() < 1e-9 && (pa[1] - pb[1]).abs() < 1e-9);
    assert_eq!(info["status"]["degrees_of_freedom"], json!(2));
    // a point with itself is refused; so are three points, or points and a line at once
    for bad in [
        json!({"kind": "horizontal", "points": [a, a]}),
        json!({"kind": "vertical", "points": [a, b, a]}),
        json!({"kind": "horizontal", "points": [a]}),
    ] {
        let mut args = bad.clone();
        args["sketch"] = json!(sk);
        let got = call(&r, &mut s, "sketch.constrain", args);
        assert_eq!(got["ok"], json!(false), "{bad} was taken: {got}");
    }
}

#[test]
fn a_line_drawn_with_its_end_lined_up_with_a_point_is_held_there_in_one_undo_step() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let p = ok(call(
        &r,
        &mut s,
        "sketch.add_point",
        json!({"sketch": sk, "at": [30, 12]}),
    ))["points"][0]
        .as_u64()
        .unwrap();
    // as the window asks it: the end of the line level with the point
    let drawn = ok(call(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [0, 0], "to": [10, 12],
               "infer": [{"kind": "horizontal", "points": [{"new": 0, "point": 1}, p]}]}),
    ));
    assert_eq!(drawn["inferred"][0]["kind"], json!("horizontal"), "{drawn}");
    assert!(drawn["inferred"][0]["constraint"].is_u64(), "{drawn}");
    let line = drawn["entities"][0].as_u64().unwrap();
    // moving the point drags the end of the line with it (the two stay level)
    ok(call(
        &r,
        &mut s,
        "sketch.move_point",
        json!({"sketch": sk, "point": p, "to": [30, 20]}),
    ));
    let info = ok(call(&r, &mut s, "sketch.info", json!({"sketch": sk})));
    let ent = info["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == json!(line))
        .unwrap()
        .clone();
    let end = ent["to"][1].as_f64().unwrap();
    let held = point(&info, p)[1];
    assert!((end - held).abs() < 1e-6, "end {end}, point {held}");
    // one undo takes the line and its constraint
    let n_before = info["constraints"].as_array().unwrap().len();
    ok(call(&r, &mut s, "session.undo", json!({})));
    ok(call(&r, &mut s, "session.undo", json!({})));
    let info = ok(call(&r, &mut s, "sketch.info", json!({"sketch": sk})));
    assert!(
        info["entities"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["id"] != json!(line))
    );
    assert!(info["constraints"].as_array().unwrap().len() < n_before);
}

fn rectangle(r: &CommandRegistry, s: &mut Session, sk: i64) {
    ok(call(
        r,
        s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [20, 10]}),
    ));
}

fn volumes(r: &CommandRegistry, s: &mut Session) -> Vec<f64> {
    ok(call(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .collect()
}

#[test]
fn one_sketch_is_shared_by_an_extrude_and_a_revolve_and_says_so() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    rectangle(&r, &mut s, sk);
    let info = ok(call(&r, &mut s, "sketch.info", json!({"sketch": sk})));
    assert_eq!(info["used_by"], json!([]), "nothing uses it yet");
    let e = ok(call(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 5, "operation": "new"}),
    ));
    let rv = ok(call(
        &r,
        &mut s,
        "feature.add_revolve",
        json!({"sketch_id": sk, "axis": "Y", "angle": 360, "operation": "new"}),
    ));
    let info = ok(call(&r, &mut s, "sketch.info", json!({"sketch": sk})));
    let users = info["used_by"].as_array().unwrap();
    assert_eq!(users.len(), 2, "{info}");
    assert_eq!(users[0]["type"], json!("extrude"));
    assert_eq!(users[1]["type"], json!("revolve"));
    assert_eq!(users[0]["id"], e["feature"], "{e}");
    assert_eq!(users[1]["id"], rv["feature"], "{rv}");
    // both built from the one sketch, each with its own volume
    let mut v = volumes(&r, &mut s);
    v.sort_by(f64::total_cmp);
    assert_eq!(v.len(), 2, "{v:?}");
    let box_ = 20.0 * 10.0 * 5.0;
    let ring = std::f64::consts::PI * 20.0 * 20.0 * 10.0;
    assert!((v[0] - box_).abs() < 1e-3 * box_, "{v:?}");
    assert!((v[1] - ring).abs() < 1e-3 * ring, "{v:?}");
    // a suppressed user is still listed, and says so
    let id = users[0]["id"].clone();
    ok(call(&r, &mut s, "feature.suppress", json!({"feature": id})));
    let info = ok(call(&r, &mut s, "sketch.info", json!({"sketch": sk})));
    assert_eq!(info["used_by"][0]["suppressed"], json!(true), "{info}");
    assert_eq!(info["used_by"][1]["suppressed"], json!(false));
}
