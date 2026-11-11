#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Bend Part on a body whose cross-section changes through the bend zone: a straight (ruled) loft
//! from a 20 x 10 rectangle to a 10 x 10 one, 100 long, through the commands. The volume is worked
//! out here: the straight parts as they are, the bent zone by Pappus with a changing section (the
//! integral of area x distance of its centroid from the axis over the angle), by the midpoint rule.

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
    ok(&run(r, s, "part.measure", json!({})))["total_volume"]
        .as_f64()
        .unwrap()
}

fn first_error(r: &CommandRegistry, s: &mut Session) -> String {
    ok(&run(r, s, "part.rebuild", json!({})))["errors"][0]["message"]
        .as_str()
        .unwrap_or("")
        .to_owned()
}

fn integral(f: impl Fn(f64) -> f64, from: f64, to: f64) -> f64 {
    let n = 20000;
    let h = (to - from) / n as f64;
    (0..n).map(|i| f(from + (i as f64 + 0.5) * h)).sum::<f64>() * h
}

fn rectangle_sketch(r: &CommandRegistry, s: &mut Session, z: f64, w: f64) -> i64 {
    let plane = if z == 0.0 {
        "XY".to_owned()
    } else {
        ok(&run(
            r,
            s,
            "feature.add_workplane",
            json!({"base": "XY", "offset": z}),
        ))["name"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let sk = ok(&run(r, s, "sketch.new", json!({"plane": plane})))["sketch"]
        .as_i64()
        .unwrap();
    // 10 thick on the -y side of y = 0, the side the XZ plane faces
    ok(&run(
        r,
        s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [-w / 2.0, -10.0], "corner2": [w / 2.0, 0.0]}),
    ));
    sk
}

/// The tapered bar along z and a bend line across it at z = 50 on the XZ plane (y = 0, its flat
/// side). The line runs towards -x, so the part past z = 50 is the one that moves.
fn tapered_bar(r: &CommandRegistry, s: &mut Session) -> i64 {
    let a = rectangle_sketch(r, s, 0.0, 20.0);
    let b = rectangle_sketch(r, s, 100.0, 10.0);
    let v = run(
        r,
        s,
        "feature.add_loft",
        json!({"sections": [a, b], "ruled": true}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let want = 10.0 * (20.0 + 10.0) / 2.0 * 100.0;
    assert!((volume(r, s) - want).abs() < 1e-6 * want);
    let sk = ok(&run(r, s, "sketch.new", json!({"plane": "XZ"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        r,
        s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [20, 50], "to": [-20, 50]}),
    ));
    sk
}

/// The bent bar: the zone from z = 50 to 50 + radius x angle, its sections 10 deep with the
/// centroid 5 from the neutral plane towards the axis.
fn want(radius: f64, deg: f64) -> f64 {
    let a = deg.to_radians();
    let area = |z: f64| 10.0 * (20.0 - 0.1 * z);
    let end = 50.0 + radius * a;
    integral(area, 0.0, 50.0)
        + integral(area, end, 100.0)
        + integral(|th| area(50.0 + radius * th) * (radius - 5.0), 0.0, a)
}

#[test]
fn a_tapered_bar_bends_by_pappus_and_follows_the_angle_and_radius() {
    let (r, mut s) = setup();
    let sk = tapered_bar(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "feature.add_bend_body",
        json!({"sketch_id": sk, "radius": 20, "angle": 90}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let id = ok(&v)["feature"].as_i64().unwrap();
    let got = volume(&r, &mut s);
    assert!(
        (got - want(20.0, 90.0)).abs() < 1e-4 * got,
        "{got} {}",
        want(20.0, 90.0)
    );
    // and less than the straight bar: the sections sit inside the neutral plane
    assert!(got < 1500.0 * 10.0 - 50.0, "{got}");
    for (radius, angle) in [(15.0, 60.0), (25.0, 45.0)] {
        ok(&run(
            &r,
            &mut s,
            "feature.update",
            json!({"feature": id, "set": {"radius": radius, "angle": angle}}),
        ));
        let got = volume(&r, &mut s);
        let w = want(radius, angle);
        assert!((got - w).abs() < 1e-4 * w, "{radius} {angle}: {got} {w}");
    }
    // a hole along the bar through the zone (z 60 to 80) is still refused, with the same words
    // as for a plain bar
    let (r, mut s) = setup();
    let sk = tapered_bar(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 2, "b": 20, "origin": [0, -5, 60], "operation": "cut"}),
    ));
    run(
        &r,
        &mut s,
        "feature.add_bend_body",
        json!({"sketch_id": sk, "radius": 20, "angle": 90}),
    );
    let e = first_error(&r, &mut s);
    assert!(e.contains("same cross-section"), "{e}");
}
