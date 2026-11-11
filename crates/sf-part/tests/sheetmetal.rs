#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Sheet metal, called the way an agent calls it. The folded solids are checked against volumes
//! and boxes worked out here from the bend geometry (a sector of a ring for each bend), and the
//! flat pattern against the bend-allowance formula; the crate's own code is not used to say what
//! is right.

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

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * b.abs().max(1.0)
}

const PLATE: [[f64; 2]; 4] = [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]];

/// A part with the sheet defined (t 2, r 2, k 0.4) and the 100 x 50 plate as its base.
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
        json!({"points": PLATE}),
    ));
    (r, s)
}

fn flange(r: &CommandRegistry, s: &mut Session, args: Value) -> Value {
    run(r, s, "feature.add_flange", args)
}

fn measure(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "part.measure", json!({})))["bodies"].clone()
}

fn volume(r: &CommandRegistry, s: &mut Session) -> f64 {
    measure(r, s)[0]["volume"].as_f64().unwrap()
}

fn bbox(r: &CommandRegistry, s: &mut Session) -> ([f64; 3], [f64; 3]) {
    let b = &measure(r, s)[0]["bbox"];
    let v = |k: &str| [0, 1, 2].map(|i| b[k][i].as_f64().unwrap());
    (v("min"), v("max"))
}

/// The volume of a bend of `angle` degrees through a sheet `t` thick on an inner radius `r`, `w`
/// wide: a sector of a ring, angle / 2 * ((r + t)^2 - r^2) * w.
fn sector(angle: f64, r: f64, t: f64, w: f64) -> f64 {
    angle.to_radians() / 2.0 * ((r + t).powi(2) - r * r) * w
}

fn flat(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "sheetmetal.flat_pattern", json!({}))).clone()
}

const BA90: f64 = PI / 2.0 * 2.8;

// ------------------------------------------------------------------------ the folded solid

#[test]
fn the_plate_alone_is_a_slab_of_the_thickness() {
    let (r, mut s) = plate();
    assert!(near(volume(&r, &mut s), 100.0 * 50.0 * 2.0, 1e-9));
    let (lo, hi) = bbox(&r, &mut s);
    assert!(near(hi[2] - lo[2], 2.0, 1e-5) && near(hi[0] - lo[0], 100.0, 1e-5));
}

#[test]
fn an_l_bracket_has_the_volume_of_plate_leg_and_one_ring_sector_and_stands_t_plus_r_plus_leg_high()
{
    let (r, mut s) = plate();
    let made = flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 30, "angle": 90}),
    );
    assert_eq!(ok(&made)["built"], json!(true), "{made}");
    // 100 x 50 x 2 plate, a 30 x 50 x 2 leg, and a quarter of a ring 2 to 4 out, 50 wide
    let want = 10000.0 + 30.0 * 50.0 * 2.0 + sector(90.0, 2.0, 2.0, 50.0);
    assert!(near(want, 13471.2389, 1e-6), "{want}");
    let got = volume(&r, &mut s);
    assert!(near(got, want, 1e-3), "{got} against {want}");
    // one piece, bent: out to the outside of the bend (100 + r + t), up to t + r + leg
    assert_eq!(measure(&r, &mut s).as_array().unwrap().len(), 1);
    let (lo, hi) = bbox(&r, &mut s);
    let tol = 1e-3;
    assert!(
        near(lo[0], 0.0, tol) && near(lo[1], 0.0, tol) && near(lo[2], 0.0, tol),
        "{lo:?}"
    );
    assert!(near(hi[0], 104.0, tol), "{hi:?}");
    assert!(near(hi[1], 50.0, tol));
    assert!(near(hi[2], 34.0, tol));
}

#[test]
fn the_flat_pattern_differs_from_the_solid_by_the_k_factor_model() {
    let (r, mut s) = plate();
    ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 30}),
    ));
    let f = flat(&r, &mut s);
    let area = f["area"].as_f64().unwrap();
    // blank length 100 + BA + 30, 50 wide
    assert!(near(area, 50.0 * (100.0 + BA90 + 30.0), 1e-9), "{area}");
    // area * t is the volume of the blank; the solid has the ring sector instead of BA * t * w:
    // w * angle * t^2 * (0.5 - k) more, 50 * (pi/2) * 4 * 0.1
    let blank_volume = area * 2.0;
    let solid = volume(&r, &mut s);
    assert!(
        near(solid - blank_volume, 50.0 * PI / 2.0 * 4.0 * 0.1, 1e-3),
        "{solid} {blank_volume}"
    );
}

