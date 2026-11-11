#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Bend relief and hems, called the way an agent calls them. Volumes, areas and developed lengths
//! are worked out here from the geometry (boxes, ring sectors, the bend-allowance formula), not
//! taken from the crate: the relief notches of w x d x thickness leave the solid, and their
//! w x d leave the flat blank.

use std::f64::consts::PI;
use std::path::PathBuf;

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

/// A 100 x 50 plate of 2 mm steel, r = 2, K = 0.4, counter-clockwise from the origin: edge 0 is
/// the bottom (y = 0, x from 0 to 100).
fn plate() -> (CommandRegistry, Session) {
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
    (r, s)
}

fn body(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "part.measure", json!({})))["bodies"][0].clone()
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    body(r, s)["volume"].as_f64().unwrap()
}

fn flat(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "sheetmetal.flat_pattern", json!({}))).clone()
}

fn shoelace(points: &Value) -> f64 {
    let p: Vec<[f64; 2]> = points
        .as_array()
        .unwrap()
        .iter()
        .map(|q| [q[0].as_f64().unwrap(), q[1].as_f64().unwrap()])
        .collect();
    let n = p.len();
    let mut a = 0.0;
    for i in 0..n {
        let (u, v) = (p[i], p[(i + 1) % n]);
        a += u[0] * v[1] - v[0] * u[1];
    }
    a.abs() / 2.0
}

const T: f64 = 2.0;
/// the neutral line of a quarter turn on r = 2, t = 2, K = 0.4
fn ba90() -> f64 {
    PI / 2.0 * (2.0 + 0.4 * 2.0)
}

/// plate + a 90 degree bend (a quarter of a ring of radii 2 and 4) + the leg, across `w`
fn flange_volume(w: f64, leg: f64) -> f64 {
    100.0 * 50.0 * T + w * PI / 4.0 * (16.0 - 4.0) + leg * T * w
}

fn flange(r: &CommandRegistry, s: &mut Session, extra: Value) -> Value {
    let mut args = json!({"edge": {"index": 0}, "length": 10});
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    run(r, s, "feature.add_flange", args)
}

#[test]
fn a_rectangular_relief_removes_two_notches_from_the_solid_and_the_blank() {
    let (r, mut s) = plate();
    // x from 20 to 60; reliefs 3 wide and 5 deep on both sides: x 17..20 and 60..63, y 0..5
    ok(&flange(
        &r,
        &mut s,
        json!({"offset": 20, "width": 40, "relief": "rectangular", "relief_width": 3, "relief_depth": 5}),
    ));
    let want = flange_volume(40.0, 10.0) - 2.0 * (3.0 * 5.0 * T);
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-3, "{got} want {want}");
    // the blank: plate + flange blank (width x (allowance + leg)) - the two notches
    let f = flat(&r, &mut s);
    let want_area = 100.0 * 50.0 + 40.0 * (ba90() + 10.0) - 2.0 * 15.0;
    assert!(
        (f["area"].as_f64().unwrap() - want_area).abs() < 1e-6,
        "{f}"
    );
    // the outline is one polygon that has the notches in it: its own area is the same
    let outline_area = shoelace(&f["outline"]);
    assert!((outline_area - want_area).abs() < 1e-6, "{outline_area}");
    let corners = f["outline"].as_array().unwrap();
    let has = |x: f64, y: f64| {
        corners.iter().any(|p| {
            (p[0].as_f64().unwrap() - x).abs() < 1e-9 && (p[1].as_f64().unwrap() - y).abs() < 1e-9
        })
    };
    for (x, y) in [(17.0, 5.0), (20.0, 5.0), (60.0, 5.0), (63.0, 5.0)] {
        assert!(
            has(x, y),
            "({x}, {y}) is a corner of the outline: {corners:?}"
        );
    }
    assert_eq!(f["relief_cutouts"].as_array().unwrap().len(), 2);
    // the bend does not change: still one bend with the allowance of the table
    assert!((f["bend_table"][0]["allowance"].as_f64().unwrap() - ba90()).abs() < 1e-9);
}

#[test]
fn a_relief_next_to_the_corner_is_only_as_wide_as_the_plate_that_is_left() {
    let (r, mut s) = plate();
    // from 2 to 40: the start side has 2 mm of edge left, the end side 3 + room
    ok(&flange(
        &r,
        &mut s,
        json!({"offset": 2, "width": 38, "relief": "rectangular", "relief_width": 3, "relief_depth": 4}),
    ));
    let want = flange_volume(38.0, 10.0) - (2.0 + 3.0) * 4.0 * T;
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-3, "{got} want {want}");
    let f = flat(&r, &mut s);
    let want_area = 5000.0 + 38.0 * (ba90() + 10.0) - 5.0 * 4.0;
    assert!((f["area"].as_f64().unwrap() - want_area).abs() < 1e-6);
}

