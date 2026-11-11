#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Parabolas and hyperbolas through the commands, as profiles of solids. The areas are worked out
//! here by calculus: the region between y = x^2 / (4f) and the line y = h is (4/3) x_h h with
//! x_h = sqrt(4 f h); the region between the branch x = a sqrt(1 + y^2/b^2) and the line x = X,
//! from y = -Y to Y, is 2XY - a (Y sqrt(1 + Y^2/b^2) + b asinh(Y/b)). The curves are exact in the
//! model (rational Bezier pieces), so the volumes agree to 1e-7 (a parabola) and
//! a few parts in a million (a hyperbola: the kernel's integration of a rational face).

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
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum()
}

fn new_sketch(r: &CommandRegistry, s: &mut Session) -> i64 {
    ok(&run(r, s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap()
}

fn entity(r: &CommandRegistry, s: &mut Session, sk: i64, id: &Value) -> Value {
    ok(&run(r, s, "sketch.info", json!({"sketch": sk})))["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == *id)
        .unwrap()
        .clone()
}

fn pt(v: &Value) -> [f64; 2] {
    [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()]
}

#[test]
fn a_parabolic_segment_extrudes_to_four_thirds_x_h_times_its_length() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let (f, xh): (f64, f64) = (2.0, 6.0);
    let h = xh * xh / (4.0 * f);
    let made = ok(&run(
        &r,
        &mut s,
        "sketch.add_parabola",
        json!({"sketch": sk, "vertex": [0, 0], "focus": [0, f], "start": xh, "end": -xh}),
    ))
    .clone();
    let id = made["entities"][0].clone();
    let e = entity(&r, &mut s, sk, &id);
    assert_eq!(e["kind"], json!("parabola"));
    assert!((e["focal_length"].as_f64().unwrap() - f).abs() < 1e-12);
    for q in e["samples"].as_array().unwrap() {
        let [x, y] = pt(q);
        assert!((y - x * x / (4.0 * f)).abs() < 1e-9);
    }
    // the ends (across the axis: +6 is to the left looking up, x = -6)
    let pts = made["points"].as_array().unwrap();
    assert_eq!(pts.len(), 4);
    ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [-xh, h], "to": [xh, h]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 5}),
    ));
    let want = 4.0 / 3.0 * xh * h * 5.0;
    let v = volume(&r, &mut s);
    assert!((v - want).abs() < 1e-7 * want, "{v} vs {want}");
}

#[test]
fn a_hyperbolic_region_extrudes_to_its_integral() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let (a, b, y): (f64, f64, f64) = (3.0, 2.0, 4.0);
    let made = ok(&run(
        &r,
        &mut s,
        "sketch.add_hyperbola",
        json!({"sketch": sk, "center": [0, 0], "vertex": [a, 0], "minor_radius": b, "start": -y, "end": y}),
    ))
    .clone();
    let e = entity(&r, &mut s, sk, &made["entities"][0]);
    let c = (a * a + b * b).sqrt();
    for q in e["samples"].as_array().unwrap() {
        let [px, py] = pt(q);
        let d = ((px + c).hypot(py) - (px - c).hypot(py)).abs();
        assert!((d - 2.0 * a).abs() < 1e-9, "|d1 - d2| = {d}");
    }
    let x = 8.0;
    let xe = a * (1.0 + (y / b).powi(2)).sqrt();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_polyline",
        json!({"sketch": sk, "points": [[xe, y], [x, y], [x, -y], [xe, -y]]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 2}),
    ));
    let area = 2.0 * x * y - a * (y * (1.0 + (y / b).powi(2)).sqrt() + b * (y / b).asinh());
    let v = volume(&r, &mut s);
    // (the curve is exact; the kernel integrates the volume of a rational face to a few parts in a
    // million, while the old fitted spline was off by 2e-4)
    assert!((v - 2.0 * area).abs() < 2e-5 * v, "{v} vs {}", 2.0 * area);
}

#[test]
fn conic_dimensions_and_refusals() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let made = ok(&run(
        &r,
        &mut s,
        "sketch.add_hyperbola",
        json!({"sketch": sk, "center": [0, 0], "vertex": [3, 0], "minor_radius": 2, "start": -2, "end": 2}),
    ))
    .clone();
    let id = made["entities"][0].clone();
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "radius_minor", "entities": [id], "value": 5}),
    ));
    let e = entity(&r, &mut s, sk, &id);
    assert!((e["minor_radius"].as_f64().unwrap() - 5.0).abs() < 1e-6);
    // a line tangent to it
    let l = ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [6, -1], "to": [6, 1]}),
    ))["entities"][0]
        .clone();
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "tangent", "entities": [l, id]}),
    ));
    // a parabola refuses a radius and two conics cannot be tangent here
    let p = ok(&run(
        &r,
        &mut s,
        "sketch.add_parabola",
        json!({"sketch": sk, "vertex": [20, 0], "focus": [21, 0], "start": -3, "end": 3}),
    ))["entities"][0]
        .clone();
    let no = run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "radius", "entities": [p], "value": 3}),
    );
    assert_eq!(no["ok"], json!(false));
    let no = run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "tangent", "entities": [p, id]}),
    );
    assert_eq!(no["ok"], json!(false));
    let no = run(
        &r,
        &mut s,
        "sketch.add_parabola",
        json!({"sketch": sk, "vertex": [0, 0], "focus": [0, 0], "start": -3, "end": 3}),
    );
    assert!(
        no["error"]["message"]
            .as_str()
            .unwrap()
            .contains("focal length"),
        "{no}"
    );
    let no = run(
        &r,
        &mut s,
        "sketch.add_hyperbola",
        json!({"sketch": sk, "center": [0, 0], "vertex": [1, 0], "minor_radius": 1, "start": 2, "end": 2}),
    );
    assert!(
        no["error"]["message"]
            .as_str()
            .unwrap()
            .contains("different"),
        "{no}"
    );
    // a point put on the parabola sits on it
    let q = ok(&run(
        &r,
        &mut s,
        "sketch.add_point",
        json!({"sketch": sk, "at": [25, 6], "on_entity": p}),
    ))["points"][0]
        .clone();
    let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk}))).clone();
    let at = pt(&info["points"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == q)
        .unwrap()["at"]);
    // the parabola may have moved to take it: |PF| = u + f in its frame as it is now
    let e = entity(&r, &mut s, sk, &p);
    let (v, f) = (pt(&e["vertex"]), pt(&e["focus"]));
    let fl = e["focal_length"].as_f64().unwrap();
    let axis = [(f[0] - v[0]) / fl, (f[1] - v[1]) / fl];
    let u = (at[0] - v[0]) * axis[0] + (at[1] - v[1]) * axis[1];
    let across = -(at[0] - v[0]) * axis[1] + (at[1] - v[1]) * axis[0];
    assert!(
        (u - across * across / (4.0 * fl)).abs() < 1e-6,
        "{at:?} {e}"
    );
}