#[test]
fn a_flange_bent_down_goes_under_the_plate_with_the_same_volume() {
    let (r, mut s) = plate();
    ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 30, "angle": 90, "direction": "down"}),
    ));
    let want = 10000.0 + 3000.0 + sector(90.0, 2.0, 2.0, 50.0);
    assert!(near(volume(&r, &mut s), want, 1e-3));
    // the bend turns about a line r below the underside: the leg hangs from z = -r down to -(r + leg)
    let (lo, hi) = bbox(&r, &mut s);
    assert!(near(lo[2], -32.0, 1e-3), "{lo:?}");
    assert!(near(hi[2], 2.0, 1e-3) && near(hi[0], 104.0, 1e-3), "{hi:?}");
}

#[test]
fn a_u_channel_has_a_leg_on_each_side() {
    let (r, mut s) = plate();
    ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 30}),
    ));
    ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"index": 3}, "length": 20}),
    ));
    let want = 10000.0 + 3000.0 + 2000.0 + 2.0 * sector(90.0, 2.0, 2.0, 50.0);
    assert!(near(volume(&r, &mut s), want, 1e-3));
    let (lo, hi) = bbox(&r, &mut s);
    // out to -(r + t) on the left, 100 + r + t on the right, the longer leg 34 high
    assert!(
        near(lo[0], -4.0, 1e-3) && near(hi[0], 104.0, 1e-3),
        "{lo:?} {hi:?}"
    );
    assert!(near(hi[2], 34.0, 1e-3));
    assert_eq!(measure(&r, &mut s).as_array().unwrap().len(), 1);
    let f = flat(&r, &mut s);
    assert!(near(
        f["blank"]["width"].as_f64().unwrap(),
        100.0 + 2.0 * BA90 + 50.0,
        1e-9
    ));
    assert_eq!(f["bend_count"], json!(2));
}

#[test]
fn a_flange_on_a_flange_makes_a_z_bracket() {
    let (r, mut s) = plate();
    let first = ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 20}),
    ))["feature"]
        .clone();
    let second = flange(
        &r,
        &mut s,
        json!({"parent": first, "length": 25, "angle": 90, "radius": 4, "direction": "down"}),
    );
    assert_eq!(ok(&second)["built"], json!(true), "{second}");
    // plate, two legs, two ring sectors (inner radius 2 and 4)
    let want = 10000.0
        + 20.0 * 100.0
        + 25.0 * 100.0
        + sector(90.0, 2.0, 2.0, 50.0)
        + sector(90.0, 4.0, 2.0, 50.0);
    assert!(
        near(volume(&r, &mut s), want, 1e-3),
        "{} {want}",
        volume(&r, &mut s)
    );
    // the first leg ends at z = 2 + 2 + 20 = 24 (its inner face at x = 102); the down bend turns about
    // a line (t + r2) = 6 out and its outside is 6 above that end: top z = 24 + 6 = 30, and the second
    // leg runs out from x = 102 + 6 for 25: 133
    let (lo, hi) = bbox(&r, &mut s);
    assert!(
        near(hi[2], 30.0, 1e-3) && near(hi[0], 133.0, 1e-3),
        "{hi:?}"
    );
    assert!(near(lo[0], 0.0, 1e-3));
    let f = flat(&r, &mut s);
    let ba2 = PI / 2.0 * (4.0 + 0.8);
    assert!(near(
        f["blank"]["width"].as_f64().unwrap(),
        100.0 + BA90 + 20.0 + ba2 + 25.0,
        1e-9
    ));
    let table = f["bend_table"].as_array().unwrap();
    assert_eq!(table.len(), 2);
    assert_eq!(table[1]["direction"], json!("down"));
    assert!(near(table[1]["allowance"].as_f64().unwrap(), ba2, 1e-9));
}