#[test]
fn a_flange_across_the_whole_edge_has_nothing_to_relieve() {
    let (r, mut s) = plate();
    ok(&flange(
        &r,
        &mut s,
        json!({"relief": "rectangular", "relief_width": 3, "relief_depth": 5}),
    ));
    let got = volume(&r, &mut s);
    assert!((got - flange_volume(100.0, 10.0)).abs() < 1e-3, "{got}");
    assert_eq!(flat(&r, &mut s)["relief_cutouts"], json!([]));
}

#[test]
fn the_default_relief_is_none_and_its_size_is_the_thickness() {
    let (r, mut s) = plate();
    ok(&flange(&r, &mut s, json!({"offset": 20, "width": 40})));
    assert!((volume(&r, &mut s) - flange_volume(40.0, 10.0)).abs() < 1e-3);
    // with a kind and no sizes: 2 x 2 notches
    let (r, mut s) = plate();
    ok(&flange(
        &r,
        &mut s,
        json!({"offset": 20, "width": 40, "relief": "rectangular"}),
    ));
    let want = flange_volume(40.0, 10.0) - 2.0 * (2.0 * 2.0 * T);
    assert!((volume(&r, &mut s) - want).abs() < 1e-3);
}

#[test]
fn a_round_relief_is_a_slot_with_a_half_round_bottom_drawn_in_24_pieces() {
    let (r, mut s) = plate();
    ok(&flange(
        &r,
        &mut s,
        json!({"offset": 20, "width": 40, "relief": "round", "relief_width": 4, "relief_depth": 5}),
    ));
    // one notch: a rectangle 4 wide and 3 deep and a half circle of radius 2 drawn as 24
    // straight pieces (a fan of 24 triangles of 1/2 rho^2 sin(pi/24) from the centre)
    let rho: f64 = 2.0;
    let notch = 4.0 * 3.0 + 24.0 * 0.5 * rho * rho * (PI / 24.0).sin();
    assert!(notch < 12.0 + PI * rho * rho / 2.0 && notch > 12.0 + 0.99 * PI * rho * rho / 2.0);
    let want = flange_volume(40.0, 10.0) - 2.0 * notch * T;
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-3, "{got} want {want}");
    let f = flat(&r, &mut s);
    let want_area = 5000.0 + 40.0 * (ba90() + 10.0) - 2.0 * notch;
    assert!((f["area"].as_f64().unwrap() - want_area).abs() < 1e-6);
    assert!((shoelace(&f["outline"]) - want_area).abs() < 1e-6);
    // the deepest point of the slot is 5 mm into the plate
    let low = f["outline"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p[0].as_f64().unwrap() > 15.9 && p[0].as_f64().unwrap() < 20.1)
        .map(|p| p[1].as_f64().unwrap())
        .fold(f64::MIN, f64::max);
    assert!((low - 5.0).abs() < 1e-9, "{low}");
}

#[test]
fn a_relief_that_does_not_fit_or_collides_is_refused_and_leaves_the_part_alone() {
    let (r, mut s) = plate();
    let before = volume(&r, &mut s);
    // 60 deep in a plate that is 50 deep
    let e = refused(&flange(
        &r,
        &mut s,
        json!({"offset": 20, "width": 40, "relief": "rectangular", "relief_width": 3, "relief_depth": 60}),
    ));
    assert!(e.contains("does not fit"), "{e}");
    // a round relief deeper than half of its width only
    let e = refused(&flange(
        &r,
        &mut s,
        json!({"offset": 20, "width": 40, "relief": "round", "relief_width": 10, "relief_depth": 4}),
    ));
    assert!(e.contains("half"), "{e}");
    let e = refused(&flange(
        &r,
        &mut s,
        json!({"offset": 20, "width": 40, "relief": "triangular"}),
    ));
    assert!(e.contains("rectangular"), "{e}");
    let e = refused(&flange(
        &r,
        &mut s,
        json!({"offset": 20, "width": 40, "relief": "rectangular", "relief_width": 0}),
    ));
    assert!(e.contains("width"), "{e}");
    assert!((volume(&r, &mut s) - before).abs() < 1e-9);
    // two flanges on one edge 2 mm apart cannot both have 3 mm reliefs
    ok(&flange(&r, &mut s, json!({"offset": 0, "width": 30})));
    let e = refused(&flange(
        &r,
        &mut s,
        json!({"offset": 32, "width": 30, "relief": "rectangular", "relief_width": 3}),
    ));
    assert!(e.contains("would run under flange"), "{e}");
    // 5 apart: the two reliefs of 3 would meet inside the gap, but the first flange has none
    ok(&flange(
        &r,
        &mut s,
        json!({"offset": 40, "width": 20, "relief": "rectangular", "relief_width": 3}),
    ));
}

