#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The P2 options of holes and threads, called the way an agent calls them: the drill point of a
//! blind hole, left-hand and multi-start threads, and cosmetic threads (noted, not cut). Volumes
//! are worked out here from the formulas of cylinders and cones; the hand and the starts of a
//! thread are told apart by probing the part with a small ball where one would have a groove and
//! the other a ridge, from the geometry of a helix (it climbs the lead a turn, counter-clockwise
//! for a right-hand thread seen from the end it climbs to).

use std::f64::consts::PI;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    (r, Session::new())
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

const BLOCK: f64 = 40.0 * 40.0 * 20.0;

/// A block 40 x 40 x 20 standing on the origin, one circle at (20, 20) on its bottom, and a hole
/// made with `hole` (drilled up, into the block).
fn block_with(hole: Value) -> (CommandRegistry, Session, Value) {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 20}),
    ));
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"].clone();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [20.0, 20.0], "radius": 1.0}),
    ));
    let mut args = hole;
    args["sketch_id"] = sk;
    let made = run(&r, &mut s, "feature.add_hole", args);
    (r, s, made)
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["bodies"][0]["volume"]
        .as_f64()
        .unwrap()
}

fn removed(hole: Value) -> f64 {
    let (r, mut s, made) = block_with(hole);
    ok(&made);
    BLOCK - volume(&r, &mut s)
}

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1.0)
}

fn cyl(d: f64, h: f64) -> f64 {
    PI * d * d / 4.0 * h
}

fn rebuild_text(r: &CommandRegistry, s: &mut Session) -> String {
    ok(&run(r, s, "part.rebuild", json!({}))).to_string()
}

// ---------------------------------------------------------------- drill point

#[test]
fn a_blind_hole_with_a_drill_point_ends_in_a_118_degree_cone_past_its_depth() {
    // 6 across, 10 deep: the cone of a 118 degree point is 3 / tan(59) high
    let got = removed(json!({"diameter": 6, "through": false, "depth": 10, "drill_point": true}));
    let h = 3.0 / 59.0_f64.to_radians().tan();
    let want = cyl(6.0, 10.0) + PI * 9.0 * h / 3.0;
    assert!(near(got, want, 1e-6), "{got} against {want}");
    // without it the bottom is flat, as before
    let flat = removed(json!({"diameter": 6, "through": false, "depth": 10}));
    assert!(near(flat, cyl(6.0, 10.0), 1e-6), "{flat}");
    // another angle: 90 degrees makes a cone as high as the radius
    let got = removed(json!({
        "diameter": 6, "through": false, "depth": 10, "drill_point": true, "point_angle": 90
    }));
    let want = cyl(6.0, 10.0) + PI * 9.0 * 3.0 / 3.0;
    assert!(near(got, want, 1e-6), "{got} against {want}");
    // a through hole has no bottom, so no point
    let through = removed(json!({"diameter": 6, "drill_point": true}));
    assert!(near(through, cyl(6.0, 20.0), 1e-6), "{through}");
}

#[test]
fn a_tapped_blind_hole_has_its_point_at_the_tap_drill_and_a_bad_angle_is_refused() {
    // M8 tapped 12 deep: drilled 6.8, the point of that drill
    let got = removed(json!({
        "standard": "M8", "purpose": "tapped", "through": false, "depth": 12, "drill_point": true
    }));
    let h = 3.4 / 59.0_f64.to_radians().tan();
    let want = cyl(6.8, 12.0) + PI * 3.4 * 3.4 * h / 3.0;
    assert!(near(got, want, 1e-6), "{got} against {want}");
    for angle in [0, 180, 200] {
        let (r, mut s, made) = block_with(json!({
            "diameter": 6, "through": false, "depth": 10, "drill_point": true,
            "point_angle": angle
        }));
        ok(&made);
        let text = rebuild_text(&r, &mut s);
        assert!(text.contains("drill point angle must be between"), "{text}");
    }
}

// ---------------------------------------------------------------- hand and starts