#[test]
fn a_flange_of_part_of_the_edge_and_other_angles_follow_the_same_volume_formula() {
    let (r, mut s) = plate();
    // a tab 20 wide, 10 from the start of edge 0 (the bottom side), 45 degrees up, leg 30
    ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"index": 0}, "offset": 10, "width": 20, "length": 30, "angle": 45}),
    ));
    let want = 10000.0 + 30.0 * 20.0 * 2.0 + sector(45.0, 2.0, 2.0, 20.0);
    assert!(
        near(volume(&r, &mut s), want, 1e-3),
        "{} {want}",
        volume(&r, &mut s)
    );
    // the plate's own width is untouched; the tab leans out to -y: its outer bend face is 4 from the
    // bend axis, its far corner 30 along the leg at 45 degrees
    let (lo, hi) = bbox(&r, &mut s);
    let c = 45.0_f64.to_radians();
    assert!(
        near(lo[1], -(4.0 * c.sin() + 30.0 * c.cos()), 1e-3),
        "{lo:?}"
    );
    // the highest point is the inner far corner: 4 - 2 cos(45) + 30 sin(45)
    assert!(
        near(hi[2], 4.0 - 2.0 * c.cos() + 30.0 * c.sin(), 1e-3),
        "{hi:?}"
    );
    assert!(near(lo[0], 0.0, 1e-3) && near(hi[0], 100.0, 1e-3));
    // 135 degrees: a leg that leans back over the plate
    let (r2, mut s2) = plate();
    ok(&flange(
        &r2,
        &mut s2,
        json!({"edge": {"index": 1}, "length": 10, "angle": 135}),
    ));
    let want = 10000.0 + 10.0 * 50.0 * 2.0 + sector(135.0, 2.0, 2.0, 50.0);
    assert!(near(volume(&r2, &mut s2), want, 1e-3));
}

#[test]
fn a_sharp_bend_has_a_zero_radius_and_the_ring_is_a_wedge() {
    let (r, mut s) = plate();
    ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 30, "radius": 0}),
    ));
    let want = 10000.0 + 3000.0 + sector(90.0, 0.0, 2.0, 50.0);
    assert!(
        near(volume(&r, &mut s), want, 1e-3),
        "{} {want}",
        volume(&r, &mut s)
    );
    let (_, hi) = bbox(&r, &mut s);
    assert!(
        near(hi[0], 102.0, 1e-3) && near(hi[2], 32.0, 1e-3),
        "{hi:?}"
    );
}

#[test]
fn an_edge_can_be_picked_by_a_point_near_it() {
    let (r, mut s) = plate();
    ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"near": [101.0, 30.0, 1.0]}, "length": 30}),
    ));
    let (_, hi) = bbox(&r, &mut s);
    assert!(near(hi[0], 104.0, 1e-3) && near(hi[2], 34.0, 1e-3));
    let f = flat(&r, &mut s);
    assert!(near(
        f["blank"]["max"][0].as_f64().unwrap(),
        100.0 + BA90 + 30.0,
        1e-9
    ));
}

// ------------------------------------------------------------------------ the flat pattern

