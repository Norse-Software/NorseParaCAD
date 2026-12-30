#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Overlapping corners in the folded solid, called the way an agent calls them. A 100 x 50 plate
//! of 2 mm steel (r = 2, K = 0.4) has 90 degree flanges with 10 mm legs on the bottom edge (y = 0)
//! and the right edge (x = 100). The volumes are worked out here: each tab is a box of its width
//! by the leg length by the thickness; a flange cut back loses its whole cross-section (a quarter
//! ring and the leg) over the cut.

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

fn refused(v: &Value) -> String {
    assert_eq!(v["ok"], json!(false), "{v}");
    format!("{} {}", v["error"]["code"], v["error"]["message"])
}

const T: f64 = 2.0;
const R: f64 = 2.0;
const LEG: f64 = 10.0;

fn two_flanges(angle: f64) -> (CommandRegistry, Session, i64, i64) {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.define",
        json!({"thickness": 2, "radius": 2, "k_factor": 0.4, "material": "steel"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_sheet_base",
        json!({"points": [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]]}),
    ));
    let mut ids = Vec::new();
    for edge in [0, 1] {
        ids.push(
            ok(&run(
                &r,
                &mut s,
                "feature.add_flange",
                json!({"edge": {"index": edge}, "length": LEG, "angle": angle}),
            ))["feature"]
                .as_i64()
                .unwrap(),
        );
    }
    (r, s, ids[0], ids[1])
}

fn body(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "part.measure", json!({})))["bodies"][0].clone()
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    body(r, s)["volume"].as_f64().unwrap()
}

fn flat_area(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(&run(r, s, "sheetmetal.flat_pattern", json!({})))["area"]
        .as_f64()
        .unwrap()
}

/// One millimetre of a flange: a quarter ring of radii 2 and 4 and the leg.
fn cross_section() -> f64 {
    PI / 4.0 * ((R + T) * (R + T) - R * R) + LEG * T
}

#[test]
fn an_overlapping_corner_adds_the_two_leg_tabs_to_the_solid_and_the_blank() {
    for gap in [0.0, 0.5] {
        let (r, mut s, a, b) = two_flanges(90.0);
        let before = volume(&r, &mut s);
        let area_before = flat_area(&r, &mut s);
        let full = 100.0 * 50.0 * T + 150.0 * cross_section();
        assert!((before - full).abs() < 1e-2, "{before} want {full}");
        let c = ok(&run(
            &r,
            &mut s,
            "feature.add_corner",
            json!({"flange1": a, "flange2": b, "kind": "overlap", "gap": gap}),
        ))
        .clone();
        assert!(c["feature"].as_i64().is_some(), "{c}");
        // flange a's leg runs r + t = 4 past the corner, flange b's leg r - g towards it
        let tabs = ((R + T) + (R - gap)) * LEG;
        let got = volume(&r, &mut s);
        let want = full + tabs * T;
        assert!((got - want).abs() < 1e-2, "gap {gap}: {got} want {want}");
        let area = flat_area(&r, &mut s);
        assert!(
            (area - (area_before + tabs)).abs() < 1e-9,
            "{area} want {}",
            area_before + tabs
        );
        // the tab ends flush with the outer face of the other wall: the box is still 104 by 54
        // in plan less nothing, and one solid
        let bb = body(&r, &mut s);
        assert_eq!(bb["solids"], json!(1), "{bb}");
        assert!((bb["bbox"]["max"][0].as_f64().unwrap() - 104.0).abs() < 1e-4);
        assert!((bb["bbox"]["min"][1].as_f64().unwrap() + 4.0).abs() < 1e-4);
    }
}

#[test]
fn a_seam_wider_than_the_radius_cuts_the_under_flange_back() {
    let (r, mut s, a, b) = two_flanges(90.0);
    let full = volume(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_corner",
        json!({"flange1": b, "flange2": a, "kind": "overlap", "gap": 3}),
    ));
    // b overlaps: its leg gets r + t; a has no tab and loses g - r = 1 of its whole cross-section
    let want = full + (R + T) * LEG * T - (3.0 - R) * cross_section();
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    let p = ok(&run(&r, &mut s, "sheetmetal.flat_pattern", json!({}))).clone();
    assert!(p["area"].as_f64().unwrap() > 0.0);
}

#[test]
fn an_overlapping_corner_on_flanges_not_at_90_degrees_or_with_a_relief_is_refused() {
    let (r, mut s, a, b) = two_flanges(80.0);
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_corner",
        json!({"flange1": a, "flange2": b, "kind": "overlap"}),
    ));
    assert!(e.contains("bent 90 degrees"), "{e}");
    let (r, mut s, a, b) = two_flanges(90.0);
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_corner",
        json!({"flange1": a, "flange2": b, "kind": "overlap", "relief": "square"}),
    ));
    assert!(e.contains("no corner relief"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_corner",
        json!({"flange1": a, "flange2": b, "kind": "lapped"}),
    ));
    assert!(e.contains("`overlap`"), "{e}");
}

#[test]
fn an_overlapping_corner_is_undone_and_survives_save_and_reopen() {
    let (r, mut s, a, b) = two_flanges(90.0);
    let full = volume(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_corner",
        json!({"flange1": a, "flange2": b, "kind": "overlap"}),
    ));
    let with = volume(&r, &mut s);
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!((volume(&r, &mut s) - full).abs() < 1e-6);
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!((volume(&r, &mut s) - with).abs() < 1e-6);
    let dir = std::env::temp_dir().join(format!("sf-overlap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    s.project_dir = Some(dir.clone());
    ok(&run(&r, &mut s, "document.save", json!({"path": "o"})));
    let (r2, mut s2) = setup();
    s2.project_dir = Some(dir.clone());
    ok(&run(
        &r2,
        &mut s2,
        "document.open",
        json!({"path": "o.sforge"}),
    ));
    assert!((volume(&r2, &mut s2) - with).abs() < 1e-6);
    let _ = std::fs::remove_dir_all(&dir);
}
