#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wave 6 seen from outside, with numbers worked out here and not taken from the code.
//!
//! Stack: a plate (80 x 60 x 6, z from 0 to 6) with a cube of 10 (A) mated on its top at offset
//! `d1` stands from z = 6 + d1 to 16 + d1, and a second cube (B) mated on the top of A at offset
//! `d2` stands from 16 + d1 + d2 to 26 + d1 + d2. Changing `d1` carries B along; leaving the first
//! mate out lets A be put anywhere and B still follows A.
//!
//! Hinge: a pin on the origin and a lever whose hole is on the pin's axis. The tip (55, 5, 2.5) of
//! the lever is 50 from the axis and stands at (50, 0) with the joint at 0; turned by `a` it is at
//! 50 (cos a, sin a). Laws: smooth from 0 to 90 degrees in 2 s: a(t) = 90 (u - sin(2 pi u) / 2 pi),
//! u = t / 2, speed of the tip = 50 a'(t) in radians with a'(t) = 90 (1 - cos(2 pi u)) / 2 per
//! second; table [0,0] [1,60] [2,60] [3,0]: straight lines between.

use std::f64::consts::PI;
use std::path::PathBuf;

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

fn project(name: &str) -> (CommandRegistry, Session, PathBuf) {
    let dir = std::env::temp_dir().join(format!("sf-wave6-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    (registry(), s, dir)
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

fn part(r: &CommandRegistry, s: &mut Session, file: &str, first: Value, more: &[Value]) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(r, s, "feature.add_primitive", first));
    for m in more {
        ok(&run(r, s, "feature.add_primitive", m.clone()));
    }
    let d = ok(&run(r, s, "document.save", json!({"path": file})))["doc"].clone();
    ok(&run(r, s, "document.close", json!({"doc": d})));
}

fn z_of(r: &CommandRegistry, s: &mut Session, name: &str) -> (f64, f64) {
    let info = ok(&run(r, s, "assembly.info", json!({}))).clone();
    let o = info["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == name)
        .unwrap()
        .clone();
    (
        o["bbox"]["min"][2].as_f64().unwrap(),
        o["bbox"]["max"][2].as_f64().unwrap(),
    )
}

fn stack(name: &str) -> (CommandRegistry, Session, PathBuf) {
    let (r, mut s, dir) = project(name);
    part(
        &r,
        &mut s,
        "plate",
        json!({"kind": "box", "a": 80, "b": 60, "c": 6}),
        &[],
    );
    part(
        &r,
        &mut s,
        "cube",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
        &[],
    );
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "plate.sforge", "grounded": true}),
    ));
    for at in [[10, 10, 40], [10, 10, 80]] {
        ok(&run(
            &r,
            &mut s,
            "assembly.place",
            json!({"path": "cube.sforge", "position": at}),
        ));
    }
    ok(&run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "name": "First", "offset": 1,
               "a": {"occurrence": "plate:1", "face": {"where": {"facing": "top"}}},
               "b": {"occurrence": "cube:1", "face": {"where": {"facing": "bottom"}}}}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "name": "Second", "offset": 3,
               "a": {"occurrence": "cube:1", "face": {"where": {"facing": "top"}}},
               "b": {"occurrence": "cube:2", "face": {"where": {"facing": "bottom"}}}}),
    ));
    (r, s, dir)
}

#[test]
fn changing_the_first_mate_of_a_stack_carries_the_second_cube_along() {
    let (r, mut s, _) = stack("stack_edit");
    let (a, b) = (z_of(&r, &mut s, "cube:1"), z_of(&r, &mut s, "cube:2"));
    assert!(near(a.0, 7.0) && near(a.1, 17.0), "{a:?}");
    assert!(near(b.0, 20.0) && near(b.1, 30.0), "{b:?}");
    ok(&run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "First", "offset": 4}),
    ));
    let (a, b) = (z_of(&r, &mut s, "cube:1"), z_of(&r, &mut s, "cube:2"));
    assert!(near(a.0, 10.0) && near(a.1, 20.0), "{a:?}");
    assert!(near(b.0, 23.0) && near(b.1, 33.0), "{b:?}");
    // the name stays and the id: the second mate is found by its old name still
    ok(&run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Second", "offset": 0}),
    ));
    let b = z_of(&r, &mut s, "cube:2");
    assert!(near(b.0, 20.0) && near(b.1, 30.0), "{b:?}");
}

