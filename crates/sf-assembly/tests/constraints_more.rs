#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The constraints of F13.8b (parallel, perpendicular, distance with and without a range,
//! symmetric, gear, rack), driving with a collision stop, the contact set and the list of
//! constraints that fight, driven as an agent drives them. Every expected number is worked out
//! here from the sizes of the parts.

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
    let dir = std::env::temp_dir().join(format!("sf-asmmore-{}-{name}", std::process::id()));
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

fn make_part(r: &CommandRegistry, s: &mut Session, file: &str, primitive: Value, more: &[Value]) {
    ok(&run(r, s, "part.new", json!({})));
    ok(&run(r, s, "feature.add_primitive", primitive));
    for m in more {
        ok(&run(r, s, "feature.add_primitive", m.clone()));
    }
    ok(&run(r, s, "document.save", json!({"path": file})));
}

fn parts(r: &CommandRegistry, s: &mut Session) {
    make_part(r, s, "plate", json!({"a": 20, "b": 20, "c": 10}), &[]);
    make_part(r, s, "block", json!({"a": 10, "b": 10, "c": 10}), &[]);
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
    make_part(
        r,
        s,
        "rail",
        json!({"kind": "cylinder", "a": 4, "b": 60}),
        &[json!({"a": 4, "b": 2, "c": 60, "origin": [3, -1, 0]})],
    );
    make_part(
        r,
        s,
        "sleeve",
        json!({"a": 20, "b": 20, "c": 10}),
        &[
            json!({"kind": "cylinder", "a": 4, "b": 30, "operation": "cut", "origin": [10, 10, -10]}),
        ],
    );
}

fn place(r: &CommandRegistry, s: &mut Session, file: &str, at: [f64; 3]) {
    ok(&run(
        r,
        s,
        "assembly.place",
        json!({"path": file, "position": at}),
    ));
}

fn face(occ: &str, facing: &str) -> Value {
    json!({"occurrence": occ, "face": {"where": {"facing": facing}}})
}

fn cyl(occ: &str) -> Value {
    json!({"occurrence": occ, "face": {"where": {"type": "cylinder"}}})
}

fn occ<'a>(v: &'a Value, name: &str) -> &'a Value {
    v["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == name)
        .unwrap_or_else(|| panic!("no {name} in {v}"))
}

fn bbox(v: &Value, name: &str) -> ([f64; 3], [f64; 3]) {
    let o = occ(v, name);
    (
        [0, 1, 2].map(|k| o["bbox"]["min"][k].as_f64().unwrap()),
        [0, 1, 2].map(|k| o["bbox"]["max"][k].as_f64().unwrap()),
    )
}

/// A point of the part in the world, by Rodrigues' formula from the reported placement.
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

/// Which way a lever points about +z, degrees: from its hole (5, 5) to its tip (55, 5).
fn lever_angle(v: &Value, name: &str) -> f64 {
    let o = occ(v, name);
    let c = world_point(o, [5.0, 5.0, 2.5]);
    let t = world_point(o, [55.0, 5.0, 2.5]);
    (t[1] - c[1]).atan2(t[0] - c[0]).to_degrees()
}

/// The difference of two angles in degrees, give or take whole turns.
fn turn_diff(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    if d > 180.0 { d - 360.0 } else { d }
}

fn info(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "assembly.info", json!({}))).clone()
}

fn plate_and_block(r: &CommandRegistry, s: &mut Session, at: [f64; 3]) {
    parts(r, s);
    ok(&run(r, s, "assembly.new", json!({})));
    place(r, s, "plate.sforge", [0.0, 0.0, 0.0]);
    place(r, s, "block.sforge", at);
}

// ------------------------------------------------------------------ parallel, perpendicular

