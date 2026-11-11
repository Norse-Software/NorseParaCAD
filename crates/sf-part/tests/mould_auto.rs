#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Mould tooling that finds its own way: gates whose length runs to the part, and cooling
//! channels that move clear of the sprue and the gates. Every length, place and volume is worked
//! out here by hand (a slot to a flat wall, a slot to a round wall, a leaning tunnel to a flat
//! wall, the axis of a channel beside the sprue), not read from the program.
//!
//! The box part is 40 x 30 x 20 from the origin with the parting plane at z = 10 and a margin of
//! 20: the block is x -20..60, y -20..50, z -20..40.

use std::f64::consts::PI;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-7 * a.abs().max(b.abs()).max(1.0)
}

/// Two cut volumes agree: they come from taking one block volume from another, so the room is
/// 0.02 mm3.
fn cut_near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.02
}

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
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

fn volume_of(r: &CommandRegistry, s: &mut Session, name: &str) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == name)
        .unwrap_or_else(|| panic!("no body {name}"))["volume"]
        .as_f64()
        .unwrap()
}

fn first_error(r: &CommandRegistry, s: &mut Session) -> String {
    ok(&run(r, s, "part.rebuild", json!({})))["errors"][0]["message"]
        .as_str()
        .unwrap_or("")
        .to_owned()
}

fn report(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "mould.report", json!({})))["moulds"][0].clone()
}

/// A path drawn on the work plane at z = 10; the id of its sketch.
fn path(r: &CommandRegistry, s: &mut Session, pts: &[[f64; 2]]) -> i64 {
    let sk = ok(&run(r, s, "sketch.new", json!({"plane": "Work Plane"})))["sketch"]
        .as_i64()
        .unwrap();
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

fn plane_at_10(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 10}),
    ));
}

/// The box part and the work plane.
fn box_part(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    ));
    plane_at_10(r, s);
}

fn mould(r: &CommandRegistry, s: &mut Session, extra: Value) -> Value {
    let mut args = json!({"plane": "XY", "offset": 10, "margin": 20});
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    run(r, s, "feature.add_mould_split", args)
}

/// The distance from a point to a body of the model, 0 inside it.
fn distance(s: &Session, body: &str, p: [f64; 3]) -> f64 {
    let model = s.entry(None).unwrap().1.doc.model.clone();
    let built = sf_part::rebuild(&model, "");
    let shape = &built.bodies.iter().find(|b| b.name == body).unwrap().shape;
    shape
        .solids()
        .unwrap()
        .iter()
        .map(|s| s.distance_to(p).unwrap())
        .fold(f64::MAX, f64::min)
}

/// Each half of the box mould with no tooling: the block less the part, halved at z = 10.
const HALF: f64 = 80.0 * 70.0 * 30.0 - 40.0 * 30.0 * 10.0;

// ------------------------------------------------------------------ gate length to the part

#[test]
fn an_edge_gate_left_at_zero_runs_from_the_runner_end_to_the_flat_wall_of_a_box() {
    let (r, mut s) = setup();
    box_part(&r, &mut s);
    // a round runner 4 across along x ending at x = -8, 8 short of the wall at x = 0
    let main = path(&r, &mut s, &[[-18.0, 15.0], [-8.0, 15.0]]);
    let v = mould(
        &r,
        &mut s,
        json!({"runner_sketch": main, "runner_size": 4, "gate_style": "edge",
               "gate_width": 4, "gate_depth": 1.5}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let g = report(&r, &mut s)["gates"].clone();
    assert_eq!(g["length_auto"], json!(true));
    assert!(near(g["lengths"][0].as_f64().unwrap(), 8.0), "{g}");
    assert!(near(g["touch_lengths"][0].as_f64().unwrap(), 8.0), "{g}");
    assert_eq!(g["reaches_part"], json!([true]));
    // a slot 4 x 1.5 x 8 in the cavity half, ending on the wall: nothing of it is in the part
    let slot = 4.0 * 1.5 * 8.0;
    assert!(cut_near(g["volume_cut"].as_f64().unwrap(), slot), "{g}");
    let runner = PI * 4.0 * 10.0;
    assert!(cut_near(
        volume_of(&r, &mut s, "Mould Cavity"),
        HALF - runner / 2.0 - slot
    ));
    // the slot is open right up to the wall: half a millimetre short of it, in the middle of the
    // slot, the nearest steel of the cavity half is its top, half the thickness (0.75) up
    let d = distance(&s, "Mould Cavity", [-0.5, 15.0, 10.75]);
    assert!((d - 0.75).abs() < 1e-6, "{d}");

    // a length given is used as it is: 5 stops 3 short of the wall
    let id = ok(&v)["feature"].as_i64().unwrap();
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"gate_length": 5}}),
    ));
    let g = report(&r, &mut s)["gates"].clone();
    assert_eq!(g["length_auto"], json!(false), "{g}");
    assert!(near(g["lengths"][0].as_f64().unwrap(), 5.0));
    assert_eq!(g["touch_lengths"], json!([null]));
    assert_eq!(g["reaches_part"], json!([false]));
    // empty is the same as 0
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"gate_length": ""}}),
    ));
    let g = report(&r, &mut s)["gates"].clone();
    assert!(near(g["lengths"][0].as_f64().unwrap(), 8.0), "{g}");
}

