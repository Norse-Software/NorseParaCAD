#![allow(clippy::unwrap_used, clippy::expect_used)]
//! F17.3: the options of the check (beam axis, buckling end factor K, clamped ends), several
//! bodies in one part, the report (text and PNG) and the material table against its documented
//! ranges. The expected numbers are textbook formulas worked out here.

mod common;

use common::{Rig, f, near};
use serde_json::{Value, json};
use sf_analysis::materials::{STRUCTURAL, by_name, doc_row};
use std::f64::consts::PI;

const E_STEEL: f64 = 210_000.0;
const DISCLAIMER: &str = "Indicative result, not a certification";

/// A beam 200 x 10 x 6 (x, y, z), both end faces held with `kind`, and a force down on the top
/// face (its centroid is in the middle of the span).
fn two_supports(rig: &mut Rig, kind: &str, force: f64) {
    rig.bar(200.0, 10.0, 6.0);
    rig.material("Steel S355");
    rig.support([0.0, 5.0, 3.0], kind);
    rig.support([200.0, 5.0, 3.0], kind);
    rig.force([100.0, 5.0, 6.0], force, [0.0, 0.0, -1.0]);
}

#[test]
fn clamped_ends_give_fl_over_8_and_fl3_over_192ei_for_a_central_load() {
    let mut rig = Rig::new("clamped");
    let (l, b, h, force): (f64, f64, f64, f64) = (200.0, 10.0, 6.0, 500.0);
    two_supports(&mut rig, "fixed", force);
    let i = b * h.powi(3) / 12.0;
    // the default: simple supports, F L / 4 (on the safe side), with a warning
    let r = rig.check();
    assert_eq!(r["beam"]["case"], "simply_supported");
    assert!(near(
        f(&r["beam"]["max_sigma_mpa"]),
        force * l / 4.0 * (h / 2.0) / i,
        0.01
    ));
    assert!(
        r["warnings"]
            .to_string()
            .contains("taken as simple supports")
    );
    // clamped at both ends
    rig.ok("analysis.set_options", json!({"two_supports": "clamped"}));
    assert_eq!(
        rig.ok("analysis.setup", json!({}))["options"]["two_supports"],
        "clamped"
    );
    let r = rig.check();
    assert_eq!(r["beam"]["case"], "clamped_clamped");
    assert_eq!(r["options"]["two_supports"], "clamped");
    let sigma = force * l / 8.0 * (h / 2.0) / i;
    let delta = force * l.powi(3) / (192.0 * E_STEEL * i);
    let got_s = f(&r["beam"]["max_sigma_mpa"]);
    let got_d = f(&r["beam"]["max_deflection_mm"]);
    assert!(near(got_s, sigma, 0.01), "sigma {got_s} want {sigma}");
    assert!(near(got_d, delta, 0.005), "delta {got_d} want {delta}");
    assert!((f(&r["beam"]["max_deflection_at"][0]) - 100.0).abs() < 2.0);
    // the moment at the ends and in the middle are both F L / 8
    let st = r["beam"]["stations"].as_array().unwrap();
    let m_at = |x: f64| {
        let s = st
            .iter()
            .min_by(|a, b| {
                (f(&a["at"][0]) - x)
                    .abs()
                    .total_cmp(&(f(&b["at"][0]) - x).abs())
            })
            .unwrap();
        f(&s["moment_nmm"])
    };
    for x in [0.0, 100.0, 200.0] {
        assert!(
            near(m_at(x), force * l / 8.0, 0.01),
            "M at {x}: {}",
            m_at(x)
        );
    }
    // and a quarter of the way the moment is zero (it changes sign at L / 4)
    assert!(m_at(50.0) < 0.02 * force * l / 8.0, "{}", m_at(50.0));
    // the clamps take F L / 8 each
    let cc = &r["beam"]["end_couples_nmm"];
    let mag = |v: &Value| (f(&v[0]).powi(2) + f(&v[1]).powi(2) + f(&v[2]).powi(2)).sqrt();
    assert!(near(mag(&cc[0]), force * l / 8.0, 0.01), "{cc}");
    assert!(near(mag(&cc[1]), force * l / 8.0, 0.01), "{cc}");
    assert!(r["warnings"].to_string().contains("perfectly clamped"));
    // back to simple supports
    rig.ok("analysis.set_options", json!({"two_supports": "simple"}));
    assert_eq!(rig.check()["beam"]["case"], "simply_supported");
}

