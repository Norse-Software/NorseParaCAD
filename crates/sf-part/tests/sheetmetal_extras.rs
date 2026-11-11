#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Contour flanges, corners, cut-outs, stamped forms, styles and the conversion of a box, called the
//! way an agent calls them. Volumes, areas and lengths are worked out here from the geometry (boxes,
//! ring sectors, the bend-allowance formula, a polygon area), not taken from the crate.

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

/// A 100 x 50 plate of 2 mm steel, r = 2, K = 0.4: edge 0 is the bottom (y = 0), edge 1 the right.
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

fn top(r: &CommandRegistry, s: &mut Session) -> f64 {
    body(r, s)["bbox"]["max"][2].as_f64().unwrap()
}

fn flat(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "sheetmetal.flat_pattern", json!({}))).clone()
}

/// the neutral line of a bend of `angle` degrees on r = 2, t = 2, K = 0.4
fn ba(angle: f64) -> f64 {
    angle.to_radians() * (2.0 + 0.4 * T)
}

/// area of one millimetre of a 90 degree bend (a quarter of a ring of radii 2 and 4)
fn bend_section() -> f64 {
    PI / 4.0 * (16.0 - 4.0)
}

// ------------------------------------------------------------------ contour flange

#[test]
fn a_contour_flange_from_profile_points_has_the_volume_and_developed_length_of_its_legs_and_bends()
{
    let (r, mut s) = plate();
    // up 20, then out 10: width 60 from x = 10
    let a = run(
        &r,
        &mut s,
        "feature.add_contour_flange",
        json!({"edge": {"index": 0}, "profile": [[0, 0], [0, 20], [10, 20]],
               "offset": 10, "width": 60}),
    );
    ok(&a);
    let w = 60.0;
    // two bends (each a quarter ring on r = 2) and legs of 20 and 10
    let want = 100.0 * 50.0 * T + w * (2.0 * bend_section() + (20.0 + 10.0) * T);
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    // the brim's top face is at t + r + 20 + (t + r) = 28
    assert!((top(&r, &mut s) - 28.0).abs() < 1e-4);
    // flat: the blank hangs below the plate by ba + 20 + ba + 10
    let p = flat(&r, &mut s);
    let developed = 2.0 * ba(90.0) + 30.0;
    assert!(
        (p["blank"]["min"][1].as_f64().unwrap() + developed).abs() < 1e-9,
        "{p}"
    );
    assert!(
        (p["area"].as_f64().unwrap() - (5000.0 + w * developed)).abs() < 1e-8,
        "{p}"
    );
    let bends = p["bend_table"].as_array().unwrap();
    assert_eq!(bends.len(), 2);
    assert_eq!(bends[0]["direction"], json!("up"));
    assert_eq!(bends[1]["direction"], json!("down"));
}

#[test]
fn a_contour_flange_from_a_sketch_square_to_the_edge_is_the_same_as_from_points() {
    let (r, mut s) = plate();
    // the profile is drawn in the YZ plane, which is square to the bottom edge
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "YZ"})))["sketch"].clone();
    // in the YZ plane the sketch's x runs along world y and its y along z: the profile starts on
    // the edge (y = 0) at the plate's top face (z = 2), goes up 20 and then outwards (negative y)
    ok(&run(
        &r,
        &mut s,
        "sketch.add_polyline",
        json!({"sketch": sk, "points": [[0, 2], [0, 22], [-10, 22]]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_contour_flange",
        json!({"edge": {"index": 0}, "sketch_id": sk}),
    ));
    let want = 100.0 * 50.0 * T + 100.0 * (2.0 * bend_section() + 30.0 * T);
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
}

#[test]
fn a_contour_flange_that_cannot_be_made_is_refused_in_plain_english() {
    let (r, mut s) = plate();
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_contour_flange",
        json!({"edge": {"index": 0}, "profile": [[0, 0], [10, 0], [10, 10]]}),
    ));
    assert!(e.contains("must leave the edge at an angle"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_contour_flange",
        json!({"edge": {"index": 0}}),
    ));
    assert!(e.contains("either `sketch_id` or `profile`"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_contour_flange",
        json!({"edge": {"index": 0}, "profile": [[0, 0], [0, 10]], "width": 500}),
    ));
    assert!(e.contains("wider than its edge"), "{e}");
    // a sketch with a circle, and one that does not start at the edge
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "YZ"})))["sketch"].clone();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_polyline",
        json!({"sketch": sk, "points": [[-5, 2], [-5, 22]]}),
    ));
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_contour_flange",
        json!({"edge": {"index": 0}, "sketch_id": sk}),
    ));
    assert!(e.contains("must start at the edge"), "{e}");
    // nothing was added
    assert_eq!(flat(&r, &mut s)["bend_count"], json!(0));
    assert!((volume(&r, &mut s) - 10000.0).abs() < 1e-6);
}

