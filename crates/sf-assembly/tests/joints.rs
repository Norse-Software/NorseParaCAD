#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Joints driven as an agent drives them: made between parts picked by face, moved by value,
//! limited, listed, saved, undone. Positions are worked out here from the geometry of the
//! parts, not read from the code under test.

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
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
    let dir = std::env::temp_dir().join(format!("sf-asmjoint-{}-{name}", std::process::id()));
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

fn message(v: &Value) -> String {
    v["error"]["message"].as_str().unwrap().to_owned()
}

fn make_part(r: &CommandRegistry, s: &mut Session, file: &str, primitive: Value, more: &[Value]) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(r, s, "feature.add_primitive", primitive));
    for m in more {
        ok(&run(r, s, "feature.add_primitive", m.clone()));
    }
    ok(&run(r, s, "document.save", json!({"path": file})));
}

fn parts(r: &CommandRegistry, s: &mut Session) {
    // a pin of radius 4 standing 40 tall on the z axis
    make_part(
        r,
        s,
        "pin",
        json!({"kind": "cylinder", "a": 4, "b": 40}),
        &[],
    );
    // a lever 60 x 10 x 5 with a hole of radius 4 through (5, 5)
    make_part(
        r,
        s,
        "lever",
        json!({"a": 60, "b": 10, "c": 5}),
        &[json!({"kind": "cylinder", "a": 4, "b": 15, "operation": "cut", "origin": [5, 5, -5]})],
    );
    // a rail: a pin 60 tall with a thin fin on its +x side (the fin's face at x = 7 faces +x)
    make_part(
        r,
        s,
        "rail",
        json!({"kind": "cylinder", "a": 4, "b": 60}),
        &[json!({"a": 4, "b": 2, "c": 60, "origin": [3, -1, 0]})],
    );
    // a sleeve: a plate 20 x 20 x 10 with a hole of radius 4 through (10, 10)
    make_part(
        r,
        s,
        "sleeve",
        json!({"a": 20, "b": 20, "c": 10}),
        &[
            json!({"kind": "cylinder", "a": 4, "b": 30, "operation": "cut", "origin": [10, 10, -10]}),
        ],
    );
    make_part(r, s, "base", json!({"a": 100, "b": 100, "c": 5}), &[]);
}

fn new_assembly(r: &CommandRegistry, s: &mut Session) {
    parts(r, s);
    ok(&run(r, s, "assembly.new", json!({})));
}

fn place(r: &CommandRegistry, s: &mut Session, file: &str, at: [f64; 3]) {
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": file, "position": at}),
    ));
}

fn cyl() -> Value {
    json!({"where": {"type": "cylinder"}})
}

/// A pin (grounded) and a lever on it, joined by a revolute joint.
fn hinge(r: &CommandRegistry, s: &mut Session, extra: Value) -> Value {
    new_assembly(r, s);
    place(r, s, "pin.sforge", [0.0, 0.0, 0.0]);
    // the lever starts a little off: the joint has to bring its hole onto the pin
    place(r, s, "lever.sforge", [-3.0, 2.0, 10.0]);
    let mut args = json!({"kind": "revolute", "name": "Hinge",
        "a": {"occurrence": "pin:1", "face": cyl()},
        "b": {"occurrence": "lever:1", "face": cyl()}});
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    run(r, s, "assembly.joint", args)
}

fn lever_box(v: &Value) -> ([f64; 3], [f64; 3]) {
    let o = v["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == "lever:1")
        .unwrap();
    (
        [0, 1, 2].map(|k| o["bbox"]["min"][k].as_f64().unwrap()),
        [0, 1, 2].map(|k| o["bbox"]["max"][k].as_f64().unwrap()),
    )
}

fn occ<'a>(v: &'a Value, name: &str) -> &'a Value {
    v["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == name)
        .unwrap()
}

/// A point of the part, in the world, by Rodrigues' formula from the reported placement.
fn world_point(o: &Value, p: [f64; 3]) -> [f64; 3] {
    let axis = [0, 1, 2].map(|k| o["placement"]["rotation"]["axis"][k].as_f64().unwrap());
    let th = o["placement"]["rotation"]["angle_deg"]
        .as_f64()
        .unwrap()
        .to_radians();
    let (s, c) = th.sin_cos();
    let d = axis[0] * p[0] + axis[1] * p[1] + axis[2] * p[2];
    let cross = [
        axis[1] * p[2] - axis[2] * p[1],
        axis[2] * p[0] - axis[0] * p[2],
        axis[0] * p[1] - axis[1] * p[0],
    ];
    let pos = [0, 1, 2].map(|k| o["placement"]["position"][k].as_f64().unwrap());
    [0, 1, 2].map(|k| p[k] * c + cross[k] * s + axis[k] * d * (1.0 - c) + pos[k])
}

fn info(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "assembly.info", json!({}))).clone()
}

fn joint_list(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "assembly.joints", json!({}))).clone()
}

// ------------------------------------------------------------------ revolute

