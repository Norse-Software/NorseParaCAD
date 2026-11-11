#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Plastic-part features: boss, rest, snap hook, lip and groove, vent. Volumes are worked out here
//! from the formulas (frusta, the gusset section integrated, the beam and hook, the area between
//! two loops, the slot areas), not read from the program.

mod common;

use std::f64::consts::PI;
use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn near(a: f64, b: f64) -> bool {
    common::near(a, b)
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * a.abs().max(b.abs()).max(1.0)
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

fn bodies(r: &CommandRegistry, s: &mut Session) -> Vec<Value> {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .clone()
}

fn total(r: &CommandRegistry, s: &mut Session) -> f64 {
    bodies(r, s)
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum()
}

fn first_error(r: &CommandRegistry, s: &mut Session) -> String {
    ok(&run(r, s, "part.rebuild", json!({})))["errors"][0]["message"]
        .as_str()
        .unwrap_or("")
        .to_owned()
}

/// A floor 80 x 60 x 4 under the XY plane (its top at z = 0).
fn floor(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 80, "b": 60, "c": 4, "origin": [-40, -30, -4]}),
    ));
}

/// A floor 4 x 4 x 4 under the XY plane, small enough for a feature on it to set the box.
fn small_floor(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 4, "b": 4, "c": 4, "origin": [-2, -2, -4]}),
    ));
}

const FLOOR: f64 = 80.0 * 60.0 * 4.0;

/// A sketch on XY with points at these places.
fn marks(r: &CommandRegistry, s: &mut Session, at: &[[f64; 2]]) -> i64 {
    let sk = ok(&run(r, s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    for p in at {
        ok(&run(
            r,
            s,
            "sketch.add_point",
            json!({"sketch": sk, "at": p}),
        ));
    }
    sk
}

fn frustum(h: f64, r1: f64, r2: f64) -> f64 {
    PI * h / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2)
}

fn add(r: &CommandRegistry, s: &mut Session, args: Value) -> Value {
    let v = run(r, s, "feature.add_plastic", args);
    ok(&v);
    assert_eq!(v["result"]["built"], json!(true), "{v}");
    v
}

// ------------------------------------------------------------------ boss

#[test]
fn a_boss_is_a_tube_of_the_wall_times_the_height() {
    let (r, mut s) = setup();
    floor(&r, &mut s);
    let sk = marks(&r, &mut s, &[[0.0, 0.0]]);
    add(
        &r,
        &mut s,
        json!({"kind": "boss", "sketch_id": sk, "outer_diameter": 10, "hole_diameter": 4, "height": 12}),
    );
    assert!(near(total(&r, &mut s), FLOOR + PI * (25.0 - 4.0) * 12.0));
    assert_eq!(bodies(&r, &mut s).len(), 1, "joined to the floor");
    let rep = ok(&run(&r, &mut s, "plastic.report", json!({}))).clone();
    assert!(near(rep["features"][0]["wall"].as_f64().unwrap(), 3.0));
    assert!(near(
        rep["features"][0]["volume"].as_f64().unwrap(),
        PI * 21.0 * 12.0
    ));
}

#[test]
fn draft_leans_the_wall_and_the_hole_in_going_up() {
    let (r, mut s) = setup();
    floor(&r, &mut s);
    let sk = marks(&r, &mut s, &[[0.0, 0.0]]);
    add(
        &r,
        &mut s,
        json!({"kind": "boss", "sketch_id": sk, "outer_diameter": 10, "hole_diameter": 4, "height": 12, "draft": 2}),
    );
    let t = 2f64.to_radians().tan();
    let outer = frustum(12.0, 5.0, 5.0 - 12.0 * t);
    let hole = frustum(12.0, 2.0, 2.0 - 12.0 * t);
    assert!(
        near(total(&r, &mut s), FLOOR + outer - hole),
        "{} vs {}",
        total(&r, &mut s),
        FLOOR + outer - hole
    );
    // the top is narrower than the foot
    let b = bodies(&r, &mut s).remove(0);
    assert!(b["bbox"]["max"][2].as_f64().unwrap() > 11.99);
}

/// What one gusset adds outside a boss wall of radius `rr`: the slab `t` thick across the wall's
/// curve, the triangle of reach `l` and height `h`, and the strip between the flat and the curve.
fn gusset_volume(rr: f64, t: f64, h: f64, l: f64) -> f64 {
    let n = 20000;
    let dy = t / f64::from(n);
    (0..n)
        .map(|i| {
            let y = -t / 2.0 + (f64::from(i) + 0.5) * dy;
            (0.5 * l * h + h * (rr - (rr * rr - y * y).sqrt())) * dy
        })
        .sum()
}

#[test]
fn gussets_add_a_triangle_each_outside_the_wall() {
    let (r, mut s) = setup();
    floor(&r, &mut s);
    let sk = marks(&r, &mut s, &[[0.0, 0.0]]);
    add(
        &r,
        &mut s,
        json!({"kind": "boss", "sketch_id": sk, "outer_diameter": 10, "hole_diameter": 4, "height": 12,
               "gussets": 3, "gusset_thickness": 1.5, "gusset_height": 8, "gusset_length": 6}),
    );
    let want = FLOOR + PI * 21.0 * 12.0 + 3.0 * gusset_volume(5.0, 1.5, 8.0, 6.0);
    assert!(
        close(total(&r, &mut s), want, 1e-6),
        "{} vs {want}",
        total(&r, &mut s)
    );
    // a gusset taller than the boss is refused
    let v = run(
        &r,
        &mut s,
        "feature.add_plastic",
        json!({"kind": "boss", "sketch_id": sk, "gussets": 2, "gusset_height": 20}),
    );
    ok(&v);
    assert!(first_error(&r, &mut s).contains("taller than the boss"));
}

#[test]
fn a_deep_hole_goes_on_into_the_floor_and_several_marks_make_several_bosses() {
    let (r, mut s) = setup();
    floor(&r, &mut s);
    let sk = marks(&r, &mut s, &[[-20.0, 0.0], [20.0, 0.0]]);
    add(
        &r,
        &mut s,
        json!({"kind": "boss", "sketch_id": sk, "outer_diameter": 10, "hole_diameter": 4, "height": 12, "hole_depth": 15}),
    );
    // each boss is a tube 12 high, and the hole bores 3 into the floor
    let want = FLOOR + 2.0 * (PI * 21.0 * 12.0 - PI * 4.0 * 3.0);
    assert!(
        close(total(&r, &mut s), want, 1e-6),
        "{} vs {want}",
        total(&r, &mut s)
    );
}

#[test]
fn a_boss_can_grow_against_the_normal() {
    let (r, mut s) = setup();
    // a floor over the plane (z 0..4): the sketch normal points into it, so flip grows down
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 80, "b": 60, "c": 4, "origin": [-40, -30, 0]}),
    ));
    let sk = marks(&r, &mut s, &[[0.0, 0.0]]);
    add(
        &r,
        &mut s,
        json!({"kind": "boss", "sketch_id": sk, "outer_diameter": 10, "hole_diameter": 0, "height": 7, "flip": true}),
    );
    assert!(near(total(&r, &mut s), FLOOR + PI * 25.0 * 7.0));
    let b = bodies(&r, &mut s).remove(0);
    assert!(
        (b["bbox"]["min"][2].as_f64().unwrap() + 7.0).abs() < 1e-5,
        "{b}"
    );
}