#[test]
fn clamped_ends_with_a_load_off_the_middle_give_fab2_over_l2() {
    let mut rig = Rig::new("clamped-off");
    let (l, b, h, force, a): (f64, f64, f64, f64, f64) = (200.0, 10.0, 6.0, 400.0, 50.0);
    let bb = l - a;
    rig.bar(l, b, h);
    rig.material("Steel S355");
    rig.support([0.0, 5.0, 3.0], "fixed");
    rig.support([200.0, 5.0, 3.0], "fixed");
    rig.ok(
        "analysis.add_load",
        json!({"kind": "force", "point": [a, 5.0, 3.0], "vector": [0.0, 0.0, -force]}),
    );
    rig.ok("analysis.set_options", json!({"two_supports": "clamped"}));
    let r = rig.check();
    let i = b * h.powi(3) / 12.0;
    // the largest moment is at the near clamp: F a b^2 / L^2
    let m_a = force * a * bb * bb / (l * l);
    let sigma = m_a * (h / 2.0) / i;
    assert!(
        near(f(&r["beam"]["max_sigma_mpa"]), sigma, 0.01),
        "{} {sigma}",
        r["beam"]["max_sigma_mpa"]
    );
    assert!(f(&r["weakest"]["location"][0]) < 2.0);
    // the deflection under the load: F a^3 b^3 / (3 E I L^3)
    let under = force * a.powi(3) * bb.powi(3) / (3.0 * E_STEEL * i * l.powi(3));
    let st = r["beam"]["stations"].as_array().unwrap();
    let at_load = st
        .iter()
        .min_by(|p, q| {
            (f(&p["at"][0]) - a)
                .abs()
                .total_cmp(&(f(&q["at"][0]) - a).abs())
        })
        .unwrap();
    assert!(
        near(f(&at_load["deflection_mm"]), under, 0.01),
        "{} {under}",
        at_load["deflection_mm"]
    );
    // the far clamp: F a^2 b / L^2
    let cc = &r["beam"]["end_couples_nmm"];
    let mag = |v: &Value| (f(&v[0]).powi(2) + f(&v[1]).powi(2) + f(&v[2]).powi(2)).sqrt();
    assert!(near(mag(&cc[0]), m_a, 0.01), "{cc}");
    assert!(
        near(mag(&cc[1]), force * a * a * bb / (l * l), 0.01),
        "{cc}"
    );
}

#[test]
fn clamped_ends_need_two_fixed_supports() {
    let mut rig = Rig::new("clamped-pinned");
    two_supports(&mut rig, "pinned", 500.0);
    rig.ok("analysis.set_options", json!({"two_supports": "clamped"}));
    let r = rig.check();
    assert_eq!(r["beam"]["case"], "simply_supported");
    assert!(r["warnings"].to_string().contains("not both fixed"), "{r}");
    assert!(r["beam"]["end_couples_nmm"].is_null());
    let (code, _) = rig.err("analysis.set_options", json!({"two_supports": "glued"}));
    assert!(!code.is_empty());
}

/// A column 200 long, 10 x 10, held at x = 0 and pushed along -x at x = 200.
fn column(rig: &mut Rig, push: f64) {
    rig.bar(200.0, 10.0, 10.0);
    rig.material("Steel S235");
    rig.support([0.0, 5.0, 5.0], "fixed");
    rig.force([200.0, 5.0, 5.0], push, [-1.0, 0.0, 0.0]);
}

#[test]
fn each_buckling_end_factor_gives_pi2_ei_over_kl_squared() {
    let mut rig = Rig::new("k-factor");
    let push = 1000.0;
    column(&mut rig, push);
    let (l, i) = (200.0, 10.0 * 10.0f64.powi(3) / 12.0);
    let pcr = |k: f64| PI * PI * E_STEEL * i / (k * l).powi(2);
    // auto: a cantilever, K = 2
    let r = rig.check();
    let bk = &r["beam"]["buckling"];
    assert_eq!(f(&bk["k"]), 2.0);
    assert!(near(f(&bk["p_cr_n"]), pcr(2.0), 1e-6), "{bk}");
    assert!(near(f(&bk["safety"]), pcr(2.0) / push, 1e-6));
    for k in [1.0, 2.0, 0.5, 0.7] {
        rig.ok("analysis.set_options", json!({"buckling_k": k}));
        let r = rig.check();
        let bk = &r["beam"]["buckling"];
        assert_eq!(f(&bk["k"]), k);
        assert!(near(f(&bk["p_cr_n"]), pcr(k), 1e-6), "K {k}: {bk}");
        assert_eq!(f(&r["options"]["buckling_k"]), k);
    }
    // back to the one that follows the case
    rig.ok("analysis.set_options", json!({"auto_k": true}));
    let r = rig.check();
    assert_eq!(f(&r["beam"]["buckling"]["k"]), 2.0);
    assert!(r["options"]["buckling_k"].is_null());
    let (code, _) = rig.err("analysis.set_options", json!({"buckling_k": 0}));
    assert_eq!(code, "invalid_input");
}

