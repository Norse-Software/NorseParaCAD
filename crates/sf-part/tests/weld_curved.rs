#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Fillet welds along round and curved edges: a tube standing on a plate, an elliptical boss and a
//! pipe meeting a pipe. The volumes are worked out here, not read from the program: Pappus for the
//! ring round a tube (leg^2 / 2 * 2 pi * the radius of the triangle's centroid), Steiner's formula
//! for the ring round a convex boss (the centroid's path is the edge pushed out by leg / 3, so its
//! length is the perimeter + 2 pi leg / 3), and for the saddle where two pipes meet the integral
//! of the section's area times the speed of its centroid across the section, with the section
//! worked out from the two cylinders' own normals.

mod common;

use std::f64::consts::PI;
use std::path::PathBuf;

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

fn bodies(r: &CommandRegistry, s: &mut Session) -> Vec<Value> {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .clone()
}

fn weld_volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    bodies(r, s)
        .iter()
        .find(|b| b["name"] == "Weld")
        .unwrap_or_else(|| panic!("no weld body"))["volume"]
        .as_f64()
        .unwrap()
}

fn first_error(r: &CommandRegistry, s: &mut Session) -> String {
    ok(&run(r, s, "part.rebuild", json!({})))["errors"][0]["message"]
        .as_str()
        .unwrap_or("")
        .to_owned()
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs().max(1e-12)
}

const R: f64 = 12.0;

/// A plate 100 x 100 x 10 with a solid tube of radius 12 and height 30 standing on it in the
/// middle, joined (one body) or as a body of its own.
fn tube_on_plate(r: &CommandRegistry, s: &mut Session, joined: bool) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 100, "b": 100, "c": 10}),
    ));
    let mut tube = json!({"kind": "cylinder", "a": R, "b": 30, "origin": [50, 50, 10]});
    if !joined {
        tube["operation"] = json!("new");
    }
    ok(&run(r, s, "feature.add_primitive", tube));
}

/// The weld round the foot of the tube: the plate's top and the tube's side.
fn ring(leg: Value) -> Value {
    json!({
        "face1": {"near": [5, 5, 10]},
        "face2": {"near": [50 + 12, 50, 25]},
        "edges": [{"near": [50, 50 + 12, 10]}],
        "leg": leg,
    })
}

/// Pappus: a triangle with legs `a` on the plate and up the tube, its centroid a / 3 out from the
/// tube, turned by `angle` radians.
fn pappus(a: f64, angle: f64) -> f64 {
    a * a / 2.0 * angle * (R + a / 3.0)
}

#[test]
fn a_ring_weld_round_a_tube_on_a_plate_has_the_volume_pappus_gives() {
    for joined in [true, false] {
        for a in [0.5, 4.0, 9.0] {
            let (r, mut s) = setup();
            tube_on_plate(&r, &mut s, joined);
            let v = run(&r, &mut s, "feature.add_weld", ring(json!(a)));
            ok(&v);
            assert_eq!(v["result"]["built"], json!(true), "{v}");
            let want = pappus(a, 2.0 * PI);
            let got = weld_volume(&r, &mut s);
            assert!(rel(got, want) < 1e-7, "a {a}: {got} vs {want}");
            let rep = ok(&run(&r, &mut s, "weld.report", json!({}))).clone();
            let w = &rep["welds"][0];
            assert!(rel(w["nominal_volume"].as_f64().unwrap(), want) < 1e-9);
            assert!(rel(w["length"].as_f64().unwrap(), 2.0 * PI * R) < 1e-9);
            assert_eq!(w["curved_edges"], json!(1));
            assert!((w["angle"].as_f64().unwrap() - 90.0).abs() < 1e-6);
            // the symbol data are the same as on a straight weld
            assert_eq!(w["symbol"]["type"], json!("fillet"));
            assert_eq!(w["symbol"]["size"], json!(a));
            // the bead lies outside the tube, on the plate: from radius R to R + a, z 10 to 10 + a
            let b = bodies(&r, &mut s)
                .into_iter()
                .find(|b| b["name"] == "Weld")
                .unwrap();
            let lo = b["bbox"]["min"].as_array().unwrap().clone();
            let hi = b["bbox"]["max"].as_array().unwrap().clone();
            let f = |v: &Value| v.as_f64().unwrap();
            assert!((f(&hi[0]) - (50.0 + R + a)).abs() < 1e-6, "{b}");
            assert!((f(&lo[1]) - (50.0 - R - a)).abs() < 1e-6, "{b}");
            assert!((f(&lo[2]) - 10.0).abs() < 1e-6 && (f(&hi[2]) - (10.0 + a)).abs() < 1e-6);
        }
    }
}