#[test]
fn parallel_turns_the_tilted_block_level_and_leaves_four_ways_free() {
    let (r, mut s, _) = project("parallel");
    plate_and_block(&r, &mut s, [40.0, 0.0, 30.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "block:1", "position": [40, 0, 30], "rotate": {"axis": [1, 0, 0], "angle_deg": 25}}),
    ));
    let v = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "parallel", "a": face("plate:1", "top"), "b": face("block:1", "top")}),
    );
    let v = ok(&v);
    assert_eq!(v["report"]["ok"], true, "{v}");
    // parallel holds two turns: six less two
    assert_eq!(v["report"]["dof"], 4, "{v}");
    // level again: the box of a 10 cube that is not tilted is 10 high
    let (lo, hi) = bbox(v, "block:1");
    assert!(near(hi[2] - lo[2], 10.0), "{lo:?} {hi:?}");
    assert_eq!(info(&r, &mut s)["constraints"][0]["kind"], "parallel");
}

#[test]
fn perpendicular_stands_a_side_square_to_the_plate_top() {
    let (r, mut s, _) = project("perp");
    plate_and_block(&r, &mut s, [40.0, 0.0, 30.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "block:1", "position": [40, 0, 30], "rotate": {"axis": [1, 0, 0], "angle_deg": 20}}),
    ));
    let v = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "perpendicular", "a": face("plate:1", "top"), "b": face("block:1", "right")}),
    );
    let v = ok(&v);
    assert_eq!(v["report"]["ok"], true, "{v}");
    // one direction held square: five ways left
    assert_eq!(v["report"]["dof"], 5, "{v}");
}

// ------------------------------------------------------------------ distance

#[test]
fn a_distance_holds_the_faces_apart_and_a_range_takes_the_nearest_end() {
    let (r, mut s, _) = project("distance");
    plate_and_block(&r, &mut s, [40.0, 0.0, 90.0]);
    // the plate's top (z = 10) and the block's bottom, 25 apart along the plate's normal
    let v = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "distance", "offset": 25, "a": face("plate:1", "top"), "b": face("block:1", "bottom")}),
    );
    let (lo, _) = bbox(ok(&v), "block:1");
    assert!(near(lo[2], 35.0), "{lo:?}");
    // a range: from 90 the block comes down to the most, 20 above the top
    ok(&run(
        &r,
        &mut s,
        "assembly.remove_constraint",
        json!({"constraint": "Distance:1"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "block:1", "position": [40, 0, 90]}),
    ));
    let v = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "distance", "least": 5, "most": 20, "a": face("plate:1", "top"), "b": face("block:1", "bottom")}),
    );
    let v = ok(&v);
    assert_eq!(v["report"]["ok"], true, "{v}");
    let (lo, _) = bbox(v, "block:1");
    assert!(near(lo[2], 30.0), "{lo:?}");
    let i = info(&r, &mut s);
    assert_eq!(i["constraints"][0]["least"], 5.0);
    assert_eq!(i["constraints"][0]["most"], 20.0);
    // inside the range it stays where it is
    ok(&run(
        &r,
        &mut s,
        "assembly.move",
        json!({"occurrence": "block:1", "position": [40, 0, 22]}),
    ));
    let (lo, _) = bbox(&info(&r, &mut s), "block:1");
    assert!(near(lo[2], 22.0), "{lo:?}");
    // a range the wrong way round is refused, and so is a range on a mate
    let bad = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "distance", "least": 9, "most": 2, "a": face("plate:1", "top"), "b": face("block:1", "bottom")}),
    );
    assert_eq!(code(&bad), "invalid_input");
    let bad = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "mate", "least": 1, "a": face("plate:1", "top"), "b": face("block:1", "bottom")}),
    );
    assert_eq!(code(&bad), "invalid_input");
}

// ------------------------------------------------------------------ symmetric

#[test]
fn symmetric_puts_the_second_block_where_the_first_is_mirrored_in_the_plate_side() {
    let (r, mut s, _) = project("symmetric");
    plate_and_block(&r, &mut s, [30.0, 0.0, 0.0]);
    ok(&run(
        &r,
        &mut s,
        "assembly.ground",
        json!({"occurrence": "block:1"}),
    ));
    place(&r, &mut s, "block.sforge", [-25.0, 3.0, 2.0]);
    // block:1 spans x 30..40; its right face (x = 40) mirrored in the plate's right face
    // (x = 20) is the plane x = 0 facing -x: block:2's left face goes there, so it spans 0..10
    let v = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "symmetric", "a": face("block:1", "right"), "b": face("block:2", "left"),
               "mid": face("plate:1", "right")}),
    );
    let v = ok(&v);
    assert_eq!(v["report"]["ok"], true, "{v}");
    let (lo, hi) = bbox(v, "block:2");
    assert!(near(lo[0], 0.0) && near(hi[0], 10.0), "{lo:?} {hi:?}");
    // without a plane, or with a round face for one, it is refused
    let bad = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "symmetric", "a": face("block:1", "right"), "b": face("block:2", "left")}),
    );
    assert_eq!(code(&bad), "invalid_input");
    assert_eq!(
        info(&r, &mut s)["constraints"][0]["mid"]["occurrence"],
        json!(1)
    );
}

