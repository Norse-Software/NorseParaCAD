#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Holes made for threads and screws, called the way an agent calls them. The sizes come from the
//! tables; what is checked is the part that comes out, against volumes worked out here from the
//! formulas of the thread profile and of cylinders and cones, and not from the crate's own code.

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

/// A block 40 x 40 x 20 with one circle at its middle on the bottom, and a hole made with `hole`.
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

#[test]
fn a_clearance_hole_takes_the_diameter_of_the_table_for_the_fit() {
    for (fit, d) in [("close", 6.4), ("medium", 6.6), ("coarse", 7.0)] {
        let got = removed(json!({"standard": "M6", "fit": fit}));
        assert!(
            near(got, cyl(d, 20.0), 1e-6),
            "{fit}: {got} against {}",
            cyl(d, 20.0)
        );
    }
    // the default is the medium fit and a through hole
    assert!(near(
        removed(json!({"standard": "M8"})),
        cyl(9.0, 20.0),
        1e-6
    ));
    // a blind one stops where it is told
    let got = removed(json!({"standard": "M6", "through": false, "depth": 8}));
    assert!(near(got, cyl(6.6, 8.0), 1e-6), "{got}");
}

#[test]
fn a_socket_head_gets_a_counterbore_and_a_flat_head_a_ninety_degree_countersink() {
    // M6 socket head: counterbore 11 wide and 6.5 deep over a 6.6 hole
    let got = removed(json!({"standard": "M6", "head": "socket_cap"}));
    let want = cyl(6.6, 20.0) + (cyl(11.0, 6.5) - cyl(6.6, 6.5));
    assert!(near(got, want, 1e-6), "{got} against {want}");
    // M6 flat head: 13.64 across at the surface, narrowing at 45 degrees to the hole
    let got = removed(json!({"standard": "M6", "head": "countersunk"}));
    let (big, small) = (13.64_f64, 6.6_f64);
    let h = (big - small) / 2.0;
    let frustum =
        PI * h / 3.0 * ((big / 2.0).powi(2) + (big / 2.0) * (small / 2.0) + (small / 2.0).powi(2));
    let want = cyl(6.6, 20.0) + (frustum - cyl(6.6, h));
    assert!(near(got, want, 1e-4), "{got} against {want}");
}

#[test]
fn a_tapped_hole_is_drilled_for_the_tap_and_the_thread_is_noted_for_the_drawing() {
    let hole = json!({"standard": "M8", "purpose": "tapped"});
    let (r, mut s, made) = block_with(hole);
    ok(&made);
    // the drill of the tables: 6.8 for M8
    assert!(near(BLOCK - volume(&r, &mut s), cyl(6.8, 20.0), 1e-6));
    let t = ok(&run(&r, &mut s, "part.threads", json!({}))).clone();
    let list = t["threads"].as_array().unwrap();
    assert_eq!(list.len(), 1, "{t}");
    let th = &list[0];
    assert_eq!(th["designation"], "M8");
    assert_eq!(th["purpose"], "tapped");
    assert_eq!(th["modelled"], false);
    assert_eq!(th["pitch"], 1.25);
    assert_eq!(th["hole_diameter"], 6.8);
    assert_eq!(th["tap_drill"], 6.8);
    assert!(near(
        th["minor_diameter_nut"].as_f64().unwrap(),
        8.0 - 1.0825 * 1.25,
        1e-3
    ));
    assert_eq!(th["centres"], json!([[20.0, 20.0, 0.0]]));
    // a clearance hole is listed too, with the diameter it has
    let (r2, mut s2, made) = block_with(json!({"standard": "M6"}));
    ok(&made);
    let t = ok(&run(&r2, &mut s2, "part.threads", json!({}))).clone();
    assert_eq!(t["threads"][0]["purpose"], "clearance");
    assert_eq!(t["threads"][0]["hole_diameter"], 6.6);
    // a hole with no thread is not
    let (r3, mut s3, made) = block_with(json!({"diameter": 5}));
    ok(&made);
    assert_eq!(
        ok(&run(&r3, &mut s3, "part.threads", json!({})))["threads"],
        json!([])
    );
}

/// What the groove of an internal thread takes out beyond the drilled hole: the part of the ridge
/// (a trapezoid with the 30 degree flanks of the basic profile) that lies outside the drill.
fn groove_per_turn(d: f64, p: f64, drill: f64) -> f64 {
    let r_out = d / 2.0;
    let r_in = (d - 1.0825 * p) / 2.0;
    let start = drill / 2.0;
    let k = 2.0 * (PI / 6.0).tan();
    let width = |r: f64| 0.75 * p - (r - r_in) * k;
    let n = 100_000;
    let mut moment = 0.0;
    for i in 0..n {
        let r = start + (r_out - start) * (f64::from(i) + 0.5) / f64::from(n);
        moment += r * width(r) * (r_out - start) / f64::from(n);
    }
    2.0 * PI * moment
}