#[test]
fn boss_mistakes_are_said_in_plain_english() {
    let (r, mut s) = setup();
    floor(&r, &mut s);
    let sk = marks(&r, &mut s, &[[0.0, 0.0]]);
    let v = run(&r, &mut s, "feature.add_plastic", json!({"kind": "boss"}));
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Say where the feature goes"),
        "{v}"
    );
    let v = run(
        &r,
        &mut s,
        "feature.add_plastic",
        json!({"kind": "lip", "sketch_id": sk}),
    );
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("follows a face"),
        "{v}"
    );
    ok(&run(
        &r,
        &mut s,
        "feature.add_plastic",
        json!({"kind": "boss", "sketch_id": sk, "outer_diameter": 4, "hole_diameter": 5}),
    ));
    assert!(first_error(&r, &mut s).contains("must be smaller than the boss"));
    let (r, mut s) = setup();
    floor(&r, &mut s);
    let sk = marks(&r, &mut s, &[[0.0, 0.0]]);
    ok(&run(
        &r,
        &mut s,
        "feature.add_plastic",
        json!({"kind": "boss", "sketch_id": sk, "outer_diameter": 10, "hole_diameter": 4, "height": 40, "draft": 8}),
    ));
    assert!(first_error(&r, &mut s).contains("closes up"));
    let (r, mut s) = setup();
    floor(&r, &mut s);
    let empty = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "feature.add_plastic",
        json!({"kind": "boss", "sketch_id": empty}),
    ));
    assert!(first_error(&r, &mut s).contains("mark the places"));
}

// ------------------------------------------------------------------ rest