#[test]
fn a_revolute_joint_brings_the_hole_onto_the_pin_and_keeps_the_height() {
    let (r, mut s, _) = project("hinge");
    let v = hinge(&r, &mut s, json!({}));
    assert_eq!(ok(&v)["report"]["ok"], true, "{v}");
    assert_eq!(ok(&v)["kind"], "revolute");
    assert_eq!(
        ok(&v)["dof"],
        1,
        "a pin in a hole turns, and only turns: {v}"
    );
    // the hole is at (5, 5) in the lever: the lever's corner is at (-5, -5), and the lever
    // is where it was in height (the distance along the axis is what it measured)
    let (lo, hi) = lever_box(ok(&v));
    assert!(near(lo[0], -5.0) && near(hi[0], 55.0), "{lo:?} {hi:?}");
    assert!(near(lo[1], -5.0) && near(hi[1], 5.0), "{lo:?} {hi:?}");
    assert!(near(lo[2], 10.0) && near(hi[2], 15.0), "{lo:?} {hi:?}");
    // two constraints are not made for it: one insert does it
    assert_eq!(info(&r, &mut s)["constraints"].as_array().unwrap().len(), 1);
    assert_eq!(info(&r, &mut s)["constraints"][0]["kind"], "insert");
}

#[test]
fn driving_a_revolute_joint_ninety_degrees_swings_the_lever_a_quarter_turn() {
    let (r, mut s, _) = project("swing");
    ok(&hinge(&r, &mut s, json!({})));
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": 90}),
    );
    assert_eq!(ok(&v)["report"]["ok"], true, "{v}");
    assert_eq!(ok(&v)["value"], 90.0);
    // the far end of the lever's centre line, 50 from the pin along x, is 50 along y now
    let tip = world_point(occ(ok(&v), "lever:1"), [55.0, 5.0, 2.5]);
    assert!(
        near(tip[0], 0.0) && near(tip[1], 50.0) && near(tip[2], 12.5),
        "{tip:?}"
    );
    // the hole stays on the pin
    let hole = world_point(occ(ok(&v), "lever:1"), [5.0, 5.0, 2.5]);
    assert!(
        near(hole[0], 0.0) && near(hole[1], 0.0) && near(hole[2], 12.5),
        "{hole:?}"
    );
    // the lever lay along x in -5..55 x -5..5; a quarter turn counter-clockwise: x -5..5, y -5..55
    let (lo, hi) = lever_box(ok(&v));
    assert!(near(lo[0], -5.0) && near(hi[0], 5.0), "{lo:?} {hi:?}");
    assert!(near(lo[1], -5.0) && near(hi[1], 55.0), "{lo:?} {hi:?}");
    assert!(near(lo[2], 10.0) && near(hi[2], 15.0));
    // another value is measured from where the joint was made, not from where it is
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": 30}),
    );
    let tip = world_point(occ(ok(&v), "lever:1"), [55.0, 5.0, 2.5]);
    let a = 30.0_f64.to_radians();
    assert!(
        near(tip[0], 50.0 * a.cos()) && near(tip[1], 50.0 * a.sin()),
        "{tip:?}"
    );
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": -60}),
    );
    let tip = world_point(occ(ok(&v), "lever:1"), [55.0, 5.0, 2.5]);
    let a = (-60.0_f64).to_radians();
    assert!(
        near(tip[0], 50.0 * a.cos()) && near(tip[1], 50.0 * a.sin()),
        "{tip:?}"
    );
}

#[test]
fn a_joint_is_listed_with_its_value_axis_and_freedom() {
    let (r, mut s, _) = project("list");
    ok(&hinge(
        &r,
        &mut s,
        json!({"limits": {"min": -30, "max": 120}}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": 45}),
    ));
    let l = joint_list(&r, &mut s);
    let j = &l["joints"][0];
    assert_eq!(j["name"], "Hinge");
    assert_eq!(j["kind"], "revolute");
    assert_eq!(j["a"], "pin:1");
    assert_eq!(j["b"], "lever:1");
    assert_eq!(j["value"], 45.0);
    assert_eq!(j["limits"], json!([-30.0, 120.0]));
    assert_eq!(j["dof"], 1);
    assert_eq!(j["nominal_dof"], 1);
    assert_eq!(j["intact"], true);
    // the axis is the pin's: through the origin, along z
    let d = &j["axis"]["direction"];
    assert!(near(d[0].as_f64().unwrap(), 0.0) && near(d[1].as_f64().unwrap(), 0.0));
    assert!(near(d[2].as_f64().unwrap().abs(), 1.0));
    let p = &j["axis"]["point"];
    assert!(near(p[0].as_f64().unwrap(), 0.0) && near(p[1].as_f64().unwrap(), 0.0));
    // assembly.info carries the short list
    assert_eq!(info(&r, &mut s)["joints"][0]["value"], 45.0);
}

#[test]
fn limits_refuse_a_value_outside_with_a_message_naming_the_joint_and_parts() {
    let (r, mut s, _) = project("limits");
    ok(&hinge(
        &r,
        &mut s,
        json!({"limits": {"min": -30, "max": 120}}),
    ));
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": 150}),
    );
    assert_eq!(code(&v), "outside_limits");
    let m = message(&v);
    assert!(
        m.contains("Hinge") && m.contains("pin:1") && m.contains("lever:1"),
        "{m}"
    );
    assert!(
        m.contains("150") && m.contains("-30") && m.contains("120"),
        "{m}"
    );
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": -30.5}),
    );
    assert_eq!(code(&v), "outside_limits");
    // nothing moved, the value is still 0
    assert_eq!(joint_list(&r, &mut s)["joints"][0]["value"], 0.0);
    let (lo, hi) = lever_box(&info(&r, &mut s));
    assert!(near(hi[0], 55.0) && near(lo[1], -5.0), "{lo:?} {hi:?}");
    // the ends themselves are allowed
    ok(&run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": 120}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": -30}),
    ));
    // changed limits apply, and one that leaves the joint outside is refused
    let v = run(
        &r,
        &mut s,
        "assembly.set_joint",
        json!({"joint": "Hinge", "limits": {"min": 0, "max": 10}}),
    );
    assert_eq!(code(&v), "invalid_input");
    ok(&run(
        &r,
        &mut s,
        "assembly.set_joint",
        json!({"joint": "Hinge", "limits": {"min": -40, "max": 0}}),
    ));
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": 1}),
    );
    assert_eq!(code(&v), "outside_limits");
    ok(&run(
        &r,
        &mut s,
        "assembly.set_joint",
        json!({"joint": "Hinge", "clear_limits": true}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": 1000}),
    ));
}