#[test]
fn the_flat_pattern_of_an_l_bracket_gives_outline_bend_line_blank_and_table() {
    let (r, mut s) = plate();
    ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 30}),
    ));
    let f = flat(&r, &mut s);
    // the outline: the plate and the strip of bend zone and leg, as a rectangle
    let outline: Vec<(f64, f64)> = f["outline"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap()))
        .collect();
    assert_eq!(outline.len(), 4);
    let xmax = 100.0 + BA90 + 30.0;
    for (x, y) in [(0.0, 0.0), (xmax, 0.0), (xmax, 50.0), (0.0, 50.0)] {
        assert!(
            outline
                .iter()
                .any(|p| near(p.0, x, 1e-9) && near(p.1, y, 1e-9)),
            "{x},{y} not in {outline:?}"
        );
    }
    assert_eq!(f["outlines"].as_array().unwrap().len(), 1);
    assert!(near(f["blank"]["width"].as_f64().unwrap(), xmax, 1e-9));
    assert!(near(f["blank"]["height"].as_f64().unwrap(), 50.0, 1e-9));
    assert!(near(f["area"].as_f64().unwrap(), 50.0 * xmax, 1e-9));
    // the bend line runs the width of the flange in the middle of the bend zone
    let b = &f["bend_lines"][0];
    assert!(near(
        b["from"][0].as_f64().unwrap(),
        100.0 + BA90 / 2.0,
        1e-9
    ));
    assert!(near(b["to"][0].as_f64().unwrap(), 100.0 + BA90 / 2.0, 1e-9));
    let (y0, y1) = (b["from"][1].as_f64().unwrap(), b["to"][1].as_f64().unwrap());
    assert!(near((y1 - y0).abs(), 50.0, 1e-9));
    assert_eq!(b["direction"], json!("up"));
    assert!(near(b["angle"].as_f64().unwrap(), 90.0, 1e-12));
    assert!(near(b["radius"].as_f64().unwrap(), 2.0, 1e-12));
    // the table
    let row = &f["bend_table"][0];
    assert_eq!(row["bend"], json!(1));
    assert!(near(row["allowance"].as_f64().unwrap(), BA90, 1e-9));
    assert_eq!(f["bend_count"], json!(1));
    assert!(near(f["sheet"]["k_factor"].as_f64().unwrap(), 0.4, 1e-12));
    assert_eq!(f["sheet"]["material"], json!("steel"));
}

#[test]
fn the_k_factor_moves_the_blank_by_the_bend_allowance() {
    let (r, mut s) = plate();
    ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 30}),
    ));
    for (k, want) in [(0.0, 2.0), (0.5, 3.0), (0.25, 2.5)] {
        ok(&run(
            &r,
            &mut s,
            "sheetmetal.define",
            json!({"thickness": 2, "radius": 2, "k_factor": k}),
        ));
        let f = flat(&r, &mut s);
        let w = f["blank"]["width"].as_f64().unwrap();
        // r + k t = 2 + 2k
        assert!(near(w, 100.0 + PI / 2.0 * want + 30.0, 1e-9), "k {k}: {w}");
    }
}

// ------------------------------------------------------------------------ dxf

/// The (code, value) pairs of a DXF file after its ENTITIES section starts, grouped by entity.
fn entities(text: &str) -> Vec<(String, Vec<(i32, String)>)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut pairs = Vec::new();
    let mut i = 0;
    while i + 1 < lines.len() {
        pairs.push((
            lines[i].trim().parse::<i32>().unwrap(),
            lines[i + 1].trim().to_owned(),
        ));
        i += 2;
    }
    let start = pairs
        .iter()
        .position(|p| p.0 == 2 && p.1 == "ENTITIES")
        .unwrap();
    let mut out: Vec<(String, Vec<(i32, String)>)> = Vec::new();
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

fn layer(e: &(String, Vec<(i32, String)>)) -> String {
    e.1.iter().find(|p| p.0 == 8).unwrap().1.clone()
}

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-sheet-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_dxf_has_the_outline_on_cut_and_the_bend_lines_on_bend() {
    let (r, mut s) = plate();
    ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 30}),
    ));
    ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"index": 3}, "length": 20, "direction": "down"}),
    ));
    let d = dir("dxf");
    s.project_dir = Some(d.clone());
    let done = run(
        &r,
        &mut s,
        "sheetmetal.export_dxf",
        json!({"path": "bracket"}),
    );
    let result = ok(&done);
    assert_eq!(result["bends"], json!(2));
    let text = std::fs::read_to_string(d.join("bracket.dxf")).unwrap();
    let ents = entities(&text);
    let cut: Vec<_> = ents.iter().filter(|e| layer(e) == "CUT").collect();
    let bend: Vec<_> = ents.iter().filter(|e| layer(e) == "BEND").collect();
    assert_eq!(cut.len(), 1);
    assert_eq!(cut[0].0, "LWPOLYLINE");
    assert!(cut[0].1.contains(&(70, "1".to_owned())), "closed");
    let xs: Vec<f64> = cut[0]
        .1
        .iter()
        .filter(|p| p.0 == 10)
        .map(|p| p.1.parse().unwrap())
        .collect();
    let ys: Vec<f64> = cut[0]
        .1
        .iter()
        .filter(|p| p.0 == 20)
        .map(|p| p.1.parse().unwrap())
        .collect();
    assert_eq!(xs.len(), 4);
    // the blank spans -(BA + 20) to 100 + BA + 30, 0 to 50
    let lo = xs.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    assert!(
        near(lo, -(BA90 + 20.0), 1e-6) && near(hi, 100.0 + BA90 + 30.0, 1e-6),
        "{lo} {hi}"
    );
    assert!(
        ys.iter()
            .all(|&y| near(y, 0.0, 1e-6) || near(y, 50.0, 1e-6))
    );
    // two bend lines, vertical, in the middle of their zones, 50 long
    assert_eq!(bend.len(), 2);
    let mut at: Vec<f64> = bend
        .iter()
        .map(|e| {
            assert_eq!(e.0, "LINE");
            let g = |c: i32| -> f64 { e.1.iter().find(|p| p.0 == c).unwrap().1.parse().unwrap() };
            assert!(near(g(10), g(11), 1e-9));
            assert!(near((g(20) - g(21)).abs(), 50.0, 1e-6));
            g(10)
        })
        .collect();
    at.sort_by(f64::total_cmp);
    assert!(
        near(at[0], -BA90 / 2.0, 1e-6) && near(at[1], 100.0 + BA90 / 2.0, 1e-6),
        "{at:?}"
    );
    // a file that is there is not replaced without being told to
    let again = run(
        &r,
        &mut s,
        "sheetmetal.export_dxf",
        json!({"path": "bracket.dxf"}),
    );
    assert!(refused(&again).contains("file_exists"), "{again}");
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.export_dxf",
        json!({"path": "bracket.dxf", "overwrite": true}),
    ));
}