/// A shaft of the given diameter, 30 long, standing on the origin along +Z.
fn shaft(d: f64) -> (CommandRegistry, Session) {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": d / 2.0, "b": 30}),
    ));
    (r, s)
}

fn thread_on(r: &CommandRegistry, s: &mut Session, args: Value) -> Value {
    let mut a = json!({"face": {"where": {"type": "cylinder"}}});
    for (k, v) in args.as_object().unwrap() {
        a[k] = v.clone();
    }
    run(r, s, "feature.add_thread", a)
}

/// Whether there is material at a point of the part: a small ball there meets it.
fn solid_at(s: &mut Session, p: [f64; 3]) -> bool {
    let (_, built) = sf_part::commands::rebuilt(s, None).unwrap();
    let part = built.shape().unwrap();
    let ball = sf_kernel::sphere(0.08, p).unwrap();
    // nothing in common is an error of the kernel ("removed all material"): no material there
    let v = sf_kernel::boolean(&part, &ball, sf_kernel::BoolOp::Intersect)
        .and_then(|both| both.properties())
        .map_or(0.0, |p| p.volume);
    let full = 4.0 / 3.0 * PI * 0.08_f64.powi(3);
    assert!(
        v < 0.05 * full || v > 0.95 * full,
        "the probe at {p:?} is on an edge of the groove ({v} of {full})"
    );
    v > 0.5 * full
}

/// An M10 thread (pitch 1.5) 15 long cut from the foot of a 10 mm shaft, with `extra`.
fn m10_shaft(extra: Value) -> (CommandRegistry, Session) {
    let (r, mut s) = shaft(10.0);
    let mut args = json!({"standard": "M10", "length": 15, "modelled": true});
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    ok(&thread_on(&r, &mut s, args));
    (r, s)
}

#[test]
fn a_left_hand_thread_winds_the_other_way_and_takes_out_as_much() {
    // between the root (4.19) and the crest (5) of M10; the groove's middle is at the foot (z = 0
    // and every pitch on) at +X, and a quarter turn on (+Y) a quarter pitch higher for a right-hand
    // thread, a quarter pitch lower for a left-hand one: half a pitch apart, a groove against a ridge
    let r_probe = 4.7;
    let z = 4.0 * 1.5 + 1.5 / 4.0;
    let (rr, mut right) = m10_shaft(json!({}));
    let (rl, mut left) = m10_shaft(json!({"left_hand": true}));
    assert!(!solid_at(&mut right, [0.0, r_probe, z]), "right: a groove");
    assert!(solid_at(&mut left, [0.0, r_probe, z]), "left: a ridge");
    // and half a pitch higher it is the other way round
    assert!(solid_at(&mut right, [0.0, r_probe, z + 0.75]));
    assert!(!solid_at(&mut left, [0.0, r_probe, z + 0.75]));
    // at +X, where both start, both have the groove
    assert!(!solid_at(&mut right, [r_probe, 0.0, 6.0]));
    assert!(!solid_at(&mut left, [r_probe, 0.0, 6.0]));
    let full = cyl(10.0, 30.0);
    let (vr, vl) = (
        full - volume(&rr, &mut right),
        full - volume(&rl, &mut left),
    );
    assert!(near(vl, vr, 1e-3), "{vl} against {vr}");
}

