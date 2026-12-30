#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Redefine Sketch Plane (`sketch.set_plane`): a sketch drawn on the wrong plane is moved to the
//! right one, its drawing keeps its place in the sketch's own X and Y, and the extrusion made
//! from it goes along. A plane made after the sketch cannot carry it, and Undo puts it back.
//! Where the solid ends up is worked out here from the plane's offset and the extrusion depth.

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
    assert_eq!(r.call(&mut s, "part.new", json!({})).0["ok"], json!(true));
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    v["result"].clone()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// The box round the part: (min, max).
fn bbox(r: &CommandRegistry, s: &mut Session) -> ([f64; 3], [f64; 3]) {
    let m = ok(&run(r, s, "part.measure", json!({})));
    let b = &m["bodies"][0]["bbox"];
    let v = |k: &str| [0, 1, 2].map(|i| b[k][i].as_f64().unwrap());
    (v("min"), v("max"))
}

/// A work plane 80 above XY, then a 10 x 20 rectangle sketched on XY and extruded 5.
fn part(r: &CommandRegistry, s: &mut Session) -> i64 {
    ok(&run(
        r,
        s,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 80}),
    ));
    let sk = ok(&run(r, s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        r,
        s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [10, 20]}),
    ));
    ok(&run(
        r,
        s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 5}),
    ));
    sk
}

#[test]
fn a_sketch_moved_to_the_work_plane_takes_its_extrusion_with_it() {
    let (r, mut s) = setup();
    let sk = part(&r, &mut s);
    let (lo, hi) = bbox(&r, &mut s);
    assert!(near(lo[2], 0.0) && near(hi[2], 5.0), "{lo:?} {hi:?}");
    let moved = ok(&run(
        &r,
        &mut s,
        "sketch.set_plane",
        json!({"sketch": sk, "plane": "Work Plane"}),
    ));
    assert_eq!(moved["plane"], json!("Work Plane"));
    assert!(near(moved["frame"]["origin"][2].as_f64().unwrap(), 80.0));
    // the plane is 80 up and the extrusion 5 deep: from 80 to 85, the same 10 x 20 in X and Y
    let (lo, hi) = bbox(&r, &mut s);
    assert!(near(lo[2], 80.0) && near(hi[2], 85.0), "{lo:?} {hi:?}");
    assert!(near(hi[0] - lo[0], 10.0) && near(hi[1] - lo[1], 20.0));
    let m = ok(&run(&r, &mut s, "part.measure", json!({})));
    assert!(near(m["total_volume"].as_f64().unwrap(), 10.0 * 20.0 * 5.0));
    // the sketch says where it is now
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk})));
    assert_eq!(info["plane"]["name"], json!("Work Plane"));
    assert!(near(info["plane"]["origin"][2].as_f64().unwrap(), 80.0));
    // one undo step puts it back on XY
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let (lo, hi) = bbox(&r, &mut s);
    assert!(near(lo[2], 0.0) && near(hi[2], 5.0), "{lo:?} {hi:?}");
}

#[test]
fn a_sketch_moved_to_the_front_plane_stands_upright() {
    let (r, mut s) = setup();
    let sk = part(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "sketch.set_plane",
        json!({"sketch": sk, "plane": "XZ"}),
    ));
    // on XZ the sketch's 20 runs up Z and the 5 of the extrusion along Y
    let (lo, hi) = bbox(&r, &mut s);
    assert!(near(hi[2] - lo[2], 20.0), "{lo:?} {hi:?}");
    assert!(near(hi[1] - lo[1], 5.0), "{lo:?} {hi:?}");
}

#[test]
fn a_plane_made_after_the_sketch_cannot_carry_it_and_says_why() {
    let (r, mut s) = setup();
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 30}),
    ));
    // (a work plane is called Work Plane when it is given no name)
    let later = "Work Plane";
    let refused = run(
        &r,
        &mut s,
        "sketch.set_plane",
        json!({"sketch": sk, "plane": later}),
    );
    assert_eq!(refused["ok"], json!(false), "{refused}");
    assert_eq!(refused["error"]["code"], json!("unknown_plane"));
    assert!(
        refused["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("made after this sketch"),
        "{refused}"
    );
    // nothing moved
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk})));
    assert_eq!(info["plane"]["name"], json!("XY"));
    // plane and face together, or neither, are refused too
    for args in [
        json!({"sketch": sk}),
        json!({"sketch": sk, "plane": "XZ", "face": {"index": 0}}),
    ] {
        let v = run(&r, &mut s, "sketch.set_plane", args);
        assert_eq!(v["ok"], json!(false), "{v}");
    }
}