#[test]
fn a_contour_flange_is_undone_and_survives_save_and_reopen() {
    let (r, mut s) = plate();
    let before = volume(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_contour_flange",
        json!({"edge": {"index": 0}, "profile": [[0, 0], [0, 15], [8, 15]]}),
    ));
    let made = volume(&r, &mut s);
    assert!(made > before + 1000.0);
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!((volume(&r, &mut s) - before).abs() < 1e-6);
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!((volume(&r, &mut s) - made).abs() < 1e-6);
    // save, open in another session
    let dir = std::env::temp_dir().join(format!("sf-contour-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    s.project_dir = Some(dir.clone());
    ok(&run(&r, &mut s, "document.save", json!({"path": "c"})));
    let (r2, mut s2) = setup();
    s2.project_dir = Some(dir);
    ok(&run(
        &r2,
        &mut s2,
        "document.open",
        json!({"path": "c.sforge"}),
    ));
    assert!((volume(&r2, &mut s2) - made).abs() < 1e-6);
    let p = flat(&r2, &mut s2);
    assert_eq!(p["bend_count"], json!(2));
}

// ------------------------------------------------------------------ corner

fn two_flanges() -> (CommandRegistry, Session, i64, i64) {
    let (r, mut s) = plate();
    let a = ok(&run(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"index": 0}, "length": 10}),
    ))["feature"]
        .as_i64()
        .unwrap();
    let b = ok(&run(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"index": 1}, "length": 10}),
    ))["feature"]
        .as_i64()
        .unwrap();
    (r, s, a, b)
}

#[test]
fn an_open_corner_takes_half_the_gap_from_each_flange_in_the_solid_and_the_blank() {
    let (r, mut s, a, b) = two_flanges();
    let cross = bend_section() + 10.0 * T;
    let full = 100.0 * 50.0 * T + (100.0 + 50.0) * cross;
    assert!((volume(&r, &mut s) - full).abs() < 1e-2);
    let area_full = flat(&r, &mut s)["area"].as_f64().unwrap();
    ok(&run(
        &r,
        &mut s,
        "feature.add_corner",
        json!({"flange1": a, "flange2": b, "kind": "open", "gap": 4}),
    ));
    // 2 mm leaves each flange: 4 mm of the cross-section in all
    let want = full - 4.0 * cross;
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    let p = flat(&r, &mut s);
    let leg_row = ba(90.0) + 10.0;
    assert!(
        (p["area"].as_f64().unwrap() - (area_full - 4.0 * leg_row)).abs() < 1e-8,
        "{p}"
    );
}

#[test]
fn a_closed_corner_changes_nothing_and_a_wrong_one_is_explained() {
    let (r, mut s, a, b) = two_flanges();
    let before = volume(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_corner",
        json!({"flange1": a, "flange2": b}),
    ));
    assert!((volume(&r, &mut s) - before).abs() < 1e-6);
    // the same pair again
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_corner",
        json!({"flange1": a, "flange2": b}),
    ));
    assert!(e.contains("have a corner already"), "{e}");
    let (r, mut s, a, b) = two_flanges();
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_corner",
        json!({"flange1": a, "flange2": b, "kind": "open"}),
    ));
    assert!(e.contains("needs a gap above 0"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_corner",
        json!({"flange1": a, "flange2": 99}),
    ));
    assert!(e.contains("no feature"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_corner",
        json!({"flange1": 1, "flange2": b}),
    ));
    assert!(e.contains("is not a flange"), "{e}");
}