#[test]
fn a_modelled_thread_takes_out_the_groove_the_profile_says_for_every_turn_of_the_hole() {
    // M8 through a block 20 thick: 16 turns of 1.25
    let got = removed(json!({"standard": "M8", "purpose": "tapped", "modelled": true}));
    let want = cyl(6.8, 20.0) + 16.0 * groove_per_turn(8.0, 1.25, 6.8);
    assert!(near(got, want, 1e-4), "{got} against {want}");
    // the thread alone is a few per cent of the drill's volume: not nothing, not much
    assert!(got > cyl(6.8, 20.0) + 10.0);
    // half the length gives half the grooves (a little under: the thread ends part way round, and
    // the whole turns are what the formula counts)
    let half = removed(json!({
        "standard": "M8", "purpose": "tapped", "modelled": true, "thread_length": 10
    }));
    let want = cyl(6.8, 20.0) + 8.0 * groove_per_turn(8.0, 1.25, 6.8);
    assert!(near(half, want, 5e-3), "{half} against {want}");
    assert!(half < got);
}

#[test]
fn a_blind_modelled_thread_stays_inside_the_hole_and_a_fine_pitch_has_more_turns() {
    // M10x1 blind 12 deep, thread 8 long
    let got = removed(json!({
        "standard": "M10x1", "purpose": "tapped", "modelled": true,
        "through": false, "depth": 12, "thread_length": 8
    }));
    let want = cyl(9.0, 12.0) + 8.0 * groove_per_turn(10.0, 1.0, 9.0);
    assert!(near(got, want, 5e-3), "{got} against {want}");
}

#[test]
fn what_is_not_in_the_tables_is_refused_in_words() {
    let (_, _, made) = block_with(json!({"standard": "M7"}));
    assert_eq!(
        made["ok"],
        json!(true),
        "the feature is added even if it does not build"
    );
    let (r, mut s, _) = block_with(json!({"standard": "M7"}));
    let rebuilt = ok(&run(&r, &mut s, "part.rebuild", json!({}))).clone();
    let text = rebuilt.to_string();
    assert!(text.contains("not a thread in the tables"), "{text}");
    // a size with no head in the table
    let (r, mut s, _) = block_with(json!({"standard": "M2", "head": "socket_cap"}));
    let text = ok(&run(&r, &mut s, "part.rebuild", json!({}))).to_string();
    assert!(text.contains("no recess for a screw head of M2"), "{text}");
}

#[test]
fn the_tables_can_be_asked_for_by_family_and_by_name() {
    let (r, mut s) = setup();
    let all = ok(&run(&r, &mut s, "thread.list", json!({}))).clone();
    assert!(all["threads"].as_array().unwrap().len() > 100);
    let m = ok(&run(
        &r,
        &mut s,
        "thread.list",
        json!({"designation": "m10"}),
    ))
    .clone();
    let list = m["threads"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["pitch"], 1.5);
    assert_eq!(list[0]["flank_angle"], 60.0);
    let fine = ok(&run(
        &r,
        &mut s,
        "thread.list",
        json!({"family": "metric_fine"}),
    ))
    .clone();
    assert!(
        fine["threads"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["family"] == "metric_fine")
    );
    let tr = ok(&run(
        &r,
        &mut s,
        "thread.list",
        json!({"designation": "Tr16x4"}),
    ))
    .clone();
    assert_eq!(tr["threads"][0]["flank_angle"], 30.0);
}

/// A shaft of the given diameter, 30 long, standing on the origin.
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

/// What the groove of an external thread takes out of a shaft in a turn: the space between the
/// ridges, from the root up to the shaft's own surface, round the axis.
fn space_per_turn(d: f64, p: f64) -> f64 {
    let r1 = (d - 1.0825 * p) / 2.0;
    let k = 2.0 * (PI / 6.0).tan();
    let ridge = |r: f64| 0.75 * p - (r - r1) * k;
    let n = 100_000;
    let mut moment = 0.0;
    for i in 0..n {
        let r = r1 + (d / 2.0 - r1) * (f64::from(i) + 0.5) / f64::from(n);
        moment += r * (p - ridge(r)) * (d / 2.0 - r1) / f64::from(n);
    }
    2.0 * PI * moment
}

