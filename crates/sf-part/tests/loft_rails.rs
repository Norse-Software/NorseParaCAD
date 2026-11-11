#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Lofts with a chosen continuity and lofts guided by rails, through the commands. Volumes are
//! worked out here: a frustum for two circles, the integral of the square of the side for squares
//! that grow along a rail through a corner.

use std::f64::consts::PI;
use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0)
}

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

fn measure(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "part.measure", json!({}))).clone()
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    measure(r, s)["total_volume"].as_f64().unwrap()
}

fn first_error(r: &CommandRegistry, s: &mut Session) -> String {
    ok(&run(r, s, "part.rebuild", json!({})))["errors"][0]["message"]
        .as_str()
        .unwrap_or("")
        .to_owned()
}

fn sketch(r: &CommandRegistry, s: &mut Session, plane: &str) -> i64 {
    ok(&run(r, s, "sketch.new", json!({"plane": plane})))["sketch"]
        .as_i64()
        .unwrap()
}

/// A sketch on a work plane `z` above XY.
fn high(r: &CommandRegistry, s: &mut Session, z: f64) -> i64 {
    let wp = ok(&run(
        r,
        s,
        "feature.add_workplane",
        json!({"base": "XY", "offset": z}),
    ))["name"]
        .as_str()
        .map(str::to_owned);
    let name = wp.unwrap_or_else(|| "Work Plane".to_owned());
    sketch(r, s, &name)
}

fn square(r: &CommandRegistry, s: &mut Session, sk: i64, side: f64) {
    ok(&run(
        r,
        s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [side, side]}),
    ));
}

fn circle(r: &CommandRegistry, s: &mut Session, sk: i64, radius: f64) {
    ok(&run(
        r,
        s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [0, 0], "radius": radius}),
    ));
}

/// Squares 10 at z = 0 and 20 at z = 40, both with a corner on the z axis.
fn squares(r: &CommandRegistry, s: &mut Session) -> (i64, i64) {
    let a = sketch(r, s, "XY");
    square(r, s, a, 10.0);
    let b = high(r, s, 40.0);
    square(r, s, b, 20.0);
    (a, b)
}

/// The side grows from 10 to 20 over 40: the integral of (10 + z / 4)^2.
const GROWN: f64 = (8000.0 - 1000.0) * 4.0 / 3.0;

/// A rail on XZ (u = x, v = z) through these points, as lines.
fn rail(r: &CommandRegistry, s: &mut Session, pts: &[[f64; 2]]) -> i64 {
    let sk = sketch(r, s, "XZ");
    for w in pts.windows(2) {
        ok(&run(
            r,
            s,
            "sketch.add_line",
            json!({"sketch": sk, "from": w[0], "to": w[1]}),
        ));
    }
    sk
}

#[test]
fn every_continuity_gives_the_frustum_for_two_circles_and_a_kink_needs_three() {
    let (r1, r2, h) = (10.0, 6.0, 30.0);
    let frustum = PI * h * (r1 * r1 + r1 * r2 + r2 * r2) / 3.0;
    for (continuity, smoothing) in [("c2", false), ("c1", false), ("c0", false), ("c2", true)] {
        let (r, mut s) = setup();
        let a = sketch(&r, &mut s, "XY");
        circle(&r, &mut s, a, r1);
        let b = high(&r, &mut s, h);
        circle(&r, &mut s, b, r2);
        let v = run(
            &r,
            &mut s,
            "feature.add_loft",
            json!({"sections": [a, b], "continuity": continuity, "smoothing": smoothing}),
        );
        assert_eq!(ok(&v)["built"], json!(true), "{v}");
        assert!(near(volume(&r, &mut s), frustum), "{continuity}");
    }
    // three circles: joined only (c0) kinks at the middle one, c2 bulges smoothly through it
    let mut got = Vec::new();
    for continuity in ["c0", "c2"] {
        let (r, mut s) = setup();
        let a = sketch(&r, &mut s, "XY");
        circle(&r, &mut s, a, r1);
        let m = high(&r, &mut s, h / 2.0);
        circle(&r, &mut s, m, 12.0);
        let b = high(&r, &mut s, h);
        circle(&r, &mut s, b, r2);
        ok(&run(
            &r,
            &mut s,
            "feature.add_loft",
            json!({"sections": [a, m, b], "continuity": continuity}),
        ));
        got.push(volume(&r, &mut s));
    }
    let cone = |ra: f64, rb: f64, hh: f64| PI * hh * (ra * ra + ra * rb + rb * rb) / 3.0;
    let kinked = cone(r1, 12.0, h / 2.0) + cone(12.0, r2, h / 2.0);
    assert!(
        got[1] > kinked + 1.0,
        "the smooth one bulges: {got:?} vs {kinked}"
    );
    assert!(got[0] > kinked - 1.0, "{got:?}");
}

