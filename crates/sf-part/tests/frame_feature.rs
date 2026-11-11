#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Frames: structural members along sketch lines, mitred, coped or square, with a cut list. The
//! volumes and cut lengths are worked out here from the sections and the corner angles.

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

/// A sketch on XY with these lines.
fn lines(r: &CommandRegistry, s: &mut Session, list: &[([f64; 2], [f64; 2])]) -> i64 {
    let sk = ok(&run(r, s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    for (a, b) in list {
        ok(&run(
            r,
            s,
            "sketch.add_line",
            json!({"sketch": sk, "from": a, "to": b}),
        ));
    }
    sk
}

/// 40 x 40 x 4 hollow section: 40 x 40 less 32 x 32.
const A: f64 = 40.0 * 40.0 - 32.0 * 32.0;
const STEEL: f64 = 7.85e-6;

fn rectangle(r: &CommandRegistry, s: &mut Session) -> i64 {
    lines(
        r,
        s,
        &[
            ([0.0, 0.0], [1000.0, 0.0]),
            ([1000.0, 0.0], [1000.0, 600.0]),
            ([1000.0, 600.0], [0.0, 600.0]),
            ([0.0, 600.0], [0.0, 0.0]),
        ],
    )
}

#[test]
fn a_rectangular_frame_is_four_mitred_members_of_the_section_times_the_centre_lines() {
    let (r, mut s) = setup();
    let sk = rectangle(&r, &mut s);
    let v = run(&r, &mut s, "feature.add_frame", json!({"sketch_id": sk}));
    ok(&v);
    assert_eq!(v["result"]["built"], json!(true), "{v}");
    assert_eq!(bodies(&r, &mut s).len(), 4);
    // a mitre cuts as much off one side as it leaves on the other: the section times the centre line
    let want = A * 3200.0;
    assert!(
        near(total(&r, &mut s), want),
        "{} vs {want}",
        total(&r, &mut s)
    );
    let list = ok(&run(&r, &mut s, "frame.cut_list", json!({}))).clone();
    // long point to long point: each mitred end adds half the section over tan(45 degrees)
    let rows = list["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{list}");
    let row = |l: f64| {
        rows.iter()
            .find(|x| (x["length"].as_f64().unwrap() - l).abs() < 1e-3)
            .unwrap_or_else(|| panic!("no row of length {l}: {list}"))
    };
    assert_eq!(row(1040.0)["count"], json!(2));
    assert_eq!(row(640.0)["count"], json!(2));
    assert_eq!(row(1040.0)["ends"], json!(["mitre", "mitre"]));
    assert_eq!(list["pieces"], json!(4));
    assert!(near(
        list["total_length"].as_f64().unwrap(),
        2.0 * 1040.0 + 2.0 * 640.0
    ));
    assert!(near(list["total_mass_kg"].as_f64().unwrap(), want * STEEL));
    assert!(near(
        row(1040.0)["unit_mass"].as_f64().unwrap(),
        (A * 1000.0) * STEEL
    ));
    assert_eq!(row(1040.0)["designation"], json!("EN 10219-2 40x40x4"));
}

#[test]
fn square_ends_keep_the_centre_length_and_the_volume_is_the_same() {
    let (r, mut s) = setup();
    let sk = rectangle(&r, &mut s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_frame",
        json!({"sketch_id": sk, "ends": "square"}),
    ));
    assert!(near(total(&r, &mut s), A * 3200.0));
    let list = ok(&run(&r, &mut s, "frame.cut_list", json!({}))).clone();
    let lens: Vec<f64> = list["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["length"].as_f64().unwrap())
        .collect();
    assert!(lens.iter().any(|l| near(*l, 1000.0)) && lens.iter().any(|l| near(*l, 600.0)));
}

#[test]
fn a_mitre_at_another_angle_reaches_half_the_section_over_tan_of_half_the_corner() {
    for (size, roll, half) in [
        ("40x40x4", 0.0, 20.0),
        ("60x40x4", 0.0, 20.0),
        ("60x40x4", 90.0, 30.0),
    ] {
        let (r, mut s) = setup();
        // two members from the origin, 60 degrees apart
        let p = [800.0 * 0.5_f64, 800.0 * 3f64.sqrt() / 2.0];
        let sk = lines(&r, &mut s, &[([1000.0, 0.0], [0.0, 0.0]), ([0.0, 0.0], p)]);
        ok(&run(
            &r,
            &mut s,
            "feature.add_frame",
            json!({"sketch_id": sk, "size": size, "roll": roll}),
        ));
        let list = ok(&run(&r, &mut s, "frame.cut_list", json!({}))).clone();
        let reach = half / 30f64.to_radians().tan();
        let mut got: Vec<f64> = list["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["length"].as_f64().unwrap())
            .collect();
        got.sort_by(f64::total_cmp);
        assert!(
            near(got[0], 800.0 + reach),
            "{size} roll {roll}: {got:?} reach {reach}"
        );
        assert!(near(got[1], 1000.0 + reach), "{size} roll {roll}: {got:?}");
    }
}

#[test]
fn an_angle_is_mitred_to_the_long_side_of_its_own_corner() {
    let (r, mut s) = setup();
    // two members from the origin at right angles; the angle is turned a quarter of a right angle
    // back, which puts the outer corner of the L (25 x sqrt 2 from the centre of its box) across the
    // mitre of the first member and the legs' ends across the mitre of the second
    let sk = lines(
        &r,
        &mut s,
        &[([0.0, 0.0], [1000.0, 0.0]), ([0.0, 0.0], [0.0, 800.0])],
    );
    ok(&run(
        &r,
        &mut s,
        "feature.add_frame",
        json!({"sketch_id": sk, "profile": "angle", "size": "50x50x5", "roll": -45}),
    ));
    let list = ok(&run(&r, &mut s, "frame.cut_list", json!({}))).clone();
    let len_of = |name: &str| {
        list["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["members"][0] == name)
            .unwrap()["length"]
            .as_f64()
            .unwrap()
    };
    assert!(
        near(len_of("Member 1"), 1000.0 + 25.0 * 2f64.sqrt()),
        "{list}"
    );
    assert!(
        near(len_of("Member 2"), 800.0 + 5.0 / 2f64.sqrt()),
        "{list}"
    );
}

#[test]
fn a_member_that_ends_on_another_is_coped_to_it() {
    let (r, mut s) = setup();
    // a beam along x and a leg down from its middle
    let sk = lines(
        &r,
        &mut s,
        &[([0.0, 0.0], [1000.0, 0.0]), ([500.0, 0.0], [500.0, -400.0])],
    );
    ok(&run(
        &r,
        &mut s,
        "feature.add_frame",
        json!({"sketch_id": sk}),
    ));
    // the beam is 40 across: the leg stops at its face, 20 short of the centre line
    let bs = bodies(&r, &mut s);
    let leg = bs.iter().find(|b| b["name"] == "Member 2").unwrap();
    assert!(near(leg["volume"].as_f64().unwrap(), A * 380.0), "{leg}");
    let beam = bs.iter().find(|b| b["name"] == "Member 1").unwrap();
    assert!(near(beam["volume"].as_f64().unwrap(), A * 1000.0));
    let list = ok(&run(&r, &mut s, "frame.cut_list", json!({}))).clone();
    let leg_row = list["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["members"][0] == "Member 2")
        .unwrap();
    assert_eq!(leg_row["ends"], json!(["cope", "square"]));
}

#[test]
fn every_profile_kind_has_the_area_of_its_table_row_times_the_length() {
    // (kind, size, the area worked out here from the table row)
    let pi4 = std::f64::consts::FRAC_PI_4;
    let cases: Vec<(&str, &str, f64)> = vec![
        ("rhs", "60x40x3", 60.0 * 40.0 - 54.0 * 34.0),
        ("chs", "60.3x4", pi4 * (60.3_f64.powi(2) - 52.3_f64.powi(2))),
        ("en10056", "50x50x5", 5.0 * (2.0 * 50.0 - 5.0)),
        ("en10058", "50x10", 500.0),
        ("ipe", "100", 2.0 * 55.0 * 5.7 + (100.0 - 2.0 * 5.7) * 4.1),
        ("upn", "100", 100.0 * 6.0 + 2.0 * (50.0 - 6.0) * 8.5),
    ];
    for (kind, size, area) in cases {
        let (r, mut s) = setup();
        let sk = lines(&r, &mut s, &[([0.0, 0.0], [500.0, 0.0])]);
        let v = run(
            &r,
            &mut s,
            "feature.add_frame",
            json!({"sketch_id": sk, "profile": kind, "size": size}),
        );
        assert_eq!(ok(&v)["built"], json!(true), "{kind} {size}: {v}");
        assert!(
            near(total(&r, &mut s), area * 500.0),
            "{kind} {size}: {} vs {}",
            total(&r, &mut s),
            area * 500.0
        );
        // the table listing gives the same area
        let list = ok(&run(&r, &mut s, "frame.profiles", json!({"profile": kind}))).clone();
        let row = list["profiles"][0]["sizes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["size"] == size)
            .unwrap();
        assert!(
            near(row["area"].as_f64().unwrap(), area),
            "{kind} {size}: {row}"
        );
    }
}

#[test]
fn profile_names_work_and_the_tables_are_listed() {
    let (r, mut s) = setup();
    let sk = lines(&r, &mut s, &[([0.0, 0.0], [300.0, 0.0])]);
    for name in [
        "angle",
        "channel",
        "i_beam",
        "flat_bar",
        "round_tube",
        "square_tube",
    ] {
        let size = match name {
            "angle" => "40x40x4",
            "channel" | "i_beam" => "80",
            "flat_bar" => "40x5",
            "round_tube" => "48.3x3.2",
            _ => "40x40x3",
        };
        let v = run(
            &r,
            &mut s,
            "feature.add_frame",
            json!({"sketch_id": sk, "profile": name, "size": size}),
        );
        assert_eq!(ok(&v)["built"], json!(true), "{name}: {v}");
    }
    let list = ok(&run(
        &r,
        &mut s,
        "frame.profiles",
        json!({"profile": "angle"}),
    ))
    .clone();
    let p = &list["profiles"][0];
    assert_eq!(p["profile"], json!("en10056"));
    let row = p["sizes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["size"] == "40x40x4")
        .unwrap();
    assert!(near(row["area"].as_f64().unwrap(), 4.0 * 76.0));
    assert!(near(
        row["mass_per_metre"].as_f64().unwrap(),
        4.0 * 76.0 * 1000.0 * STEEL
    ));
    assert_eq!(
        ok(&run(&r, &mut s, "frame.profiles", json!({})))["profiles"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
}

#[test]
fn a_frame_follows_a_3d_sketch_and_picked_edges() {
    let (r, mut s) = setup();
    let sp = ok(&run(&r, &mut s, "sketch.new_space", json!({})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_space_polyline",
        json!({"sketch": sp, "points": [[0, 0, 0], [0, 0, 500], [400, 0, 500]]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_frame",
        json!({"sketch_id": sp}),
    ));
    assert_eq!(bodies(&r, &mut s).len(), 2);
    assert!(near(total(&r, &mut s), A * 900.0));
    // and an edge of a box
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 100, "b": 100, "c": 100}),
    ));
    let v = run(
        &r,
        &mut s,
        "feature.add_frame",
        json!({"edges": [{"near": [50, 0, 0]}]}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let bs = bodies(&r, &mut s);
    assert_eq!(bs.len(), 2);
    let member = bs.iter().find(|b| b["name"] == "Member 1").unwrap();
    assert!(near(member["volume"].as_f64().unwrap(), A * 100.0));
}

#[test]
fn mistakes_are_said_in_plain_english() {
    let (r, mut s) = setup();
    let sk = lines(&r, &mut s, &[([0.0, 0.0], [300.0, 0.0])]);
    let msg = |v: &Value| v["error"]["message"].as_str().unwrap_or("").to_owned();
    let v = run(&r, &mut s, "feature.add_frame", json!({}));
    assert!(msg(&v).contains("Say where the members go"), "{v}");
    let v = run(
        &r,
        &mut s,
        "feature.add_frame",
        json!({"sketch_id": sk, "profile": "zigzag"}),
    );
    assert!(
        msg(&v).contains("there is no profile called `zigzag`"),
        "{v}"
    );
    let v = run(
        &r,
        &mut s,
        "feature.add_frame",
        json!({"sketch_id": sk, "size": "41x41x4"}),
    );
    assert!(
        msg(&v).contains("no size `41x41x4`") && msg(&v).contains("40x40x4"),
        "{v}"
    );
    // a sketch without lines
    let empty = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "feature.add_frame",
        json!({"sketch_id": empty}),
    ));
    assert!(first_error(&r, &mut s).contains("no straight lines"));
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-frame-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_frame_is_saved_undone_and_follows_the_parameters() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "w", "expression": "1000"}),
    ));
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [1000, 600]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_frame",
        json!({"sketch_id": sk, "roll": "0"}),
    ));
    let before = total(&r, &mut s);
    assert!(near(before, A * 3200.0));
    let dir = temp_dir("frame");
    s.project_dir = Some(dir.clone());
    ok(&run(&r, &mut s, "document.save", json!({"path": "frame"})));
    let mut t = Session::new();
    t.project_dir = Some(dir);
    ok(&run(
        &r,
        &mut t,
        "document.open",
        json!({"path": "frame.sforge"}),
    ));
    assert!(near(total(&r, &mut t), before));
    let a = ok(&run(&r, &mut s, "frame.cut_list", json!({}))).clone();
    let b = ok(&run(&r, &mut t, "frame.cut_list", json!({}))).clone();
    assert_eq!(a["rows"], b["rows"]);
    // undo and redo
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(
        ok(&run(&r, &mut s, "part.measure", json!({})))["bodies"]
            .as_array()
            .map_or(0, Vec::len),
        0
    );
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!(near(total(&r, &mut s), before));
    // a second rebuild changes nothing
    ok(&run(&r, &mut s, "part.rebuild", json!({})));
    assert!(near(total(&r, &mut s), before));
}