#[test]
fn an_intermittent_ring_weld_has_pieces_measured_along_the_edge() {
    let (r, mut s) = setup();
    tube_on_plate(&r, &mut s, true);
    let mut args = ring(json!(3));
    args["length"] = json!(10);
    args["pitch"] = json!(20);
    ok(&run(&r, &mut s, "feature.add_weld", args));
    let edge = 2.0 * PI * R;
    let n = ((edge - 10.0) / 20.0).floor() + 1.0;
    assert_eq!(n, 4.0);
    // each piece turns through 10 / R radians
    let want = n * pappus(3.0, 10.0 / R);
    assert!(rel(weld_volume(&r, &mut s), want) < 1e-7);
    let rep = ok(&run(&r, &mut s, "weld.report", json!({}))).clone();
    assert_eq!(rep["welds"][0]["pieces"], json!(4));
    assert!(rel(rep["welds"][0]["length"].as_f64().unwrap(), 40.0) < 1e-9);
    assert_eq!(rep["welds"][0]["symbol"]["pitch"], json!(20.0));
}

/// The perimeter of an ellipse with semi-axes a and b, by the integral of its speed.
fn perimeter(a: f64, b: f64) -> f64 {
    let n = 200_000;
    (0..n)
        .map(|i| {
            let t = 2.0 * PI * (i as f64 + 0.5) / n as f64;
            (a * a * t.sin().powi(2) + b * b * t.cos().powi(2)).sqrt() * 2.0 * PI / n as f64
        })
        .sum()
}

#[test]
fn a_weld_round_an_elliptical_boss_follows_steiners_formula() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 100, "b": 100, "c": 10}),
    ));
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_ellipse",
        json!({"sketch": sk, "center": [50, 50], "major_radius": 20, "minor_radius": 12}),
    ));
    let e = run(
        &r,
        &mut s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 25}),
    );
    assert_eq!(ok(&e)["built"], json!(true), "{e}");
    let a = 3.0;
    let v = run(
        &r,
        &mut s,
        "feature.add_weld",
        json!({
            "face1": {"near": [5, 5, 10]},
            "face2": {"near": [70, 50, 18]},
            "edges": [{"near": [70, 50, 10]}],
            "leg": a,
        }),
    );
    ok(&v);
    assert_eq!(v["result"]["built"], json!(true), "{v}");
    // the boss's wall is upright, so the legs are square: the area a^2 / 2 is carried along the
    // centroid's path, the ellipse pushed out by a / 3
    let want = a * a / 2.0 * (perimeter(20.0, 12.0) + 2.0 * PI * a / 3.0);
    let got = weld_volume(&r, &mut s);
    assert!(rel(got, want) < 1e-3, "{got} vs {want}");
}

/// A main pipe of radius 20 along x (solid) and a branch of radius 10 standing on it along z.
fn pipes(r: &CommandRegistry, s: &mut Session) {
    let sk = ok(&run(r, s, "sketch.new", json!({"plane": "YZ"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        r,
        s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [0, 0], "radius": 20}),
    ));
    let e = run(
        r,
        s,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 100, "extent": "symmetric"}),
    );
    assert_eq!(ok(&e)["built"], json!(true), "{e}");
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 50}),
    ));
}