/// Four squares (sides 20, 8, 24, 10 at z = 0, 10, 20, 30, a corner on the z axis): the exact
/// skin does not depend on the continuity (the kernel interpolates the sections), so it is the
/// same every time; smoothed, each continuity gives a skin of its own, and the straight one is
/// the sum of three pyramid frustums h / 3 (A1 + A2 + sqrt(A1 A2)).
#[test]
fn the_continuity_shapes_a_smoothed_skin_and_a_straight_one_is_three_frustums() {
    let sides = [20.0, 8.0, 24.0, 10.0];
    let build = |continuity: &str, smoothing: bool, ruled: bool| {
        let (r, mut s) = setup();
        let mut ids = Vec::new();
        for (k, side) in sides.iter().enumerate() {
            let sk = if k == 0 {
                sketch(&r, &mut s, "XY")
            } else {
                high(&r, &mut s, 10.0 * k as f64)
            };
            square(&r, &mut s, sk, *side);
            ids.push(sk);
        }
        let v = run(
            &r,
            &mut s,
            "feature.add_loft",
            json!({"sections": ids, "continuity": continuity, "smoothing": smoothing, "ruled": ruled}),
        );
        assert_eq!(ok(&v)["built"], json!(true), "{v}");
        volume(&r, &mut s)
    };
    let straight: f64 = sides
        .windows(2)
        .map(|w| {
            let (a1, a2) = (w[0] * w[0], w[1] * w[1]);
            10.0 / 3.0 * (a1 + a2 + (a1 * a2).sqrt())
        })
        .sum();
    assert!(near(build("c2", false, true), straight));
    let exact: Vec<f64> = ["c2", "c1", "c0"]
        .iter()
        .map(|c| build(c, false, false))
        .collect();
    assert!(
        near(exact[0], exact[1]) && near(exact[0], exact[2]),
        "{exact:?}"
    );
    // the smooth skin bulges past the straight pieces between the sketches
    assert!(exact[0] > straight + 10.0, "{exact:?} {straight}");
    let smoothed: Vec<f64> = ["c2", "c1", "c0"]
        .iter()
        .map(|c| build(c, true, false))
        .collect();
    for i in 0..3 {
        assert!(
            (smoothed[i] - exact[0]).abs() > 10.0,
            "{smoothed:?} {exact:?}"
        );
        for j in 0..i {
            assert!((smoothed[i] - smoothed[j]).abs() > 1.0, "{smoothed:?}");
        }
    }
}

#[test]
fn a_rail_through_a_corner_holds_that_corner_and_shapes_the_volume() {
    for space in [false, true] {
        let (r, mut s) = setup();
        let (a, b) = squares(&r, &mut s);
        let path = if space {
            let sp = ok(&run(&r, &mut s, "sketch.new_space", json!({})))["sketch"]
                .as_i64()
                .unwrap();
            ok(&run(
                &r,
                &mut s,
                "sketch.add_space_line",
                json!({"sketch": sp, "from": [0, 0, 0], "to": [0, 0, 40]}),
            ));
            sp
        } else {
            rail(&r, &mut s, &[[0.0, 0.0], [0.0, 40.0]])
        };
        let v = run(
            &r,
            &mut s,
            "feature.add_loft",
            json!({"sections": [a, b], "rails": "one", "rail1": path}),
        );
        assert_eq!(ok(&v)["built"], json!(true), "{v}");
        assert!(
            near(volume(&r, &mut s), GROWN),
            "{space}: {}",
            volume(&r, &mut s)
        );
    }
}

