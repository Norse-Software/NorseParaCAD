#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The corner an angle dimension measures: two lines 71 degrees apart make corners of 71 and 109
//! degrees; the dimension stores which one (`quadrant`), holds it through the solver, and keeps it
//! through undo, redo, save and reopen. The numbers are worked out in the test from the
//! directions of the lines.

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

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

/// Two free lines through the origin-ish: the first along +x, the second at 71 degrees.
fn two_lines(r: &CommandRegistry, s: &mut Session) -> (i64, u64, u64) {
    let sk = ok(&run(r, s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    let t = 71.0_f64.to_radians();
    let a = ok(&run(
        r,
        s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [0, 0], "to": [30, 0]}),
    ))["entities"][0]
        .as_u64()
        .unwrap();
    let b = ok(&run(
        r,
        s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [0, 0], "to": [30.0 * t.cos(), 30.0 * t.sin()]}),
    ))["entities"][0]
        .as_u64()
        .unwrap();
    (sk, a, b)
}

fn dirs(r: &CommandRegistry, s: &mut Session, sk: i64, a: u64, b: u64) -> ([f64; 2], [f64; 2]) {
    let info = ok(&run(r, s, "sketch.info", json!({"sketch": sk}))).clone();
    let dir = |id: u64| {
        let e = info["entities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == json!(id))
            .unwrap();
        let f = |k: &str, i: usize| e[k][i].as_f64().unwrap();
        [f("to", 0) - f("from", 0), f("to", 1) - f("from", 1)]
    };
    (dir(a), dir(b))
}

/// The angle between two rays in degrees, by the dot product alone.
fn between(u: [f64; 2], v: [f64; 2]) -> f64 {
    let c = (u[0] * v[0] + u[1] * v[1]) / (u[0].hypot(u[1]) * v[0].hypot(v[1]));
    c.clamp(-1.0, 1.0).acos().to_degrees()
}

fn neg(u: [f64; 2]) -> [f64; 2] {
    [-u[0], -u[1]]
}

fn angle_constraint(r: &CommandRegistry, s: &mut Session, sk: i64) -> Value {
    ok(&run(r, s, "sketch.info", json!({"sketch": sk})))["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == json!("angle"))
        .unwrap()
        .clone()
}

#[test]
fn each_of_the_four_corners_holds_its_own_angle() {
    // (quadrant, first ray sign, second ray sign)
    for (q, s1, s2) in [
        (0, 1.0, 1.0),
        (1, -1.0, 1.0),
        (2, -1.0, -1.0),
        (3, 1.0, -1.0),
    ] {
        let (r, mut s) = setup();
        let (sk, a, b) = two_lines(&r, &mut s);
        // 30 degrees in the corner asked for, whichever corner it is
        ok(&run(
            &r,
            &mut s,
            "sketch.constrain",
            json!({"sketch": sk, "kind": "angle", "entities": [a, b], "value": 30, "quadrant": q}),
        ));
        let (d1, d2) = dirs(&r, &mut s, sk, a, b);
        let (r1, r2) = ([s1 * d1[0], s1 * d1[1]], [s2 * d2[0], s2 * d2[1]]);
        assert!(
            (between(r1, r2) - 30.0).abs() < 1e-4,
            "corner {q}: {}",
            between(r1, r2)
        );
        // the lines have moved by the smaller turn: the other corner is 150
        let other = [neg(r1), r2];
        assert!((between(other[0], other[1]) - 150.0).abs() < 1e-4);
        let c = angle_constraint(&r, &mut s, sk);
        assert_eq!(c["quadrant"], json!(q));
    }
}

#[test]
fn a_number_above_180_measures_the_rest_of_the_turn() {
    let (r, mut s) = setup();
    let (sk, a, b) = two_lines(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "angle", "entities": [a, b], "value": 300, "quadrant": 0}),
    ));
    let (d1, d2) = dirs(&r, &mut s, sk, a, b);
    // 300 around is 60 in the corner
    assert!((between(d1, d2) - 60.0).abs() < 1e-4);
}

#[test]
fn a_reference_angle_reports_the_corner_asked_for() {
    let (r, mut s) = setup();
    let (sk, a, b) = two_lines(&r, &mut s);
    for (q, want) in [(0, 71.0), (1, 109.0), (2, 71.0), (3, 109.0)] {
        let id = ok(&run(
            &r,
            &mut s,
            "sketch.constrain",
            json!({"sketch": sk, "kind": "angle", "entities": [a, b], "quadrant": q, "driving": false}),
        ))["constraint"]
            .as_u64()
            .unwrap();
        let info = ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk}))).clone();
        let c = info["constraints"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == json!(id))
            .unwrap();
        assert!(
            (c["value"].as_f64().unwrap() - want).abs() < 1e-6,
            "corner {q}: {c}"
        );
        ok(&run(
            &r,
            &mut s,
            "sketch.remove_constraint",
            json!({"sketch": sk, "constraint": id}),
        ));
    }
}

#[test]
fn the_corner_can_be_moved_and_is_checked() {
    let (r, mut s) = setup();
    let (sk, a, b) = two_lines(&r, &mut s);
    let bad = run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "angle", "entities": [a, b], "value": 30, "quadrant": 4}),
    );
    assert_eq!(bad["ok"], json!(false));
    let wrong_kind = run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "perpendicular", "entities": [a, b], "quadrant": 1}),
    );
    assert_eq!(wrong_kind["ok"], json!(false));
    let id = ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "angle", "entities": [a, b], "value": 71, "quadrant": 0}),
    ))["constraint"]
        .as_u64()
        .unwrap();
    // the same number in the next corner turns the second line over to the other side
    ok(&run(
        &r,
        &mut s,
        "sketch.set_dimension",
        json!({"sketch": sk, "constraint": id, "quadrant": 1}),
    ));
    let (d1, d2) = dirs(&r, &mut s, sk, a, b);
    assert!((between(neg(d1), d2) - 71.0).abs() < 1e-4);
    assert!((between(d1, d2) - 109.0).abs() < 1e-4);
}

#[test]
fn the_corner_survives_undo_redo_save_and_reopen() {
    let d = std::env::temp_dir().join(format!("sf-angle-corner-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let (r, mut s) = setup();
    s.project_dir = Some(d);
    let (sk, a, b) = two_lines(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "angle", "entities": [a, b], "value": 40, "quadrant": 2}),
    ));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(
        ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk})))["constraints"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["kind"] != json!("angle"))
    );
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert_eq!(angle_constraint(&r, &mut s, sk)["quadrant"], json!(2));
    ok(&run(&r, &mut s, "document.save", json!({"path": "corner"})));
    let opened = run(
        &r,
        &mut s,
        "document.open",
        json!({"path": "corner.sforge"}),
    );
    let doc = ok(&opened)["doc"].as_str().unwrap().to_owned();
    let info = ok(&run(
        &r,
        &mut s,
        "sketch.info",
        json!({"doc": doc, "sketch": sk}),
    ))
    .clone();
    let c = info["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == json!("angle"))
        .unwrap();
    assert_eq!(c["quadrant"], json!(2));
    assert!((c["value"].as_f64().unwrap() - 40.0).abs() < 1e-9);
}
