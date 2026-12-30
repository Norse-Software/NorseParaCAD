#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A region `part.regions` finds is one an extrude of the whole sketch can use: a pointed arch
//! whose two arcs meet at the top in two points of their own, tied by a coincident constraint,
//! extrudes; and so does a triangle whose sides run on past the corners. Areas and volumes are
//! checked against formulas worked out here.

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

fn ids(v: &Value, key: &str) -> Vec<u64> {
    v[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap())
        .collect()
}

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1.0)
}

#[test]
fn a_pointed_arch_whose_arcs_meet_in_two_coincident_points_extrudes() {
    let (r, mut s) = setup();
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    // an equilateral pointed arch over a span of 40, its top at (0, 118): each arc has the
    // span as radius and is centred on the other springing point
    let span = 40.0_f64;
    let spring = 118.0 - span / 2.0 * 3.0_f64.sqrt();
    let bottom = 40.0;
    // the left arc from the top down to the left springing, the right one from the right
    // springing up to (nearly) the top: it stops a hair short, so its end is a point of its own
    let left = ok(&run(
        &r,
        &mut s,
        "sketch.add_arc",
        json!({"sketch": sk, "center": [20.0, spring], "radius": span,
               "start_deg": 120, "end_deg": 180, "weld": false}),
    ));
    let right = ok(&run(
        &r,
        &mut s,
        "sketch.add_arc",
        json!({"sketch": sk, "center": [-20.0, spring], "radius": span,
               "start_deg": 0, "end_deg": 59.999, "weld": false}),
    ));
    let (lp, rp) = (ids(&left, "points"), ids(&right, "points"));
    // the two ends at the top are points of their own
    let (top_left, top_right) = (lp[1], rp[2]);
    assert_ne!(top_left, top_right);
    // the walls and the sill, joined to the arcs' springing points
    for (from, to) in [
        ([-20.0, spring], [-20.0, bottom]),
        ([-20.0, bottom], [20.0, bottom]),
        ([20.0, bottom], [20.0, spring]),
    ] {
        ok(&run(
            &r,
            &mut s,
            "sketch.add_line",
            json!({"sketch": sk, "from": from, "to": to}),
        ));
    }
    // the centres and the springing points stay where they are, and the top is tied with a
    // coincident constraint, as the person did: the solver brings the two ends together
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "fix", "points": [lp[0], lp[2], rp[0], rp[1]]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "coincident", "points": [top_left, top_right]}),
    ));
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk})));
    let pts = info["points"].as_array().unwrap();
    let id_of = |p: &Value| p["id"].as_u64().unwrap();
    assert!(
        pts.iter().any(|p| id_of(p) == top_left) && pts.iter().any(|p| id_of(p) == top_right),
        "the two top points are still two: {info}"
    );
    let at = |id: u64| {
        let p = pts.iter().find(|p| id_of(p) == id).unwrap();
        [p["at"][0].as_f64().unwrap(), p["at"][1].as_f64().unwrap()]
    };
    let (a, b) = (at(top_left), at(top_right));
    assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6, "{a:?} {b:?}");
    assert!(a[0].abs() < 1e-6 && (a[1] - 118.0).abs() < 1e-6, "{a:?}");
    assert!(info["open_ends"].as_array().unwrap().is_empty(), "{info}");

    let arch = span * span * (std::f64::consts::PI / 3.0 - 3.0_f64.sqrt() / 4.0);
    let area = arch + span * (spring - bottom);
    let regions = ok(&run(&r, &mut s, "part.regions", json!({"sketch": sk})));
    let regions = regions["regions"].as_array().unwrap();
    assert_eq!(regions.len(), 1, "{regions:?}");
    assert!(near(regions[0]["area"].as_f64().unwrap(), area, 1e-6));
    assert_eq!(info["closed_regions"], json!(1), "{info}");

    // the whole sketch, as the Extrude button gives it
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 10}),
    ));
    let measured = ok(&run(&r, &mut s, "part.measure", json!({})));
    let volume = measured["total_volume"].as_f64().unwrap();
    assert!(
        near(volume, area * 10.0, 1e-6),
        "{volume} != {}",
        area * 10.0
    );
}

#[test]
fn a_triangle_whose_sides_run_on_past_the_corners_extrudes() {
    let (r, mut s) = setup();
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    // three lines that cross each other: the triangle (0,0) (30,0) (0,30), each side 5 longer
    // at both ends, so no line ends where another does
    for (from, to) in [
        ([-5.0, 0.0], [35.0, 0.0]),
        ([0.0, -5.0], [0.0, 35.0]),
        ([-5.0, 35.0], [35.0, -5.0]),
    ] {
        ok(&run(
            &r,
            &mut s,
            "sketch.add_line",
            json!({"sketch": sk, "from": from, "to": to}),
        ));
    }
    let regions = ok(&run(&r, &mut s, "part.regions", json!({"sketch": sk})));
    let regions = regions["regions"].as_array().unwrap();
    assert_eq!(regions.len(), 1, "{regions:?}");
    let area = 30.0 * 30.0 / 2.0;
    assert!(near(regions[0]["area"].as_f64().unwrap(), area, 1e-6));
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 4}),
    ));
    let measured = ok(&run(&r, &mut s, "part.measure", json!({})));
    let volume = measured["total_volume"].as_f64().unwrap();
    assert!(near(volume, area * 4.0, 1e-6), "{volume}");
}