#[test]
fn clamped_ends_take_k_one_half_unless_given() {
    let mut rig = Rig::new("k-clamped");
    let push = 1000.0;
    rig.bar(200.0, 10.0, 10.0);
    rig.material("Steel S235");
    rig.support([0.0, 5.0, 5.0], "fixed");
    rig.support([200.0, 5.0, 5.0], "fixed");
    // pushed along the axis towards the first support, on the top face in the middle (the
    // first support takes the axial force, so the first half is in compression)
    rig.force([100.0, 5.0, 10.0], push, [-1.0, 0.0, 0.0]);
    let i = 10.0 * 10.0f64.powi(3) / 12.0;
    let pcr = |k: f64| PI * PI * E_STEEL * i / (k * 200.0f64).powi(2);
    let r = rig.check();
    assert_eq!(f(&r["beam"]["buckling"]["k"]), 1.0);
    rig.ok("analysis.set_options", json!({"two_supports": "clamped"}));
    let r = rig.check();
    let bk = &r["beam"]["buckling"];
    assert_eq!(f(&bk["k"]), 0.5);
    assert!(near(f(&bk["p_cr_n"]), pcr(0.5), 1e-6), "{bk}");
    rig.ok("analysis.set_options", json!({"buckling_k": 0.7}));
    assert_eq!(f(&rig.check()["beam"]["buckling"]["k"]), 0.7);
}

#[test]
fn the_beam_axis_can_be_chosen() {
    let mut rig = Rig::new("axis");
    // 30 along x, 40 along y, 10 high: the long axis is y, but the part is held at x = 0 and
    // loaded at x = 30, a cantilever along x
    let (l, b, h, force): (f64, f64, f64, f64) = (30.0, 40.0, 10.0, 200.0);
    rig.bar(l, b, h);
    rig.material("Steel S235");
    rig.support([0.0, 20.0, 5.0], "fixed");
    rig.force([30.0, 20.0, 5.0], force, [0.0, 0.0, -1.0]);
    let auto = rig.check();
    assert_eq!(auto["options"]["axis"], "auto");
    let a = &auto["beam"]["axis"];
    assert!(f(&a[1]).abs() > 0.999, "{a}");
    for (axis, want) in [
        ([1.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
        ([0.0, 1.0, 0.0], [0.0, 1.0, 0.0]),
    ] {
        rig.ok("analysis.set_options", json!({"axis": axis}));
        let r = rig.check();
        let got = &r["beam"]["axis"];
        for k in 0..3 {
            assert!((f(&got[k]) - want[k]).abs() < 1e-12, "{got}");
        }
        assert_eq!(r["options"]["axis"], json!(axis));
    }
    rig.ok("analysis.set_options", json!({"axis": [1.0, 0.0, 0.0]}));
    let r = rig.check();
    let sigma = 6.0 * force * l / (b * h * h);
    assert!(near(f(&r["beam"]["max_sigma_mpa"]), sigma, 0.01), "{r}");
    assert!(near(f(&r["beam"]["length_mm"]), l, 1e-6));
    // along Z the beam is 10 long
    rig.ok("analysis.set_options", json!({"axis": [0.0, 0.0, 1.0]}));
    let r = rig.check();
    assert!(near(f(&r["beam"]["length_mm"]), h, 1e-6), "{r}");
    rig.ok("analysis.set_options", json!({"auto_axis": true}));
    assert_eq!(rig.check()["options"]["axis"], "auto");
}

/// Two separate beams in one part: A 100 x 10 x 5 at the origin, B 200 x 20 x 10 at y = 50,
/// each held at x = 0 with a force down at its far end.
fn two_beams(rig: &mut Rig) {
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 100, "b": 10, "c": 5, "body_name": "BeamA"}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 200, "b": 20, "c": 10, "operation": "new",
               "origin": [0, 50, 0], "body_name": "BeamB"}),
    );
    rig.material("Steel S235");
    rig.support([0.0, 5.0, 2.5], "fixed");
    rig.support([0.0, 60.0, 5.0], "fixed");
    rig.force([100.0, 5.0, 2.5], 100.0, [0.0, 0.0, -1.0]);
    rig.force([200.0, 60.0, 5.0], 300.0, [0.0, 0.0, -1.0]);
}

