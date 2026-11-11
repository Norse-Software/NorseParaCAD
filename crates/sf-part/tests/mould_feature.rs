#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Mould split: the core and cavity of a block round a body. Volumes come from the box sizes
//! worked out here, the draft check from the slope of a cone.

mod common;

use std::f64::consts::PI;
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

fn first_error(r: &CommandRegistry, s: &mut Session) -> String {
    ok(&run(r, s, "part.rebuild", json!({})))["errors"][0]["message"]
        .as_str()
        .unwrap_or("")
        .to_owned()
}

/// A box 40 x 30 x 20 from the origin.
fn block(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    ));
}

fn mould(r: &CommandRegistry, s: &mut Session, args: Value) -> Value {
    let v = run(r, s, "feature.add_mould_split", args);
    ok(&v);
    assert_eq!(v["result"]["built"], json!(true), "{v}");
    v
}

#[test]
fn the_two_halves_are_the_block_cut_at_the_plane_less_the_part() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    mould(
        &r,
        &mut s,
        json!({"plane": "XY", "offset": 12, "margin": 10}),
    );
    // the block is 60 x 50 x 40 from z = -10 to 30; the part is 40 x 30 from z = 0 to 20
    let cavity = 60.0 * 50.0 * (30.0 - 12.0) - 40.0 * 30.0 * (20.0 - 12.0);
    let core = 60.0 * 50.0 * (12.0 + 10.0) - 40.0 * 30.0 * 12.0;
    assert!(near(volume_of(&r, &mut s, "Mould Cavity"), cavity));
    assert!(near(volume_of(&r, &mut s, "Mould Core"), core));
    assert!(near(cavity + core, 60.0 * 50.0 * 40.0 - 40.0 * 30.0 * 20.0));
    // the part stays
    assert!(near(volume_of(&r, &mut s, "Solid1"), 24000.0));
    assert_eq!(bodies(&r, &mut s).len(), 3);
    let rep = ok(&run(&r, &mut s, "mould.report", json!({}))).clone();
    let m = &rep["moulds"][0];
    assert!(near(m["block_volume"].as_f64().unwrap(), 120000.0));
    assert!(near(m["cavity_volume"].as_f64().unwrap(), cavity));
    assert_eq!(m["pull_direction"], json!([0.0, 0.0, 1.0]));
}

#[test]
fn the_shrink_makes_the_impression_larger_about_the_middle() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    mould(
        &r,
        &mut s,
        json!({"plane": "XY", "offset": 12, "margin": 10, "shrink": 0.01}),
    );
    // the part grows to 40.4 x 30.3 x 20.2 about (20, 15, 10): z from -0.1 to 20.1; the block
    // is 20 bigger than that: 60.4 x 50.3 from z = -10.1 to 30.1
    let (bxy, pxy) = (60.4 * 50.3, 40.4 * 30.3);
    let cavity = bxy * (30.1 - 12.0) - pxy * (20.1 - 12.0);
    let core = bxy * (12.0 + 10.1) - pxy * (12.0 + 0.1);
    assert!(
        near(volume_of(&r, &mut s, "Mould Cavity"), cavity),
        "{}",
        volume_of(&r, &mut s, "Mould Cavity")
    );
    assert!(near(volume_of(&r, &mut s, "Mould Core"), core));
    // the kept part is not enlarged
    assert!(near(volume_of(&r, &mut s, "Solid1"), 24000.0));
}

#[test]
fn a_sprue_is_a_cylinder_cut_from_the_cavity_half() {
    // beside the part, down to the parting plane: the whole cylinder
    let (r, mut s) = setup();
    block(&r, &mut s);
    mould(
        &r,
        &mut s,
        json!({"plane": "XY", "offset": 12, "margin": 10, "sprue_diameter": 6, "sprue_at": [-5, 15, 0]}),
    );
    let cavity = 60.0 * 50.0 * 18.0 - 40.0 * 30.0 * 8.0 - PI * 9.0 * 18.0;
    assert!(
        near(volume_of(&r, &mut s, "Mould Cavity"), cavity),
        "{}",
        volume_of(&r, &mut s, "Mould Cavity")
    );
    // over the middle of the part: only the 10 above the part is solid to cut
    let (r, mut s) = setup();
    block(&r, &mut s);
    mould(
        &r,
        &mut s,
        json!({"plane": "XY", "offset": 12, "margin": 10, "sprue_diameter": 6}),
    );
    let cavity = 60.0 * 50.0 * 18.0 - 40.0 * 30.0 * 8.0 - PI * 9.0 * 10.0;
    assert!(
        near(volume_of(&r, &mut s, "Mould Cavity"), cavity),
        "{}",
        volume_of(&r, &mut s, "Mould Cavity")
    );
}