// ------------------------------------------------------------------ cut-out

#[test]
fn a_cutout_across_the_bend_removes_the_plate_the_bend_and_the_leg_it_covers() {
    let (r, mut s) = plate();
    let f = ok(&run(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"index": 0}, "length": 20}),
    ))["feature"]
        .as_i64()
        .unwrap();
    let before = volume(&r, &mut s);
    // 10 wide, from 5 into the plate to 12 mm out across the flat blank: the whole bend zone
    // (ba = 4.398) and the leg beyond it
    ok(&run(
        &r,
        &mut s,
        "feature.add_sheet_cutout",
        json!({"flange": f, "s_start": 20, "width": 10, "y_start": -5, "length": 17}),
    ));
    let removed = 10.0 * 5.0 * T + 10.0 * bend_section() + 10.0 * (12.0 - ba(90.0)) * T;
    let got = volume(&r, &mut s);
    assert!(
        (before - got - removed).abs() < 1e-2,
        "{} want {removed}",
        before - got
    );
    // the flat blank loses 10 x 17
    let p = flat(&r, &mut s);
    let full = 5000.0 + 100.0 * (ba(90.0) + 20.0);
    assert!(
        (p["area"].as_f64().unwrap() - (full - 170.0)).abs() < 1e-8,
        "{p}"
    );
    assert_eq!(p["holes"].as_array().unwrap().len(), 1);
}

#[test]
fn a_cutout_that_ends_inside_the_bend_takes_the_part_of_the_bend_its_flat_length_covers() {
    let (r, mut s) = plate();
    let f = ok(&run(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"index": 0}, "length": 20}),
    ))["feature"]
        .as_i64()
        .unwrap();
    let before = volume(&r, &mut s);
    // from 1 to 3 mm of the bend zone's 4.398: 2 / ba of the quarter ring, 10 wide
    ok(&run(
        &r,
        &mut s,
        "feature.add_sheet_cutout",
        json!({"flange": f, "s_start": 40, "width": 10, "y_start": 1, "length": 2}),
    ));
    let removed = 10.0 * bend_section() * (2.0 / ba(90.0));
    let got = volume(&r, &mut s);
    assert!(
        (before - got - removed).abs() < 5e-2,
        "{} want {removed}",
        before - got
    );
}

#[test]
fn cutouts_that_are_not_holes_are_refused_with_the_reason() {
    let (r, mut s) = plate();
    let f = ok(&run(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"index": 0}, "length": 20}),
    ))["feature"]
        .as_i64()
        .unwrap();
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_sheet_cutout",
        json!({"flange": f, "width": 5, "y_start": 10, "length": 30}),
    ));
    assert!(e.contains("runs past the end of the flange"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_sheet_cutout",
        json!({"flange": f, "s_start": 98, "width": 5, "length": 5}),
    ));
    assert!(e.contains("sticks out at the side"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_sheet_cutout",
        json!({"flange": f, "width": -1, "length": 5}),
    ));
    assert!(e.contains("width and a length above 0"), "{e}");
}

// ------------------------------------------------------------------ forms

#[test]
fn a_dimple_rises_by_its_height_and_keeps_the_volume() {
    let (r, mut s) = plate();
    ok(&run(
        &r,
        &mut s,
        "feature.add_sheet_form",
        json!({"kind": "dimple", "x": 50, "y": 25, "size": 14, "height": 3}),
    ));
    // pressed in from below: the same cone leaves at the underside, so the volume is the plate's
    let got = volume(&r, &mut s);
    assert!((got - 100.0 * 50.0 * T).abs() < 1e-2, "{got}");
    assert!((top(&r, &mut s) - (T + 3.0)).abs() < 1e-4);
    let p = flat(&r, &mut s);
    assert_eq!(p["form_marks"].as_array().unwrap().len(), 1);
    assert!((p["area"].as_f64().unwrap() - 5000.0).abs() < 1e-9);
}