fn cantilever(force: f64, l: f64, b: f64, h: f64) -> (f64, f64) {
    (
        6.0 * force * l / (b * h * h),
        4.0 * force * l.powi(3) / (E_STEEL * b * h.powi(3)),
    )
}

#[test]
fn each_body_of_a_part_is_checked_on_its_own() {
    let mut rig = Rig::new("bodies");
    two_beams(&mut rig);
    let setup = rig.ok("analysis.setup", json!({}));
    assert_eq!(
        setup["bodies"],
        json!([
            {"name": "BeamA", "supports": ["S1"], "loads": ["L1"]},
            {"name": "BeamB", "supports": ["S2"], "loads": ["L2"]},
        ])
    );
    let (sa, da) = cantilever(100.0, 100.0, 10.0, 5.0);
    let (sb, db) = cantilever(300.0, 200.0, 20.0, 10.0);
    let a = rig.ok("analysis.check", json!({"body": "BeamA", "overlay": true}));
    assert_eq!(a["body"], "BeamA");
    assert!(near(f(&a["beam"]["max_sigma_mpa"]), sa, 0.01), "{a}");
    assert!(near(f(&a["beam"]["max_deflection_mm"]), da, 0.001));
    assert_eq!(a["supports_used"], json!(["S1"]));
    assert_eq!(a["loads_used"], json!(["L1"]));
    // its colour map is of its own mesh only
    for p in a["overlay"]["positions"].as_array().unwrap() {
        assert!(f(&p[1]) <= 10.0 + 1e-6, "{p}");
    }
    let b = rig.ok("analysis.check", json!({"body": "BeamB", "overlay": true}));
    assert_eq!(b["body"], "BeamB");
    assert!(near(f(&b["beam"]["max_sigma_mpa"]), sb, 0.01), "{b}");
    assert!(near(f(&b["beam"]["max_deflection_mm"]), db, 0.001));
    assert_eq!(b["supports_used"], json!(["S2"]));
    for p in b["overlay"]["positions"].as_array().unwrap() {
        assert!(f(&p[1]) >= 50.0 - 1e-6, "{p}");
    }
    assert!(near(f(&b["min_safety"]), 235.0 / sb, 0.01));
    // no body given: the first with a support, and a warning naming both
    let d = rig.check();
    assert_eq!(d["body"], "BeamA");
    assert_eq!(d["bodies"], json!(["BeamA", "BeamB"]));
    let w = d["warnings"].to_string();
    assert!(w.contains("2 bodies (BeamA, BeamB)"), "{w}");
    // a body that is not there
    let (code, msg) = rig.err("analysis.check", json!({"body": "BeamC"}));
    assert_eq!(code, "unknown_body");
    assert!(msg.contains("BeamC"), "{msg}");
    // a load at a point counts for the body nearest to it: 50 N at the middle of B
    rig.ok(
        "analysis.add_load",
        json!({"kind": "force", "point": [100.0, 60.0, 5.0], "vector": [0.0, 0.0, -50.0]}),
    );
    let b2 = rig.ok("analysis.check", json!({"body": "BeamB"}));
    let sigma_b2 = 6.0 * (300.0 * 200.0 + 50.0 * 100.0) / (20.0 * 100.0);
    assert!(
        near(f(&b2["beam"]["max_sigma_mpa"]), sigma_b2, 0.01),
        "{b2}"
    );
    let a2 = rig.ok("analysis.check", json!({"body": "BeamA"}));
    assert!(near(f(&a2["beam"]["max_sigma_mpa"]), sa, 0.01));
    // a body with no support of its own
    rig.ok("analysis.remove", json!({"id": "S2"}));
    let (code, msg) = rig.err("analysis.check", json!({"body": "BeamB"}));
    assert_eq!(code, "no_support");
    assert!(msg.contains("BeamB") && msg.contains("S1"), "{msg}");
}