/// The ideal bead on the saddle, from the cylinders' own normals: the integral of A (dC . t).
fn saddle_volume(big: f64, small: f64, a: f64) -> f64 {
    let p = |ph: f64| {
        [
            small * ph.cos(),
            small * ph.sin(),
            (big * big - small * small * ph.sin().powi(2)).sqrt(),
        ]
    };
    let sub = |u: [f64; 3], v: [f64; 3]| [u[0] - v[0], u[1] - v[1], u[2] - v[2]];
    let dot = |u: [f64; 3], v: [f64; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    let cross = |u: [f64; 3], v: [f64; 3]| {
        [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]
    };
    let unit = |u: [f64; 3]| {
        let l = dot(u, u).sqrt();
        [u[0] / l, u[1] / l, u[2] / l]
    };
    let section = |ph: f64| {
        let q = p(ph);
        let t = unit(sub(p(ph + 1e-6), p(ph - 1e-6)));
        let n1 = unit([0.0, q[1], q[2]]);
        let n2 = unit([q[0], q[1], 0.0]);
        let side = |n: [f64; 3], o: [f64; 3]| {
            let c = cross(n, t);
            unit(if dot(c, o) >= 0.0 {
                c
            } else {
                [-c[0], -c[1], -c[2]]
            })
        };
        let (u1, u2) = (side(n1, n2), side(n2, n1));
        let area = a * a / 2.0 * dot(cross(u1, u2), cross(u1, u2)).sqrt();
        let c = [
            q[0] + (u1[0] + u2[0]) * a / 3.0,
            q[1] + (u1[1] + u2[1]) * a / 3.0,
            q[2] + (u1[2] + u2[2]) * a / 3.0,
        ];
        (area, c, t)
    };
    let n = 20_000;
    let h = 2.0 * PI / n as f64;
    (0..n)
        .map(|i| {
            let ph = (i as f64 + 0.5) * h;
            let (area, _, t) = section(ph);
            let (_, c0, _) = section(ph - h / 2.0);
            let (_, c1, _) = section(ph + h / 2.0);
            area * dot(sub(c1, c0), t)
        })
        .sum()
}

#[test]
fn a_weld_where_a_branch_pipe_meets_a_main_pipe_follows_the_saddle() {
    let (r, mut s) = setup();
    pipes(&r, &mut s);
    let a = 3.0;
    // the saddle edge passes through (10, 0, 20) on the side of the branch facing +x
    let v = run(
        &r,
        &mut s,
        "feature.add_weld",
        json!({
            "face1": {"near": [-40, 0, 20]},
            "face2": {"near": [10, 0, 40]},
            "edges": [{"near": [10, 0, 20]}, {"near": [-10, 0, 20]}],
            "leg": a,
        }),
    );
    ok(&v);
    assert_eq!(v["result"]["built"], json!(true), "{v}");
    let want = saddle_volume(20.0, 10.0, a);
    let got = weld_volume(&r, &mut s);
    assert!(rel(got, want) < 2e-3, "{got} vs {want}");
    let w = bodies(&r, &mut s)
        .into_iter()
        .find(|b| b["name"] == "Weld")
        .unwrap();
    // the saddle is the same on both sides of x = 0 and of y = 0, so is the bead
    let c = &w["centre_of_mass"];
    assert!(
        c[0].as_f64().unwrap().abs() < 1e-2 && c[1].as_f64().unwrap().abs() < 1e-2,
        "{w}"
    );
}

#[test]
fn a_curved_edge_off_the_faces_or_an_edge_between_unwelded_faces_is_refused_plainly() {
    let (r, mut s) = setup();
    tube_on_plate(&r, &mut s, true);
    // the top circle of the tube is not on the plate
    let mut args = ring(json!(3));
    args["edges"] = json!([{"near": [62, 50, 40]}]);
    let v = run(&r, &mut s, "feature.add_weld", args);
    assert_eq!(v["result"]["built"], json!(false), "{v}");
    let e = first_error(&r, &mut s);
    assert!(e.contains("does not lie on both faces"), "{e}");
    // nothing panics with a leg far bigger than the tube, and nothing with a tiny one
    for leg in [40.0, 0.01] {
        let (r, mut s) = setup();
        tube_on_plate(&r, &mut s, true);
        ok(&run(&r, &mut s, "feature.add_weld", ring(json!(leg))));
        assert!(rel(weld_volume(&r, &mut s), pappus(leg, 2.0 * PI)) < 1e-6);
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-weld-curved-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_ring_weld_survives_undo_redo_saving_and_a_change_to_the_tube() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "tube", "expression": "12"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 100, "b": 100, "c": 10}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": "tube", "b": 30, "origin": [50, 50, 10]}),
    ));
    ok(&run(&r, &mut s, "feature.add_weld", ring(json!(4))));
    let want = pappus(4.0, 2.0 * PI);
    assert!(rel(weld_volume(&r, &mut s), want) < 1e-7);
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(bodies(&r, &mut s).iter().all(|b| b["name"] != "Weld"));
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!(rel(weld_volume(&r, &mut s), want) < 1e-7);

    let dir = temp_dir("ring");
    s.project_dir = Some(dir.clone());
    ok(&run(&r, &mut s, "document.save", json!({"path": "ring"})));
    let mut t = Session::new();
    t.project_dir = Some(dir);
    ok(&run(
        &r,
        &mut t,
        "document.open",
        json!({"path": "ring.sforge"}),
    ));
    assert!(rel(weld_volume(&r, &mut t), want) < 1e-7);

    // a thinner tube: the weld finds its edge again and follows (radius 10 now)
    ok(&run(
        &r,
        &mut t,
        "param.set",
        json!({"name": "tube", "expression": "10"}),
    ));
    let a = 4.0;
    let thinner = a * a / 2.0 * 2.0 * PI * (10.0 + a / 3.0);
    let got = weld_volume(&r, &mut t);
    assert!(rel(got, thinner) < 1e-7, "{got} vs {thinner}");
}