#[test]
fn a_bead_rises_by_its_height_and_keeps_the_volume() {
    let (r, mut s) = plate();
    ok(&run(
        &r,
        &mut s,
        "feature.add_sheet_form",
        json!({"kind": "bead", "x": 50, "y": 25, "size": 10, "length": 40, "height": 2, "rotation": 30}),
    ));
    let got = volume(&r, &mut s);
    assert!((got - 100.0 * 50.0 * T).abs() < 1e-2, "{got}");
    assert!((top(&r, &mut s) - (T + 2.0)).abs() < 1e-4);
}

#[test]
fn a_louvre_cuts_a_slot_and_stands_the_tab_up_by_its_angle() {
    let (r, mut s) = plate();
    ok(&run(
        &r,
        &mut s,
        "feature.add_sheet_form",
        json!({"kind": "louvre", "x": 50, "y": 20, "size": 20, "length": 15, "angle": 30}),
    ));
    // the tab (20 x 15 x 2) leaves the plate and comes back turned about the hinge edge on the
    // underside: the part of it that lies in the plate beside the hinge is counted once. In the
    // (y, z) section that part is the polygon A(0, 0), C(-t sin a, t cos a), F(-t tan(a/2), t),
    // E(0, t).
    let a = 30.0_f64.to_radians();
    let poly = [
        [0.0, 0.0],
        [-T * a.sin(), T * a.cos()],
        [-T * (a / 2.0).tan(), T],
        [0.0, T],
    ];
    let mut area = 0.0;
    for i in 0..4 {
        let (p, q) = (poly[i], poly[(i + 1) % 4]);
        area += p[0] * q[1] - q[0] * p[1];
    }
    let overlap = area.abs() / 2.0;
    let want = 100.0 * 50.0 * T - overlap * 20.0;
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-2, "{got} want {want}");
    // the far top corner of the tab: L sin a + t cos a above the underside
    let high = 15.0 * a.sin() + T * a.cos();
    assert!((top(&r, &mut s) - high).abs() < 1e-3, "{}", top(&r, &mut s));
}

#[test]
fn forms_off_the_plate_or_out_of_the_library_are_refused() {
    let (r, mut s) = plate();
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_sheet_form",
        json!({"kind": "dimple", "x": 3, "y": 25, "size": 14, "height": 3}),
    ));
    assert!(e.contains("does not lie wholly on the plate"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_sheet_form",
        json!({"kind": "rivet", "x": 50, "y": 25, "size": 14}),
    ));
    assert!(e.contains("not in the library"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "feature.add_sheet_form",
        json!({"kind": "dimple", "x": 50, "y": 25, "size": 6, "height": 3}),
    ));
    assert!(e.contains("needs a diameter above 6"), "{e}");
    let lib = ok(&run(&r, &mut s, "sheetmetal.form_library", json!({}))).clone();
    assert_eq!(lib["forms"].as_array().unwrap().len(), 3);
}

// ------------------------------------------------------------------ styles

