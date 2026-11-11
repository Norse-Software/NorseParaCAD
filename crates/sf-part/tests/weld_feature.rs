#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Welds: fillet beads between two flat faces and groove preparations, made through the
//! commands. The volumes are worked out here from the formulas (a^2 / 2 * L for a fillet bead,
//! the bevel triangle and the root gap setback for a groove), not read from the program.

mod common;

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn near(a: f64, b: f64) -> bool {
    common::near(a, b)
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

fn volume_of(r: &CommandRegistry, s: &mut Session, name: &str) -> f64 {
    bodies(r, s)
        .iter()
        .find(|b| b["name"] == name)
        .unwrap_or_else(|| panic!("no body {name}"))["volume"]
        .as_f64()
        .unwrap()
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

/// A base 80 x 60 x 4 with a block 20 x 20 x 10 standing on it at x 30..50, y 20..40. One body.
fn boss_on_base(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 80, "b": 60, "c": 4}),
    ));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 20, "b": 20, "c": 10, "origin": [30, 20, 4]}),
    ));
}

/// A tee: a base 60 x 40 x 6 and a wall 6 x 40 x 30 on it at x 27..33. One body.
fn tee(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 60, "b": 40, "c": 6}),
    ));
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 6, "b": 40, "c": 30, "origin": [27, 0, 6]}),
    ));
}

/// The right-hand joint edge of the tee, where the wall meets the top of the base.
fn tee_weld(leg: f64) -> Value {
    json!({
        "face1": {"near": [33, 20, 20]},
        "face2": {"near": [50, 20, 6]},
        "edges": [{"near": [33, 20, 6]}],
        "leg": leg,
    })
}

#[test]
fn a_fillet_weld_is_a_bead_of_a_squared_over_two_times_the_length() {
    let (r, mut s) = setup();
    tee(&r, &mut s);
    let before = total(&r, &mut s);
    let v = run(&r, &mut s, "feature.add_weld", tee_weld(4.0));
    ok(&v);
    assert_eq!(v["result"]["built"], json!(true), "{v}");
    // the bead is a body of its own: 4 x 4 / 2 x 40
    assert!(near(volume_of(&r, &mut s, "Weld"), 4.0 * 4.0 / 2.0 * 40.0));
    assert!(near(total(&r, &mut s), before + 320.0));
    let rep = ok(&run(&r, &mut s, "weld.report", json!({}))).clone();
    let w = &rep["welds"][0];
    assert!(near(w["nominal_volume"].as_f64().unwrap(), 320.0));
    assert!(near(w["volume"].as_f64().unwrap(), 320.0));
    assert!(near(w["throat"].as_f64().unwrap(), 4.0 / 2f64.sqrt()));
    assert!(near(w["angle"].as_f64().unwrap(), 90.0));
    assert!(near(w["mass"].as_f64().unwrap(), 320.0 * 7.85e-6));
    assert!(near(
        rep["total_mass_kg"].as_f64().unwrap(),
        320.0 * 7.85e-6
    ));
    assert_eq!(w["symbol"]["type"], json!("fillet"));
    assert_eq!(w["symbol"]["side"], json!("arrow"));
}

#[test]
fn the_bead_lies_in_the_corner_on_the_free_side_of_both_faces() {
    let (r, mut s) = setup();
    tee(&r, &mut s);
    ok(&run(&r, &mut s, "feature.add_weld", tee_weld(5.0)));
    let b = bodies(&r, &mut s)
        .into_iter()
        .find(|b| b["name"] == "Weld")
        .unwrap();
    let (lo, hi) = (&b["bbox"]["min"], &b["bbox"]["max"]);
    // x from the wall (33) out to 38, z from the base top (6) up to 11, y along the whole joint
    for (got, want) in [
        (&lo[0], 33.0),
        (&hi[0], 38.0),
        (&lo[1], 0.0),
        (&hi[1], 40.0),
        (&lo[2], 6.0),
        (&hi[2], 11.0),
    ] {
        assert!(near(got.as_f64().unwrap(), want), "{b}");
    }
}