// ------------------------------------------------------------------------ refusals

#[test]
fn numbers_out_of_range_are_refused_with_a_reason_and_leave_the_part_alone() {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    let bad = |v: Value| refused(&v);
    assert!(
        bad(run(
            &r,
            &mut s,
            "sheetmetal.define",
            json!({"thickness": 0})
        ))
        .contains("thickness must be above 0")
    );
    assert!(
        bad(run(
            &r,
            &mut s,
            "sheetmetal.define",
            json!({"thickness": -2})
        ))
        .contains("thickness must be above 0")
    );
    assert!(
        bad(run(
            &r,
            &mut s,
            "sheetmetal.define",
            json!({"thickness": 2, "radius": -1})
        ))
        .contains("radius must not be negative")
    );
    assert!(
        bad(run(
            &r,
            &mut s,
            "sheetmetal.define",
            json!({"thickness": 2, "k_factor": 0.6})
        ))
        .contains("K-factor must be from 0 to 0.5")
    );
    assert!(
        bad(run(
            &r,
            &mut s,
            "sheetmetal.define",
            json!({"thickness": 2, "k_factor": -0.1})
        ))
        .contains("K-factor must be from 0 to 0.5")
    );
    // nothing was defined by those; a base needs a sheet
    assert!(
        bad(run(
            &r,
            &mut s,
            "feature.add_sheet_base",
            json!({"points": PLATE})
        ))
        .contains("no_sheet_defined")
    );
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.define",
        json!({"thickness": 2}),
    ));
    // radius defaults to the thickness and K to 0.4
    let (r, mut s) = (r, s);
    ok(&run(
        &r,
        &mut s,
        "feature.add_sheet_base",
        json!({"points": PLATE}),
    ));
    let f = flat(&r, &mut s);
    assert!(near(f["sheet"]["radius"].as_f64().unwrap(), 2.0, 1e-12));
    assert!(near(f["sheet"]["k_factor"].as_f64().unwrap(), 0.4, 1e-12));

    let count = |r: &CommandRegistry, s: &mut Session| {
        ok(&run(r, s, "document.info", json!({})))["features"]
            .as_array()
            .unwrap()
            .len()
    };
    let n = count(&r, &mut s);
    let e = flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 30, "angle": 0}),
    );
    assert!(bad(e).contains("angle must be above 0 and at most 180"));
    let e = flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 30, "angle": 181}),
    );
    assert!(bad(e).contains("angle must be above 0 and at most 180"));
    let e = flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 30, "radius": -1}),
    );
    assert!(bad(e).contains("radius must not be negative"));
    let e = flange(&r, &mut s, json!({"edge": {"index": 1}, "length": 0}));
    assert!(bad(e).contains("length must be above 0"));
    let e = flange(&r, &mut s, json!({"edge": {"index": 7}, "length": 10}));
    assert!(bad(e).contains("there is no edge 7"));
    let e = flange(&r, &mut s, json!({"length": 10}));
    assert!(bad(e).contains("needs its edge"));
    let e = flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 10, "direction": "sideways"}),
    );
    assert!(bad(e).contains("`up` or `down`"));
    let e = flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 10, "offset": 30, "width": 40}),
    );
    assert!(bad(e).contains("wider than its edge"));
    let e = flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1, "near": [0, 0, 0]}, "length": 10}),
    );
    assert!(bad(e).contains("one of the two"));
    let e = flange(&r, &mut s, json!({"parent": 1, "length": 10}));
    assert!(bad(e).contains("is not a flange"));
    // nothing of this was kept
    assert_eq!(count(&r, &mut s), n);
    // a second base
    assert!(
        bad(run(
            &r,
            &mut s,
            "feature.add_sheet_base",
            json!({"points": PLATE})
        ))
        .contains("already has")
    );
}