#[test]
fn an_edge_gate_to_a_round_cavity_is_long_enough_for_its_whole_width_to_open() {
    let (r, mut s) = setup();
    // a cylinder r = 15, 20 high, standing on the origin; the block is x -35..35
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 15, "b": 20}),
    ));
    plane_at_10(&r, &mut s);
    // the runner along x to x = -20, pointing at the axis; the slot 6 wide (h = 3), 1.5 thick
    let main = path(&r, &mut s, &[[-34.0, 0.0], [-20.0, 0.0]]);
    let v = mould(
        &r,
        &mut s,
        json!({"runner_sketch": main, "runner_size": 4, "gate_style": "edge",
               "gate_width": 6, "gate_depth": 1.5}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let g = report(&r, &mut s)["gates"].clone();
    let (big_r, h, dist) = (15.0_f64, 3.0_f64, 20.0);
    // the middle first touches the wall 20 - 15 = 5 from the start; the edges of the slot, 3 off
    // the middle, meet it at x = -sqrt(15^2 - 3^2)
    let c = (big_r * big_r - h * h).sqrt();
    assert!(
        near(g["touch_lengths"][0].as_f64().unwrap(), dist - big_r),
        "{g}"
    );
    assert!(near(g["lengths"][0].as_f64().unwrap(), dist - c), "{g}");
    assert_eq!(g["reaches_part"], json!([true]));
    // the slot's volume less what of it is inside the round cavity: in plan, the strip |y| <= h
    // from x = -c to the circle, an area of R^2 asin(h / R) - h c
    let inside = big_r * big_r * (h / big_r).asin() - h * c;
    let slot = 1.5 * (6.0 * (dist - c) - inside);
    assert!(
        cut_near(g["volume_cut"].as_f64().unwrap(), slot),
        "{} vs {slot}",
        g["volume_cut"]
    );
}

#[test]
fn a_submarine_gate_to_a_flat_wall_is_measured_along_its_leaning_axis() {
    let (r, mut s) = setup();
    box_part(&r, &mut s);
    let main = path(&r, &mut s, &[[-18.0, 15.0], [-8.0, 15.0]]);
    let v = mould(
        &r,
        &mut s,
        json!({"runner_sketch": main, "runner_size": 4, "gate_style": "submarine",
               "gate_width": 2, "gate_angle": 30}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let g = report(&r, &mut s)["gates"].clone();
    // the axis meets the wall 8 / cos 30 along; the edge of the tunnel that is furthest back (r
    // sin 30 behind the middle, measured along x) is the last to arrive
    let (a, rad) = (30f64.to_radians(), 1.0);
    assert!(
        near(
            g["lengths"][0].as_f64().unwrap(),
            (8.0 + rad * a.sin()) / a.cos()
        ),
        "{g}"
    );
    assert!(near(
        g["touch_lengths"][0].as_f64().unwrap(),
        (8.0 - rad * a.sin()) / a.cos()
    ));
    assert_eq!(g["reaches_part"], json!([true]));
}

#[test]
fn every_branch_gets_its_own_length_to_the_part() {
    let (r, mut s) = setup();
    box_part(&r, &mut s);
    // the runner along x at y = 15 to x = -12, and two branches 3 across that turn towards the
    // wall: one ends at x = -6 (6 short), the other at x = -3 (3 short)
    let main = path(&r, &mut s, &[[-18.0, 15.0], [-12.0, 15.0]]);
    let a = path(&r, &mut s, &[[-12.0, 15.0], [-12.0, 25.0], [-6.0, 25.0]]);
    let b = path(&r, &mut s, &[[-12.0, 15.0], [-12.0, 5.0], [-3.0, 5.0]]);
    let v = mould(
        &r,
        &mut s,
        json!({"runner_sketch": main, "runner_size": 4, "runner_branches": [a, b],
               "branch_size": 3, "gate_style": "edge", "gate_width": 2, "gate_depth": 1}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let g = report(&r, &mut s)["gates"].clone();
    assert!(near(g["lengths"][0].as_f64().unwrap(), 6.0), "{g}");
    assert!(near(g["lengths"][1].as_f64().unwrap(), 3.0), "{g}");
    assert_eq!(g["reaches_part"], json!([true, true]));
    assert!(
        cut_near(g["volume_cut"].as_f64().unwrap(), 2.0 * 9.0),
        "{g}"
    );
}

#[test]
fn a_gate_that_finds_no_part_or_starts_on_it_is_refused_by_name() {
    // the runner points away from the part
    let (r, mut s) = setup();
    box_part(&r, &mut s);
    let away = path(&r, &mut s, &[[-8.0, 15.0], [-18.0, 15.0]]);
    let v = mould(
        &r,
        &mut s,
        json!({"runner_sketch": away, "gate_style": "edge"}),
    );
    assert_eq!(ok(&v)["built"], json!(false), "{v}");
    let e = first_error(&r, &mut s);
    assert!(e.contains("gate 1 (at the end of the runner)"), "{e}");
    assert!(e.contains("meets no surface of the part"), "{e}");
    assert!(e.contains("give the gate length"), "{e}");

    // the second branch runs off the side; the message names it
    let (r, mut s) = setup();
    box_part(&r, &mut s);
    let main = path(&r, &mut s, &[[-18.0, 15.0], [-12.0, 15.0]]);
    let a = path(&r, &mut s, &[[-12.0, 15.0], [-12.0, 25.0], [-6.0, 25.0]]);
    let b = path(&r, &mut s, &[[-12.0, 15.0], [-12.0, -10.0]]);
    let v = mould(
        &r,
        &mut s,
        json!({"runner_sketch": main, "runner_size": 4, "runner_branches": [a, b],
               "branch_size": 3, "gate_style": "pin"}),
    );
    assert_eq!(ok(&v)["built"], json!(false), "{v}");
    let e = first_error(&r, &mut s);
    // (a pin gate goes up along the pull beside the part: the first one already misses)
    assert!(e.contains("gate 1 (at the end of branch 1)"), "{e}");
    let v = run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": ok(&v)["feature"], "set": {"gate_style": "edge"}}),
    );
    ok(&v);
    let e = first_error(&r, &mut s);
    assert!(e.contains("gate 2 (at the end of branch 2)"), "{e}");

    // the runner ends on the wall: there is no room for a gate
    let (r, mut s) = setup();
    box_part(&r, &mut s);
    let on = path(&r, &mut s, &[[-18.0, 15.0], [0.0, 15.0]]);
    let v = mould(
        &r,
        &mut s,
        json!({"runner_sketch": on, "gate_style": "edge"}),
    );
    assert_eq!(ok(&v)["built"], json!(false), "{v}");
    assert!(
        first_error(&r, &mut s).contains("starts on the part already"),
        "{}",
        first_error(&r, &mut s)
    );

    // a negative length is a mistake, not a request to find it
    let (r, mut s) = setup();
    box_part(&r, &mut s);
    let main = path(&r, &mut s, &[[-18.0, 15.0], [-8.0, 15.0]]);
    let v = mould(
        &r,
        &mut s,
        json!({"runner_sketch": main, "gate_style": "edge", "gate_length": -2}),
    );
    assert_eq!(ok(&v)["built"], json!(false), "{v}");
    assert!(first_error(&r, &mut s).contains("0 to run the gate to the part"));
}

// ------------------------------------------------------------------ cooling clear of other cuts

#[test]
fn a_cooling_channel_in_the_way_of_the_sprue_moves_aside_by_the_wall_rule() {
    let (r, mut s) = setup();
    box_part(&r, &mut s);
    // one channel per half, 4 across (r = 2), 8 off the cavity: planned along x at y = 15 (the
    // middle of the 30 wide part), the cavity one at z = 30. The sprue, 6 across, stands at
    // x = 20, y = 17. Kept one diameter (4) of steel away, the axis must be 3 + 4 + 2 = 9 from the
    // sprue's: y <= 8 or y >= 26; 8 is nearer to 15.
    let v = mould(
        &r,
        &mut s,
        json!({"sprue_diameter": 6, "sprue_at": [20, 17, 30],
               "cooling_diameter": 4, "cooling_offset": 8, "cooling_count": 1}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let c = report(&r, &mut s)["cooling"].clone();
    assert_eq!(c["moved"].as_array().unwrap().len(), 1, "{c}");
    let m = &c["moved"][0];
    assert_eq!(m["half"], json!("cavity"));
    assert_eq!(m["channel"], json!(1));
    assert_eq!(m["axis"], json!("Y"));
    assert_eq!(m["avoids"], json!(["the sprue"]));
    assert!(near(m["from"].as_f64().unwrap(), 15.0));
    assert!(near(m["to"].as_f64().unwrap(), 8.0), "{m}");
    assert!(near(m["by"].as_f64().unwrap(), -7.0));
    // the core channel is not in the way of anything
    let core = c["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|ch| ch["half"] == "core")
        .unwrap();
    assert_eq!(core["moved"], json!(false));
    assert!(near(core["at"].as_f64().unwrap(), 15.0));
    // the volumes: the sprue takes its 20 above the part, the channels their 80 each, and they
    // do not meet
    let (sprue, chan) = (PI * 9.0 * 20.0, PI * 4.0 * 80.0);
    assert!(cut_near(
        volume_of(&r, &mut s, "Mould Cavity"),
        HALF - sprue - chan
    ));
    assert!(cut_near(volume_of(&r, &mut s, "Mould Core"), HALF - chan));
    // no overlap by distance: the channel's axis is a hole of radius 2, and all the way across
    // from its wall (y = 10) to the sprue's (y = 14) there is steel
    let d = distance(&s, "Mould Cavity", [20.0, 8.0, 30.0]);
    assert!((d - 2.0).abs() < 1e-6, "{d}");
    for k in 1..20 {
        let y = 10.0 + 4.0 * f64::from(k) / 20.0;
        let d = distance(&s, "Mould Cavity", [20.0, y, 30.0]);
        assert!(d.abs() < 1e-9, "steel at y {y}: {d}");
    }
    // and the hole of the sprue is still round and 3 across at the channel's level
    let d = distance(&s, "Mould Cavity", [20.0, 17.0, 30.0]);
    assert!((d - 3.0).abs() < 1e-6, "{d}");
}

#[test]
fn two_channels_either_side_of_the_sprue_move_out_to_the_nearest_clear_place() {
    let (r, mut s) = setup();
    box_part(&r, &mut s);
    // planned at y = 7.5 and 22.5; the sprue 8 across at the middle (20, 15) keeps the axes out of
    // 15 +- (4 + 4 + 2) = 5..25
    let v = mould(
        &r,
        &mut s,
        json!({"sprue_diameter": 8, "cooling_diameter": 4, "cooling_offset": 8,
               "cooling_count": 2, "cooling_sides": "cavity"}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let c = report(&r, &mut s)["cooling"].clone();
    let to: Vec<f64> = c["moved"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["to"].as_f64().unwrap())
        .collect();
    assert_eq!(to.len(), 2, "{c}");
    assert!(near(to[0], 5.0) && near(to[1], 25.0), "{to:?}");
    let cut = PI * 16.0 * 20.0 + 2.0 * PI * 4.0 * 80.0;
    assert!(cut_near(volume_of(&r, &mut s, "Mould Cavity"), HALF - cut));
}

#[test]
fn a_channel_with_no_room_beside_the_sprue_is_refused_with_how_far_it_must_move() {
    let (r, mut s) = setup();
    box_part(&r, &mut s);
    // three channels at y = 5, 15, 25 (10 apart, at least 2 diameters); the sprue 8 across at the
    // middle keeps the axes out of 5..25. The middle one would have to go to 5 or 25, where its
    // neighbours are.
    let v = mould(
        &r,
        &mut s,
        json!({"sprue_diameter": 8, "cooling_diameter": 4, "cooling_offset": 8,
               "cooling_count": 3, "cooling_sides": "cavity"}),
    );
    assert_eq!(ok(&v)["built"], json!(false), "{v}");
    let e = first_error(&r, &mut s);
    assert!(e.contains("cooling channel 2 in the cavity half"), "{e}");
    assert!(e.contains("the sprue"), "{e}");
    assert!(e.contains("10.000 mm in -Y (to 5.000)"), "{e}");
    assert!(e.contains("10.000 mm in +Y (to 25.000)"), "{e}");
}

#[test]
fn a_channel_moves_clear_of_a_long_pin_gate_too() {
    let (r, mut s) = setup();
    box_part(&r, &mut s);
    // a trapezoid runner in the core along x at y = 16 to x = -8, and a pin gate 2 across given
    // 25 long: it stands from z = 10 to 35 through the cavity channel's level (z = 30). Planned at
    // y = 15, the channel must keep its axis out of 16 +- (1 + 4 + 2) = 9..23: it goes to 9.
    let main = path(&r, &mut s, &[[-18.0, 16.0], [-8.0, 16.0]]);
    let v = mould(
        &r,
        &mut s,
        json!({"runner_sketch": main, "runner_shape": "trapezoid", "runner_size": 4,
               "runner_depth": 1.5, "runner_angle": 5, "runner_side": "core",
               "gate_style": "pin", "gate_width": 2, "gate_length": 25,
               "cooling_diameter": 4, "cooling_offset": 8, "cooling_count": 1,
               "cooling_sides": "cavity"}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let c = report(&r, &mut s)["cooling"].clone();
    let m = &c["moved"][0];
    assert_eq!(m["avoids"], json!(["gate 1"]), "{c}");
    assert!(near(m["to"].as_f64().unwrap(), 9.0), "{m}");
    // steel between the channel wall (y = 11) and the gate (y = 15) at the gate's x
    for y in [11.5, 13.0, 14.5] {
        assert!(
            distance(&s, "Mould Cavity", [-8.0, y, 30.0]).abs() < 1e-9,
            "{y}"
        );
    }
}

#[test]
fn the_report_gives_each_channels_distance_to_the_cavity_and_warns_below_the_wall_rule() {
    for (offset, warned) in [(8.0, false), (3.0, true)] {
        let (r, mut s) = setup();
        box_part(&r, &mut s);
        let v = mould(
            &r,
            &mut s,
            json!({"cooling_diameter": 4, "cooling_offset": offset, "cooling_count": 2}),
        );
        assert_eq!(ok(&v)["built"], json!(true), "{v}");
        let c = report(&r, &mut s)["cooling"].clone();
        assert!(
            c["wall_rule"]
                .as_str()
                .unwrap()
                .contains("one channel diameter")
        );
        let channels = c["channels"].as_array().unwrap();
        assert_eq!(channels.len(), 4);
        for ch in channels {
            // the wall of a channel above the part's top (z = 20) or below its bottom (z = 0)
            assert!(
                near(ch["clearance_to_cavity"].as_f64().unwrap(), offset),
                "{ch}"
            );
            assert_eq!(ch["reaches_part"], json!(false));
            assert_eq!(ch["moved"], json!(false));
        }
        let warnings = c["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), if warned { 4 } else { 0 }, "{c}");
        if warned {
            let w = warnings[0].as_str().unwrap();
            assert!(w.contains("3.000 mm from the cavity"), "{w}");
            assert!(w.contains("less than one channel diameter (4 mm)"), "{w}");
        }
        assert_eq!(c["moved"], json!([]));
    }
}

#[test]
fn a_gate_left_to_find_the_part_is_not_written_into_the_document() {
    let (r, mut s) = setup();
    box_part(&r, &mut s);
    let main = path(&r, &mut s, &[[-18.0, 15.0], [-8.0, 15.0]]);
    ok(&mould(
        &r,
        &mut s,
        json!({"runner_sketch": main, "gate_style": "edge"}),
    ));
    let model = s.entry(None).unwrap().1.doc.model.clone();
    let text = Value::Object(model).to_string();
    assert!(!text.contains("gate_length"), "{text}");
}

#[test]
fn a_cross_drill_that_would_run_through_the_sprue_is_refused() {
    let (r, mut s) = setup();
    box_part(&r, &mut s);
    // two linked channels in the cavity half: the cross drill at x = 60 - 1.5 * 4 = 54 joins
    // them. The sprue, 4 across, stands at x = 54, y = 15: the channels step out to y = 7 and 23,
    // clear of it, but the cross drill between them still runs through it.
    let v = mould(
        &r,
        &mut s,
        json!({"sprue_diameter": 4, "sprue_at": [54, 15, 30], "cooling_diameter": 4,
               "cooling_offset": 8, "cooling_count": 2, "cooling_link": true,
               "cooling_sides": "cavity"}),
    );
    assert_eq!(ok(&v)["built"], json!(false), "{v}");
    let e = first_error(&r, &mut s);
    assert!(
        e.contains("the cross drill between cooling channels 1 and 2 in the cavity half comes 0.000 mm from the sprue"),
        "{e}"
    );
}