#[test]
fn a_joint_and_its_value_survive_saving_and_opening() {
    let (r, mut s, dir) = project("save");
    ok(&hinge(
        &r,
        &mut s,
        json!({"limits": {"min": -30, "max": 120}}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": 90}),
    ));
    ok(&run(&r, &mut s, "document.save", json!({"path": "arm"})));
    let mut t = Session::new();
    t.project_dir = Some(dir);
    ok(&run(
        &r,
        &mut t,
        "document.open",
        json!({"path": "arm.sforge"}),
    ));
    let l = joint_list(&r, &mut t);
    assert_eq!(l["joints"][0]["name"], "Hinge");
    assert_eq!(l["joints"][0]["value"], 90.0);
    assert_eq!(l["joints"][0]["dof"], 1);
    // the lever is where it was left, and driving on from there is measured from the same zero
    let i = info(&r, &mut t);
    let tip = world_point(occ(&i, "lever:1"), [55.0, 5.0, 2.5]);
    assert!(near(tip[0], 0.0) && near(tip[1], 50.0), "{tip:?}");
    let v = run(
        &r,
        &mut t,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": 0}),
    );
    let tip = world_point(occ(ok(&v), "lever:1"), [55.0, 5.0, 2.5]);
    assert!(near(tip[0], 50.0) && near(tip[1], 0.0), "{tip:?}");
    // and the limits came back with it
    let v = run(
        &r,
        &mut t,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": 121}),
    );
    assert_eq!(code(&v), "outside_limits");
}

#[test]
fn joint_making_and_driving_are_undone_a_step_at_a_time() {
    let (r, mut s, _) = project("undo");
    ok(&hinge(&r, &mut s, json!({})));
    ok(&run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": 90}),
    ));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let i = info(&r, &mut s);
    let tip = world_point(occ(&i, "lever:1"), [55.0, 5.0, 2.5]);
    assert!(near(tip[0], 50.0) && near(tip[1], 0.0), "{tip:?}");
    assert_eq!(joint_list(&r, &mut s)["joints"][0]["value"], 0.0);
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert_eq!(joint_list(&r, &mut s)["joints"][0]["value"], 90.0);
    ok(&run(&r, &mut s, "session.undo", json!({})));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    // the joint is gone, with its constraint
    assert_eq!(joint_list(&r, &mut s)["joints"], json!([]));
    assert_eq!(info(&r, &mut s)["constraints"], json!([]));
}

#[test]
fn removing_a_joint_takes_its_constraints_unless_asked_to_keep_them() {
    let (r, mut s, _) = project("remove");
    ok(&hinge(&r, &mut s, json!({})));
    let v = run(
        &r,
        &mut s,
        "assembly.remove_joint",
        json!({"joint": "Hinge", "keep_constraints": true}),
    );
    assert_eq!(ok(&v)["removed"], "Hinge");
    assert_eq!(joint_list(&r, &mut s)["joints"], json!([]));
    assert_eq!(info(&r, &mut s)["constraints"].as_array().unwrap().len(), 1);
    // a joint whose component goes goes too, constraints and all
    ok(&run(
        &r,
        &mut s,
        "assembly.remove_constraint",
        json!({"constraint": "Hinge Insert:1"}),
    ));
    let (r2, mut s2, _) = project("remove2");
    ok(&hinge(&r2, &mut s2, json!({})));
    ok(&run(
        &r2,
        &mut s2,
        "assembly.remove",
        json!({"occurrence": "lever:1"}),
    ));
    assert_eq!(joint_list(&r2, &mut s2)["joints"], json!([]));
    assert_eq!(info(&r2, &mut s2)["constraints"], json!([]));
    // and one taken apart by hand says so rather than being driven
    let (r3, mut s3, _) = project("remove3");
    ok(&hinge(&r3, &mut s3, json!({})));
    ok(&run(
        &r3,
        &mut s3,
        "assembly.set_constraint",
        json!({"constraint": "Hinge Insert:1", "suppressed": true}),
    ));
    let j = joint_list(&r3, &mut s3);
    assert_eq!(j["joints"][0]["intact"], false);
    assert!(
        j["joints"][0]["problem"]
            .as_str()
            .unwrap()
            .contains("suppressed")
    );
    let v = run(
        &r3,
        &mut s3,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": 5}),
    );
    assert_eq!(code(&v), "joint_broken");
    assert!(message(&v).contains("Hinge"));
    let v = run(
        &r3,
        &mut s3,
        "assembly.remove_joint",
        json!({"joint": "Nope"}),
    );
    assert_eq!(code(&v), "unknown_joint");
}