/// The numbers in a line of text.
fn numbers(line: &str) -> Vec<f64> {
    line.split(|c: char| c.is_whitespace() || c == ',' || c == ':' || c == '(' || c == ')')
        .filter_map(|t| t.parse::<f64>().ok())
        .collect()
}

#[test]
fn the_report_is_written_as_text_and_png_with_the_disclaimer_and_the_numbers() {
    let mut rig = Rig::new("report");
    let (l, b, h, force): (f64, f64, f64, f64) = (100.0, 10.0, 5.0, 100.0);
    rig.bar(l, b, h);
    rig.material("Steel S235");
    rig.support([0.0, 5.0, 2.5], "fixed");
    rig.force([100.0, 5.0, 2.5], force, [0.0, 0.0, -1.0]);
    let v = rig.ok("analysis.report", json!({"path": "out/beam-report.txt"}));
    let txt = std::path::PathBuf::from(v["text_path"].as_str().unwrap());
    let png_path = std::path::PathBuf::from(v["png_path"].as_str().unwrap());
    assert_eq!(txt, rig.dir.join("out/beam-report.txt"));
    assert_eq!(png_path, rig.dir.join("out/beam-report.png"));
    assert_eq!(v["disclaimer"], DISCLAIMER);
    assert_eq!(v["status"], "fails");
    let text = std::fs::read_to_string(&txt).unwrap();
    // the disclaimer at the top and at the bottom
    let lines: Vec<&str> = text.lines().collect();
    assert!(text.matches(DISCLAIMER).count() >= 2, "{text}");
    assert!(lines[..5].iter().any(|x| x.contains(DISCLAIMER)), "{text}");
    let last = lines.iter().rev().find(|x| x.contains(DISCLAIMER)).unwrap();
    let last_at = lines.iter().rposition(|x| x == last).unwrap();
    assert!(last_at + 3 >= lines.len(), "{text}");
    // the document, the date, the material and its constants, the setup
    assert!(text.contains("Document:  "), "{text}");
    let date = lines.iter().find(|x| x.starts_with("Date:")).unwrap();
    let d = date.trim_start_matches("Date:").trim();
    assert_eq!(d.len(), 10);
    assert_eq!(d.as_bytes()[4], b'-');
    for want in [
        "Steel S235",
        "Young's modulus E      210000 MPa",
        "Poisson's ratio nu     0.3",
        "Yield strength         235 MPa",
        "Tensile strength       360 MPa",
        "Density                7.85 g/cm3",
        "EN 10025-2",
        "S1 Fixed face",
        "L1 Force",
        "Status: fails",
        "cantilever",
    ] {
        assert!(text.contains(want), "{want} missing:\n{text}");
    }
    // sigma = N / A + M c / I with the numbers put in: recomputed here
    let at = lines
        .iter()
        .position(|x| x.trim() == "sigma = N / A + M c / I")
        .unwrap();
    let put = numbers(lines[at + 1]);
    // N, A, M, c, I
    assert_eq!(put.len(), 5, "{}", lines[at + 1]);
    let i = b * h.powi(3) / 12.0;
    assert!(put[0].abs() < 1e-6);
    assert!(near(put[1], b * h, 1e-6), "{put:?}");
    assert!(near(put[2], force * l, 1e-4), "{put:?}");
    assert!(near(put[3], h / 2.0, 1e-6), "{put:?}");
    assert!(near(put[4], i, 1e-6), "{put:?}");
    let sigma = force * l * (h / 2.0) / i;
    let res = numbers(lines[at + 2]);
    assert_eq!(res.len(), 3, "{}", lines[at + 2]);
    assert!(res[0].abs() < 1e-9);
    assert!(near(res[1], sigma, 0.001), "{res:?}");
    assert!(near(res[2], sigma, 0.001), "{res:?}");
    let n = lines
        .iter()
        .find(|x| x.contains("Safety factor n = yield strength / sigma"))
        .unwrap();
    let nn = numbers(n);
    assert!(near(*nn.last().unwrap(), 235.0 / sigma, 0.01), "{n}");
    assert!(text.contains(&format!("Largest stress:         {sigma:.2} MPa")));
    // the PNG: decodes, has the size, is not blank (red at the clamp, green at the tip)
    let bytes = std::fs::read(&png_path).unwrap();
    let dec = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = dec.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!((info.width, info.height), (1500, 1000));
    let ch = info.color_type.samples();
    let px: Vec<&[u8]> = buf[..info.buffer_size()].chunks(ch).collect();
    // the picture of the part: x 8 to 188 mm, y 34 to 174 mm up from the bottom of the
    // 300 x 200 mm sheet, at 5 pixels a millimetre (a margin left off for the frame)
    let in_picture = |i: usize| {
        let (x, y) = (i % 1500, i / 1500);
        (45..935).contains(&x) && (135..825).contains(&y)
    };
    let red = px
        .iter()
        .enumerate()
        .filter(|(i, p)| in_picture(*i) && p[0] > 150 && p[1] < 80 && p[2] < 80)
        .count();
    let green = px
        .iter()
        .enumerate()
        .filter(|(i, p)| in_picture(*i) && p[1] > 120 && p[0] < 110 && p[2] < 110)
        .count();
    let dark = px
        .iter()
        .filter(|p| p[0] < 60 && p[1] < 60 && p[2] < 60)
        .count();
    assert!(red > 300, "red {red}");
    assert!(green > 2000, "green {green}");
    assert!(dark > 500, "no text: {dark}");
    let mut colours: Vec<[u8; 3]> = px.iter().map(|p| [p[0], p[1], p[2]]).collect();
    colours.sort_unstable();
    colours.dedup();
    assert!(colours.len() > 100, "{}", colours.len());
    // the same again is refused, unless told to write over it
    let (code, _) = rig.err("analysis.report", json!({"path": "out/beam-report"}));
    assert_eq!(code, "file_exists");
    rig.ok(
        "analysis.report",
        json!({"path": "out/beam-report.png", "overwrite": true}),
    );
    // outside the project folder: refused
    let (code, _) = rig.err("analysis.report", json!({"path": "/tmp/escape-report"}));
    assert_eq!(code, "outside_project");
    // no path: next to the document, here in the project folder
    let v = rig.ok("analysis.report", json!({}));
    let p = std::path::PathBuf::from(v["text_path"].as_str().unwrap());
    assert_eq!(p.parent().unwrap(), rig.dir);
    assert!(
        p.file_name()
            .unwrap()
            .to_string_lossy()
            .ends_with("-stress-report.txt")
    );
    assert!(p.exists());
}