#[test]
fn an_intermittent_weld_makes_pieces_of_the_length_at_the_pitch() {
    let (r, mut s) = setup();
    tee(&r, &mut s);
    let mut args = tee_weld(4.0);
    args["length"] = json!(10);
    args["pitch"] = json!(15);
    ok(&run(&r, &mut s, "feature.add_weld", args));
    // pieces start at 0, 15 and 30 on an edge 40 long: floor((40 - 10) / 15) + 1 = 3 of them
    assert!(near(volume_of(&r, &mut s, "Weld"), 3.0 * 8.0 * 10.0));
    let rep = ok(&run(&r, &mut s, "weld.report", json!({}))).clone();
    assert_eq!(rep["welds"][0]["pieces"], json!(3));
    assert!(near(rep["welds"][0]["length"].as_f64().unwrap(), 30.0));
    assert_eq!(rep["welds"][0]["symbol"]["pitch"], json!(15.0));
    assert_eq!(rep["welds"][0]["symbol"]["length"], json!(10.0));
}

#[test]
fn a_weld_all_round_a_block_is_mitred_at_the_corners() {
    let (r, mut s) = setup();
    boss_on_base(&r, &mut s);
    let a = 3.0;
    // the four joint edges, each with the face of the block it lies on
    let args = json!({
        "face1": {"near": [50, 30, 9]},
        "more_faces": [
            {"near": [30, 30, 9]},
            {"near": [40, 20, 9]},
            {"near": [40, 40, 9]},
        ],
        "face2": {"near": [10, 10, 4]},
        "edges": [
            {"near": [50, 30, 4]},
            {"near": [30, 30, 4]},
            {"near": [40, 20, 4]},
            {"near": [40, 40, 4]},
        ],
        "leg": a,
    });
    let v = run(&r, &mut s, "feature.add_weld", args);
    ok(&v);
    assert_eq!(v["result"]["built"], json!(true), "{v}");
    // the section is a triangle with legs a: at a distance s from the block its height is a - s,
    // and the mitred ring has the perimeter 80 + 8 s there
    let want = 80.0 * a * a / 2.0 + 4.0 * a * a * a / 3.0;
    let got = volume_of(&r, &mut s, "Weld");
    assert!((got - want).abs() < 1e-6 * want, "{got} vs {want}");
    // one ring: a single solid
    let rep = ok(&run(&r, &mut s, "weld.report", json!({}))).clone();
    assert_eq!(rep["welds"][0]["edges"], json!(4));
    // the nominal formula leaves the corners out
    assert!(near(
        rep["welds"][0]["nominal_volume"].as_f64().unwrap(),
        80.0 * a * a / 2.0
    ));
}

#[test]
fn a_join_weld_becomes_part_of_the_body() {
    let (r, mut s) = setup();
    tee(&r, &mut s);
    let before = total(&r, &mut s);
    let mut args = tee_weld(4.0);
    args["operation"] = json!("join");
    ok(&run(&r, &mut s, "feature.add_weld", args));
    assert_eq!(bodies(&r, &mut s).len(), 1);
    assert!(near(total(&r, &mut s), before + 320.0));
}

#[test]
fn two_separate_plates_are_welded_in_the_corner_between_them() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 60, "b": 40, "c": 6}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 6, "b": 40, "c": 30, "origin": [27, 0, 6], "operation": "new"}),
    ));
    assert_eq!(bodies(&r, &mut s).len(), 2);
    // the edge belongs to the upright plate: its bottom edge at x = 33
    let v = run(&r, &mut s, "feature.add_weld", tee_weld(3.0));
    ok(&v);
    assert_eq!(v["result"]["built"], json!(true), "{v}");
    assert!(near(volume_of(&r, &mut s, "Weld"), 3.0 * 3.0 / 2.0 * 40.0));
}

// ------------------------------------------------------------------ groove

/// A plate 60 x 40 x 10; the groove opens in its top, the end at x = 60.
fn plate(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 60, "b": 40, "c": 10}),
    ));
}

fn groove(bevel: f64, root: f64, gap: f64) -> Value {
    json!({
        "kind": "groove",
        "face": {"near": [30, 20, 10]},
        "edges": [{"near": [60, 20, 10]}],
        "bevel_angle": bevel,
        "root_face": root,
        "root_gap": gap,
    })
}