#[test]
fn a_bowed_rail_pulls_the_loft_out_with_it() {
    let (r, mut s) = setup();
    let a = sketch(&r, &mut s, "XY");
    square(&r, &mut s, a, 10.0);
    let b = high(&r, &mut s, 40.0);
    square(&r, &mut s, b, 10.0);
    let bow = sketch(&r, &mut s, "XZ");
    ok(&run(
        &r,
        &mut s,
        "sketch.add_arc_three_points",
        json!({"sketch": bow, "start": [0, 0], "through": [8, 20], "end": [0, 40]}),
    ));
    let v = run(
        &r,
        &mut s,
        "feature.add_loft",
        json!({"sections": [a, b], "rails": "one", "rail1": bow}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    // without the rail the two squares make a 10 x 10 x 40 prism; the corner on the rail swings
    // out to x = 8 in the middle, so the body reaches past x = 10 there
    let m = measure(&r, &mut s);
    let body = &m["bodies"][0];
    assert!(body["bbox"]["max"][0].as_f64().unwrap() > 15.0, "{body}");
    assert_eq!(body["solids"], json!(1));
}

#[test]
fn two_rails_make_the_section_reach_the_second() {
    let (r, mut s) = setup();
    let (a, b) = squares(&r, &mut s);
    let one = rail(&r, &mut s, &[[0.0, 0.0], [0.0, 40.0]]);
    let two = ok(&run(&r, &mut s, "sketch.new_space", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_space_line",
        json!({"sketch": two, "from": [10, 10, 0], "to": [20, 20, 40]}),
    ));
    let v = run(
        &r,
        &mut s,
        "feature.add_loft",
        json!({"sections": [a, b], "rails": "two", "rail1": one, "rail2": two}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let got = volume(&r, &mut s);
    assert!((got - GROWN).abs() < 1e-4 * GROWN, "{got} vs {GROWN}");
}

/// A second rail that bows out along the diagonal: an arc through (10, 10, 0), (20, 20, 20) and
/// (20, 20, 40). The far corner of the square follows it, so the body reaches as far out as the
/// arc does (worked out here from the circle through the three points); guided by the first rail
/// only, it would stop at the last square, x = 20.
#[test]
fn a_bowed_second_rail_takes_the_far_corner_out_with_it() {
    let (r, mut s) = setup();
    let (a, b) = squares(&r, &mut s);
    let one = rail(&r, &mut s, &[[0.0, 0.0], [0.0, 40.0]]);
    let two = ok(&run(&r, &mut s, "sketch.new_space", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_space_arc",
        json!({"sketch": two, "start": [10, 10, 0], "through": [20, 20, 20], "end": [20, 20, 40]}),
    ));
    let v = run(
        &r,
        &mut s,
        "feature.add_loft",
        json!({"sections": [a, b], "rails": "two", "rail1": one, "rail2": two}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    // the arc in the diagonal plane, t = x sqrt 2 across and z up: its circle, and the furthest
    // place out on the piece from the start through the middle to the end
    let k = 2f64.sqrt();
    let p = [[10.0 * k, 0.0], [20.0 * k, 20.0], [20.0 * k, 40.0]];
    let d = 2.0
        * (p[0][0] * (p[1][1] - p[2][1])
            + p[1][0] * (p[2][1] - p[0][1])
            + p[2][0] * (p[0][1] - p[1][1]));
    let sq = |q: [f64; 2]| q[0] * q[0] + q[1] * q[1];
    let cx = (sq(p[0]) * (p[1][1] - p[2][1])
        + sq(p[1]) * (p[2][1] - p[0][1])
        + sq(p[2]) * (p[0][1] - p[1][1]))
        / d;
    let cz = (sq(p[0]) * (p[2][0] - p[1][0])
        + sq(p[1]) * (p[0][0] - p[2][0])
        + sq(p[2]) * (p[1][0] - p[0][0]))
        / d;
    let radius = (p[0][0] - cx).hypot(p[0][1] - cz);
    let ang = |q: [f64; 2]| (q[1] - cz).atan2(q[0] - cx);
    let (a0, a1, a2) = (ang(p[0]), ang(p[1]), ang(p[2]));
    let tau = 2.0 * PI;
    let ccw = (a1 - a0).rem_euclid(tau) < (a2 - a0).rem_euclid(tau);
    let sweep = if ccw {
        (a2 - a0).rem_euclid(tau)
    } else {
        -(a0 - a2).rem_euclid(tau)
    };
    let furthest = (0..=20000)
        .map(|i| cx + radius * (a0 + sweep * f64::from(i) / 20000.0).cos())
        .fold(f64::MIN, f64::max)
        / k;
    assert!(furthest > 20.5, "{furthest}");
    // the square's side at height z is where the arc is out at that height (the right half of
    // its circle); the kernel pairs the rails by share of length, which is within a few hundredths
    // of a millimetre of pairing them by height here, so the volume is within 1 %
    let side = |z: f64| (cx + (radius * radius - (z - cz).powi(2)).sqrt()) / k;
    let n = 20000;
    let want: f64 = (0..n)
        .map(|i| side(40.0 * (f64::from(i) + 0.5) / f64::from(n)).powi(2))
        .sum::<f64>()
        * 40.0
        / f64::from(n);
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-2 * want, "{got} vs {want}");
    assert!(want > GROWN * 1.1, "{want} {GROWN}");
    // the box round it reaches the arc's furthest place (a box round free-form faces may stand a
    // little proud of them, never short)
    let m = measure(&r, &mut s);
    let x = m["bodies"][0]["bbox"]["max"][0].as_f64().unwrap();
    assert!(
        x > furthest - 0.05 && x < furthest + 0.2,
        "{x} vs {furthest}"
    );
    assert_eq!(m["bodies"][0]["solids"], json!(1));
}

#[test]
fn rail_mistakes_are_said_in_plain_english() {
    // no rail given
    let (r, mut s) = setup();
    let (a, b) = squares(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "feature.add_loft",
        json!({"sections": [a, b], "rails": "one"}),
    );
    assert_eq!(v["ok"], json!(false));
    assert!(
        v["error"]["message"].as_str().unwrap().contains("`rail1`"),
        "{v}"
    );
    // a rail off to the side touches no section
    let off = rail(&r, &mut s, &[[30.0, 0.0], [30.0, 40.0]]);
    let v = run(
        &r,
        &mut s,
        "feature.add_loft",
        json!({"sections": [a, b], "rails": "one", "rail1": off}),
    );
    assert_eq!(ok(&v)["built"], json!(false));
    let e = first_error(&r, &mut s);
    assert!(e.contains("does not pass through section 1"), "{e}");
    // a section given as the rail, and a rail with straight sides
    let (r, mut s) = setup();
    let (a, b) = squares(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "feature.add_loft",
        json!({"sections": [a, b], "rails": "one", "rail1": a}),
    );
    assert_eq!(ok(&v)["built"], json!(false));
    assert!(first_error(&r, &mut s).contains("is one of the sections"));
    let (r, mut s) = setup();
    let (a, b) = squares(&r, &mut s);
    let good = rail(&r, &mut s, &[[0.0, 0.0], [0.0, 40.0]]);
    let v = run(
        &r,
        &mut s,
        "feature.add_loft",
        json!({"sections": [a, b], "rails": "one", "rail1": good, "ruled": true}),
    );
    assert_eq!(ok(&v)["built"], json!(false));
    assert!(first_error(&r, &mut s).contains("cannot also be straight"));
    // an unknown continuity
    let (r, mut s) = setup();
    let (a, b) = squares(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "feature.add_loft",
        json!({"sections": [a, b], "continuity": "c9"}),
    );
    assert_eq!(v["ok"], json!(false), "{v}");
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-loft-rails-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_loft_along_a_rail_survives_undo_redo_and_saving() {
    let (r, mut s) = setup();
    let (a, b) = squares(&r, &mut s);
    let path = rail(&r, &mut s, &[[0.0, 0.0], [0.0, 40.0]]);
    ok(&run(
        &r,
        &mut s,
        "feature.add_loft",
        json!({"sections": [a, b], "rails": "one", "rail1": path}),
    ));
    assert!(near(volume(&r, &mut s), GROWN));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(volume(&r, &mut s), 0.0));
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!(near(volume(&r, &mut s), GROWN));
    let dir = temp_dir("rail");
    s.project_dir = Some(dir.clone());
    ok(&run(&r, &mut s, "document.save", json!({"path": "rail"})));
    let mut t = Session::new();
    t.project_dir = Some(dir);
    ok(&run(
        &r,
        &mut t,
        "document.open",
        json!({"path": "rail.sforge"}),
    ));
    assert!(near(volume(&r, &mut t), GROWN));
}
