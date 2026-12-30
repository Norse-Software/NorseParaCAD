#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The flat pattern of a sheet-metal part, written as a DXF and read back with a second reader
//! (`sf_io::readback::read_dxf` for layers and entity counts, a small group-code reader here for
//! coordinates), and the bend deduction table. Every expected number is worked out by hand from
//! the bend allowance `BA = angle * (r + K t)` or from the deduction `BD = 2 (r + t) tan(a / 2) - BA`;
//! none is taken from the code under test.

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

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} is not {b}");
}

const PLATE: [[f64; 2]; 4] = [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]];

/// A 100 x 50 plate of 2 mm steel, r = 2, K = 0.4, with a 30 mm flange up (90 degrees, r 2) on
/// the right edge and a 20 mm flange down (60 degrees, r 4) on the left edge.
fn bracket() -> (CommandRegistry, Session, PathBuf, i64) {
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
        json!({"points": PLATE}),
    ));
    let right = ok(&run(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"index": 1}, "length": 30}),
    ))["feature"]
        .as_i64()
        .unwrap();
    ok(&run(
        &r,
        &mut s,
        "feature.add_flange",
        json!({"edge": {"index": 3}, "length": 20, "angle": 60, "radius": 4, "direction": "down"}),
    ));
    let d = std::env::temp_dir().join(format!("sf-flat-dxf-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    s.project_dir = Some(d.clone());
    (r, s, d, right)
}

type Entity = (String, Vec<(i32, String)>);

/// The entities of a DXF as (type, group code pairs), read straight from the code/value lines.
fn entities(text: &str) -> Vec<Entity> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let pairs: Vec<(i32, String)> = lines
        .chunks(2)
        .map(|c| (c[0].parse().unwrap(), c[1].to_owned()))
        .collect();
    let start = pairs
        .iter()
        .position(|p| p.0 == 2 && p.1 == "ENTITIES")
        .unwrap();
    let mut out: Vec<Entity> = Vec::new();
    for p in &pairs[start + 1..] {
        if p.0 == 0 {
            if p.1 == "ENDSEC" {
                break;
            }
            out.push((p.1.clone(), Vec::new()));
        } else if let Some(e) = out.last_mut() {
            e.1.push(p.clone());
        }
    }
    out
}

fn layer(e: &Entity) -> &str {
    &e.1.iter().find(|p| p.0 == 8).unwrap().1
}

/// All the (x, y) points of an entity: the vertices of a polyline, or both ends of a line.
fn points(e: &Entity) -> Vec<[f64; 2]> {
    let num = |v: &str| v.parse::<f64>().unwrap();
    let mut out = Vec::new();
    let mut pending: Option<f64> = None;
    for (code, v) in &e.1 {
        match code {
            10 | 11 => pending = Some(num(v)),
            20 | 21 => out.push([pending.take().unwrap(), num(v)]),
            _ => {}
        }
    }
    out
}

fn bbox(pts: &[[f64; 2]]) -> ([f64; 2], [f64; 2]) {
    let f = |k: usize, lo: bool| {
        pts.iter().map(|p| p[k]).fold(
            if lo { f64::INFINITY } else { f64::NEG_INFINITY },
            |a, b| {
                if lo { a.min(b) } else { a.max(b) }
            },
        )
    };
    ([f(0, true), f(1, true)], [f(0, false), f(1, false)])
}

fn export(r: &CommandRegistry, s: &mut Session, d: &std::path::Path, name: &str) -> String {
    ok(&run(
        r,
        s,
        "sheetmetal.export_dxf",
        json!({"path": name, "overwrite": true}),
    ));
    std::fs::read_to_string(d.join(format!("{name}.dxf"))).unwrap()
}

/// By hand: the bend allowance for an angle in degrees, inner radius r, thickness 2, K 0.4.
fn ba(angle: f64, r: f64) -> f64 {
    angle.to_radians() * (r + 0.4 * 2.0)
}