#[test]
fn the_default_report_folder_is_never_the_home_folder() {
    use sf_analysis::report::{default_folder, paths_for};
    use std::path::Path;
    let temp = Path::new("/tmp");
    assert_eq!(
        default_folder(Some(Path::new("/w/p/a.sforge")), None, temp),
        Path::new("/w/p")
    );
    assert_eq!(
        default_folder(
            Some(Path::new("/w/p/a.sforge")),
            Some(Path::new("/w")),
            temp
        ),
        Path::new("/w/p")
    );
    // the document outside the project: the project
    assert_eq!(
        default_folder(Some(Path::new("/x/a.sforge")), Some(Path::new("/w")), temp),
        Path::new("/w")
    );
    assert_eq!(
        default_folder(None, None, temp),
        Path::new("/tmp/Norse ParaCAD")
    );
    let (t, p) = paths_for(Path::new("/w/r.png"));
    assert_eq!(
        (t.as_path(), p.as_path()),
        (Path::new("/w/r.txt"), Path::new("/w/r.png"))
    );
    let (t, _) = paths_for(Path::new("/w/r.v2"));
    assert_eq!(t, Path::new("/w/r.v2.txt"));
}

#[test]
fn a_report_of_a_body_in_a_part_with_two_names_it() {
    let mut rig = Rig::new("report-bodies");
    two_beams(&mut rig);
    let v = rig.ok("analysis.report", json!({"path": "b", "body": "BeamB"}));
    assert_eq!(v["body"], "BeamB");
    let text = std::fs::read_to_string(v["text_path"].as_str().unwrap()).unwrap();
    assert!(
        text.contains("Body:      BeamB (bodies in the part: BeamA, BeamB)"),
        "{text}"
    );
    let (sb, _) = cantilever(300.0, 200.0, 20.0, 10.0);
    assert!(
        text.contains(&format!("Largest stress:         {sb:.2} MPa")),
        "{text}"
    );
}

