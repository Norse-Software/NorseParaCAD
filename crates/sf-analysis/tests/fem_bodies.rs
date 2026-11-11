#![allow(clippy::unwrap_used, clippy::expect_used)]
//! All the bodies of a part checked together (F17.6): each body meshed on its own, joined where
//! they touch, bonded or frictionless. Against hand calculations written here and against the
//! same part made as one body:
//!
//! * two bars 10 x 10 x 50 stacked end to end (S235), the bottom held, 10 MPa pushing on the top:
//!   `sigma = 10 MPa`, the top moves `sigma L / E` with L = 100 (4.762 um); the same as one bar
//!   10 x 10 x 100; the joint carries `F = 1000 N` (bonded: a frictionless joint would not hold
//!   the upper bar sideways, see below; `sf-fem/tests/contact.rs` has the frictionless case with
//!   symmetry supports).
//! * two layers 200 x 20 x 5 stacked into a cantilever 10 deep, both clamped at x = 0, 100 N
//!   down on the end of the upper one: bonded they bend as one beam of depth 10 (Timoshenko
//!   `F L^3 / (3 E I) + F L / (kappa G A)` = 0.76339 mm), frictionless as two of depth 5 sliding
//!   on each other (bending part four times as large: 3.0491 mm).
//! * a frictionless joint does not hold the upper bar sideways (not held, with a plain hint); a
//!   bonded one does.
//!
//! The tests that mesh skip (and say `SKIPPED`) when the mesher library is not there;
//! `SF_NETGEN_REQUIRE=1` makes that a failure.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use common::*;
use serde_json::{Value, json};
use sf_core::progress::{Jobs, board};

const E: f64 = 210_000.0;
const NU: f64 = 0.3;

fn mesher() -> bool {
    match sf_netgen::Mesher::load() {
        Ok(_) => true,
        Err(e) => {
            assert!(
                std::env::var("SF_NETGEN_REQUIRE").as_deref() != Ok("1"),
                "the mesher is required: {e}"
            );
            eprintln!("SKIPPED: {e}");
            false
        }
    }
}

/// A box as a new body of the part.
fn new_body(rig: &mut Rig, size: [f64; 3], at: [f64; 3]) {
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": size[0], "b": size[1], "c": size[2], "origin": at,
               "operation": "new"}),
    );
}

/// Two bars 10 x 10 x 50 stacked (z 0..50 and 50..100), or one bar 10 x 10 x 100, of S235: the
/// bottom fixed, 10 MPa pushing on the top, element size 2.5.
fn stacked(label: &str, two: bool) -> Rig {
    let mut rig = Rig::new(label);
    if two {
        rig.bar(10.0, 10.0, 50.0);
        new_body(&mut rig, [10.0, 10.0, 50.0], [0.0, 0.0, 50.0]);
    } else {
        rig.bar(10.0, 10.0, 100.0);
    }
    rig.material("Steel S235");
    rig.support([5.0, 5.0, 0.0], "fixed");
    rig.ok(
        "analysis.add_load",
        json!({"kind": "pressure", "face": {"near": [5.0, 5.0, 100.0]}, "pressure": 10.0}),
    );
    rig.ok(
        "analysis.set_options",
        json!({"method": "fem", "mesh_size": 2.5}),
    );
    rig
}

fn all(rig: &mut Rig) -> Value {
    rig.ok(
        "analysis.check",
        json!({"all_bodies": true, "overlay": true}),
    )
}

/// The mean von Mises stress (from the colour map's safety factor, yield 235 MPa) at the surface
/// points that pass `keep`.
fn surface_mean(r: &Value, keep: impl Fn([f64; 3]) -> bool) -> f64 {
    let o = &r["overlay"];
    let v: Vec<f64> = o["positions"]
        .as_array()
        .unwrap()
        .iter()
        .zip(o["safety"].as_array().unwrap())
        .filter_map(|(p, n)| {
            let p = [f(&p[0]), f(&p[1]), f(&p[2])];
            keep(p).then(|| n.as_f64().map_or(0.0, |n| 235.0 / n))
        })
        .collect();
    assert!(!v.is_empty());
    v.iter().sum::<f64>() / v.len() as f64
}