#[test]
fn without_keep_part_only_the_halves_remain() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    mould(&r, &mut s, json!({"offset": 10, "keep_part": false}));
    let names: Vec<String> = bodies(&r, &mut s)
        .iter()
        .map(|b| b["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names, vec!["Mould Cavity", "Mould Core"]);
}

/// The side of a cone (base radius `r1`, top radius `r2`, height `h`) leans by atan((r1 - r2) / h).
fn cone_draft(r1: f64, r2: f64, h: f64) -> f64 {
    ((r1 - r2) / h).atan().to_degrees()
}

#[test]
fn the_draft_check_reads_the_lean_of_a_cone_against_the_pull() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cone", "a": 15, "b": 10, "c": 20}),
    ));
    // parted at its base: the whole cone is in the cavity half and is pulled up, narrowing
    mould(
        &r,
        &mut s,
        json!({"plane": "XY", "offset": 0, "min_draft": 1}),
    );
    let rep = ok(&run(&r, &mut s, "mould.report", json!({}))).clone();
    let m = &rep["moulds"][0];
    assert!(
        (m["worst_draft"].as_f64().unwrap() - cone_draft(15.0, 10.0, 20.0)).abs() < 1e-6,
        "{m}"
    );
    assert_eq!(m["faces_ok"], json!(2), "{m}");
    assert_eq!(m["faces_low_draft"], json!(0));
    assert_eq!(m["faces_undercut"], json!(0));
    assert!(m["problem_faces"].as_array().unwrap().is_empty());
}

#[test]
fn a_cone_that_widens_upward_is_an_undercut_for_the_same_pull() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cone", "a": 10, "b": 15, "c": 20}),
    ));
    mould(&r, &mut s, json!({"plane": "XY", "offset": 0}));
    let rep = ok(&run(&r, &mut s, "mould.report", json!({}))).clone();
    let m = &rep["moulds"][0];
    assert_eq!(m["faces_undercut"], json!(1), "{m}");
    assert!(
        (m["worst_draft"].as_f64().unwrap() - cone_draft(10.0, 15.0, 20.0)).abs() < 1e-6,
        "{m}"
    );
    let side = PI * (10.0 + 15.0) * (20.0_f64 * 20.0 + 25.0).sqrt();
    assert!(near(m["area_undercut"].as_f64().unwrap(), side), "{m}");
    assert_eq!(m["problem_faces"][0]["status"], json!("undercut"));
    assert_eq!(m["problem_faces"][0]["curved"], json!(true));
}

#[test]
fn a_leaning_wall_across_the_parting_plane_cannot_be_pulled_both_ways() {
    // the cone leans 14 degrees, but a wall over both halves faces against the pull of one of them
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cone", "a": 15, "b": 10, "c": 20}),
    ));
    mould(&r, &mut s, json!({"plane": "XY", "offset": 10}));
    let rep = ok(&run(&r, &mut s, "mould.report", json!({}))).clone();
    let m = &rep["moulds"][0];
    assert_eq!(m["faces_undercut"], json!(1), "{m}");
    let f = &m["problem_faces"][0];
    assert_eq!(f["side"], json!("crosses"));
    assert!(
        (f["draft"].as_f64().unwrap() + cone_draft(15.0, 10.0, 20.0)).abs() < 1e-6,
        "{f}"
    );
}

#[test]
fn walls_without_draft_and_faces_across_the_plane_are_reported() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    mould(
        &r,
        &mut s,
        json!({"plane": "XY", "offset": 10, "min_draft": 1}),
    );
    let rep = ok(&run(&r, &mut s, "mould.report", json!({}))).clone();
    let m = &rep["moulds"][0];
    // the top is in the cavity half and the bottom in the core half, both square to their pull;
    // the four walls cross the plane and have no draft
    assert_eq!(m["faces_ok"], json!(2), "{m}");
    assert_eq!(m["faces_low_draft"], json!(4), "{m}");
    assert!(near(
        m["area_low_draft"].as_f64().unwrap(),
        2.0 * (40.0 + 30.0) * 20.0
    ));
    let faces = m["problem_faces"].as_array().unwrap();
    assert_eq!(faces.len(), 4);
    assert!(
        faces
            .iter()
            .all(|f| f["side"] == "crosses" && f["status"] == "low_draft")
    );
    // a draft of 0.5 degrees passes a minimum of 0.4 but not 1
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cone", "a": 10.2, "b": 10, "c": 12}),
    ));
    let d = cone_draft(10.2, 10.0, 12.0);
    assert!(d > 0.9 && d < 1.0);
    mould(&r, &mut s, json!({"offset": 0, "min_draft": 1}));
    let m = ok(&run(&r, &mut s, "mould.report", json!({}))).clone();
    assert_eq!(m["moulds"][0]["faces_low_draft"], json!(1));
}

#[test]
fn mistakes_are_said_in_plain_english() {
    let (r, mut s) = setup();
    block(&r, &mut s);
    for (args, want) in [
        (json!({"plane": "Q"}), "there is no plane called `Q`"),
        (json!({"offset": 100}), "does not touch the part"),
        (json!({"shrink": 0.5}), "shrink is a fraction"),
        (json!({"body_name": "Nope"}), "no body called `Nope`"),
        (
            json!({"margin": 0}),
            "margin round the part must be positive",
        ),
        (
            json!({"sprue_diameter": -2}),
            "sprue diameter cannot be negative",
        ),
    ] {
        let (r, mut s) = setup();
        block(&r, &mut s);
        let v = run(&r, &mut s, "feature.add_mould_split", args.clone());
        ok(&v);
        let e = first_error(&r, &mut s);
        assert!(e.contains(want), "{args}: {e}");
    }
    let v = run(&r, &mut s, "feature.add_mould_split", json!({"plane": " "}));
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Say which plane"),
        "{v}"
    );
}