// ------------------------------------------------------------------ gear and rack

/// Two pins (grounded) 80 apart, a lever turning on each, and a gear between the levers.
fn gears(r: &CommandRegistry, s: &mut Session, ratio: f64, flip: bool) -> Value {
    parts(r, s);
    ok(&run(r, s, "assembly.new", json!({})));
    place(r, s, "pin.sforge", [0.0, 0.0, 0.0]);
    place(r, s, "pin.sforge", [80.0, 0.0, 0.0]);
    ok(&run(
        r,
        s,
        "assembly.ground",
        json!({"occurrence": "pin:2"}),
    ));
    place(r, s, "lever.sforge", [-5.0, -5.0, 10.0]);
    place(r, s, "lever.sforge", [75.0, -5.0, 25.0]);
    for (name, pin, lever) in [
        ("Hinge", "pin:1", "lever:1"),
        ("Hinge2", "pin:2", "lever:2"),
    ] {
        ok(&run(
            r,
            s,
            "assembly.joint",
            json!({"kind": "revolute", "name": name, "a": cyl(pin), "b": cyl(lever)}),
        ));
    }
    run(
        r,
        s,
        "assembly.constrain",
        json!({"kind": "gear", "offset": ratio, "flip": flip, "a": cyl("lever:1"), "b": cyl("lever:2")}),
    )
}

#[test]
fn a_gear_of_ratio_two_turns_the_second_lever_twice_as_far() {
    let (r, mut s, _) = project("gear");
    let v = gears(&r, &mut s, 2.0, false);
    assert_eq!(ok(&v)["report"]["ok"], true, "{v}");
    // two levers that each turn, tied by one gear: one way left
    assert_eq!(ok(&v)["report"]["dof"], 1, "{v}");
    let (a0, b0) = (
        lever_angle(ok(&v), "lever:1"),
        lever_angle(ok(&v), "lever:2"),
    );
    for input in [30.0_f64, 75.0, -40.0] {
        let v = run(
            &r,
            &mut s,
            "assembly.drive_joint",
            json!({"joint": "Hinge", "value": input}),
        );
        let v = ok(&v);
        assert_eq!(v["report"]["ok"], true, "{v}");
        let ta = turn_diff(lever_angle(v, "lever:1"), a0);
        let tb = turn_diff(lever_angle(v, "lever:2"), b0);
        // the input turned as far as asked (about its own axis, whichever way that points)
        assert!(near(ta.abs(), input.abs()), "{input}: {ta}");
        // driven angle = ratio x input angle, the same way round
        assert!(near(tb, turn_diff(2.0 * ta, 0.0)), "{input}: {ta} {tb}");
    }
}

#[test]
fn a_reversed_gear_of_one_half_counts_whole_turns_of_the_input() {
    let (r, mut s, _) = project("gear-turns");
    let v = gears(&r, &mut s, 0.5, true);
    let (a0, b0) = (
        lever_angle(ok(&v), "lever:1"),
        lever_angle(ok(&v), "lever:2"),
    );
    // one and a quarter turns of the input in one go: the second goes 225 degrees the other way
    let v = run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": 450}),
    );
    let v = ok(&v);
    assert_eq!(v["report"]["ok"], true, "{v}");
    let ta = turn_diff(lever_angle(v, "lever:1"), a0);
    let tb = turn_diff(lever_angle(v, "lever:2"), b0);
    assert!(near(ta.abs(), 90.0), "{ta}");
    let sign = ta.signum();
    assert!(near(tb, turn_diff(-sign * 225.0, 0.0)), "{ta} {tb}");
    // the count is kept in the file: 450 and 225 degrees
    let i = info(&r, &mut s);
    let m = &i["constraints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "gear")
        .unwrap()["motion"];
    assert!(
        near(m["a"]["turn_deg"].as_f64().unwrap().abs(), 450.0),
        "{m}"
    );
    assert!(
        near(m["b"]["turn_deg"].as_f64().unwrap().abs(), 225.0),
        "{m}"
    );
    // a ratio of zero is refused
    let bad = run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "gear", "offset": 0, "a": cyl("lever:1"), "b": cyl("lever:2")}),
    );
    assert_eq!(code(&bad), "invalid_input");
}