#[test]
fn a_flange_without_a_base_and_a_bad_outline_are_refused() {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.define",
        json!({"thickness": 1.5}),
    ));
    assert!(
        refused(&flange(
            &r,
            &mut s,
            json!({"edge": {"index": 0}, "length": 10})
        ))
        .contains("needs a sheet-metal base")
    );
    let two = run(
        &r,
        &mut s,
        "feature.add_sheet_base",
        json!({"points": [[0, 0], [10, 0]]}),
    );
    assert!(refused(&two).contains("at least 3 corners"));
    let bow = run(
        &r,
        &mut s,
        "feature.add_sheet_base",
        json!({"points": [[0, 0], [10, 0], [10, 10], [4, -5]]}),
    );
    assert!(refused(&bow).contains("crosses itself"));
    let neither = run(&r, &mut s, "feature.add_sheet_base", json!({}));
    assert!(refused(&neither).contains("either `sketch_id` or `points`"));
    // a circle is not an outline of straight lines
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"].clone();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [0, 0], "radius": 5}),
    ));
    let on_circle = run(
        &r,
        &mut s,
        "feature.add_sheet_base",
        json!({"sketch_id": sk}),
    );
    assert!(
        refused(&on_circle).contains("straight lines"),
        "{on_circle}"
    );
    let no_part = run(&r, &mut s, "sheetmetal.flat_pattern", json!({}));
    assert!(refused(&no_part).contains("no_sheet_metal"));
}

#[test]
fn a_flange_whose_blank_would_run_into_the_plate_is_refused_as_too_long() {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.define",
        json!({"thickness": 2, "radius": 2}),
    ));
    // a U-shaped plate, slot x 40..60 for y 20..50
    let u = json!([
        [0, 0],
        [100, 0],
        [100, 50],
        [60, 50],
        [60, 20],
        [40, 20],
        [40, 50],
        [0, 50]
    ]);
    ok(&run(
        &r,
        &mut s,
        "feature.add_sheet_base",
        json!({"points": u}),
    ));
    // edge 3 is the slot wall at x = 60; bend zone 4.4 + 30 reaches across the 20 wide slot
    let e = refused(&flange(
        &r,
        &mut s,
        json!({"edge": {"index": 3}, "length": 30}),
    ));
    assert!(e.contains("longer than possible"), "{e}");
    // 4.4 + 10 does not
    let ok_one = flange(&r, &mut s, json!({"edge": {"index": 3}, "length": 10}));
    assert_eq!(ok(&ok_one)["built"], json!(true), "{ok_one}");
}

// ------------------------------------------------------------------------ the part follows