#[test]
fn a_groove_takes_out_the_bevel_triangle_and_the_set_back_of_the_gap() {
    let (r, mut s) = setup();
    plate(&r, &mut s);
    let before = total(&r, &mut s);
    let v = run(&r, &mut s, "feature.add_weld", groove(30.0, 2.0, 2.0));
    ok(&v);
    assert_eq!(v["result"]["built"], json!(true), "{v}");
    // thickness 10, land 2: the bevel is 8 deep and 8 tan 30 wide at the top; the end is set back 1
    let depth: f64 = 10.0 - 2.0;
    let per_length = 1.0 * 10.0 + 0.5 * depth * depth * 30f64.to_radians().tan();
    let removed = before - total(&r, &mut s);
    assert!(
        (removed - per_length * 40.0).abs() < 1e-6 * removed,
        "{removed} vs {}",
        per_length * 40.0
    );
    let rep = ok(&run(&r, &mut s, "weld.report", json!({}))).clone();
    assert!(near(
        rep["welds"][0]["nominal_volume"].as_f64().unwrap(),
        per_length * 40.0
    ));
    assert_eq!(rep["welds"][0]["symbol"]["type"], json!("bevel"));
    // the end is set back by half the gap: the plate now ends at 59
    let b = &bodies(&r, &mut s)[0];
    assert!(
        (b["bbox"]["max"][0].as_f64().unwrap() - 59.0).abs() < 1e-5,
        "{b}"
    );
}

#[test]
fn without_a_gap_the_groove_is_just_the_bevel() {
    let (r, mut s) = setup();
    plate(&r, &mut s);
    let before = total(&r, &mut s);
    ok(&run(&r, &mut s, "feature.add_weld", groove(45.0, 3.0, 0.0)));
    let want = 0.5 * 7.0 * 7.0 * 40.0; // tan 45 = 1
    let removed = before - total(&r, &mut s);
    assert!((removed - want).abs() < 1e-6 * want, "{removed} vs {want}");
}

#[test]
fn the_cut_away_wedge_can_be_kept_as_the_weld_body() {
    let (r, mut s) = setup();
    plate(&r, &mut s);
    let mut args = groove(30.0, 2.0, 2.0);
    args["bead"] = json!(true);
    ok(&run(&r, &mut s, "feature.add_weld", args));
    let want = (1.0 * 10.0 + 0.5 * 64.0 * 30f64.to_radians().tan()) * 40.0;
    assert!(near(volume_of(&r, &mut s, "Weld Prep"), want));
    assert!(near(total(&r, &mut s), 60.0 * 40.0 * 10.0));
}

#[test]
fn a_v_groove_is_a_bevel_on_each_of_two_plates() {
    let (r, mut s) = setup();
    // two plates 50 x 40 x 10 with a root gap of 2 between them: x 0..50 and x 52..102
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 50, "b": 40, "c": 10}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 50, "b": 40, "c": 10, "origin": [52, 0, 0], "operation": "new"}),
    ));
    let before = total(&r, &mut s);
    let one = json!({
        "kind": "groove", "bevel_angle": 30, "root_face": 2, "root_gap": 0, "bead": false,
        "face": {"near": [25, 20, 10]}, "edges": [{"near": [50, 20, 10]}],
    });
    let two = json!({
        "kind": "groove", "bevel_angle": 30, "root_face": 2, "root_gap": 0,
        "face": {"near": [77, 20, 10]}, "edges": [{"near": [52, 20, 10]}],
    });
    ok(&run(&r, &mut s, "feature.add_weld", one));
    ok(&run(&r, &mut s, "feature.add_weld", two));
    let each = 0.5 * 64.0 * 30f64.to_radians().tan() * 40.0;
    assert!(near(before - total(&r, &mut s), 2.0 * each));
}

// ------------------------------------------------------------------ errors

#[test]
fn mistakes_are_said_in_plain_english() {
    let (r, mut s) = setup();
    tee(&r, &mut s);
    let msg = |v: &Value| v["error"]["message"].as_str().unwrap_or("").to_owned();
    // no faces
    let v = run(
        &r,
        &mut s,
        "feature.add_weld",
        json!({"edges": [{"near": [33, 20, 6]}]}),
    );
    assert_eq!(v["ok"], json!(false));
    assert!(msg(&v).contains("face1"), "{v}");
    // no edges
    let v = run(
        &r,
        &mut s,
        "feature.add_weld",
        json!({"face1": {"near": [33, 20, 20]}, "face2": {"near": [50, 20, 6]}}),
    );
    assert!(msg(&v).contains("edges"), "{v}");
    // a groove without its face
    let v = run(
        &r,
        &mut s,
        "feature.add_weld",
        json!({"kind": "groove", "edges": [{"near": [33, 20, 6]}]}),
    );
    assert!(msg(&v).contains("face"), "{v}");
    // a pitch shorter than the piece
    let mut args = tee_weld(3.0);
    args["length"] = json!(20);
    args["pitch"] = json!(10);
    ok(&run(&r, &mut s, "feature.add_weld", args));
    assert!(first_error(&r, &mut s).contains("pitch"));
}