#[test]
fn rests_are_cylinders_and_pyramids_with_their_draft() {
    let (r, mut s) = setup();
    floor(&r, &mut s);
    let sk = marks(&r, &mut s, &[[0.0, 0.0]]);
    add(
        &r,
        &mut s,
        json!({"kind": "rest", "sketch_id": sk, "size": 6, "height": 2}),
    );
    assert!(near(total(&r, &mut s), FLOOR + PI * 9.0 * 2.0));

    let (r, mut s) = setup();
    floor(&r, &mut s);
    let sk = marks(&r, &mut s, &[[0.0, 0.0]]);
    add(
        &r,
        &mut s,
        json!({"kind": "rest", "sketch_id": sk, "shape": "square", "size": 6, "height": 2, "draft": 3}),
    );
    let s2 = 6.0 - 2.0 * 2.0 * 3f64.to_radians().tan();
    let want = 2.0 / 3.0 * (36.0 + (36.0_f64 * s2 * s2).sqrt() + s2 * s2);
    assert!(
        near(total(&r, &mut s), FLOOR + want),
        "{} vs {}",
        total(&r, &mut s),
        FLOOR + want
    );

    let (r, mut s) = setup();
    floor(&r, &mut s);
    let sk = marks(&r, &mut s, &[[0.0, 0.0]]);
    add(
        &r,
        &mut s,
        json!({"kind": "rest", "sketch_id": sk, "size": 8, "height": 3, "draft": 2}),
    );
    let want = frustum(3.0, 4.0, 4.0 - 3.0 * 2f64.to_radians().tan());
    assert!(near(total(&r, &mut s), FLOOR + want));
}

// ------------------------------------------------------------------ snap hook

#[test]
fn a_snap_hook_is_a_beam_and_a_triangle_across_its_width() {
    let (r, mut s) = setup();
    small_floor(&r, &mut s);
    let sk = marks(&r, &mut s, &[[0.0, 0.0]]);
    add(
        &r,
        &mut s,
        json!({"kind": "snap_hook", "sketch_id": sk, "length": 12, "thickness": 1.5, "width": 6, "hook_height": 1, "hook_angle": 30}),
    );
    let want = 6.0 * (1.5 * 12.0 + 0.5 * 1.0 / 30f64.to_radians().tan());
    assert!(
        near(total(&r, &mut s), 4.0 * 4.0 * 4.0 + want),
        "{} vs {}",
        total(&r, &mut s),
        64.0 + want
    );
    let rep = ok(&run(&r, &mut s, "plastic.report", json!({}))).clone();
    // 1.5 * t * y / L^2 = 1.5 * 1.5 * 1 / 144, in percent
    assert!(near(
        rep["features"][0]["strain_percent"].as_f64().unwrap(),
        150.0 * 1.5 / 144.0
    ));
    assert!(near(
        rep["features"][0]["ramp_length"].as_f64().unwrap(),
        1.0 / 30f64.to_radians().tan()
    ));
    // the hook stands out of the beam by its height: the box is 1.5 + 1 deep, 6 wide, 12 high
    let b = bodies(&r, &mut s).remove(0);
    assert!(near(b["bbox"]["max"][0].as_f64().unwrap(), 2.5), "{b}");
    assert!(near(b["bbox"]["max"][1].as_f64().unwrap(), 3.0), "{b}");
    assert!(near(b["bbox"]["max"][2].as_f64().unwrap(), 12.0), "{b}");
}

#[test]
fn a_snap_hook_turns_with_the_angle_and_a_ramp_that_is_too_long_is_refused() {
    let (r, mut s) = setup();
    small_floor(&r, &mut s);
    let sk = marks(&r, &mut s, &[[0.0, 0.0]]);
    add(
        &r,
        &mut s,
        json!({"kind": "snap_hook", "sketch_id": sk, "angle": 90, "length": 12, "thickness": 1.5, "width": 6, "hook_height": 1}),
    );
    let b = bodies(&r, &mut s).remove(0);
    // turned a quarter: the hook now stands out along +y and is 6 wide along x
    assert!(near(b["bbox"]["max"][1].as_f64().unwrap(), 2.5), "{b}");
    assert!(near(b["bbox"]["max"][0].as_f64().unwrap(), 3.0), "{b}");
    let (r, mut s) = setup();
    floor(&r, &mut s);
    let sk = marks(&r, &mut s, &[[0.0, 0.0]]);
    ok(&run(
        &r,
        &mut s,
        "feature.add_plastic",
        json!({"kind": "snap_hook", "sketch_id": sk, "hook_height": 2, "hook_angle": 5}),
    ));
    assert!(first_error(&r, &mut s).contains("lead-in ramp"));
}