#[test]
fn a_relief_is_a_feature_field_that_can_be_changed_afterwards() {
    let (r, mut s) = plate();
    let made = ok(&flange(&r, &mut s, json!({"offset": 20, "width": 40}))).clone();
    let id = made["feature"].as_i64().unwrap();
    assert!((volume(&r, &mut s) - flange_volume(40.0, 10.0)).abs() < 1e-3);
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"relief": "rectangular", "relief_width": 3, "relief_depth": 5}}),
    ));
    let want = flange_volume(40.0, 10.0) - 2.0 * 15.0 * T;
    assert!((volume(&r, &mut s) - want).abs() < 1e-3);
}

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sf-relief-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn the_dxf_outline_goes_round_the_relief_notches() {
    let (r, mut s) = plate();
    ok(&flange(
        &r,
        &mut s,
        json!({"offset": 20, "width": 40, "relief": "rectangular", "relief_width": 3, "relief_depth": 5}),
    ));
    let d = dir("dxf");
    s.project_dir = Some(d.clone());
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.export_dxf",
        json!({"path": "relief"}),
    ));
    let text = std::fs::read_to_string(d.join("relief.dxf")).unwrap();
    // the vertices of the polyline: group codes 10 and 20 in the LWPOLYLINE
    let rows: Vec<(i32, String)> = text
        .lines()
        .collect::<Vec<_>>()
        .chunks(2)
        .filter_map(|c| Some((c[0].trim().parse().ok()?, c.get(1)?.trim().to_owned())))
        .collect();
    let mut poly = Vec::new();
    let mut inside = false;
    let mut x = 0.0;
    for (code, v) in rows {
        match code {
            0 => inside = v == "LWPOLYLINE",
            10 if inside => x = v.parse().unwrap(),
            20 if inside => poly.push([x, v.parse::<f64>().unwrap()]),
            _ => {}
        }
    }
    let mut a = 0.0;
    for i in 0..poly.len() {
        let (u, v) = (poly[i], poly[(i + 1) % poly.len()]);
        a += u[0] * v[1] - v[0] * u[1];
    }
    let want = 5000.0 + 40.0 * (ba90() + 10.0) - 30.0;
    assert!(
        (a.abs() / 2.0 - want).abs() < 1e-4,
        "{} {want}",
        a.abs() / 2.0
    );
    assert!(
        poly.iter()
            .any(|p| (p[0] - 17.0).abs() < 1e-6 && (p[1] - 5.0).abs() < 1e-6)
    );
}

// ------------------------------------------------------------------------ hems

fn hem(r: &CommandRegistry, s: &mut Session, extra: Value) -> Value {
    let mut args = json!({"edge": {"index": 0}, "length": 15});
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    run(r, s, "feature.add_hem", args)
}

#[test]
fn a_closed_hem_folds_the_edge_flat_back_on_the_plate() {
    let (r, mut s) = plate();
    ok(&hem(&r, &mut s, json!({})));
    // the radius is 0: the bend is half of a disc of radius t across 100, and the leg lies on
    // the plate (15 x 2 x 100)
    let want = 100.0 * 50.0 * T + 100.0 * PI * T * T / 2.0 + 15.0 * T * 100.0;
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-3, "{got} want {want}");
    // the return leg lies on the top face: the highest point is 2 t above the underside
    let top = body(&r, &mut s)["bbox"]["max"][2].as_f64().unwrap();
    assert!((top - 2.0 * T).abs() < 1e-6, "{top}");
    // developed length: the leg + the allowance of 180 degrees on r = 0, K = 0.4, t = 2
    let developed = 15.0 + PI * (0.0 + 0.4 * T);
    let f = flat(&r, &mut s);
    assert!((f["blank"]["height"].as_f64().unwrap() - (50.0 + developed)).abs() < 1e-9);
    assert!((f["bend_table"][0]["angle"].as_f64().unwrap() - 180.0).abs() < 1e-12);
    assert!((f["bend_table"][0]["allowance"].as_f64().unwrap() - PI * 0.8).abs() < 1e-9);
    assert!((f["area"].as_f64().unwrap() - 100.0 * (50.0 + developed)).abs() < 1e-6);
}