/// A lever turning on a grounded pin and a sleeve sliding on a grounded rail, tied by a rack.
fn rack(r: &CommandRegistry, s: &mut Session, flip: bool) -> Value {
    parts(r, s);
    ok(&run(r, s, "assembly.new", json!({})));
    place(r, s, "pin.sforge", [0.0, 0.0, 0.0]);
    place(r, s, "rail.sforge", [100.0, 0.0, 0.0]);
    ok(&run(
        r,
        s,
        "assembly.ground",
        json!({"occurrence": "rail:1"}),
    ));
    place(r, s, "lever.sforge", [-5.0, -5.0, 10.0]);
    place(r, s, "sleeve.sforge", [90.0, -10.0, 20.0]);
    ok(&run(
        r,
        s,
        "assembly.joint",
        json!({"kind": "revolute", "name": "Hinge", "a": cyl("pin:1"), "b": cyl("lever:1")}),
    ));
    ok(&run(
        r,
        s,
        "assembly.joint",
        json!({"kind": "slider", "name": "Slide", "a": cyl("rail:1"), "b": cyl("sleeve:1"),
               "also": [{"a": face("rail:1", "right"), "b": face("sleeve:1", "right")}]}),
    ));
    // 40 mm of slide per turn, along the sleeve's upright edge at its corner
    run(
        r,
        s,
        "assembly.constrain",
        json!({"kind": "rack", "offset": 40, "flip": flip, "a": cyl("lever:1"),
               "b": {"occurrence": "sleeve:1", "edge": {"near": [0, 0, 5]}}}),
    )
}

fn sleeve_bottom(v: &Value) -> f64 {
    bbox(v, "sleeve:1").0[2]
}

#[test]
fn a_rack_slides_forty_millimetres_per_turn_and_flip_reverses_it() {
    let mut moved = Vec::new();
    for flip in [false, true] {
        let (r, mut s, _) = project(if flip { "rack-flip" } else { "rack" });
        let v = rack(&r, &mut s, flip);
        assert_eq!(ok(&v)["report"]["ok"], true, "{v}");
        let z0 = sleeve_bottom(ok(&v));
        let v = run(
            &r,
            &mut s,
            "assembly.drive_joint",
            json!({"joint": "Hinge", "value": 90}),
        );
        let v = ok(&v);
        assert_eq!(v["report"]["ok"], true, "{v}");
        // a quarter turn: a quarter of 40
        let dz = sleeve_bottom(v) - z0;
        assert!(near(dz.abs(), 10.0), "{flip}: {dz}");
        moved.push(dz);
    }
    assert!(near(moved[0], -moved[1]), "{moved:?}");
}

// ------------------------------------------------------------------ driving and collisions

/// The plate and a block 20 to its right, held there by a distance between their facing sides.
fn apart(r: &CommandRegistry, s: &mut Session) {
    plate_and_block(r, s, [40.0, 0.0, 0.0]);
    ok(&run(
        r,
        s,
        "assembly.constrain",
        json!({"kind": "distance", "offset": 20, "name": "Gap",
               "a": face("plate:1", "right"), "b": face("block:1", "left")}),
    ));
}