#[test]
fn a_two_start_thread_climbs_twice_the_pitch_a_turn_with_its_ridges_a_pitch_apart() {
    // half a turn on (-X) a one-start groove has climbed half a pitch; with two starts the lead
    // is 3, and the second start, half a turn behind the first, has its groove back at the height
    // of the foot's
    let r_probe = 4.7;
    let (r1, mut one) = m10_shaft(json!({}));
    let (r2, mut two) = m10_shaft(json!({"starts": 2}));
    assert!(
        solid_at(&mut one, [-r_probe, 0.0, 6.0]),
        "one start: a ridge"
    );
    assert!(
        !solid_at(&mut two, [-r_probe, 0.0, 6.0]),
        "two starts: a groove"
    );
    assert!(!solid_at(&mut one, [-r_probe, 0.0, 6.75]));
    assert!(solid_at(&mut two, [-r_probe, 0.0, 6.75]));
    // at the start (+X) both have their groove every pitch
    for z in [4.5, 6.0, 7.5] {
        assert!(!solid_at(&mut one, [r_probe, 0.0, z]));
        assert!(!solid_at(&mut two, [r_probe, 0.0, z]));
    }
    // a pitch apart either way, so as much is taken out over the same length
    let full = cyl(10.0, 30.0);
    let (v1, v2) = (full - volume(&r1, &mut one), full - volume(&r2, &mut two));
    assert!(near(v2, v1, 2e-2), "{v2} against {v1}");
    // three starts too, and left-handed
    let (r3, mut three) = m10_shaft(json!({"starts": 3, "left_hand": true}));
    let v3 = full - volume(&r3, &mut three);
    assert!(near(v3, v1, 3e-2), "{v3} against {v1}");
}

#[test]
fn a_tapped_hole_can_be_cut_left_handed_with_two_starts() {
    let single = removed(json!({"standard": "M8", "purpose": "tapped", "modelled": true}));
    let (r, mut s, made) = block_with(json!({
        "standard": "M8", "purpose": "tapped", "modelled": true, "left_hand": true, "starts": 2
    }));
    ok(&made);
    let got = BLOCK - volume(&r, &mut s);
    assert!(near(got, single, 2e-2), "{got} against {single}");
    let t = ok(&run(&r, &mut s, "part.threads", json!({}))).clone();
    assert_eq!(t["threads"][0]["left_hand"], true);
    assert_eq!(t["threads"][0]["starts"], 2);
}

#[test]
fn starts_that_are_not_a_whole_number_from_one_to_eight_are_refused() {
    for starts in [json!(0), json!(9), json!(1.5), json!("-2")] {
        let (r, mut s) = shaft(10.0);
        ok(&thread_on(
            &r,
            &mut s,
            json!({"standard": "M10", "modelled": true, "starts": starts}),
        ));
        let text = rebuild_text(&r, &mut s);
        assert!(
            text.contains("whole number from 1 to 8"),
            "{starts}: {text}"
        );
    }
    // a tapped hole says the same, also when the thread is only noted
    let (r, mut s, _) = block_with(json!({"standard": "M8", "purpose": "tapped", "starts": 0}));
    assert!(rebuild_text(&r, &mut s).contains("whole number from 1 to 8"));
    // an expression is fine
    let (r, mut s) = shaft(10.0);
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "n", "expression": "2"}),
    ));
    ok(&thread_on(
        &r,
        &mut s,
        json!({"standard": "M10", "modelled": true, "starts": "n"}),
    ));
    assert!(!rebuild_text(&r, &mut s).contains("whole number"));
}

// ---------------------------------------------------------------- cosmetic threads

fn cosmetic(r: &CommandRegistry, s: &mut Session) -> Vec<Value> {
    let t = ok(&run(r, s, "part.threads", json!({}))).clone();
    t["threads"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|th| th["cosmetic"].as_array().cloned().unwrap_or_default())
        .collect()
}

fn v3(v: &Value) -> [f64; 3] {
    [0, 1, 2].map(|i| v[i].as_f64().unwrap())
}

fn close3(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4)
}