#[test]
fn an_open_hem_is_a_bend_of_180_less_the_gap_angle() {
    let (r, mut s) = plate();
    ok(&hem(
        &r,
        &mut s,
        json!({"kind": "open", "gap_angle": 30, "length": 12}),
    ));
    // radius 2 (the sheet's): a sector of 150 degrees of the ring 2..4 across 100, and the leg
    let want = 100.0 * 50.0 * T + 100.0 * (150.0 / 360.0) * PI * (16.0 - 4.0) + 12.0 * T * 100.0;
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-3, "{got} want {want}");
    let ba = 150.0_f64.to_radians() * (2.0 + 0.4 * T);
    let f = flat(&r, &mut s);
    assert!((f["blank"]["height"].as_f64().unwrap() - (50.0 + ba + 12.0)).abs() < 1e-9);
    assert!((f["bend_table"][0]["angle"].as_f64().unwrap() - 150.0).abs() < 1e-12);
    assert!((f["bend_table"][0]["allowance"].as_f64().unwrap() - ba).abs() < 1e-9);
    // a given radius is used by a closed hem too: the leg then stands 2 r off the plate
    let (r, mut s) = plate();
    ok(&hem(&r, &mut s, json!({"radius": 1})));
    let top = body(&r, &mut s)["bbox"]["max"][2].as_f64().unwrap();
    // the plate's top (2) + 2 r (gap) + t (the leg) = 6
    assert!((top - (T + 2.0 + T)).abs() < 1e-6, "{top}");
}

#[test]
fn a_hem_with_the_wrong_gap_for_its_kind_is_refused() {
    let (r, mut s) = plate();
    let e = refused(&hem(&r, &mut s, json!({"gap_angle": 10})));
    assert!(e.contains("closed hem has no gap"), "{e}");
    let e = refused(&hem(&r, &mut s, json!({"kind": "open"})));
    assert!(e.contains("gap angle"), "{e}");
    let e = refused(&hem(&r, &mut s, json!({"kind": "open", "gap_angle": 180})));
    assert!(e.contains("below 180"), "{e}");
    let e = refused(&hem(&r, &mut s, json!({"kind": "teardrop"})));
    assert!(e.contains("closed"), "{e}");
    let e = refused(&hem(&r, &mut s, json!({"length": 0})));
    assert!(e.contains("length"), "{e}");
    // nothing was added
    assert!((volume(&r, &mut s) - 100.0 * 50.0 * T).abs() < 1e-6);
}

#[test]
fn a_hem_on_part_of_an_edge_and_a_flange_beside_it_share_the_edge() {
    let (r, mut s) = plate();
    ok(&hem(
        &r,
        &mut s,
        json!({"offset": 0, "width": 40, "length": 10}),
    ));
    ok(&flange(
        &r,
        &mut s,
        json!({"offset": 40, "width": 60, "length": 10}),
    ));
    // hem: half disc across 40 + leg 10 x 2 x 40; flange: a quarter ring across 60 + leg
    let want = 100.0 * 50.0 * T
        + 40.0 * PI * T * T / 2.0
        + 10.0 * T * 40.0
        + 60.0 * PI / 4.0 * 12.0
        + 10.0 * T * 60.0;
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-3, "{got} want {want}");
    // two bends in the table
    assert_eq!(flat(&r, &mut s)["bend_count"], json!(2));
}

#[test]
fn a_blank_word_in_a_relief_or_hem_feature_means_its_default() {
    // an open hem, then `kind` and the gap taken away: a closed hem again (radius 0)
    let (r, mut s) = plate();
    let made = ok(&hem(
        &r,
        &mut s,
        json!({"kind": "open", "gap_angle": 30, "length": 12}),
    ))
    .clone();
    let id = made["feature"].as_i64().unwrap();
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"kind": null, "gap_angle": null}}),
    ));
    let want = 100.0 * 50.0 * T + 100.0 * PI * T * T / 2.0 + 12.0 * T * 100.0;
    assert!((volume(&r, &mut s) - want).abs() < 1e-3);
    // a relief taken away the same way
    let (r, mut s) = plate();
    let made = ok(&flange(
        &r,
        &mut s,
        json!({"offset": 20, "width": 40, "relief": "rectangular", "relief_width": 3, "relief_depth": 5}),
    ))
    .clone();
    let id = made["feature"].as_i64().unwrap();
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"relief": null, "relief_width": null, "relief_depth": null}}),
    ));
    assert!((volume(&r, &mut s) - flange_volume(40.0, 10.0)).abs() < 1e-3);
}