#[test]
fn the_mould_follows_a_parameter_and_survives_save_undo_and_rebuild() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "split", "expression": "12"}),
    ));
    block(&r, &mut s);
    mould(&r, &mut s, json!({"offset": "split", "margin": 10}));
    let cavity = |z: f64| 60.0 * 50.0 * (30.0 - z) - 40.0 * 30.0 * (20.0 - z);
    assert!(near(volume_of(&r, &mut s, "Mould Cavity"), cavity(12.0)));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "split", "expression": "15"}),
    ));
    assert!(near(volume_of(&r, &mut s, "Mould Cavity"), cavity(15.0)));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "split", "expression": "12"}),
    ));
    let dir: PathBuf = std::env::temp_dir().join(format!("sf-mould-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    s.project_dir = Some(dir.clone());
    ok(&run(&r, &mut s, "document.save", json!({"path": "mould"})));
    let mut t = Session::new();
    t.project_dir = Some(dir);
    ok(&run(
        &r,
        &mut t,
        "document.open",
        json!({"path": "mould.sforge"}),
    ));
    assert!(near(volume_of(&r, &mut t, "Mould Cavity"), cavity(12.0)));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(volume_of(&r, &mut s, "Mould Cavity"), cavity(15.0)));
    ok(&run(&r, &mut s, "session.redo", json!({})));
    ok(&run(&r, &mut s, "part.rebuild", json!({})));
    assert!(near(volume_of(&r, &mut s, "Mould Cavity"), cavity(12.0)));
}

fn solids_of(r: &CommandRegistry, s: &mut Session, name: &str) -> u64 {
    bodies(r, s)
        .iter()
        .find(|b| b["name"] == name)
        .unwrap_or_else(|| panic!("no body {name}"))["solids"]
        .as_u64()
        .unwrap()
}

/// The box 40 x 30 x 20 made into a lid: open at the bottom, walls and top 2 mm.
fn lid(r: &CommandRegistry, s: &mut Session) {
    block(r, s);
    ok(&run(
        r,
        s,
        "feature.add_shell",
        json!({"faces": [{"where": {"facing": "bottom"}}], "thickness": 2}),
    ));
}

#[test]
fn the_inside_of_a_lid_open_at_the_parting_plane_goes_to_the_core_not_floating_in_the_cavity() {
    let (r, mut s) = setup();
    lid(&r, &mut s);
    mould(
        &r,
        &mut s,
        json!({"plane": "XY", "offset": 0, "margin": 10}),
    );
    // the block is 60 x 50 x 40 from z = -10 to 30; the lid is 40 x 30 x 20 less its inside of
    // 36 x 26 x 18 (open at the bottom)
    let inside = 36.0 * 26.0 * 18.0;
    let lid_volume = 40.0 * 30.0 * 20.0 - inside;
    // the cavity is the upper half less the whole of the lid and its inside: the inside is not
    // cut away by the impression, but it is not held by the cavity either; it stands on the core
    let cavity = 60.0 * 50.0 * 30.0 - lid_volume - inside;
    let core = 60.0 * 50.0 * 10.0 + inside;
    assert!(near(volume_of(&r, &mut s, "Mould Cavity"), cavity));
    assert!(near(volume_of(&r, &mut s, "Mould Core"), core));
    // one solid in each half
    assert_eq!(solids_of(&r, &mut s, "Mould Cavity"), 1);
    assert_eq!(solids_of(&r, &mut s, "Mould Core"), 1);
    // nothing is lost: the halves still add up to the block less the lid
    assert!(near(cavity + core, 60.0 * 50.0 * 40.0 - lid_volume));
    let rep = ok(&run(&r, &mut s, "mould.report", json!({}))).clone();
    assert_eq!(rep["moulds"][0]["pieces_moved_to_core"], json!(1));
}

#[test]
fn a_lid_with_shrink_gives_one_solid_in_each_half_and_loses_no_material() {
    let (r, mut s) = setup();
    lid(&r, &mut s);
    mould(
        &r,
        &mut s,
        json!({"plane": "XY", "offset": 0, "margin": 10, "shrink": 0.006}),
    );
    assert_eq!(solids_of(&r, &mut s, "Mould Cavity"), 1);
    assert_eq!(solids_of(&r, &mut s, "Mould Core"), 1);
    let rep = ok(&run(&r, &mut s, "mould.report", json!({}))).clone();
    let m = &rep["moulds"][0];
    let sum = m["cavity_volume"].as_f64().unwrap() + m["core_volume"].as_f64().unwrap();
    let want = m["block_volume"].as_f64().unwrap() - m["impression_volume"].as_f64().unwrap();
    assert!((sum - want).abs() < 1e-6 * want, "{sum} against {want}");
}