#[test]
fn the_style_table_lists_every_material_and_a_changed_style_is_used_by_new_features() {
    let (r, mut s) = plate();
    let l = ok(&run(&r, &mut s, "sheetmetal.style_list", json!({}))).clone();
    assert_eq!(l["default_material"], json!("steel"));
    let styles = l["styles"].as_array().unwrap();
    assert_eq!(styles.len(), 5);
    let steel = styles.iter().find(|x| x["material"] == "steel").unwrap();
    assert_eq!(steel["k_middle"], json!(0.4));
    assert_eq!(steel["changed"], json!(false));
    // a wider relief for steel: 2 thicknesses wide, 3 deep
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.style_set",
        json!({"material": "steel", "relief": "rectangular", "relief_width": 2, "relief_depth": 3}),
    ));
    // a flange 60 wide from x = 20 with the style's relief: notches of 4 x 6 each side
    let before = {
        ok(&run(
            &r,
            &mut s,
            "feature.add_flange",
            json!({"edge": {"index": 0}, "length": 10, "offset": 20, "width": 60}),
        ));
        volume(&r, &mut s)
    };
    ok(&run(&r, &mut s, "session.undo", json!({})));
    ok(&run(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"index": 0}, "length": 10, "offset": 20, "width": 60, "relief": "style"}),
    ));
    let with = volume(&r, &mut s);
    assert!(
        (before - with - 2.0 * 4.0 * 6.0 * T).abs() < 1e-2,
        "{}",
        before - with
    );
    let l = ok(&run(&r, &mut s, "sheetmetal.style_list", json!({}))).clone();
    let steel = l["styles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["material"] == "steel")
        .unwrap()
        .clone();
    assert_eq!(steel["changed"], json!(true));
    assert_eq!(steel["relief_width"], json!(2.0));
    // reset
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.style_set",
        json!({"material": "steel", "reset": true}),
    ));
    let l = ok(&run(&r, &mut s, "sheetmetal.style_list", json!({}))).clone();
    assert_eq!(l["styles"][0]["changed"], json!(false));
}

#[test]
fn bad_styles_are_refused_and_a_bend_below_the_smallest_radius_is_warned() {
    let (r, mut s) = plate();
    let e = refused(&run(
        &r,
        &mut s,
        "sheetmetal.style_set",
        json!({"material": "steel", "k_middle": 0.9}),
    ));
    assert!(e.contains("middle-radius K-factor"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "sheetmetal.style_set",
        json!({"material": "lead", "k_small": 0.3}),
    ));
    assert!(e.contains("no material `lead`"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "sheetmetal.style_set",
        json!({"material": "steel"}),
    ));
    assert!(e.contains("at least one number"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "sheetmetal.style_set",
        json!({"material": "steel", "reset": true, "k_small": 0.3}),
    ));
    assert!(e.contains("do not give numbers"), "{e}");
    // steel asks for a radius of one thickness at least: 1 mm on 2 mm sheet is below it
    let v = run(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"index": 0}, "length": 10, "radius": 1}),
    );
    ok(&v);
    let w = v["warnings"].to_string();
    assert!(
        w.contains("below the smallest the style of steel allows"),
        "{v}"
    );
}

#[test]
fn a_sheet_without_a_radius_takes_the_smallest_radius_of_its_material() {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    // stainless wants 1.5 thicknesses
    let d = ok(&run(
        &r,
        &mut s,
        "sheetmetal.define",
        json!({"thickness": 2, "material": "stainless"}),
    ))
    .clone();
    assert_eq!(d["radius"], json!(3.0));
    // the K-factor of the add_base route takes it from the radius: r = 3 is 1.5 t (the middle row)
    let (r2, mut s2) = setup();
    ok(&run(&r2, &mut s2, "part.new", json!({})));
    ok(&run(
        &r2,
        &mut s2,
        "feature.add_sheet_base",
        json!({"points": [[0, 0], [50, 0], [50, 30], [0, 30]], "thickness": 2, "material": "stainless"}),
    ));
    let p = flat(&r2, &mut s2);
    assert_eq!(p["sheet"]["radius"], json!(3.0));
    assert_eq!(p["sheet"]["k_factor"], json!(0.42));
}

// ------------------------------------------------------------------ convert a box

fn boxed(r: &CommandRegistry, s: &mut Session, extra: Value) {
    ok(&run(r, s, "part.new", json!({})));
    let mut args = json!({"kind": "box", "a": 80, "b": 60, "c": 30, "origin": [10, 20, 5]});
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    ok(&run(r, s, "feature.add_primitive", args));
}