/// By hand: the bend allowance a deduction table row gives, 2 (r + t) tan(a/2) - BD (t = 2).
fn ba_of_deduction(angle: f64, r: f64, bd: f64) -> f64 {
    2.0 * (r + 2.0) * (angle.to_radians() / 2.0).tan() - bd
}

#[test]
fn the_flat_length_is_the_straight_lengths_plus_the_bend_allowances() {
    let (r, mut s, d, _) = bracket();
    let text = export(&r, &mut s, &d, "len");
    // the independent reader: layers declared and what is on them
    let info = sf_io::readback::read_dxf(&text).unwrap();
    assert!(info.layers_declared.iter().any(|l| l == "CUT"));
    assert!(info.layers_declared.iter().any(|l| l == "BEND"));
    assert_eq!(info.on_layer("CUT"), 1, "{info:?}");
    assert_eq!(info.count_on("LWPOLYLINE", "CUT"), 1);
    assert_eq!(info.count_on("LINE", "BEND"), 2);
    let ents = entities(&text);
    let cut: Vec<&Entity> = ents.iter().filter(|e| layer(e) == "CUT").collect();
    // flat length by hand: 20 + BA(60, r 4) + 100 + BA(90, r 2) + 30
    let lo = -(ba(60.0, 4.0) + 20.0);
    let hi = 100.0 + ba(90.0, 2.0) + 30.0;
    let (min, max) = bbox(&points(cut[0]));
    close(min[0], lo);
    close(max[0], hi);
    close(min[1], 0.0);
    close(max[1], 50.0);
    // the same width from the command, the sum of the pieces, and the DXF
    let pattern = run(&r, &mut s, "sheetmetal.flat_pattern", json!({}));
    let width = ok(&pattern)["blank"]["width"].as_f64().unwrap();
    close(width, 20.0 + ba(60.0, 4.0) + 100.0 + ba(90.0, 2.0) + 30.0);
    close(width, max[0] - min[0]);
    // area = width x 50 (no relief: the flanges are as wide as the plate)
    close(ok(&pattern)["area"].as_f64().unwrap(), width * 50.0);
    // the bend lines sit in the middle of each bend zone, the full height of the plate
    let lines: Vec<Vec<[f64; 2]>> = ents
        .iter()
        .filter(|e| layer(e) == "BEND")
        .map(points)
        .collect();
    assert_eq!(lines.len(), 2);
    let mut xs: Vec<f64> = lines.iter().map(|l| l[0][0]).collect();
    xs.sort_by(f64::total_cmp);
    close(xs[0], -ba(60.0, 4.0) / 2.0);
    close(xs[1], 100.0 + ba(90.0, 2.0) / 2.0);
    for l in &lines {
        close(l[0][0], l[1][0]);
        close(l[0][1].min(l[1][1]), 0.0);
        close(l[0][1].max(l[1][1]), 50.0);
    }
}

#[test]
fn a_cutout_is_a_second_closed_polyline_on_the_cut_layer() {
    let (r, mut s, d, flange) = bracket();
    ok(&run(
        &r,
        &mut s,
        "feature.add_sheet_cutout",
        json!({"flange": flange, "s_start": 20, "width": 10, "y_start": 5, "length": 8}),
    ));
    let text = export(&r, &mut s, &d, "hole");
    let info = sf_io::readback::read_dxf(&text).unwrap();
    assert_eq!(info.count_on("LWPOLYLINE", "CUT"), 2, "{info:?}");
    let ents = entities(&text);
    let cuts: Vec<Vec<[f64; 2]>> = ents
        .iter()
        .filter(|e| layer(e) == "CUT")
        .map(points)
        .collect();
    // the hole is 10 x 8 (its area is not touched by the bend: it lies in the leg)
    let size = |p: &Vec<[f64; 2]>| {
        let (a, b) = bbox(p);
        (b[0] - a[0]) * (b[1] - a[1])
    };
    let hole = cuts
        .iter()
        .min_by(|a, b| size(a).total_cmp(&size(b)))
        .unwrap();
    let (min, max) = bbox(hole);
    close(max[1] - min[1] + max[0] - min[0], 18.0);
    close(size(hole), 80.0);
}