#[test]
fn leaving_out_the_first_mate_frees_the_lower_cube_and_the_upper_follows_it() {
    let (r, mut s, _) = stack("stack_out");
    ok(&run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "First", "suppressed": true}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "cube:1", "position": [10, 10, 50]}),
    ));
    let (a, b) = (z_of(&r, &mut s, "cube:1"), z_of(&r, &mut s, "cube:2"));
    // nothing grounded holds either cube now: the second mate pulls them together, so the
    // lower one is not on the plate (seat would be 7), and the gap of the second mate holds
    assert!(a.0 > 20.0, "{a:?}");
    // (a floating pair is solved to about 0.015 mm only: the boxes of the cubes are a little
    // over 10 tall, so this case takes a tolerance of 0.05)
    let loose = |x: f64, y: f64| (x - y).abs() < 0.05;
    assert!(
        loose(b.0 - a.1, 3.0) && loose(b.1 - b.0, 10.0),
        "{a:?} {b:?}"
    );
    // put back: the lower cube returns to 6 + 1 and the upper to 20
    ok(&run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "First", "suppressed": false}),
    ));
    let (a, b) = (z_of(&r, &mut s, "cube:1"), z_of(&r, &mut s, "cube:2"));
    assert!(near(a.0, 7.0) && near(b.0, 20.0), "{a:?} {b:?}");
    // an unknown constraint is refused and nothing moves
    let e = run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Nope", "offset": 1}),
    );
    assert_eq!(e["ok"], json!(false));
    let _ = code(&e);
    assert!(near(z_of(&r, &mut s, "cube:1").0, 7.0));
    // deleted, the lower cube is free of it
    ok(&run(
        &r,
        &mut s,
        "assembly.remove_constraint",
        json!({"constraint": "First"}),
    ));
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    assert_eq!(info["constraints"].as_array().unwrap().len(), 1);
}

fn hinge(name: &str) -> (CommandRegistry, Session, PathBuf, f64) {
    let (r, mut s, dir) = project(name);
    part(
        &r,
        &mut s,
        "pin",
        json!({"kind": "cylinder", "a": 4, "b": 40}),
        &[],
    );
    part(
        &r,
        &mut s,
        "lever",
        json!({"kind": "box", "a": 60, "b": 10, "c": 5}),
        &[json!({"kind": "cylinder", "a": 4, "b": 15, "operation": "cut", "origin": [5, 5, -5]})],
    );
    ok(&run(&r, &mut s, "assembly.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "pin.sforge", "grounded": true}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "lever.sforge", "position": [-5, -5, 10]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.joint",
        json!({"kind": "revolute", "name": "Hinge",
               "a": {"occurrence": "pin:1", "face": {"where": {"type": "cylinder"}}},
               "b": {"occurrence": "lever:1", "face": {"where": {"type": "cylinder"}}}}),
    ));
    let axis = ok(&run(&r, &mut s, "assembly.joints", json!({})))["joints"][0]["axis"]["direction"]
        [2]
    .as_f64()
    .unwrap();
    (r, s, dir, axis.signum())
}

fn column(v: &Value) -> Vec<f64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
}

fn tip(duration: f64, steps: usize, law: Value) -> Value {
    json!({"study": {"drivers": [{"joint": "Hinge", "law": law}],
                     "duration": duration, "steps": steps,
                     "points": [{"occurrence": "lever:1", "point": [55, 5, 2.5], "name": "Tip"}]}})
}

