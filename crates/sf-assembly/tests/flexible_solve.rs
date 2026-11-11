#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The flexible solve: a parent's constraint on a part inside a flexible copy of a sub-assembly
//! turns that part through the copy's joint. `hinge`: a grounded pin (radius 4) with a lever
//! (60 x 10 x 5, its hole on the pin's axis, from x = -5 to 55 and y = -5 to 5) on a revolute joint
//! `Hinge`; the parent places two of them, the second 100 along y. The box of the second copy with
//! the lever turned by `a` about the pin is worked out here from the lever's corners and the pin.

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
    let dir = std::env::temp_dir().join(format!("sf-flexsolve-{}-{name}", std::process::id()));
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

fn part(r: &CommandRegistry, s: &mut Session, file: &str, first: Value, more: &[Value]) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(r, s, "feature.add_primitive", first));
    for m in more {
        ok(&run(r, s, "feature.add_primitive", m.clone()));
    }
    let d = ok(&run(r, s, "document.save", json!({"path": file})))["doc"].clone();
    ok(&run(r, s, "document.close", json!({"doc": d})));
}

fn machine(r: &CommandRegistry, s: &mut Session) {
    part(
        r,
        s,
        "pin",
        json!({"kind": "cylinder", "a": 4, "b": 40}),
        &[],
    );
    part(
        r,
        s,
        "lever",
        json!({"kind": "box", "a": 60, "b": 10, "c": 5}),
        &[json!({"kind": "cylinder", "a": 4, "b": 15, "operation": "cut", "origin": [5, 5, -5]})],
    );
    part(
        r,
        s,
        "wall",
        json!({"kind": "box", "a": 40, "b": 10, "c": 40}),
        &[],
    );
    ok(&run(r, s, "assembly.new", json!({})));
    ok(&run(r, s, "assembly.place", json!({"path": "pin.sforge"})));
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": "lever.sforge", "position": [-5, -5, 10]}),
    ));
    ok(&run(
        r,
        s,
        "assembly.joint",
        json!({"kind": "revolute", "name": "Hinge", "limits": {"min": -120, "max": 120},
               "a": {"occurrence": "pin:1", "face": {"where": {"type": "cylinder"}}},
               "b": {"occurrence": "lever:1", "face": {"where": {"type": "cylinder"}}}}),
    ));
    let d = ok(&run(r, s, "document.save", json!({"path": "hinge.sforge"})))["doc"].clone();
    ok(&run(r, s, "document.close", json!({"doc": d})));
    ok(&run(r, s, "assembly.new", json!({})));
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": "hinge.sforge"}),
    ));
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": "hinge.sforge", "position": [0, 100, 0], "grounded": true}),
    ));
    ok(&run(
        r,
        s,
        "assembly.flexible",
        json!({"occurrence": "hinge:2"}),
    ));
}