#[test]
fn an_external_thread_is_cut_between_the_ridges_of_a_shaft() {
    let (r, mut s) = shaft(10.0);
    let before = volume(&r, &mut s);
    assert!(near(before, cyl(10.0, 30.0), 1e-9));
    let made = thread_on(
        &r,
        &mut s,
        json!({"standard": "M10", "length": 15, "modelled": true}),
    );
    ok(&made);
    let got = before - volume(&r, &mut s);
    let want = 10.0 * space_per_turn(10.0, 1.5);
    assert!(near(got, want, 1.5e-2), "{got} against {want}");
    // not cut as geometry it only notes the thread, and the shaft is whole
    let (r2, mut s2) = shaft(10.0);
    ok(&thread_on(&r2, &mut s2, json!({"standard": "M10"})));
    assert!(near(volume(&r2, &mut s2), cyl(10.0, 30.0), 1e-9));
    let t = ok(&run(&r2, &mut s2, "part.threads", json!({}))).clone();
    assert_eq!(t["threads"][0]["purpose"], "face");
    assert_eq!(t["threads"][0]["designation"], "M10");
    // from the other end the same grooves are cut
    let (r3, mut s3) = shaft(10.0);
    ok(&thread_on(
        &r3,
        &mut s3,
        json!({"standard": "M10", "length": 15, "modelled": true, "from_top": true}),
    ));
    let got3 = before - volume(&r3, &mut s3);
    assert!(near(got3, want, 1.5e-2), "{got3} against {want}");
}

#[test]
fn an_internal_thread_is_cut_in_the_wall_of_a_hole() {
    // a block drilled for an M10 tap, then the thread put on the wall
    let (r, mut s, made) = block_with(json!({"standard": "M10", "purpose": "tapped"}));
    ok(&made);
    let drilled = volume(&r, &mut s);
    ok(&thread_on(
        &r,
        &mut s,
        json!({"standard": "M10", "modelled": true}),
    ));
    let got = drilled - volume(&r, &mut s);
    let want = (20.0 / 1.5) * groove_per_turn(10.0, 1.5, 8.5);
    // (a little under: the groove ends inside the length it was given, about a third of a turn
    // short of the end, so that it never reaches the bottom of a blind hole)
    assert!(
        got < want && near(got, want, 3.5e-2),
        "{got} against {want}"
    );
}

#[test]
fn a_thread_that_does_not_fit_the_face_or_the_face_is_not_round_is_refused() {
    let (r, mut s) = shaft(10.0);
    ok(&thread_on(
        &r,
        &mut s,
        json!({"standard": "M8", "modelled": true}),
    ));
    let text = ok(&run(&r, &mut s, "part.rebuild", json!({}))).to_string();
    assert!(
        text.contains("the shaft is 10.000 across but M8 is 8.000"),
        "{text}"
    );
    let (r, mut s) = shaft(10.0);
    let made = run(
        &r,
        &mut s,
        "feature.add_thread",
        json!({"face": {"where": {"type": "plane", "facing": "top"}}, "standard": "M10"}),
    );
    ok(&made);
    let text = ok(&run(&r, &mut s, "part.rebuild", json!({}))).to_string();
    assert!(text.contains("that face is not round"), "{text}");
    let (r, mut s) = shaft(10.0);
    ok(&thread_on(&r, &mut s, json!({"standard": "M7"})));
    assert!(
        ok(&run(&r, &mut s, "part.rebuild", json!({})))
            .to_string()
            .contains("not a thread in the tables")
    );
    // a thread is a feature like the others: it can be taken away and the shaft is whole again
    let (r, mut s) = shaft(10.0);
    let id = ok(&thread_on(
        &r,
        &mut s,
        json!({"standard": "M10", "modelled": true}),
    ))["feature"]
        .clone();
    assert!(volume(&r, &mut s) < cyl(10.0, 30.0) - 5.0);
    ok(&run(&r, &mut s, "feature.remove", json!({"feature": id})));
    assert!(near(volume(&r, &mut s), cyl(10.0, 30.0), 1e-9));
}

#[test]
fn a_blind_thread_with_no_length_goes_as_deep_as_the_hole() {
    // M10x1 blind 12 deep: the thread goes the whole 12, not on into the part below
    let got = removed(json!({
        "standard": "M10x1", "purpose": "tapped", "modelled": true,
        "through": false, "depth": 12
    }));
    let want = cyl(9.0, 12.0) + 12.0 * groove_per_turn(10.0, 1.0, 9.0);
    assert!(near(got, want, 1.5e-2), "{got} against {want}");
}