#[test]
fn a_leg_that_is_not_positive_is_refused() {
    let (r, mut s) = setup();
    tee(&r, &mut s);
    let mut args = tee_weld(3.0);
    args["leg"] = json!(-1);
    ok(&run(&r, &mut s, "feature.add_weld", args));
    assert!(first_error(&r, &mut s).contains("leg size must be positive"));
}

#[test]
fn an_edge_that_is_not_in_the_corner_is_refused() {
    let (r, mut s) = setup();
    tee(&r, &mut s);
    let mut args = tee_weld(3.0);
    args["edges"] = json!([{"near": [0, 20, 6]}]);
    ok(&run(&r, &mut s, "feature.add_weld", args));
    let e = first_error(&r, &mut s);
    assert!(e.contains("does not lie on"), "{e}");
}

#[test]
fn a_root_face_as_thick_as_the_plate_is_refused() {
    let (r, mut s) = setup();
    plate(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_weld",
        groove(30.0, 10.0, 0.0),
    ));
    let e = first_error(&r, &mut s);
    assert!(e.contains("root face"), "{e}");
}

// ------------------------------------------------------------------ keeping

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-weld-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn round_trip(r: &CommandRegistry, s: &mut Session, name: &str) -> Session {
    let dir = temp_dir(name);
    s.project_dir = Some(dir.clone());
    ok(&run(r, s, "document.save", json!({"path": name})));
    let mut t = Session::new();
    t.project_dir = Some(dir);
    ok(&run(
        r,
        &mut t,
        "document.open",
        json!({"path": format!("{name}.sforge")}),
    ));
    t
}

#[test]
fn welds_survive_undo_redo_saving_and_changes_earlier_in_the_part() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "leg", "expression": "4"}),
    ));
    tee(&r, &mut s);
    let mut args = tee_weld(4.0);
    args["leg"] = json!("leg");
    args["tail"] = json!("135");
    args["all_around"] = json!(true);
    ok(&run(&r, &mut s, "feature.add_weld", args));
    assert!(near(volume_of(&r, &mut s, "Weld"), 320.0));
    // the parameter drives the leg
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "leg", "expression": "6"}),
    ));
    assert!(near(volume_of(&r, &mut s, "Weld"), 18.0 * 40.0));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "leg", "expression": "4"}),
    ));
    // saved and opened again
    let mut t = round_trip(&r, &mut s, "weld");
    assert!(near(volume_of(&r, &mut t, "Weld"), 320.0));
    let rep = ok(&run(&r, &mut t, "weld.report", json!({}))).clone();
    assert_eq!(rep["welds"][0]["symbol"]["tail"], json!("135"));
    assert_eq!(rep["welds"][0]["symbol"]["all_around"], json!(true));
    // undo takes the last change back (the leg), redo brings it again
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(volume_of(&r, &mut s, "Weld"), 18.0 * 40.0));
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!(near(volume_of(&r, &mut s, "Weld"), 320.0));
    // undoing the weld itself leaves the tee alone
    let (r2, mut s2) = setup();
    tee(&r2, &mut s2);
    ok(&run(&r2, &mut s2, "feature.add_weld", tee_weld(4.0)));
    assert_eq!(bodies(&r2, &mut s2).len(), 2);
    ok(&run(&r2, &mut s2, "session.undo", json!({})));
    assert_eq!(bodies(&r2, &mut s2).len(), 1);
    ok(&run(&r2, &mut s2, "session.redo", json!({})));
    assert_eq!(bodies(&r2, &mut s2).len(), 2);
    // rebuilding again gives the same part
    let again = total(&r, &mut s);
    ok(&run(&r, &mut s, "part.rebuild", json!({})));
    assert!(near(total(&r, &mut s), again));
}

#[test]
fn the_weld_finds_its_edge_again_when_the_wall_moves() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "wall", "expression": "30"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 60, "b": 40, "c": 6}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 6, "b": 40, "c": "wall", "origin": [27, 0, 6]}),
    ));
    ok(&run(&r, &mut s, "feature.add_weld", tee_weld(4.0)));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "wall", "expression": "50"}),
    ));
    assert!(near(volume_of(&r, &mut s, "Weld"), 320.0));
}
