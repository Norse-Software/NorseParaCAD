#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Path and cam constraints. A base plate (120 x 60 x 6, its top at z = 0, from x = -40 to 80 and
//! y = -30 to 30, a hole of radius 10 at x = 40). A pin (radius 2, 10 long) follows the plate's
//! front edge and the hole's rim: its bottom centre stands at the share of the edge's length the
//! offset says. A cam (a disc of radius 20 whose centre is 5 from the axis it turns about) pushes
//! a roller (radius 3) that slides along the X axis: the roller's centre stands at
//! `x = 5 cos a + sqrt(23^2 - 25 sin^2 a)` for the cam turned by `a`, worked out here.

use std::path::PathBuf;
use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

fn registry() -> CommandRegistry {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    r
}

fn project(name: &str) -> (Rc<CommandRegistry>, Session, PathBuf) {
    let dir = std::env::temp_dir().join(format!("sf-pathcam-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let r = Rc::new(registry());
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    s.attach_registry(Rc::clone(&r));
    (r, s, dir)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn code(v: &Value) -> &str {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["code"].as_str().unwrap()
}

fn part(r: &CommandRegistry, s: &mut Session, file: &str, features: &[Value]) {
    ok(&run(r, s, "part.new", json!({})));
    for f in features {
        ok(&run(r, s, "feature.add_primitive", f.clone()));
    }
    let d = ok(&run(r, s, "document.save", json!({"path": file})))["doc"].clone();
    ok(&run(r, s, "document.close", json!({"doc": d})));
}

fn parts(r: &CommandRegistry, s: &mut Session) {
    part(
        r,
        s,
        "base.sforge",
        &[
            json!({"kind": "box", "a": 120, "b": 60, "c": 6, "origin": [-40, -30, -6]}),
            json!({"kind": "cylinder", "a": 10, "b": 8, "operation": "cut", "origin": [40, 0, -7]}),
        ],
    );
    part(
        r,
        s,
        "pin.sforge",
        &[json!({"kind": "cylinder", "a": 2, "b": 10})],
    );
    part(
        r,
        s,
        "cam.sforge",
        &[json!({"kind": "cylinder", "a": 20, "b": 5, "origin": [5, 0, 0]})],
    );
    part(
        r,
        s,
        "roller.sforge",
        &[json!({"kind": "cylinder", "a": 3, "b": 10})],
    );
}

fn bbox(r: &CommandRegistry, s: &mut Session, name: &str) -> ([f64; 3], [f64; 3]) {
    let info = ok(&run(r, s, "assembly.info", json!({}))).clone();
    let o = info["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == name)
        .unwrap()
        .clone();
    let v = |k: &str| {
        let a = o["bbox"][k].as_array().unwrap();
        [0, 1, 2].map(|i| a[i].as_f64().unwrap())
    };
    (v("min"), v("max"))
}

/// Where the pin's bottom centre is: its own origin, where it is placed (the pin may lean, as a
/// point on a path leaves it free to turn).
fn pin_foot(r: &CommandRegistry, s: &mut Session) -> [f64; 3] {
    let info = ok(&run(r, s, "assembly.info", json!({}))).clone();
    let o = info["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == "pin:1")
        .unwrap()
        .clone();
    let p = o["placement"]["position"].as_array().unwrap();
    [0, 1, 2].map(|i| p[i].as_f64().unwrap())
}

fn set_t(r: &CommandRegistry, s: &mut Session, name: &str, t: f64) {
    ok(&run(
        r,
        s,
        "assembly.set_constraint",
        json!({"constraint": name, "offset": t}),
    ));
}

fn close3(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|k| near(a[k], b[k]))
}

#[test]
fn a_pin_follows_the_edge_at_the_share_of_its_length_and_is_driven_along_it() {
    let (r, mut s, dir) = project("path");
    parts(&r, &mut s);
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "base.sforge"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "pin.sforge", "position": [0, 0, 30]}),
    ));
    let c = ok(&run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "path", "offset": 0.25,
               "a": {"occurrence": "base:1", "edge": {"near": [20, -30, 0]}},
               "b": {"occurrence": "pin:1", "edge": {"near": [0, 2, 0]}}}),
    ))
    .clone();
    assert_eq!(c["name"], "Path:1");
    assert_eq!(c["report"]["ok"], json!(true), "{c}");
    let quarter = pin_foot(&r, &mut s);
    set_t(&r, &mut s, "Path:1", 0.0);
    let e0 = pin_foot(&r, &mut s);
    set_t(&r, &mut s, "Path:1", 1.0);
    let e1 = pin_foot(&r, &mut s);
    // the ends are the ends of the plate's front top edge, one way or the other
    let (left, right) = ([-40.0, -30.0, 0.0], [80.0, -30.0, 0.0]);
    assert!(
        close3(e0, left) && close3(e1, right) || close3(e0, right) && close3(e1, left),
        "{e0:?} {e1:?}"
    );
    // a quarter of the way along
    let want = [0, 1, 2].map(|k| e0[k] + 0.25 * (e1[k] - e0[k]));
    assert!(close3(quarter, want), "{quarter:?} {want:?}");
    // driven from 0 to 1 in four steps it ends at the far end
    let d = ok(&run(
        &r,
        &mut s,
        "assembly.drive",
        json!({"constraint": "Path:1", "from": 0, "to": 1, "steps": 4}),
    ))
    .clone();
    assert!(near(d["reached"].as_f64().unwrap(), 1.0), "{d}");
    assert!(close3(pin_foot(&r, &mut s), e1));
    // beyond the ends it is refused
    let bad = run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Path:1", "offset": 1.5}),
    );
    let info = ok(&bad).clone();
    assert!(info["report"]["ok"] == json!(false), "{info}");
    set_t(&r, &mut s, "Path:1", 0.5);
    let half = pin_foot(&r, &mut s);
    assert!(close3(half, [20.0, -30.0, 0.0]));
    // saved and opened again: at the half
    let saved = ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": "path.sforge"}),
    ))["doc"]
        .clone();
    ok(&run(&r, &mut s, "document.close", json!({"doc": saved})));
    ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": dir.join("path.sforge").display().to_string()}),
    ));
    assert!(close3(pin_foot(&r, &mut s), [20.0, -30.0, 0.0]));
    ok(&run(&r, &mut s, "session.undo", json!({})));
}