/// The mean z displacement is not in the answer; the largest displacement is at the top: its
/// length (the sideways swelling there is 0.3 * 10 / E * 7 mm, 0.02 % of it).
fn top_moves(r: &Value) -> f64 {
    f(&r["max_deflection"]["mm"])
}

#[test]
fn two_stacked_bars_pushed_together_and_bonded_are_one_bar() {
    if !mesher() {
        return;
    }
    let hand = 10.0 * 100.0 / E;
    let mut one = stacked("bodies-one-bar", false);
    let r1 = one.ok("analysis.check", json!({"overlay": true}));
    let d1 = top_moves(&r1);
    // the bottom held in all directions stops the swelling there, a little stiffer than sigma L / E
    assert!(near(d1, hand, 0.01), "one bar: {d1} against {hand}");
    let mut rig = stacked("bodies-two-bars", true);
    let setup = rig.ok("analysis.setup", json!({}));
    assert_eq!(setup["bodies"].as_array().unwrap().len(), 2);
    {
        let contact = "bonded";
        let r = all(&mut rig);
        assert_eq!(r["all_bodies"], json!(true));
        assert_eq!(r["method"], "fem");
        assert_eq!(r["contact"]["kind"], contact);
        assert_eq!(r["options"]["contact"], contact);
        let d = top_moves(&r);
        println!("{contact}: top moves {d:.6e} (one bar {d1:.6e}, hand {hand:.6e})");
        assert!(near(d, d1, 0.005), "{contact}: {d} against one bar {d1}");
        assert!(near(d, hand, 0.01), "{contact}: {d} against {hand}");
        // the stress away from the held face is the uniaxial 10 MPa
        let away = f(&r["fem"]["max_von_mises_away_from_held_mpa"]);
        let at = &r["fem"]["max_von_mises_away_from_held_at"];
        let mid = surface_mean(&r, |p| {
            (p[2] - 25.0).abs() < 3.0 || (p[2] - 75.0).abs() < 3.0
        });
        let joint = surface_mean(&r, |p| (p[2] - 50.0).abs() < 3.0);
        println!(
            "{contact}: von Mises away from the held face {away} at {at}; mean at mid-height {mid}, at the joint {joint}"
        );
        // uniaxial 10 MPa in the middle of each bar, and across the joint
        assert!(
            near(mid, 10.0, 0.005),
            "{contact}: von Mises at mid-height {mid}"
        );
        assert!(
            near(joint, 10.0, 0.02),
            "{contact}: von Mises at the joint {joint}"
        );
        // the highest stress away from the held face is where the held bottom stops the
        // swelling (as for one bar), not at the joint
        let one_away = f(&r1["fem"]["max_von_mises_away_from_held_mpa"]);
        assert!(
            near(away, one_away, 0.02),
            "{contact}: {away} against one bar {one_away} at {at}"
        );
        // one pair, the whole 10 x 10 joint, carrying the 1000 N
        let pairs = r["contact"]["pairs"].as_array().unwrap();
        assert_eq!(pairs.len(), 1, "{contact}: {pairs:?}");
        let p = &pairs[0];
        assert!(near(f(&p["area_mm2"]), 100.0, 0.01), "{contact}: area {p}");
        assert!(
            near(f(&p["force_n"][2]).abs(), 1000.0, 0.01),
            "{contact}: {p}"
        );
        assert!(f(&p["force_n"][0]).abs() < 5.0 && f(&p["force_n"][1]).abs() < 5.0);
        // both bodies are in the mesh and the colour map
        let bodies = r["fem"]["bodies"].as_array().unwrap();
        assert_eq!(bodies.len(), 2);
        let nodes: u64 = bodies.iter().map(|b| b["nodes"].as_u64().unwrap()).sum();
        assert_eq!(json!(nodes), r["fem"]["nodes"]);
        assert!(near(f(&r["fem"]["solid_volume_mm3"]), 10_000.0, 1e-6));
        let zs: Vec<f64> = r["overlay"]["positions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| f(&p[2]))
            .collect();
        assert!(zs.iter().any(|z| *z < 1.0) && zs.iter().any(|z| *z > 99.0));
        // equilibrium: the support carries the push
        assert!(near(f(&r["fem"]["reaction_total_n"][2]), 1000.0, 1e-6));
        assert!(r["report"][0].as_str().unwrap().contains("together"));
    }
    // one body only, without all_bodies, the upper bar is not held at all
    let (code, _) = rig.err("analysis.check", json!({"body": "Solid2", "method": "fem"}));
    assert_eq!(code, "no_support");
}

/// Two layers 200 x 20 x 5 (z 0..5 and 5..10), both clamped at x = 0, 100 N down on the end
/// face of the upper one, S235, element size 5.
fn layers(label: &str) -> Rig {
    let mut rig = Rig::new(label);
    rig.bar(200.0, 20.0, 5.0);
    new_body(&mut rig, [200.0, 20.0, 5.0], [0.0, 0.0, 5.0]);
    rig.material("Steel S235");
    rig.support([0.0, 10.0, 2.5], "fixed");
    rig.support([0.0, 10.0, 7.5], "fixed");
    rig.force([200.0, 10.0, 7.5], 100.0, [0.0, 0.0, -1.0]);
    rig.ok(
        "analysis.set_options",
        json!({"method": "fem", "mesh_size": 5}),
    );
    rig
}

#[test]
fn stacked_layers_bend_as_one_beam_bonded_and_as_two_beams_frictionless() {
    if !mesher() {
        return;
    }
    let (fz, l, b, h) = (100.0f64, 200.0f64, 20.0f64, 10.0f64);
    let g = E / (2.0 * (1.0 + NU));
    let bending = fz * l.powi(3) / (3.0 * E * b * h.powi(3) / 12.0);
    let shear = fz * l / (5.0 / 6.0 * g * b * h);
    let mut rig = layers("bodies-layers");
    let r = all(&mut rig);
    let bonded = top_moves(&r);
    assert_eq!(r["contact"]["kind"], "bonded");
    assert!(
        near(bonded, bending + shear, 0.02),
        "bonded: {bonded} against {}",
        bending + shear
    );
    rig.ok("analysis.set_options", json!({"contact": "frictionless"}));
    let r = all(&mut rig);
    let loose = top_moves(&r);
    println!(
        "tip: bonded {bonded:.5}, frictionless {loose:.5} ({} passes); Timoshenko {:.5} / {:.5}",
        r["contact"]["passes"],
        bending + shear,
        4.0 * bending + shear
    );
    assert!(
        near(loose, 4.0 * bending + shear, 0.04),
        "frictionless: {loose} against {}",
        4.0 * bending + shear
    );
    assert_eq!(r["contact"]["settled"], json!(true));
    // no friction: nothing passes along the joint, only across it
    let p = &r["contact"]["pairs"][0];
    assert!(f(&p["force_n"][0]).abs() < 1e-6 && f(&p["force_n"][1]).abs() < 1e-6);
    assert!(near(f(&p["area_mm2"]), 4000.0, 0.01));
    // the weakest place and the largest deflection say which body they are on
    assert!(r["weakest"]["body"].is_string());
    assert!(r["max_deflection"]["body"].is_string());
}

#[test]
fn a_frictionless_joint_does_not_hold_a_body_sideways_and_a_bonded_one_does() {
    if !mesher() {
        return;
    }
    let mut rig = stacked("bodies-not-held", true);
    rig.ok("analysis.set_options", json!({"contact": "frictionless"}));
    let v = rig.run("analysis.check", json!({"all_bodies": true}));
    assert_eq!(v["ok"], json!(false), "{v}");
    assert_eq!(v["error"]["code"], "not_held");
    let message = v["error"]["message"].as_str().unwrap();
    assert!(message.contains("checked together"), "{message}");
    let hint = v["error"]["hint"].as_str().unwrap();
    assert!(hint.contains("frictionless contact"), "{hint}");
    assert!(hint.contains("bonded"), "{hint}");
    rig.ok("analysis.set_options", json!({"contact": "bonded"}));
    let r = all(&mut rig);
    assert_eq!(r["status"], "ok");
}

#[test]
fn bodies_that_do_not_touch_are_checked_together_each_held_on_its_own() {
    if !mesher() {
        return;
    }
    // two bars side by side with a gap of 10, each held at its bottom, one pushed
    let mut rig = Rig::new("bodies-apart");
    rig.bar(10.0, 10.0, 50.0);
    new_body(&mut rig, [10.0, 10.0, 50.0], [20.0, 0.0, 0.0]);
    rig.material("Steel S235");
    rig.support([5.0, 5.0, 0.0], "fixed");
    rig.support([25.0, 5.0, 0.0], "fixed");
    rig.ok(
        "analysis.add_load",
        json!({"kind": "pressure", "face": {"near": [25.0, 5.0, 50.0]}, "pressure": 10.0}),
    );
    rig.ok("analysis.set_options", json!({"mesh_size": 2.5}));
    let r = all(&mut rig);
    assert_eq!(r["contact"]["pairs"], json!([]));
    let w: Vec<&str> = r["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(
        w.iter()
            .filter(|x| x.contains("touches no other body"))
            .count(),
        2,
        "{w:?}"
    );
    // the pushed bar shortens by sigma L / E; the weakest place is on it
    assert!(near(top_moves(&r), 10.0 * 50.0 / E, 0.01));
    assert_eq!(r["weakest"]["body"], r["max_deflection"]["body"]);
    // without a support the other bar is free: not held
    rig.ok("analysis.remove", json!({"id": "S1"}));
    let (code, _) = rig.err("analysis.check", json!({"all_bodies": true}));
    assert_eq!(code, "not_held");
}

#[test]
fn all_bodies_is_refused_with_body_or_the_beam_check_and_contact_is_kept_in_the_setup() {
    let mut rig = Rig::new("bodies-options");
    rig.bar(10.0, 10.0, 50.0);
    new_body(&mut rig, [10.0, 10.0, 50.0], [0.0, 0.0, 50.0]);
    rig.material("Steel S235");
    rig.support([5.0, 5.0, 0.0], "fixed");
    rig.force([5.0, 5.0, 100.0], 100.0, [0.0, 0.0, -1.0]);
    let (code, message) = rig.err(
        "analysis.check",
        json!({"all_bodies": true, "body": "Solid1"}),
    );
    assert_eq!(code, "invalid_input", "{message}");
    let (code, _) = rig.err(
        "analysis.check",
        json!({"all_bodies": true, "method": "beam"}),
    );
    assert_eq!(code, "beam_one_body");
    let (code, _) = rig.err(
        "analysis.report",
        json!({"all_bodies": true, "method": "beam"}),
    );
    assert_eq!(code, "beam_one_body");
    // the contact is an option of the setup: kept, undone, bonded is the default
    let v = rig.ok("analysis.set_options", json!({"contact": "frictionless"}));
    assert_eq!(v["options"]["contact"], "frictionless");
    rig.ok("session.undo", json!({}));
    let v = rig.ok("analysis.setup", json!({}));
    assert!(v["options"].get("contact").is_none(), "{v}");
    rig.ok("analysis.set_options", json!({"contact": "frictionless"}));
    let v = rig.ok("analysis.set_options", json!({"contact": "bonded"}));
    assert!(
        v["options"].get("contact").is_none(),
        "bonded is the default: {v}"
    );
    let v = rig.run("analysis.set_options", json!({"contact": "sticky"}));
    assert_eq!(v["ok"], json!(false));
    // a part with one body: all_bodies checks that body as usual
    let mut one = Rig::new("bodies-one");
    one.bar(10.0, 10.0, 50.0);
    one.material("Steel S235");
    one.support([5.0, 5.0, 0.0], "fixed");
    one.force([5.0, 5.0, 50.0], 100.0, [0.0, 0.0, -1.0]);
    let r = one.ok(
        "analysis.check",
        json!({"all_bodies": true, "method": "beam"}),
    );
    assert_eq!(r["method"], "beam");
    assert!(r.get("all_bodies").is_none());
}

#[test]
fn the_report_of_all_bodies_names_the_contact() {
    if !mesher() {
        return;
    }
    let mut rig = stacked("bodies-report", true);
    let r = rig.ok(
        "analysis.report",
        json!({"all_bodies": true, "path": "stack", "overwrite": true}),
    );
    let text = std::fs::read_to_string(r["text_path"].as_str().unwrap()).unwrap();
    assert!(text.contains("bonded contact"), "{text}");
    assert!(text.contains("force through the joint"), "{text}");
    assert!(text.contains("Solid1 + Solid2"), "{text}");
    assert!(
        std::fs::metadata(r["png_path"].as_str().unwrap())
            .unwrap()
            .len()
            > 1000
    );
}

#[test]
fn a_check_of_all_bodies_can_be_cancelled_while_the_second_body_is_meshed() {
    if !mesher() {
        return;
    }
    let mut rig = Rig::new("bodies-cancel");
    rig.bar(60.0, 30.0, 30.0);
    new_body(&mut rig, [60.0, 30.0, 30.0], [0.0, 0.0, 30.0]);
    rig.material("Steel S235");
    rig.support([30.0, 15.0, 0.0], "fixed");
    rig.force([30.0, 15.0, 60.0], 1000.0, [0.0, 0.0, -1.0]);
    rig.ok("analysis.set_options", json!({"mesh_size": 3}));
    let model = serde_json::to_string(&rig.s.entry(None).unwrap().1.doc.model).unwrap();
    let jobs: Arc<Jobs> = board(&mut rig.s);
    let done = Arc::new(AtomicBool::new(false));
    let seen: Arc<std::sync::Mutex<Vec<(String, f64)>>> = Arc::default();
    // the meshing share of the whole is 0.08 to 0.45; the second body's half starts at 0.265
    let watcher = {
        let (jobs, done, seen) = (Arc::clone(&jobs), Arc::clone(&done), Arc::clone(&seen));
        std::thread::spawn(move || {
            while !done.load(Ordering::SeqCst) {
                if let Some(j) = jobs.list().first() {
                    seen.lock().unwrap().push((j.stage.clone(), j.fraction));
                    if j.stage.starts_with("Meshing")
                        && j.stage.contains("body 2 of 2")
                        && j.fraction > 0.27
                        && !j.cancel_requested
                    {
                        assert!(jobs.cancel(j.id));
                    }
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        })
    };
    let v = rig.run("analysis.check", json!({"all_bodies": true}));
    done.store(true, Ordering::SeqCst);
    watcher.join().unwrap();
    assert_eq!(v["ok"], json!(false), "{v}");
    assert_eq!(v["error"]["code"], "cancelled");
    let seen = seen.lock().unwrap().clone();
    // the bar went on through both bodies' meshing, never back: the first body's meshing in the
    // first half of the meshing share, the second's in the second half
    assert!(seen.windows(2).all(|w| w[1].1 >= w[0].1), "{seen:?}");
    let first: Vec<f64> = seen
        .iter()
        .filter(|(s, _)| s.starts_with("Meshing") && s.contains("(Solid1, body 1 of 2)"))
        .map(|x| x.1)
        .collect();
    assert!(!first.is_empty(), "{seen:?}");
    assert!(first.iter().all(|x| *x <= 0.2651), "{seen:?}");
    assert!(
        seen.iter()
            .any(|(s, x)| s.contains("(Solid2, body 2 of 2)") && *x > 0.27),
        "{seen:?}"
    );
    assert!(jobs.list().is_empty(), "the job is off the board");
    let after = serde_json::to_string(&rig.s.entry(None).unwrap().1.doc.model).unwrap();
    assert_eq!(model, after);
    // and the next check runs
    rig.ok("analysis.set_options", json!({"mesh_size": 6}));
    let r = all(&mut rig);
    assert_eq!(r["all_bodies"], json!(true));
}