#[test]
fn every_material_value_lies_in_its_documented_range() {
    let doc = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/ANALYSIS.md"),
    )
    .unwrap();
    assert_eq!(STRUCTURAL.len(), 13);
    for m in STRUCTURAL {
        let p = &m.plausible;
        let inside = |x: f64, r: (f64, f64), what: &str| {
            assert!(r.0 <= r.1, "{} {what}: {r:?}", m.name);
            assert!(
                (r.0..=r.1).contains(&x),
                "{} {what}: {x} not in {r:?}",
                m.name
            );
        };
        inside(m.youngs_modulus, p.youngs_modulus, "E");
        inside(m.poisson_ratio, p.poisson_ratio, "nu");
        inside(m.yield_strength, p.yield_strength, "yield");
        inside(m.ultimate_strength, p.ultimate_strength, "ultimate");
        inside(m.density, p.density, "density");
        // G = E / (2 (1 + nu))
        let g = m.youngs_modulus / (2.0 * (1.0 + m.poisson_ratio));
        assert!((m.shear_modulus() - g).abs() <= 1e-9 * g, "{}", m.name);
        assert!(!m.basis.is_empty() && !m.source.is_empty(), "{}", m.name);
        // the document has the same row
        let row = doc_row(m);
        assert!(doc.contains(&row), "docs/ANALYSIS.md lacks the row\n{row}");
    }
    // what the answers give
    let mut rig = Rig::new("materials");
    let all = rig.ok("analysis.materials", json!({}));
    for m in all["materials"].as_array().unwrap() {
        let e = f(&m["youngs_modulus_mpa"]);
        let nu = f(&m["poisson_ratio"]);
        assert!((f(&m["shear_modulus_mpa"]) - e / (2.0 * (1.0 + nu))).abs() < 0.06);
        let r = &m["plausible"]["yield_strength_mpa"];
        assert!(f(&r[0]) <= f(&m["yield_strength_mpa"]));
        assert!(m["basis"].is_string() && m["verify"].is_string());
    }
    // the values this check changed are as the standards' conservative end
    let x = |n: &str| by_name(n).unwrap();
    assert_eq!(x("Stainless steel 304").yield_strength, 190.0);
    assert_eq!(x("Grey cast iron").yield_strength, 200.0);
    assert_eq!(x("Grey cast iron").youngs_modulus, 88_000.0);
    assert_eq!(x("Brass").yield_strength, 100.0);
    assert_eq!(x("Aluminium 6061-T6").yield_strength, 240.0);
}

#[test]
fn a_small_deflection_is_written_with_significant_digits_everywhere() {
    // 200 x 20 x 10 cantilever with 0.05 N at the tip: F L^3 / (3 E I) = 3.8e-4 mm
    let mut rig = Rig::new("small-deflection");
    rig.bar(200.0, 20.0, 10.0);
    rig.material("Steel S235");
    rig.support([0.0, 10.0, 5.0], "fixed");
    rig.force([200.0, 10.0, 5.0], 0.05, [0.0, 0.0, -1.0]);
    let r = rig.check();
    let mm = f(&r["max_deflection"]["mm"]);
    let want = 0.05 * 200f64.powi(3) / (3.0 * E_STEEL * 20.0 * 10f64.powi(3) / 12.0);
    assert!(near(mm, want, 0.01) && mm < 0.001, "{mm} against {want}");
    let digits = sf_analysis::sig(mm, 3);
    assert!(digits.starts_with("0.000") && digits.len() == 8, "{digits}");
    let line = r["report"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .find(|l| l.starts_with("Largest deflection"))
        .unwrap();
    assert!(line.contains(&digits), "{line}");
    rig.ok("analysis.report", json!({"path": "small"}));
    let text = std::fs::read_to_string(rig.dir.join("small.txt")).unwrap();
    assert!(
        text.contains(&format!("Largest deflection:     {digits} mm")),
        "{text}"
    );
    assert!(!text.contains("0.0004 mm"), "{text}");
    // the picture says it the same way
    let ctx = sf_analysis::report::Context {
        doc_name: "d".into(),
        doc_id: "d".into(),
        date: "2026-10-25".into(),
        supports: vec![],
        loads: vec![],
    };
    let scene = format!("{:?}", sf_analysis::report::sheet(&r, &ctx));
    assert!(
        scene.contains(&format!("Largest deflection {digits} mm")),
        "the picture does not say {digits}"
    );
}