#[test]
fn a_deduction_row_sets_the_bend_allowance_and_the_flat_length() {
    let (r, mut s, d, _) = bracket();
    // 90 degrees, r 2, t 2: 2 (4) tan 45 = 8 mm of setback; a deduction of 3.2 leaves BA 4.8
    let set = run(
        &r,
        &mut s,
        "sheetmetal.deduction_set",
        json!({"angle": 90, "deduction": 3.2}),
    );
    let rows = &ok(&set)["rows"];
    assert_eq!(rows.as_array().unwrap().len(), 1);
    close(rows[0]["allowance"].as_f64().unwrap(), 4.8);
    close(rows[0]["setback_sum"].as_f64().unwrap(), 8.0);
    assert_eq!(rows[0]["applies"], json!(true));
    let text = export(&r, &mut s, &d, "bd1");
    let ents = entities(&text);
    let cut = ents.iter().find(|e| layer(e) == "CUT").unwrap();
    let (min, max) = bbox(&points(cut));
    // the 90 degree bend uses 4.8, the 60 degree bend (no row) still uses the K-factor
    close(max[0], 100.0 + 4.8 + 30.0);
    close(min[0], -(ba(60.0, 4.0) + 20.0));
    let pattern = run(&r, &mut s, "sheetmetal.flat_pattern", json!({}));
    let bends = ok(&pattern)["bend_lines"].as_array().unwrap().clone();
    let by_angle = |a: f64| {
        bends
            .iter()
            .find(|b| (b["angle"].as_f64().unwrap() - a).abs() < 1e-9)
            .unwrap()
            .clone()
    };
    assert_eq!(by_angle(90.0)["rule"], json!("deduction"));
    assert_eq!(by_angle(60.0)["rule"], json!("k_factor"));
    close(by_angle(90.0)["allowance"].as_f64().unwrap(), 4.8);
    // a row given as an allowance for the 60 degree bend: BA 5.0 on r 4 means BD = 2 (6) tan 30 - 5
    let bd = 2.0 * 6.0 * (30.0f64).to_radians().tan() - 5.0;
    close(ba_of_deduction(60.0, 4.0, bd), 5.0);
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.deduction_set",
        json!({"angle": 60, "radius": 4, "allowance": 5.0}),
    ));
    let text = export(&r, &mut s, &d, "bd2");
    let ents = entities(&text);
    let cut = ents.iter().find(|e| layer(e) == "CUT").unwrap();
    let (min, max) = bbox(&points(cut));
    close(min[0], -(5.0 + 20.0));
    close(max[0], 100.0 + 4.8 + 30.0);
    // the list gives the stored deduction
    let list = run(&r, &mut s, "sheetmetal.deduction_list", json!({}));
    let rows = ok(&list)["rows"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 2);
    let row60 = rows.iter().find(|x| x["angle"] == json!(60.0)).unwrap();
    close(row60["deduction"].as_f64().unwrap(), bd);
    // setting the same row again replaces it
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.deduction_set",
        json!({"angle": 90, "deduction": 4.0}),
    ));
    let rows = ok(&run(&r, &mut s, "sheetmetal.deduction_list", json!({})))["rows"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(rows, 2);
    let text = export(&r, &mut s, &d, "bd3");
    let ents = entities(&text);
    let cut = ents.iter().find(|e| layer(e) == "CUT").unwrap();
    close(bbox(&points(cut)).1[0], 100.0 + 4.0 + 30.0);
    // taking the rows away puts the K-factor back
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.deduction_remove",
        json!({"all": true}),
    ));
    let text = export(&r, &mut s, &d, "bd4");
    let ents = entities(&text);
    let cut = ents.iter().find(|e| layer(e) == "CUT").unwrap();
    close(bbox(&points(cut)).1[0], 100.0 + ba(90.0, 2.0) + 30.0);
}