// ------------------------------------------------------------------ slider

/// A rail (grounded, on the z axis, with a fin facing +x at x = 7) and a sleeve above it.
fn slide(r: &CommandRegistry, s: &mut Session, extra: Value) -> Value {
    new_assembly(r, s);
    place(r, s, "rail.sforge", [0.0, 0.0, 0.0]);
    place(r, s, "sleeve.sforge", [-6.0, 3.0, 20.0]);
    let mut args = json!({"kind": "slider", "name": "Slide",
        "a": {"occurrence": "rail:1", "face": cyl()},
        "b": {"occurrence": "sleeve:1", "face": cyl()},
        "also": [{"a": {"occurrence": "rail:1", "face": {"where": {"facing": "right"}}},
                  "b": {"occurrence": "sleeve:1", "face": {"where": {"facing": "right"}}}}]});
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    run(r, s, "assembly.joint", args)
}

fn sleeve_z(v: &Value) -> (f64, f64) {
    let o = occ(v, "sleeve:1");
    (
        o["bbox"]["min"][2].as_f64().unwrap(),
        o["bbox"]["max"][2].as_f64().unwrap(),
    )
}

#[test]
fn a_slider_moves_twenty_five_millimetres_along_its_rail_and_nowhere_else() {
    let (r, mut s, _) = project("slider");
    let v = slide(&r, &mut s, json!({}));
    assert_eq!(ok(&v)["report"]["ok"], true, "{v}");
    assert_eq!(ok(&v)["dof"], 1, "{v}");
    // the sleeve's hole is at (10, 10): the sleeve's corner goes to (-10, -10); it stays at z 20..30
    let sleeve = occ(ok(&v), "sleeve:1");
    assert!(
        near(sleeve["bbox"]["min"][0].as_f64().unwrap(), -10.0),
        "{sleeve}"
    );
    assert!(
        near(sleeve["bbox"]["min"][1].as_f64().unwrap(), -10.0),
        "{sleeve}"
    );
    let (lo, hi) = sleeve_z(ok(&v));
    assert!(near(lo, 20.0) && near(hi, 30.0), "{lo} {hi}");
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Slide", "value": 25}),
    );
    assert_eq!(ok(&v)["report"]["ok"], true, "{v}");
    let (lo, hi) = sleeve_z(ok(&v));
    assert!(near(lo, 45.0) && near(hi, 55.0), "{lo} {hi}");
    // and only along z: x and y of the box are where they were
    let sleeve = occ(ok(&v), "sleeve:1");
    for (k, want) in [(0, -10.0), (1, -10.0)] {
        assert!(
            near(sleeve["bbox"]["min"][k].as_f64().unwrap(), want),
            "{sleeve}"
        );
        assert!(
            near(sleeve["bbox"]["max"][k].as_f64().unwrap(), want + 20.0),
            "{sleeve}"
        );
    }
    let rot = sleeve["placement"]["rotation"]["angle_deg"]
        .as_f64()
        .unwrap();
    assert!(near(rot, 0.0), "the sleeve did not turn: {rot}");
    // the value is a position, not a step: 10 now, not 35
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Slide", "value": 10}),
    );
    assert!(near(sleeve_z(ok(&v)).0, 30.0));
    // and the slide could be taken backwards
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Slide", "value": -5}),
    );
    assert!(near(sleeve_z(ok(&v)).0, 15.0));
}

#[test]
fn a_slider_has_its_own_limits_in_millimetres() {
    let (r, mut s, _) = project("slider-limits");
    ok(&slide(&r, &mut s, json!({"limits": {"min": 0, "max": 30}})));
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Slide", "value": 40}),
    );
    assert_eq!(code(&v), "outside_limits");
    let m = message(&v);
    assert!(
        m.contains("Slide")
            && m.contains("sleeve:1")
            && m.contains("rail:1")
            && m.contains("40")
            && m.contains("30"),
        "{m}"
    );
    assert!(m.contains("mm"), "{m}");
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Slide", "value": -1}),
    );
    assert_eq!(code(&v), "outside_limits");
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Slide", "value": 30}),
    );
    assert!(near(sleeve_z(ok(&v)).0, 50.0));
    assert_eq!(
        joint_list(&r, &mut s)["joints"][0]["slide_limits"],
        json!([0.0, 30.0])
    );
}

#[test]
fn a_slider_needs_its_second_pair_and_refuses_the_wrong_kind_of_piece() {
    let (r, mut s, _) = project("slider-bad");
    new_assembly(&r, &mut s);
    place(&r, &mut s, "rail.sforge", [0.0, 0.0, 0.0]);
    place(&r, &mut s, "sleeve.sforge", [-6.0, 3.0, 20.0]);
    let v = run(
        &r,
        &mut s,
        "assembly.joint",
        json!({"kind": "slider", "a": {"occurrence": 1, "face": cyl()}, "b": {"occurrence": 2, "face": cyl()}}),
    );
    assert_eq!(code(&v), "invalid_input");
    assert!(message(&v).contains("also"), "{}", message(&v));
    // the second pair must be flat faces
    let v = run(
        &r,
        &mut s,
        "assembly.joint",
        json!({"kind": "slider", "a": {"occurrence": 1, "face": cyl()}, "b": {"occurrence": 2, "face": cyl()},
               "also": [{"a": {"occurrence": 1, "face": cyl()}, "b": {"occurrence": 2, "face": cyl()}}]}),
    );
    assert_eq!(code(&v), "cannot_pair");
    // a slider cannot be given a turn range
    let v = run(
        &r,
        &mut s,
        "assembly.joint",
        json!({"kind": "slider", "a": {"occurrence": 1, "face": cyl()}, "b": {"occurrence": 2, "face": cyl()},
               "slide_limits": {"min": 0, "max": 1},
               "also": [{"a": {"occurrence": 1, "face": {"where": {"facing": "right"}}}, "b": {"occurrence": 2, "face": {"where": {"facing": "right"}}}}]}),
    );
    assert_eq!(code(&v), "invalid_input");
    // nothing was made
    assert_eq!(joint_list(&r, &mut s)["joints"], json!([]));
    assert_eq!(info(&r, &mut s)["constraints"], json!([]));
}