#[test]
fn a_flange_can_be_edited_and_the_part_and_pattern_follow() {
    let (r, mut s) = plate();
    let id = ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 30}),
    ))["feature"]
        .clone();
    let done = run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"length": 40, "angle": 60}}),
    );
    assert_eq!(ok(&done)["built"], json!(true), "{done}");
    let want = 10000.0 + 40.0 * 50.0 * 2.0 + sector(60.0, 2.0, 2.0, 50.0);
    assert!(near(volume(&r, &mut s), want, 1e-3));
    let ba = 60.0_f64.to_radians() * 2.8;
    let f = flat(&r, &mut s);
    assert!(near(
        f["blank"]["width"].as_f64().unwrap(),
        100.0 + ba + 40.0,
        1e-9
    ));
    // an angle out of range is accepted by the edit but the feature does not build, and says why
    let bad = run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"angle": 200}}),
    );
    assert_eq!(ok(&bad)["built"], json!(false));
    assert!(
        bad["result"]["error"]
            .as_str()
            .unwrap()
            .contains("angle must be above 0 and at most 180")
    );
    let flat_bad = run(&r, &mut s, "sheetmetal.flat_pattern", json!({}));
    assert!(refused(&flat_bad).contains("angle must be above 0 and at most 180"));
    // a wrong word in the fields is an error, not a default
    let typo = run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"lenght": 5}}),
    );
    assert_eq!(typo["ok"], json!(false), "{typo}");
    // back in range, suppressed, the flange is left out
    ok(&run(
        &r,
        &mut s,
        "feature.update",
        json!({"feature": id, "set": {"angle": 90}}),
    ));
    ok(&run(&r, &mut s, "feature.suppress", json!({"feature": id})));
    assert!(near(volume(&r, &mut s), 10000.0, 1e-9));
    assert_eq!(flat(&r, &mut s)["bend_count"], json!(0));
}

#[test]
fn changing_the_thickness_rebuilds_the_whole_part_and_its_pattern() {
    let (r, mut s) = plate();
    ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 30}),
    ));
    ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"index": 3}, "length": 20, "angle": 60}),
    ));
    // t 3 with the radius left at 2
    let done = run(
        &r,
        &mut s,
        "sheetmetal.define",
        json!({"thickness": 3, "radius": 2, "k_factor": 0.4}),
    );
    assert_eq!(ok(&done)["built"], json!(true), "{done}");
    let want = 100.0 * 50.0 * 3.0
        + 30.0 * 50.0 * 3.0
        + 20.0 * 50.0 * 3.0
        + sector(90.0, 2.0, 3.0, 50.0)
        + sector(60.0, 2.0, 3.0, 50.0);
    assert!(
        near(volume(&r, &mut s), want, 1e-3),
        "{} {want}",
        volume(&r, &mut s)
    );
    let (_, hi) = bbox(&r, &mut s);
    // 100 + r + t out, t + r + 30 up
    assert!(
        near(hi[0], 105.0, 1e-3) && near(hi[2], 35.0, 1e-3),
        "{hi:?}"
    );
    let f = flat(&r, &mut s);
    let ba1 = PI / 2.0 * (2.0 + 0.4 * 3.0);
    let ba2 = PI / 3.0 * (2.0 + 0.4 * 3.0);
    assert!(near(
        f["blank"]["width"].as_f64().unwrap(),
        100.0 + ba1 + 30.0 + ba2 + 20.0,
        1e-9
    ));
}

#[test]
fn the_thickness_can_be_a_parameter() {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "t", "expression": 2}),
    ));
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.define",
        json!({"thickness": "t", "radius": "t", "k_factor": 0.4}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_sheet_base",
        json!({"points": PLATE}),
    ));
    ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 30}),
    ));
    assert!(near(
        volume(&r, &mut s),
        10000.0 + 3000.0 + sector(90.0, 2.0, 2.0, 50.0),
        1e-3
    ));
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "t", "expression": 1}),
    ));
    let want = 5000.0 + 30.0 * 50.0 + sector(90.0, 1.0, 1.0, 50.0);
    assert!(
        near(volume(&r, &mut s), want, 1e-3),
        "{} {want}",
        volume(&r, &mut s)
    );
    let ba = PI / 2.0 * (1.0 + 0.4);
    assert!(near(
        flat(&r, &mut s)["blank"]["width"].as_f64().unwrap(),
        100.0 + ba + 30.0,
        1e-9
    ));
    // a parameter that makes the thickness nothing is an error of the part, not a crash
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "t", "expression": 0}),
    ));
    let broken = run(&r, &mut s, "sheetmetal.flat_pattern", json!({}));
    assert!(
        refused(&broken).contains("thickness must be above 0"),
        "{broken}"
    );
}