fn bbox(v: &Value, name: &str) -> ([f64; 3], [f64; 3]) {
    let o = v["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == name)
        .unwrap();
    (
        [0, 1, 2].map(|k| o["bbox"]["min"][k].as_f64().unwrap()),
        [0, 1, 2].map(|k| o["bbox"]["max"][k].as_f64().unwrap()),
    )
}

/// The box (x and y) of a hinge at `at` with its lever turned by `a` degrees: the lever's four
/// corners turned about the pin, and the pin's circle.
fn hinge_box(a: f64, at: [f64; 2]) -> ([f64; 2], [f64; 2]) {
    let (c, s) = (a.to_radians().cos(), a.to_radians().sin());
    let mut lo = [-4.0f64, -4.0];
    let mut hi = [4.0f64, 4.0];
    for (x, y) in [(-5.0, -5.0), (55.0, -5.0), (55.0, 5.0), (-5.0, 5.0)] {
        let p = [c * x - s * y, s * x + c * y];
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (
        [lo[0] + at[0], lo[1] + at[1]],
        [hi[0] + at[0], hi[1] + at[1]],
    )
}

fn joint_value(r: &CommandRegistry, s: &mut Session) -> f64 {
    let doc = s.active().unwrap().to_owned();
    let model = &s.entry(Some(&doc)).unwrap().1.doc.model;
    let occ = model["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == "hinge:2")
        .unwrap()
        .clone();
    let _ = r;
    occ["joint_values"]["Hinge"].as_f64().unwrap_or(0.0)
}

fn same_xy(got: ([f64; 3], [f64; 3]), want: ([f64; 2], [f64; 2])) {
    for k in 0..2 {
        assert!(
            near(got.0[k], want.0[k]) && near(got.1[k], want.1[k]),
            "{got:?} want {want:?}"
        );
    }
}

#[test]
fn an_angle_from_the_parent_turns_the_lever_inside_the_flexible_copy_only() {
    let (r, mut s, dir) = project("angle");
    machine(&r, &mut s);
    let out = ok(&run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "angle", "offset": 30,
               "a": {"occurrence": "hinge:1", "face": {"near": [30, -5, 12]}},
               "b": {"occurrence": "hinge:2", "face": {"near": [30, -5, 12]}}}),
    ))
    .clone();
    assert_eq!(out["report"]["ok"], json!(true), "{out}");
    let a = joint_value(&r, &mut s);
    assert!(near(a.abs(), 30.0), "the joint of the copy: {a}");
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    same_xy(bbox(&info, "hinge:2"), hinge_box(a, [0.0, 100.0]));
    // the other copy is as it was, and so is the file
    same_xy(bbox(&info, "hinge:1"), hinge_box(0.0, [0.0, 0.0]));
    let file = sf_io::sforge::read(&dir.join("hinge.sforge"), None).unwrap();
    let text = serde_json::to_string(&file.model).unwrap();
    assert!(!text.contains("joint_values"));
    assert!(
        text.contains("\"value\":0.0"),
        "the joint in the file is at 0"
    );
    // undone, the copy is straight again; redone, turned
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(joint_value(&r, &mut s), 0.0));
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!(near(joint_value(&r, &mut s).abs(), 30.0));
    // a new angle turns it on
    let c = ok(&run(&r, &mut s, "assembly.info", json!({})))["constraints"][0]["name"].clone();
    ok(&run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": c, "offset": 75}),
    ));
    let a = joint_value(&r, &mut s);
    assert!(near(a.abs(), 75.0), "{a}");
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    same_xy(bbox(&info, "hinge:2"), hinge_box(a, [0.0, 100.0]));
}

#[test]
fn a_mate_against_a_wall_swings_the_lever_round_to_it_and_survives_save_and_open() {
    let (r, mut s, dir) = project("wall");
    machine(&r, &mut s);
    // a wall whose face (y = 155, facing -y) the lever's end reaches when turned a quarter
    ok(&run(
        &r,
        &mut s,
        "assembly.place",
        json!({"path": "wall.sforge", "position": [-20, 155, 0], "grounded": true}),
    ));
    let out = ok(&run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate",
               "a": {"occurrence": "wall:1", "face": {"near": [20, 0, 20]}},
               "b": {"occurrence": "hinge:2", "face": {"near": [55, 0, 12]}}}),
    ))
    .clone();
    assert_eq!(out["report"]["ok"], json!(true), "{out}");
    let a = joint_value(&r, &mut s);
    assert!(near(a, 90.0), "{a}");
    let saved = ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": "machine.sforge"}),
    ))["doc"]
        .clone();
    ok(&run(&r, &mut s, "document.close", json!({"doc": saved})));
    ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": dir.join("machine.sforge").display().to_string()}),
    ));
    let info = ok(&run(&r, &mut s, "assembly.info", json!({}))).clone();
    assert_eq!(info["report"]["ok"], json!(true), "{info}");
    same_xy(bbox(&info, "hinge:2"), hinge_box(90.0, [0.0, 100.0]));
    // made rigid, the copy is the file's again and the mate cannot be met
    let v = ok(&run(
        &r,
        &mut s,
        "assembly.flexible",
        json!({"occurrence": "hinge:2", "flexible": false}),
    ))
    .clone();
    same_xy(bbox(&v, "hinge:2"), hinge_box(0.0, [0.0, 100.0]));
}