// ------------------------------------------------------------------ lip and groove

fn housing(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 60, "b": 40, "c": 10}),
    ));
}

fn ring(a: f64, b: f64, outer_in: f64, inner_in: f64) -> f64 {
    (a - 2.0 * outer_in) * (b - 2.0 * outer_in) - (a - 2.0 * inner_in) * (b - 2.0 * inner_in)
}

#[test]
fn a_lip_follows_the_loop_of_the_face_inset_from_its_edge() {
    let (r, mut s) = setup();
    housing(&r, &mut s);
    add(
        &r,
        &mut s,
        json!({"kind": "lip", "face": {"near": [30, 20, 10]}, "inset": 1, "width": 1.2, "height": 1}),
    );
    let want = 60.0 * 40.0 * 10.0 + ring(60.0, 40.0, 1.0, 2.2) * 1.0;
    assert!(
        near(total(&r, &mut s), want),
        "{} vs {want}",
        total(&r, &mut s)
    );
    let b = bodies(&r, &mut s).remove(0);
    assert!(near(b["bbox"]["max"][2].as_f64().unwrap(), 11.0));
    let rep = ok(&run(&r, &mut s, "plastic.report", json!({}))).clone();
    // the centre line of the lip: 2 * (60 + 40 - 4 * 1.6)
    assert!(near(
        rep["features"][0]["length"].as_f64().unwrap(),
        2.0 * (60.0 + 40.0) - 8.0 * 1.6
    ));
}

#[test]
fn the_groove_is_wider_by_twice_the_clearance_and_deeper_by_it() {
    let (r, mut s) = setup();
    housing(&r, &mut s);
    add(
        &r,
        &mut s,
        json!({"kind": "groove", "face": {"near": [30, 20, 10]}, "inset": 1, "width": 1.2, "height": 1, "clearance": 0.1}),
    );
    // from 0.9 to 2.3 in from the edge, 1.1 deep
    let want = 60.0 * 40.0 * 10.0 - ring(60.0, 40.0, 0.9, 2.3) * 1.1;
    assert!(
        near(total(&r, &mut s), want),
        "{} vs {want}",
        total(&r, &mut s)
    );
}

#[test]
fn a_lip_that_does_not_fit_in_the_face_is_refused() {
    let (r, mut s) = setup();
    housing(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_plastic",
        json!({"kind": "lip", "face": {"near": [30, 20, 10]}, "inset": 1, "width": 30}),
    ));
    let e = first_error(&r, &mut s);
    assert!(e.contains("does not fit"), "{e}");
    let (r, mut s) = setup();
    housing(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_plastic",
        json!({"kind": "groove", "face": {"near": [30, 20, 10]}, "inset": 0.05, "clearance": 0.1}),
    ));
    assert!(first_error(&r, &mut s).contains("clearance"));
}

// ------------------------------------------------------------------ vent

fn slot(l: f64, w: f64, round: bool) -> f64 {
    if round {
        (l - w) * w + PI * w * w / 4.0
    } else {
        l * w
    }
}

#[test]
fn a_vent_takes_out_the_slots_through_the_wall() {
    for (round, angle) in [(true, 0.0), (false, 0.0), (true, 90.0)] {
        let (r, mut s) = setup();
        floor(&r, &mut s);
        let sk = marks(&r, &mut s, &[[0.0, 0.0]]);
        add(
            &r,
            &mut s,
            json!({"kind": "vent", "sketch_id": sk, "slot_length": 12, "slot_width": 2, "count": 5, "pitch": 4,
                   "rows": 2, "row_pitch": 16, "round_ends": round, "angle": angle}),
        );
        // ten slots through a wall 4 thick
        let want = FLOOR - 10.0 * slot(12.0, 2.0, round) * 4.0;
        assert!(
            near(total(&r, &mut s), want),
            "{round} {angle}: {} vs {want}",
            total(&r, &mut s)
        );
        let rep = ok(&run(&r, &mut s, "plastic.report", json!({}))).clone();
        assert_eq!(rep["features"][0]["slots"], json!(10));
        assert!(near(
            rep["features"][0]["open_area"].as_f64().unwrap(),
            10.0 * slot(12.0, 2.0, round)
        ));
    }
}