// ------------------------------------------------------------------ cylindrical, planar, ball, fixed

#[test]
fn a_cylindrical_joint_turns_and_slides_and_leaves_two_freedoms() {
    let (r, mut s, _) = project("cyl");
    new_assembly(&r, &mut s);
    place(&r, &mut s, "pin.sforge", [0.0, 0.0, 0.0]);
    place(&r, &mut s, "lever.sforge", [-3.0, 2.0, 10.0]);
    let v = run(
        &r,
        &mut s,
        "assembly.joint",
        json!({"kind": "cylindrical", "name": "Slewing",
               "a": {"occurrence": "pin:1", "face": cyl()},
               "b": {"occurrence": "lever:1", "face": cyl()},
               "limits": {"min": -90, "max": 90}, "slide_limits": {"min": 0, "max": 20}}),
    );
    assert_eq!(ok(&v)["dof"], 2, "{v}");
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Slewing", "value": 90, "slide": 7}),
    );
    assert_eq!(ok(&v)["report"]["ok"], true, "{v}");
    let lever = occ(ok(&v), "lever:1");
    let tip = world_point(lever, [55.0, 5.0, 2.5]);
    assert!(
        near(tip[0], 0.0) && near(tip[1], 50.0) && near(tip[2], 12.5 + 7.0),
        "{tip:?}"
    );
    // each movement has its own limit
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Slewing", "value": 0, "slide": 21}),
    );
    assert_eq!(code(&v), "outside_limits");
    assert!(message(&v).contains("slide"), "{}", message(&v));
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Slewing", "value": 91}),
    );
    assert_eq!(code(&v), "outside_limits");
    assert!(message(&v).contains("turn"), "{}", message(&v));
    // only a cylindrical joint takes `slide`
    let (r2, mut s2, _) = project("cyl2");
    ok(&hinge(&r2, &mut s2, json!({})));
    let v = run(
        &r2,
        &mut s2,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": 1, "slide": 2}),
    );
    assert_eq!(code(&v), "invalid_input");
}

#[test]
fn a_planar_joint_keeps_the_gap_and_leaves_three_freedoms() {
    let (r, mut s, _) = project("planar");
    new_assembly(&r, &mut s);
    place(&r, &mut s, "base.sforge", [0.0, 0.0, 0.0]);
    place(&r, &mut s, "lever.sforge", [10.0, 10.0, 20.0]);
    let v = run(
        &r,
        &mut s,
        "assembly.joint",
        json!({"kind": "planar",
               "a": {"occurrence": "base:1", "face": {"where": {"facing": "top"}}},
               "b": {"occurrence": "lever:1", "face": {"where": {"facing": "bottom"}}}}),
    );
    assert_eq!(ok(&v)["dof"], 3, "{v}");
    assert_eq!(ok(&v)["name"], "Planar:1");
    // the lever's underside was 15 above the base top (z = 5): it stays 15 above
    let o = occ(ok(&v), "lever:1");
    assert!(near(o["bbox"]["min"][2].as_f64().unwrap(), 20.0), "{o}");
    // it only dropped: it did not turn and did not slide sideways
    let turn = o["placement"]["rotation"]["angle_deg"].as_f64().unwrap();
    assert!(near(turn, 0.0), "{o}");
    assert!(near(o["bbox"]["min"][0].as_f64().unwrap(), 10.0), "{o}");
    assert!(near(o["bbox"]["min"][1].as_f64().unwrap(), 10.0), "{o}");
    // a given offset moves it
    let v = run(
        &r,
        &mut s,
        "assembly.set_constraint",
        json!({"constraint": "Planar:1 Mate:1", "offset": "2"}),
    );
    let o = occ(ok(&v), "lever:1");
    assert!(near(o["bbox"]["min"][2].as_f64().unwrap(), 7.0), "{o}");
    let l = joint_list(&r, &mut s);
    assert_eq!(l["joints"][0]["dof"], 3);
    assert!(l["joints"][0].get("axis").is_none());
    // a planar joint has nothing to drive
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Planar:1", "value": 3}),
    );
    assert_eq!(code(&v), "not_drivable");
}