#[test]
fn a_pin_follows_a_circle_half_way_round_is_across_it() {
    let (r, mut s, _) = project("circle");
    parts(&r, &mut s);
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "base.sforge"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "pin.sforge", "position": [0, 0, 30]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "path", "offset": 0,
               "a": {"occurrence": "base:1", "edge": {"near": [50, 0, 0]}},
               "b": {"occurrence": "pin:1", "edge": {"near": [0, 2, 0]}}}),
    ));
    let centre = [40.0, 0.0, 0.0];
    let off = |p: [f64; 3]| [p[0] - centre[0], p[1] - centre[1], p[2] - centre[2]];
    let len = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let p0 = pin_foot(&r, &mut s);
    assert!(near(len(off(p0)), 10.0), "{p0:?}");
    set_t(&r, &mut s, "Path:1", 0.5);
    let p5 = pin_foot(&r, &mut s);
    assert!(close3([0, 1, 2].map(|k| (p0[k] + p5[k]) / 2.0), centre));
    set_t(&r, &mut s, "Path:1", 0.25);
    let q = pin_foot(&r, &mut s);
    assert!(near(len(off(q)), 10.0));
    let (a, b) = (off(p0), off(q));
    assert!(
        near(a[0] * b[0] + a[1] * b[1] + a[2] * b[2], 0.0),
        "a quarter turn"
    );
}

/// The roller's centre for the cam turned by `a` degrees.
fn follower_x(a: f64) -> f64 {
    let a = a.to_radians();
    5.0 * a.cos() + (23.0f64.powi(2) - 25.0 * a.sin().powi(2)).sqrt()
}

#[test]
fn the_cam_pushes_the_roller_to_where_the_formula_says_as_it_turns() {
    let (r, mut s, _) = project("cam");
    parts(&r, &mut s);
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "base.sforge"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "cam.sforge", "grounded": true, "position": [0, 0, 0]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "roller.sforge", "position": [30, 0, 0]}),
    ));
    for (kind, a, b, off) in [
        (
            "mate",
            json!({"occurrence": "base:1", "face": {"near": [-30, 20, 0]}}),
            json!({"occurrence": "roller:1", "face": {"near": [0, 0, 0]}}),
            json!(0),
        ),
        // the roller's axis 30 from the plate's front face: on the X axis
        (
            "distance",
            json!({"occurrence": "base:1", "face": {"near": [20, -30, -3]}}),
            json!({"occurrence": "roller:1", "face": {"near": [3, 0, 5]}}),
            json!(-30),
        ),
        (
            "cam",
            json!({"occurrence": "cam:1", "edge": {"near": [25, 0, 5]}}),
            json!({"occurrence": "roller:1", "face": {"near": [3, 0, 5]}}),
            json!(3),
        ),
    ] {
        ok(&run(
            &r,
            &mut s,
            "assembly.constrain",
            json!({"kind": kind, "a": a, "b": b, "offset": off}),
        ));
    }
    for a in [0.0, 60.0, 90.0, 135.0, 180.0, 270.0] {
        ok(&run(
            &r,
            &mut s,
            "assembly.move",
            json!({"occurrence": "cam:1", "rotate": {"axis": [0, 0, 1], "angle_deg": a}}),
        ));
        let (lo, hi) = bbox(&r, &mut s, "roller:1");
        let x = (lo[0] + hi[0]) / 2.0;
        let y = (lo[1] + hi[1]) / 2.0;
        assert!(near(x, follower_x(a)), "{a}: {x} want {}", follower_x(a));
        assert!(near(y, 0.0) && near(lo[2], 0.0), "{a}: {lo:?}");
    }
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    assert_eq!(info["report"]["ok"], json!(true), "{info}");
}

#[test]
fn what_cannot_be_is_said_in_words() {
    let (r, mut s, _) = project("errors");
    parts(&r, &mut s);
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "base.sforge"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "pin.sforge", "position": [0, 0, 30]}),
    ));
    let pin = json!({"occurrence": "pin:1", "edge": {"near": [0, 2, 0]}});
    let edge = json!({"occurrence": "base:1", "edge": {"near": [20, -30, 0]}});
    let face = json!({"occurrence": "base:1", "face": {"near": [-30, 20, 0]}});
    for (kind, a, off, want) in [
        ("path", edge.clone(), json!(1.5), "invalid_input"),
        ("path", face.clone(), json!(0.5), "invalid_input"),
        ("cam", edge.clone(), json!(1), "cannot_pair"),
        (
            "cam",
            json!({"occurrence": "base:1", "edge": {"near": [50, 0, 0]}}),
            json!(-1),
            "invalid_input",
        ),
    ] {
        let e = run(
            &r,
            &mut s,
            "assembly.constrain",
            json!({"kind": kind, "a": a, "b": pin, "offset": off}),
        );
        assert_eq!(code(&e), want, "{kind} {e}");
    }
    // a mate cannot use what only a path follows
    let e = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "path", "a": pin, "b": face, "offset": 0.5}),
    );
    assert_eq!(code(&e), "cannot_pair", "{e}");
}