#[test]
fn a_smooth_law_carries_the_tip_on_a_circle_and_stands_still_at_its_ends() {
    let (r, mut s, _, sign) = hinge("smooth");
    let steps = 40;
    let t = ok(&run(
        &r,
        &mut s,
        "assembly.simulate",
        tip(
            2.0,
            steps,
            json!({"kind": "smooth", "from": 0, "to": 90, "start": 0, "end": 2}),
        ),
    ))
    .clone();
    assert!(t["failed"].is_null(), "{}", t["failed"]);
    let p = &t["points"][0];
    let speed = column(&p["speed"]);
    for k in 0..=steps {
        let u = k as f64 / steps as f64;
        let a = sign * (90.0 * (u - (2.0 * PI * u).sin() / (2.0 * PI))).to_radians();
        let pos = &p["position"][k];
        let (x, y) = (pos[0].as_f64().unwrap(), pos[1].as_f64().unwrap());
        assert!(
            (x - 50.0 * a.cos()).abs() < 1e-3 && (y - 50.0 * a.sin()).abs() < 1e-3,
            "{k}: ({x}, {y})"
        );
        // the speed of the tip is 50 times the turn rate in radians per second
        let rate = (90.0f64.to_radians()) * (1.0 - (2.0 * PI * u).cos()) / 2.0;
        let want = 50.0 * rate;
        assert!(
            (speed[k] - want).abs() < 0.02 * 50.0 * 90.0f64.to_radians() + 1e-6,
            "{k}: speed {} want {want}",
            speed[k]
        );
    }
    // half way is the fastest: 50 x 90 degrees a second
    let top = 50.0 * 90.0f64.to_radians();
    assert!((speed[steps / 2] - top).abs() < 0.01 * top, "{}", speed[20]);
    // the end is a quarter turn: the tip stands on the y axis
    let end = &p["position"][steps];
    assert!(near(end[0].as_f64().unwrap(), 0.0) && near(end[1].as_f64().unwrap(), sign * 50.0));
}

#[test]
fn a_table_law_goes_straight_between_its_points_and_the_pose_at_a_time_can_be_put_on() {
    let (r, mut s, _, sign) = hinge("table");
    let t = ok(&run(
        &r,
        &mut s,
        "assembly.simulate",
        tip(
            3.0,
            6,
            json!({"kind": "table", "points": [[0, 0], [1, 60], [2, 60], [3, 0]]}),
        ),
    ))
    .clone();
    assert!(t["failed"].is_null(), "{}", t["failed"]);
    let want: [f64; 7] = [0.0, 30.0, 60.0, 60.0, 60.0, 30.0, 0.0];
    for (k, deg) in want.iter().enumerate() {
        let a = sign * deg.to_radians();
        let pos = &t["points"][0]["position"][k];
        assert!(near(pos[0].as_f64().unwrap(), 50.0 * a.cos()), "{k}: {pos}");
        assert!(near(pos[1].as_f64().unwrap(), 50.0 * a.sin()), "{k}: {pos}");
    }
    // the time 1.5 s (row 3) put on: the lever's hole end has turned 60 degrees and the joint says so
    ok(&run(
        &r,
        &mut s,
        "assembly.motion_set",
        tip(
            3.0,
            6,
            json!({"kind": "table", "points": [[0, 0], [1, 60], [2, 60], [3, 0]]}),
        ),
    ));
    ok(&run(&r, &mut s, "assembly.motion_at", json!({"time": 1.5})));
    let js = ok(&run(&r, &mut s, "assembly.joints", json!({}))).clone();
    assert!(near(js["joints"][0]["value"].as_f64().unwrap().abs(), 60.0));
    // a law with a backwards table is refused, and an unknown joint too
    let bad = run(
        &r,
        &mut s,
        "assembly.simulate",
        tip(1.0, 2, json!({"kind": "table", "points": [[1, 0], [0, 5]]})),
    );
    assert_eq!(bad["ok"], json!(false));
    let mut other = tip(1.0, 2, json!({"kind": "constant", "rate": 1}));
    other["study"]["drivers"][0]["joint"] = json!("Nope");
    assert_eq!(
        code(&run(&r, &mut s, "assembly.simulate", other)),
        "unknown_joint"
    );
}