#[test]
fn driving_a_distance_steps_the_block_and_stops_at_the_first_collision() {
    let (r, mut s, _) = project("drive");
    apart(&r, &mut s);
    // 20 down to -10 in 30 steps of 1: the faces touch at 0 (no volume) and overlap at -1
    let v = run(
        &r,
        &mut s,
        "assembly.drive",
        json!({"constraint": "Gap", "to": -10, "steps": 30, "collision": true}),
    );
    let v = ok(&v);
    assert!(near(v["reached"].as_f64().unwrap(), 0.0), "{v}");
    assert!(near(v["stopped"]["value"].as_f64().unwrap(), -1.0), "{v}");
    assert_eq!(
        (
            v["stopped"]["a"].as_str().unwrap(),
            v["stopped"]["b"].as_str().unwrap()
        ),
        ("plate:1", "block:1")
    );
    // the overlap at -1 is 1 x 10 x 10
    assert!(near(v["stopped"]["volume"].as_f64().unwrap(), 100.0), "{v}");
    // twenty frames were stepped (20 .. 1, then 0), the block where each says
    let frames = v["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 20, "{v}");
    let x = frames[4]["components"][0]["placement"]["position"][0]
        .as_f64()
        .unwrap();
    assert!(near(x, 20.0 + 15.0), "{x}");
    // the block stays touching; the constraint now says 0
    let (lo, _) = bbox(v, "block:1");
    assert!(near(lo[0], 20.0), "{lo:?}");
    let i = info(&r, &mut s);
    assert_eq!(i["constraints"][0]["offset"], "0");
    // without the check it goes all the way: 5 into the plate is a 5 x 10 x 10 overlap
    let v = run(
        &r,
        &mut s,
        "assembly.drive",
        json!({"constraint": "Gap", "to": -5, "steps": 5}),
    );
    assert!(ok(&v)["stopped"].is_null());
    let i = run(&r, &mut s, "assembly.interference", json!({}));
    assert!(
        near(ok(&i)["overlaps"][0]["volume"].as_f64().unwrap(), 500.0),
        "{i}"
    );
    // undo brings the 0 back
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(info(&r, &mut s)["constraints"][0]["offset"], "0");
}

#[test]
fn the_contact_set_decides_what_is_checked() {
    let (r, mut s, _) = project("contact");
    apart(&r, &mut s);
    let v = run(
        &r,
        &mut s,
        "assembly.drive",
        json!({"constraint": "Gap", "to": -5, "steps": 5, "collision": true, "contact_set": true}),
    );
    assert_eq!(code(&v), "contact_set_empty");
    // only the block in the set: still nothing to check against
    ok(&run(
        &r,
        &mut s,
        "assembly.contact_set",
        json!({"components": ["block:1"]}),
    ));
    let v = run(
        &r,
        &mut s,
        "assembly.drive",
        json!({"constraint": "Gap", "to": -5, "steps": 5, "collision": true, "contact_set": true}),
    );
    assert_eq!(code(&v), "contact_set_empty");
    // both: it stops at -1 (the steps are 4 apart: 16, 12 ... 0, -4)
    let v = run(
        &r,
        &mut s,
        "assembly.contact_set",
        json!({"components": ["plate:1"]}),
    );
    assert_eq!(ok(&v)["contact_set"], json!(["plate:1", "block:1"]));
    assert_eq!(occ(ok(&v), "plate:1")["contact_set"], true);
    let v = run(
        &r,
        &mut s,
        "assembly.drive",
        json!({"constraint": "Gap", "to": -4, "steps": 6, "collision": true, "contact_set": true}),
    );
    let v = ok(&v);
    assert!(near(v["reached"].as_f64().unwrap(), 0.0), "{v}");
    assert!(near(v["stopped"]["volume"].as_f64().unwrap(), 400.0), "{v}");
}

#[test]
fn a_parameter_is_driven_and_the_offset_keeps_its_expression() {
    let (r, mut s, _) = project("param");
    plate_and_block(&r, &mut s, [40.0, 0.0, 0.0]);
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "gap", "expression": 20}),
    ));
    ok(&run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "distance", "offset": "gap", "name": "Gap",
               "a": face("plate:1", "right"), "b": face("block:1", "left")}),
    ));
    let v = run(
        &r,
        &mut s,
        "assembly.drive",
        json!({"parameter": "gap", "to": 8, "steps": 3}),
    );
    let v = ok(&v);
    let (lo, _) = bbox(v, "block:1");
    assert!(near(lo[0], 28.0), "{lo:?}");
    let i = info(&r, &mut s);
    assert_eq!(i["constraints"][0]["offset"], "gap");
    let unknown = run(
        &r,
        &mut s,
        "assembly.drive",
        json!({"parameter": "nope", "to": 8}),
    );
    assert_eq!(code(&unknown), "unknown_parameter");
}