#[test]
fn a_planar_joint_with_an_offset_given_puts_the_faces_that_far_apart() {
    let (r, mut s, _) = project("planar-offset");
    new_assembly(&r, &mut s);
    place(&r, &mut s, "base.sforge", [0.0, 0.0, 0.0]);
    place(&r, &mut s, "lever.sforge", [10.0, 10.0, 20.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.joint",
        json!({"kind": "planar", "offset": 3,
               "a": {"occurrence": "base:1", "face": {"where": {"facing": "top"}}},
               "b": {"occurrence": "lever:1", "face": {"where": {"facing": "bottom"}}}}),
    ));
    let o = occ(&info(&r, &mut s), "lever:1").clone();
    assert!(near(o["bbox"]["min"][2].as_f64().unwrap(), 8.0), "{o}");
}

#[test]
fn faces_that_are_not_parallel_cannot_make_a_planar_joint() {
    let (r, mut s, _) = project("planar-bad");
    new_assembly(&r, &mut s);
    place(&r, &mut s, "base.sforge", [0.0, 0.0, 0.0]);
    place(&r, &mut s, "lever.sforge", [10.0, 10.0, 20.0]);
    let v = run(
        &r,
        &mut s,
        "assembly.joint",
        json!({"kind": "planar",
               "a": {"occurrence": "base:1", "face": {"where": {"facing": "top"}}},
               "b": {"occurrence": "lever:1", "face": {"where": {"facing": "front"}}}}),
    );
    assert_eq!(code(&v), "not_parallel");
    let m = message(&v);
    assert!(
        m.contains("base:1") && m.contains("lever:1") && m.contains("90"),
        "{m}"
    );
    // a planar joint of two round pieces
    let v = run(
        &r,
        &mut s,
        "assembly.joint",
        json!({"kind": "planar",
               "a": {"occurrence": "base:1", "face": {"where": {"facing": "top"}}},
               "b": {"occurrence": "lever:1", "face": cyl()}}),
    );
    assert_eq!(code(&v), "cannot_pair");
}

#[test]
fn a_ball_joint_pins_a_point_to_a_point_and_leaves_three_freedoms() {
    let (r, mut s, _) = project("ball");
    new_assembly(&r, &mut s);
    place(&r, &mut s, "base.sforge", [0.0, 0.0, 0.0]);
    place(&r, &mut s, "lever.sforge", [10.0, 20.0, 30.0]);
    let v = run(
        &r,
        &mut s,
        "assembly.joint",
        json!({"kind": "ball", "name": "Socket",
               "a": {"occurrence": "base:1", "point": [20, 30, 5]},
               "b": {"occurrence": "lever:1", "point": [5, 5, 0]}}),
    );
    assert_eq!(ok(&v)["report"]["ok"], true, "{v}");
    assert_eq!(ok(&v)["dof"], 3, "{v}");
    // the lever's point (5, 5, 0) is now at (20, 30, 5)
    let p = world_point(occ(ok(&v), "lever:1"), [5.0, 5.0, 0.0]);
    assert!(
        near(p[0], 20.0) && near(p[1], 30.0) && near(p[2], 5.0),
        "{p:?}"
    );
    // carried over, not turned: it has not been asked to turn
    let o = occ(ok(&v), "lever:1");
    let turn = o["placement"]["rotation"]["angle_deg"].as_f64().unwrap();
    assert!(near(turn, 0.0), "{o}");
    let l = joint_list(&r, &mut s);
    assert_eq!(l["joints"][0]["dof"], 3);
    assert_eq!(l["joints"][0]["nominal_dof"], 3);
    // there is nothing to drive, nor to limit
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Socket", "value": 3}),
    );
    assert_eq!(code(&v), "not_drivable");
    assert!(message(&v).contains("Socket"));
    let v = run(
        &r,
        &mut s,
        "assembly.joint",
        json!({"kind": "ball", "limits": {"min": -1, "max": 1},
               "a": {"occurrence": "base:1", "point": [0, 0, 0]},
               "b": {"occurrence": "lever:1", "point": [0, 0, 0]}}),
    );
    assert_eq!(code(&v), "invalid_input");
}

#[test]
fn a_ball_joint_can_use_a_picked_piece_for_its_point() {
    let (r, mut s, _) = project("ball-face");
    new_assembly(&r, &mut s);
    place(&r, &mut s, "base.sforge", [0.0, 0.0, 0.0]);
    place(&r, &mut s, "lever.sforge", [10.0, 20.0, 30.0]);
    // the centre of the base's top face is (50, 50, 5); the lever's own corner at its origin
    let v = run(
        &r,
        &mut s,
        "assembly.joint",
        json!({"kind": "ball",
               "a": {"occurrence": "base:1", "face": {"where": {"facing": "top"}}},
               "b": {"occurrence": "lever:1", "point": [0, 0, 0]}}),
    );
    assert_eq!(ok(&v)["dof"], 3, "{v}");
    let p = world_point(occ(ok(&v), "lever:1"), [0.0, 0.0, 0.0]);
    assert!(
        near(p[0], 50.0) && near(p[1], 50.0) && near(p[2], 5.0),
        "{p:?}"
    );
}