#[test]
fn every_flange_is_one_undo_step() {
    let (r, mut s) = plate();
    let before = volume(&r, &mut s);
    ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 30}),
    ));
    assert!(volume(&r, &mut s) > before + 1000.0);
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(volume(&r, &mut s), before, 1e-9));
    assert_eq!(flat(&r, &mut s)["bend_count"], json!(0));
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert_eq!(flat(&r, &mut s)["bend_count"], json!(1));
    // the sheet definition is one step too
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.define",
        json!({"thickness": 4, "radius": 4}),
    ));
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(near(
        flat(&r, &mut s)["sheet"]["thickness"].as_f64().unwrap(),
        2.0,
        1e-12
    ));
}

#[test]
fn the_part_saves_and_opens_again_with_everything_and_the_same_flat_pattern() {
    let (r, mut s) = plate();
    let first = ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"index": 1}, "length": 20}),
    ))["feature"]
        .clone();
    ok(&flange(
        &r,
        &mut s,
        json!({"parent": first, "length": 15, "direction": "down", "radius": 3}),
    ));
    ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"near": [0.0, 25.0, 0.0]}, "offset": 5, "width": 30, "length": 12, "angle": 120}),
    ));
    let before = (volume(&r, &mut s), flat(&r, &mut s));
    let d = dir("roundtrip");
    s.project_dir = Some(d.clone());
    ok(&run(&r, &mut s, "document.save", json!({"path": "sheet"})));
    let mut t = Session::new();
    t.project_dir = Some(d);
    ok(&run(
        &r,
        &mut t,
        "document.open",
        json!({"path": "sheet.sforge"}),
    ));
    let after = (volume(&r, &mut t), flat(&r, &mut t));
    assert!(near(after.0, before.0, 1e-9), "{} {}", after.0, before.0);
    assert_eq!(after.1, before.1);
    // the sheet is still the one that was defined, and still editable
    let m = ok(&run(&r, &mut t, "feature.get", json!({"feature": first}))).clone();
    assert_eq!(m["feature"]["type"], json!("sheet_flange"));
    ok(&run(
        &r,
        &mut t,
        "sheetmetal.define",
        json!({"thickness": 1, "radius": 1}),
    ));
    assert!(volume(&r, &mut t) < before.0 / 1.5);
}

#[test]
fn a_base_can_come_from_a_sketch_of_lines_in_any_direction_round() {
    let (r, mut s) = setup();
    ok(&run(&r, &mut s, "part.new", json!({})));
    ok(&run(
        &r,
        &mut s,
        "sheetmetal.define",
        json!({"thickness": 2, "radius": 2, "k_factor": 0.4}),
    ));
    let sk = ok(&run(&r, &mut s, "sketch.new", json!({"plane": "XY"})))["sketch"].clone();
    // clockwise, and the lines drawn in no particular order or direction
    for (a, b) in [
        ([0, 0], [0, 50]),
        ([100, 0], [100, 50]),
        ([0, 50], [100, 50]),
        ([100, 0], [0, 0]),
    ] {
        ok(&run(
            &r,
            &mut s,
            "sketch.add_line",
            json!({"sketch": sk, "from": a, "to": b}),
        ));
    }
    let made = run(
        &r,
        &mut s,
        "feature.add_sheet_base",
        json!({"sketch_id": sk}),
    );
    assert_eq!(ok(&made)["built"], json!(true), "{made}");
    assert!(near(volume(&r, &mut s), 10000.0, 1e-9));
    // the sketch's corners in the order the chain finds them: from the first line's start
    let id = ok(&flange(
        &r,
        &mut s,
        json!({"edge": {"near": [101.0, 25.0, 0.0]}, "length": 30}),
    ))["feature"]
        .clone();
    assert!(near(
        volume(&r, &mut s),
        10000.0 + 3000.0 + sector(90.0, 2.0, 2.0, 50.0),
        1e-3
    ));
    let f = flat(&r, &mut s);
    assert!(near(
        f["blank"]["width"].as_f64().unwrap(),
        100.0 + BA90 + 30.0,
        1e-9
    ));
    assert!(id.is_i64());
}