#[test]
fn a_joint_is_driven_in_steps_and_its_limits_are_kept() {
    let (r, mut s, _) = project("drive-joint");
    let v = gears(&r, &mut s, 1.0, false);
    let a0 = lever_angle(ok(&v), "lever:1");
    ok(&run(
        &r,
        &mut s,
        "assembly.set_joint",
        json!({"joint": "Hinge", "limits": {"min": -90, "max": 90}}),
    ));
    let v = run(
        &r,
        &mut s,
        "assembly.drive",
        json!({"joint": "Hinge", "to": 60, "steps": 4}),
    );
    let v = ok(&v);
    assert_eq!(v["frames"].as_array().unwrap().len(), 4);
    assert!(near(turn_diff(lever_angle(v, "lever:1"), a0).abs(), 60.0));
    let bad = run(
        &r,
        &mut s,
        "assembly.drive",
        json!({"joint": "Hinge", "to": 120}),
    );
    assert_eq!(code(&bad), "outside_limits");
    let bad = run(&r, &mut s, "assembly.drive", json!({"to": 1}));
    assert_eq!(code(&bad), "invalid_input");
}

// ------------------------------------------------------------------ fighting constraints

#[test]
fn the_constraints_that_fight_are_named_and_the_others_are_not() {
    let (r, mut s, _) = project("conflicts");
    plate_and_block(&r, &mut s, [0.0, 0.0, 30.0]);
    let v = run(&r, &mut s, "assembly.conflicts", json!({}));
    assert_eq!(ok(&v)["ok"], true);
    for (name, offset) in [("Low", 0), ("High", 5)] {
        run(
            &r,
            &mut s,
            "assembly.constrain",
            json!({"kind": "mate", "name": name, "offset": offset,
                   "a": face("plate:1", "top"), "b": face("block:1", "bottom")}),
        );
    }
    run(
        &r,
        &mut s,
        "assembly.constrain",
        json!({"kind": "flush", "name": "Side",
               "a": face("plate:1", "left"), "b": face("block:1", "left")}),
    );
    let v = run(&r, &mut s, "assembly.conflicts", json!({}));
    let v = ok(&v);
    assert_eq!(v["ok"], false, "{v}");
    let mut fix: Vec<String> = v["remove_one_of"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_owned())
        .collect();
    fix.sort();
    assert_eq!(fix, ["High", "Low"], "{v}");
    assert_eq!(v["tried"].as_array().unwrap().len(), 3, "{v}");
}

// ------------------------------------------------------------------ files

#[test]
fn the_new_kinds_are_saved_and_read_back_and_build_the_same() {
    let (r, mut s, _) = project("save");
    ok(&gears(&r, &mut s, 2.0, false));
    ok(&run(
        &r,
        &mut s,
        "assembly.drive_joint",
        json!({"joint": "Hinge", "value": 40}),
    ));
    let before = info(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": "gears.sforge"}),
    ));
    let doc = before["doc"].as_str().unwrap().to_owned();
    ok(&run(&r, &mut s, "document.close", json!({"doc": doc})));
    ok(&run(
        &r,
        &mut s,
        "document.open",
        json!({"path": "gears.sforge"}),
    ));
    let after = info(&r, &mut s);
    for name in ["lever:1", "lever:2"] {
        assert!(
            near(lever_angle(&before, name), lever_angle(&after, name)),
            "{name}"
        );
    }
    let g = |v: &Value| {
        v["constraints"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["kind"] == "gear")
            .unwrap()["motion"]
            .clone()
    };
    assert_eq!(g(&before), g(&after));
    // and the same once more: the answer does not wander
    assert_eq!(info(&r, &mut s)["occurrences"], after["occurrences"]);
}