#[test]
fn a_fixed_joint_leaves_no_freedom_and_cannot_be_driven() {
    let (r, mut s, _) = project("fixed");
    new_assembly(&r, &mut s);
    place(&r, &mut s, "rail.sforge", [0.0, 0.0, 0.0]);
    place(&r, &mut s, "sleeve.sforge", [-6.0, 3.0, 20.0]);
    let v = run(
        &r,
        &mut s,
        "assembly.joint",
        json!({"kind": "fixed", "name": "Clamp",
               "a": {"occurrence": "rail:1", "face": cyl()},
               "b": {"occurrence": "sleeve:1", "face": cyl()},
               "also": [{"a": {"occurrence": "rail:1", "face": {"where": {"facing": "right"}}},
                         "b": {"occurrence": "sleeve:1", "face": {"where": {"facing": "right"}}}}]}),
    );
    assert_eq!(ok(&v)["report"]["ok"], true, "{v}");
    assert_eq!(ok(&v)["dof"], 0, "{v}");
    let o = occ(ok(&v), "sleeve:1");
    // held at the height it had, with its hole on the rail
    assert!(near(o["bbox"]["min"][0].as_f64().unwrap(), -10.0), "{o}");
    assert!(near(o["bbox"]["min"][2].as_f64().unwrap(), 20.0), "{o}");
    assert_eq!(joint_list(&r, &mut s)["joints"][0]["dof"], 0);
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Clamp", "value": 1}),
    );
    assert_eq!(code(&v), "not_drivable");
    // moving the rail by hand carries the sleeve with it: it cannot slide or turn
    ok(&run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "rail:1", "position": [0, 0, 100]}),
    ));
    let i = info(&r, &mut s);
    let o = occ(&i, "sleeve:1");
    // 100 up, and nowhere else: it is held, and it did not turn
    assert!(near(o["bbox"]["min"][2].as_f64().unwrap(), 120.0), "{o}");
    assert!(near(o["bbox"]["min"][0].as_f64().unwrap(), -10.0), "{o}");
    assert!(near(o["bbox"]["min"][1].as_f64().unwrap(), -10.0), "{o}");
    assert!(
        near(
            o["placement"]["rotation"]["angle_deg"].as_f64().unwrap(),
            0.0
        ),
        "{o}"
    );
}

#[test]
fn a_fixed_joint_that_leaves_something_free_is_refused_and_says_how_much() {
    let (r, mut s, _) = project("fixed-bad");
    new_assembly(&r, &mut s);
    place(&r, &mut s, "pin.sforge", [0.0, 0.0, 0.0]);
    place(&r, &mut s, "lever.sforge", [-3.0, 2.0, 10.0]);
    // two pairs of axes: the lever could still turn
    let v = run(
        &r,
        &mut s,
        "assembly.joint",
        json!({"kind": "fixed", "a": {"occurrence": 1, "face": cyl()}, "b": {"occurrence": 2, "face": cyl()},
               "also": [{"a": {"occurrence": 1, "face": cyl()}, "b": {"occurrence": 2, "face": cyl()}}]}),
    );
    assert_eq!(code(&v), "not_fixed");
    let m = message(&v);
    assert!(
        m.contains("lever:1") && m.contains("pin:1") && m.contains("1 way"),
        "{m}"
    );
    // one pair alone is not even tried
    let v = run(
        &r,
        &mut s,
        "assembly.joint",
        json!({"kind": "fixed", "a": {"occurrence": 1, "face": cyl()}, "b": {"occurrence": 2, "face": cyl()}}),
    );
    assert_eq!(code(&v), "invalid_input");
    assert_eq!(joint_list(&r, &mut s)["joints"], json!([]));
    assert_eq!(info(&r, &mut s)["constraints"], json!([]));
    // the lever did not move
    let (lo, _) = lever_box(&info(&r, &mut s));
    assert!(near(lo[0], -3.0) && near(lo[1], 2.0), "{lo:?}");
}

// ------------------------------------------------------------------ refusals

#[test]
fn joint_refusals_name_the_components_and_the_reason() {
    let (r, mut s, _) = project("refuse");
    new_assembly(&r, &mut s);
    place(&r, &mut s, "pin.sforge", [0.0, 0.0, 0.0]);
    place(&r, &mut s, "lever.sforge", [-3.0, 2.0, 10.0]);
    let joint = |s: &mut Session, args: Value| run(&r, s, "assembly.joint", args);
    // the same component on both sides
    let v = joint(
        &mut s,
        json!({"kind": "revolute", "a": {"occurrence": "pin:1", "face": cyl()}, "b": {"occurrence": "pin:1", "face": cyl()}}),
    );
    assert_eq!(code(&v), "invalid_input");
    assert!(message(&v).contains("pin:1"));
    // flat faces for a revolute joint
    let v = joint(
        &mut s,
        json!({"kind": "revolute", "a": {"occurrence": "pin:1", "face": {"where": {"facing": "top"}}},
               "b": {"occurrence": "lever:1", "face": cyl()}}),
    );
    assert_eq!(code(&v), "cannot_pair");
    let m = message(&v);
    assert!(
        m.contains("pin:1") && m.contains("lever:1") && m.contains("revolute"),
        "{m}"
    );
    // an unknown component
    let v = joint(
        &mut s,
        json!({"kind": "revolute", "a": {"occurrence": "ghost", "face": cyl()}, "b": {"occurrence": "lever:1", "face": cyl()}}),
    );
    assert_eq!(code(&v), "unknown_occurrence");
    // an offset where it has no meaning, limits that do not include the start, and an empty side
    let v = joint(
        &mut s,
        json!({"kind": "cylindrical", "offset": 2, "a": {"occurrence": "pin:1", "face": cyl()}, "b": {"occurrence": "lever:1", "face": cyl()}}),
    );
    assert_eq!(code(&v), "invalid_input");
    let v = joint(
        &mut s,
        json!({"kind": "revolute", "limits": {"min": 10, "max": 20}, "a": {"occurrence": "pin:1", "face": cyl()}, "b": {"occurrence": "lever:1", "face": cyl()}}),
    );
    assert_eq!(code(&v), "invalid_input");
    assert!(message(&v).contains("0"), "{}", message(&v));
    let v = joint(
        &mut s,
        json!({"kind": "revolute", "limits": {"min": 5, "max": -5}, "a": {"occurrence": "pin:1", "face": cyl()}, "b": {"occurrence": "lever:1", "face": cyl()}}),
    );
    assert_eq!(code(&v), "invalid_input");
    let v = joint(
        &mut s,
        json!({"kind": "revolute", "a": {"occurrence": "pin:1"}, "b": {"occurrence": "lever:1", "face": cyl()}}),
    );
    assert_eq!(code(&v), "invalid_input");
    // both grounded
    ok(&run(
        &r,
        &mut s,
        "assembly.ground",
        json!({"occurrence": "lever:1"}),
    ));
    let v = joint(
        &mut s,
        json!({"kind": "revolute", "a": {"occurrence": "pin:1", "face": cyl()}, "b": {"occurrence": "lever:1", "face": cyl()}}),
    );
    assert_eq!(code(&v), "invalid_input");
    assert!(message(&v).contains("grounded"), "{}", message(&v));
    // a name already used
    ok(&run(
        &r,
        &mut s,
        "assembly.ground",
        json!({"occurrence": "lever:1", "grounded": false}),
    ));
    ok(&joint(
        &mut s,
        json!({"kind": "revolute", "name": "Hinge", "a": {"occurrence": "pin:1", "face": cyl()}, "b": {"occurrence": "lever:1", "face": cyl()}}),
    ));
    let v = joint(
        &mut s,
        json!({"kind": "revolute", "name": "Hinge", "a": {"occurrence": "pin:1", "face": cyl()}, "b": {"occurrence": "lever:1", "face": cyl()}}),
    );
    assert_eq!(code(&v), "name_taken");
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": "far"}),
    );
    assert_eq!(v["ok"], false);
}