#[test]
fn a_tapped_hole_that_is_not_cut_notes_a_cosmetic_thread_along_its_wall() {
    let (r, mut s, made) = block_with(json!({"standard": "M8", "purpose": "tapped"}));
    ok(&made);
    let c = cosmetic(&r, &mut s);
    assert_eq!(c.len(), 1, "{c:?}");
    let t = &c[0];
    // from the bottom face, up through the 20 of the block
    assert!(close3(v3(&t["start"]), [20.0, 20.0, 0.0]), "{t}");
    assert!(close3(v3(&t["axis"]), [0.0, 0.0, 1.0]), "{t}");
    assert!((t["length"].as_f64().unwrap() - 20.0).abs() < 1e-4, "{t}");
    // drawn at the major diameter, on a wall drilled 6.8
    assert!((t["line_radius"].as_f64().unwrap() - 4.0).abs() < 1e-9);
    assert!((t["face_radius"].as_f64().unwrap() - 3.4).abs() < 1e-9);
    assert_eq!(t["internal"], true);
    assert_eq!(t["callout"], "M8");
    // the part is the drilled hole only
    assert!(near(BLOCK - volume(&r, &mut s), cyl(6.8, 20.0), 1e-6));

    // blind and pointed: the thread runs down the wall only, not into the point
    let (r, mut s, _) = block_with(json!({
        "standard": "M8", "purpose": "tapped", "through": false, "depth": 12, "drill_point": true
    }));
    let c = cosmetic(&r, &mut s);
    assert!(
        (c[0]["length"].as_f64().unwrap() - 12.0).abs() < 1e-4,
        "{c:?}"
    );
    // a thread length shorter than that
    let (r, mut s, _) = block_with(json!({
        "standard": "M8", "purpose": "tapped", "through": false, "depth": 12, "thread_length": 8,
        "left_hand": true, "starts": 2
    }));
    let c = cosmetic(&r, &mut s);
    assert!(
        (c[0]["length"].as_f64().unwrap() - 8.0).abs() < 1e-4,
        "{c:?}"
    );
    assert_eq!(c[0]["callout"], "M8 (2 starts) LH");
    // a thread length longer than the hole stops where the wall does
    let (r, mut s, _) = block_with(json!({
        "standard": "M8", "purpose": "tapped", "through": false, "depth": 12, "thread_length": 30
    }));
    let c = cosmetic(&r, &mut s);
    assert!(
        (c[0]["length"].as_f64().unwrap() - 12.0).abs() < 1e-4,
        "{c:?}"
    );
    // cut as geometry, it is not cosmetic; a clearance hole has no thread
    let (r, mut s, _) =
        block_with(json!({"standard": "M8", "purpose": "tapped", "modelled": true}));
    assert!(cosmetic(&r, &mut s).is_empty());
    let (r, mut s, _) = block_with(json!({"standard": "M8"}));
    assert!(cosmetic(&r, &mut s).is_empty());
}

#[test]
fn a_thread_on_a_shaft_that_is_not_cut_is_drawn_at_the_minor_diameter() {
    let (r, mut s) = shaft(10.0);
    ok(&thread_on(&r, &mut s, json!({"standard": "M10"})));
    let c = cosmetic(&r, &mut s);
    assert_eq!(c.len(), 1, "{c:?}");
    let t = &c[0];
    assert_eq!(t["internal"], false);
    // D1 = D - 5/4 H, H = sqrt(3)/2 P
    let minor = 10.0 - 1.25 * 3.0_f64.sqrt() / 2.0 * 1.5;
    assert!(
        (t["line_radius"].as_f64().unwrap() - minor / 2.0).abs() < 1e-9,
        "{t}"
    );
    assert!((t["face_radius"].as_f64().unwrap() - 5.0).abs() < 1e-6);
    assert!((t["length"].as_f64().unwrap() - 30.0).abs() < 1e-3, "{t}");
    assert!(v3(&t["start"])[2].abs() < 1e-3);
    // from the top it starts at the top and runs down
    let (r, mut s) = shaft(10.0);
    ok(&thread_on(
        &r,
        &mut s,
        json!({"standard": "M10", "length": 12, "from_top": true, "left_hand": true}),
    ));
    let c = cosmetic(&r, &mut s);
    let t = &c[0];
    assert!((v3(&t["start"])[2] - 30.0).abs() < 1e-3, "{t}");
    assert!(close3(v3(&t["axis"]), [0.0, 0.0, -1.0]), "{t}");
    assert!((t["length"].as_f64().unwrap() - 12.0).abs() < 1e-6);
    assert_eq!(t["callout"], "M10 LH");
    assert!(near(volume(&r, &mut s), cyl(10.0, 30.0), 1e-9));
}