#[test]
fn rows_for_another_material_or_thickness_do_not_apply() {
    let (r, mut s, d, _) = bracket();
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.deduction_set",
        json!({"material": "aluminium", "angle": 90, "deduction": 3.2}),
    ));
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.deduction_set",
        json!({"thickness": 3, "angle": 90, "deduction": 5.0}),
    ));
    // the 60 degree bend is on r 4: a row for r 2 is for another bend
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.deduction_set",
        json!({"angle": 60, "radius": 2, "deduction": 1.0}),
    ));
    let pattern = run(&r, &mut s, "sheetmetal.flat_pattern", json!({}));
    let b60 = ok(&pattern)["bend_lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["angle"] == json!(60.0))
        .unwrap()
        .clone();
    assert_eq!(b60["rule"], json!("k_factor"));
    close(b60["allowance"].as_f64().unwrap(), ba(60.0, 4.0));
    let list = run(&r, &mut s, "sheetmetal.deduction_list", json!({}));
    let rows = ok(&list)["rows"].as_array().unwrap().clone();
    assert_eq!(rows.len(), 3);
    let others = rows.iter().filter(|x| x["applies"] == json!(false)).count();
    assert_eq!(others, 2, "{rows:?}");
    let text = export(&r, &mut s, &d, "other");
    let ents = entities(&text);
    let cut = ents.iter().find(|e| layer(e) == "CUT").unwrap();
    close(bbox(&points(cut)).1[0], 100.0 + ba(90.0, 2.0) + 30.0);
    // the sheet turns to 3 mm: the 3 mm row now applies (r 2 is kept, so BA = 8 + ... by hand:
    // 2 (2 + 3) tan 45 = 10, minus 5 is 5)
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.define",
        json!({"thickness": 3, "radius": 2, "k_factor": 0.4, "material": "steel"}),
    ));
    let pattern = run(&r, &mut s, "sheetmetal.flat_pattern", json!({}));
    let b90 = ok(&pattern)["bend_lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["angle"] == json!(90.0))
        .unwrap()
        .clone();
    assert_eq!(b90["rule"], json!("deduction"));
    close(b90["allowance"].as_f64().unwrap(), 5.0);
}

#[test]
fn bad_rows_are_refused_with_a_reason() {
    let (r, mut s, _d, _) = bracket();
    let mut bad = |args: Value| refused(&run(&r, &mut s, "sheetmetal.deduction_set", args));
    assert!(bad(json!({"angle": 180, "deduction": 1})).contains("below 180"));
    assert!(bad(json!({"angle": 0, "deduction": 1})).contains("above 0"));
    assert!(bad(json!({"angle": 90})).contains("either"));
    assert!(bad(json!({"angle": 90, "deduction": 1, "allowance": 2})).contains("either"));
    // a deduction as large as the setback leaves no allowance
    assert!(bad(json!({"angle": 90, "deduction": 8.0})).contains("no bend allowance"));
    let gone = refused(&run(
        &r,
        &mut s,
        "sheetmetal.deduction_remove",
        json!({"angle": 45}),
    ));
    assert!(gone.contains("no_such_row"), "{gone}");
}

#[test]
fn a_bend_across_the_plate_follows_the_deduction_when_folded() {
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
        json!({"points": PLATE}),
    ));
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.deduction_set",
        json!({"angle": 90, "deduction": 3.2}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_bend",
        json!({"line": [[70.0, 0.0], [70.0, 50.0]], "angle": 90}),
    ));
    let volume = ok(&run(&r, &mut s, "part.measure", json!({})))["bodies"][0]["volume"]
        .as_f64()
        .unwrap();
    // by hand: BA 4.8 (not pi/2 * 2.8), the plate keeps 100 - (30 + 2.4) = 67.6, the leg is
    // 30 - 2.4 = 27.6, the bend is a quarter ring of radii 2 and 4
    let want = 67.6 * 50.0 * 2.0 + 50.0 * 0.25 * PI * (16.0 - 4.0) + 27.6 * 2.0 * 50.0;
    assert!((volume - want).abs() < 0.5, "{volume} want {want}");
    // the blank keeps its length, with the bend line where the line was drawn
    let pattern = run(&r, &mut s, "sheetmetal.flat_pattern", json!({}));
    close(ok(&pattern)["blank"]["width"].as_f64().unwrap(), 100.0);
}