#[test]
fn a_box_becomes_a_tray_of_the_same_outer_size_with_walls_of_the_sheet_thickness() {
    let (r, mut s) = setup();
    boxed(&r, &mut s, json!({}));
    let c = ok(&run(
        &r,
        &mut s,
        "feature.convert_to_sheet_metal",
        json!({"thickness": 2, "radius": 2, "material": "steel"}),
    ))
    .clone();
    assert_eq!(c["features"].as_array().unwrap().len(), 5);
    let b = body(&r, &mut s);
    // same outer box
    for (i, (lo, hi)) in [(10.0, 90.0), (20.0, 80.0), (5.0, 35.0)].iter().enumerate() {
        assert!(
            (b["bbox"]["min"][i].as_f64().unwrap() - lo).abs() < 1e-4,
            "{b}"
        );
        assert!(
            (b["bbox"]["max"][i].as_f64().unwrap() - hi).abs() < 1e-4,
            "{b}"
        );
    }
    // volume: floor (80-8) x (60-8) x 2, four bends of a quarter ring across the inner lengths, walls
    // of 30 - t - r = 26 high; the walls meet at the corners without overlap
    let (w, d) = (80.0 - 8.0, 60.0 - 8.0);
    let leg = 30.0 - 4.0;
    let want = w * d * T + 2.0 * (w + d) * (bend_section() + leg * T);
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-1, "{got} want {want}");
    // the flat pattern of the tray: the floor and four flanges
    let p = flat(&r, &mut s);
    assert_eq!(p["bend_count"], json!(4));
    let row = ba(90.0) + leg;
    assert!(
        (p["area"].as_f64().unwrap() - (w * d + 2.0 * (w + d) * row)).abs() < 1e-3,
        "{p}"
    );
}

#[test]
fn a_box_with_the_bottom_open_bends_the_walls_down_and_a_corner_gap_rips_the_seams() {
    let (r, mut s) = setup();
    boxed(&r, &mut s, json!({}));
    ok(&run(
        &r,
        &mut s,
        "feature.convert_to_sheet_metal",
        json!({"thickness": 2, "radius": 2, "material": "steel", "open_face": "bottom", "corner_gap": 2}),
    ));
    let b = body(&r, &mut s);
    assert!(
        (b["bbox"]["min"][2].as_f64().unwrap() - 5.0).abs() < 1e-3,
        "{b}"
    );
    assert!(
        (b["bbox"]["max"][2].as_f64().unwrap() - 35.0).abs() < 1e-3,
        "{b}"
    );
    // each of the four seams is 2 wide: every wall loses 1 at both ends = 2 per wall
    let (w, d) = (72.0, 52.0);
    let leg = 26.0;
    let full = w * d * T + 2.0 * (w + d) * (bend_section() + leg * T);
    let want = full - 4.0 * 2.0 * (bend_section() + leg * T);
    let got = volume(&r, &mut s);
    assert!((got - want).abs() < 1e-1, "{got} want {want}");
}

#[test]
fn a_solid_that_is_not_a_plain_box_is_not_converted_and_the_part_is_left_as_it_was() {
    let (r, mut s) = setup();
    boxed(&r, &mut s, json!({}));
    // a hole makes it something else
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 5, "b": 10, "operation": "cut", "origin": [50, 50, 0]}),
    ));
    let e = refused(&run(
        &r,
        &mut s,
        "feature.convert_to_sheet_metal",
        json!({"thickness": 2}),
    ));
    assert!(e.contains("not a plain box"), "{e}");
    // the box and the hole are still the part: nothing was suppressed or added
    let b = body(&r, &mut s);
    assert!(
        (b["volume"].as_f64().unwrap() - (80.0 * 60.0 * 30.0 - PI * 25.0 * 5.0)).abs() < 1.0,
        "{b}"
    );
    // too thin a box for the walls
    let (r, mut s) = setup();
    boxed(&r, &mut s, json!({"a": 6, "b": 60, "c": 30}));
    let e = refused(&run(
        &r,
        &mut s,
        "feature.convert_to_sheet_metal",
        json!({"thickness": 2, "radius": 2}),
    ));
    assert!(e.contains("leave nothing for the floor"), "{e}");
    let e = refused(&run(
        &r,
        &mut s,
        "feature.convert_to_sheet_metal",
        json!({"thickness": 2, "open_face": "side"}),
    ));
    assert!(e.contains("`top` or `bottom`"), "{e}");
}