#[test]
fn a_joint_made_with_an_offset_puts_the_pieces_that_far_apart_along_the_axis() {
    let (r, mut s, _) = project("offset");
    // the pin's cylinder frame is at mid-height (z = 20), the hole's at the lever's middle
    // (2.5 above its underside): an offset of 0 puts the hole's middle at z = 20
    let v = hinge(&r, &mut s, json!({"offset": 0}));
    assert_eq!(ok(&v)["report"]["ok"], true, "{v}");
    let (lo, hi) = lever_box(ok(&v));
    assert!(near(lo[2], 17.5) && near(hi[2], 22.5), "{lo:?} {hi:?}");
}

#[test]
fn the_default_joint_names_count_up_per_kind() {
    let (r, mut s, _) = project("names");
    new_assembly(&r, &mut s);
    place(&r, &mut s, "pin.sforge", [0.0, 0.0, 0.0]);
    place(&r, &mut s, "lever.sforge", [-3.0, 2.0, 10.0]);
    place(&r, &mut s, "lever.sforge", [-3.0, 2.0, 30.0]);
    for (k, lever) in ["lever:1", "lever:2"].iter().enumerate() {
        let v = run(
            &r,
            &mut s,
            "assembly.joint",
            json!({"kind": "revolute", "a": {"occurrence": "pin:1", "face": cyl()},
                   "b": {"occurrence": lever, "face": cyl()}}),
        );
        assert_eq!(ok(&v)["name"], format!("Revolute:{}", k + 1), "{v}");
    }
    let l = joint_list(&r, &mut s);
    assert_eq!(l["joints"].as_array().unwrap().len(), 2);
}

#[test]
fn a_joint_between_two_free_components_counts_only_its_own_freedom() {
    let (r, mut s, _) = project("both-free");
    new_assembly(&r, &mut s);
    place(&r, &mut s, "base.sforge", [0.0, 0.0, 0.0]);
    place(&r, &mut s, "pin.sforge", [30.0, 30.0, 5.0]);
    place(&r, &mut s, "lever.sforge", [27.0, 35.0, 12.0]);
    let v = run(
        &r,
        &mut s,
        "assembly.joint",
        json!({"kind": "revolute", "name": "Free hinge",
               "a": {"occurrence": "pin:1", "face": cyl()},
               "b": {"occurrence": "lever:1", "face": cyl()}}),
    );
    // both are free (the base is the grounded one): twelve freedoms less five held
    // leaves seven, six of them the pair moving together; the joint's own is one
    assert_eq!(ok(&v)["dof"], 1, "{v}");
    assert_eq!(joint_list(&r, &mut s)["joints"][0]["dof"], 1);
    // driving moves the lever about the pin's axis, wherever the pin is
    ok(&run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Free hinge", "value": 90}),
    ));
    let i = info(&r, &mut s);
    // the pin is at (30, 30) and the lever's hole 5 along its own x from its corner:
    // its far end, 50 from the pin, is 50 along y after a quarter turn
    let tip = world_point(occ(&i, "lever:1"), [55.0, 5.0, 2.5]);
    assert!(near(tip[0], 30.0) && near(tip[1], 80.0), "{tip:?}");
    let hole = world_point(occ(&i, "lever:1"), [5.0, 5.0, 2.5]);
    assert!(near(hole[0], 30.0) && near(hole[1], 30.0), "{hole:?}");
}