#[test]
fn the_slots_stand_where_the_pitches_put_them() {
    // a plate 40 x 24: five slots 4 apart fill y from -9 to 9, and two rows 16 apart x from -14 to 14,
    // so all ten lie in the plate; at a bigger pitch the outer ones would run out of its edge
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 40, "b": 24, "c": 4, "origin": [-20, -12, -4]}),
    ));
    let sk = marks(&r, &mut s, &[[0.0, 0.0]]);
    add(
        &r,
        &mut s,
        json!({"kind": "vent", "sketch_id": sk, "slot_length": 12, "slot_width": 2, "count": 5, "pitch": 4,
               "rows": 2, "row_pitch": 16, "round_ends": false}),
    );
    assert!(near(
        total(&r, &mut s),
        40.0 * 24.0 * 4.0 - 10.0 * 24.0 * 4.0
    ));
    // turned a quarter, the rows are along y: 16 apart and 12 long they reach 14, past the edge at 12
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 40, "b": 24, "c": 4, "origin": [-20, -12, -4]}),
    ));
    let sk = marks(&r, &mut s, &[[0.0, 0.0]]);
    add(
        &r,
        &mut s,
        json!({"kind": "vent", "sketch_id": sk, "slot_length": 12, "slot_width": 2, "count": 5, "pitch": 4,
               "rows": 2, "row_pitch": 16, "round_ends": false, "angle": 90}),
    );
    // each outer slot has 2 of its 12 length outside the plate
    assert!(
        near(
            total(&r, &mut s),
            40.0 * 24.0 * 4.0 - (5.0 * 2.0 * 10.0 * 2.0 + 0.0) * 4.0
        ),
        "{}",
        total(&r, &mut s)
    );
}

#[test]
fn a_blind_vent_stops_at_its_depth_and_slots_that_run_together_are_refused() {
    let (r, mut s) = setup();
    floor(&r, &mut s);
    let sk = marks(&r, &mut s, &[[0.0, 0.0]]);
    add(
        &r,
        &mut s,
        json!({"kind": "vent", "sketch_id": sk, "count": 3, "pitch": 5, "slot_width": 2, "slot_length": 10, "depth": 1.5, "round_ends": false}),
    );
    assert!(near(total(&r, &mut s), FLOOR - 3.0 * 20.0 * 1.5));
    ok(&run(
        &r,
        &mut s,
        "feature.add_plastic",
        json!({"kind": "vent", "sketch_id": sk, "count": 3, "pitch": 2, "slot_width": 2}),
    ));
    assert!(first_error(&r, &mut s).contains("pitch"));
}

// ------------------------------------------------------------------ keeping

#[test]
fn plastic_features_follow_parameters_and_survive_save_undo_and_rebuild() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "h", "expression": "12"}),
    ));
    floor(&r, &mut s);
    let sk = marks(&r, &mut s, &[[0.0, 0.0]]);
    add(
        &r,
        &mut s,
        json!({"kind": "boss", "sketch_id": sk, "outer_diameter": 10, "hole_diameter": 4, "height": "h"}),
    );
    let want = |h: f64| FLOOR + PI * 21.0 * h;
    assert!(near(total(&r, &mut s), want(12.0)));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "h", "expression": "20"}),
    ));
    assert!(near(total(&r, &mut s), want(20.0)));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "h", "expression": "12"}),
    ));
    let dir: PathBuf = std::env::temp_dir().join(format!("sf-plastic-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    s.project_dir = Some(dir.clone());
    ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": "plastic"}),
    ));
    let mut t = Session::new();
    t.project_dir = Some(dir);
    ok(&run(
        &r,
        &mut t,
        "document.open",
        json!({"path": "plastic.sforge"}),
    ));
    assert!(near(total(&r, &mut t), want(12.0)));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(total(&r, &mut s), want(20.0)));
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!(near(total(&r, &mut s), want(12.0)));
    ok(&run(&r, &mut s, "part.rebuild", json!({})));
    assert!(near(total(&r, &mut s), want(12.0)));
}

#[test]
fn a_lip_finds_its_face_again_when_the_housing_changes() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "w", "expression": "60"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": "w", "b": 40, "c": 10}),
    ));
    add(
        &r,
        &mut s,
        json!({"kind": "lip", "face": {"near": [30, 20, 10]}, "inset": 1, "width": 1.2, "height": 1}),
    );
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "w", "expression": "80"}),
    ));
    let want = 80.0 * 40.0 * 10.0 + ring(80.0, 40.0, 1.0, 2.2);
    assert!(
        near(total(&r, &mut s), want),
        "{} vs {want}",
        total(&r, &mut s)
    );
}
