#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The brim switch's modes (toggle 1): the ring, mouse ears on the
//! sharp corners, and one flat pad with the word "Remove" pressed into it. Every expected number
//! is worked out here: the pad is the ring's area (`2 w (a + b)` and a 48-gon of radius `w`) less
//! nothing under the model, a pocket of the word is `depth x pixels x pitch x 0.85 pitch`
//! with the pixels counted from the font's own letters written out below, and an ear is the
//! fan of triangles from its corner round the 270 degrees the model leaves free.

mod common;

use std::f64::consts::TAU;

use common::{Rig, f, near};
use serde_json::{Value, json};
use sf_print::threemf;
use sf_sculpt::export::{Mesh, health};

fn ngon(r: f64, n: usize) -> f64 {
    0.5 * n as f64 * r * r * (TAU / n as f64).sin()
}

/// The letters of "Remove" as the font draws them, written out here a second time (7 rows, 5
/// columns, a blank column between two letters).
const WORD: [[&str; 7]; 6] = [
    [
        "####.", "#...#", "#...#", "####.", "#..#.", "#...#", "#...#",
    ],
    [
        ".....", ".....", "#####", "#...#", "#####", "#....", "#####",
    ],
    [
        ".....", ".....", "#####", "#.#.#", "#.#.#", "#.#.#", "#.#.#",
    ],
    [
        ".....", ".....", "#####", "#...#", "#...#", "#...#", "#####",
    ],
    [
        ".....", ".....", "#...#", "#...#", "#...#", ".#.#.", "..#..",
    ],
    [
        ".....", ".....", "#####", "#...#", "#####", "#....", "#####",
    ],
];

/// The set pixels counted in the letters above.
fn pixels() -> usize {
    WORD.iter()
        .flat_map(|l| l.iter())
        .map(|row| row.chars().filter(|c| *c == '#').count())
        .sum()
}

/// The rectangles of the word at pitch `p` with its lower left corner at `at`: one per run of
/// set pixels in a row, 0.85 p high (written from the letters above, not from the engine).
fn word_rects(at: [f64; 2], p: f64) -> Vec<[f64; 4]> {
    let mut out = Vec::new();
    for row in 0..7 {
        // the row as 35 columns
        let mut line = String::new();
        for (k, letter) in WORD.iter().enumerate() {
            line.push_str(letter[row]);
            if k < 5 {
                line.push('.');
            }
        }
        let b = line.as_bytes();
        let mut c = 0;
        while c < b.len() {
            if b[c] == b'#' {
                let start = c;
                while c < b.len() && b[c] == b'#' {
                    c += 1;
                }
                let y = at[1] + (6 - row) as f64 * p + 0.075 * p;
                out.push([
                    at[0] + start as f64 * p,
                    y,
                    at[0] + c as f64 * p,
                    y + 0.85 * p,
                ]);
            } else {
                c += 1;
            }
        }
    }
    out
}

fn list(rig: &mut Rig) -> Vec<Value> {
    rig.ok("print.support_list", json!({}))["supports"]
        .as_array()
        .unwrap()
        .clone()
}

fn closed(m: &Mesh) {
    let h = health(m, 1e-9);
    assert!(h.watertight && h.outward && h.consistent_winding, "{h:?}");
    assert_eq!(h.self_intersections, 0);
}

fn export(rig: &mut Rig, name: &str) -> threemf::ThreeMf {
    rig.ok("print.export", json!({"path": name, "overwrite": true}));
    threemf::read(&std::fs::read(rig.dir.join(format!("{name}.3mf"))).unwrap()).unwrap()
}

fn placed_mesh(m: &threemf::ThreeMf, name: &str) -> Mesh {
    let o = m.objects.iter().find(|o| o.name == name).unwrap();
    let item = m.items.iter().find(|i| i.objectid == o.id).unwrap();
    m.placed_mesh(item).unwrap()
}

/// A box a x b x 10 with the middle of its footprint at (100, 100).
fn boxed(rig: &mut Rig, a: f64, b: f64) {
    rig.boxed(a, b, 10.0);
    rig.ok("print.place", json!({"at": [100, 100]}));
}

/// The pad's pockets as found in the mesh: the points at the floor height, 0.1 under the top.
fn floor_points(m: &Mesh, top: f64) -> Vec<[f64; 2]> {
    let mut v: Vec<[f64; 2]> = m
        .points
        .iter()
        .filter(|p| (p[2] - (top - 0.1)).abs() < 1e-9)
        .map(|p| [p[0], p[1]])
        .collect();
    v.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    v.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
    v
}

#[test]
fn a_single_pad_is_the_ring_less_the_word_and_the_word_reads_from_above() {
    let mut rig = Rig::new("pad-box");
    boxed(&mut rig, 20.0, 30.0);
    let a = rig.ok(
        "print.support_add",
        json!({"type": "brim", "mode": "single_pad"}),
    );
    let s = &a["supports"][0];
    assert_eq!(s["status"], json!("built"), "{s}");
    assert_eq!(s["mode"], json!("single_pad"));
    // the margin is 5 wide: the word fits at pitch 0.5 (3.5 high) below the footprint
    let m = export(&mut rig, "pad");
    let mesh = placed_mesh(&m, "Solid1 brim 1");
    closed(&mesh);
    let top = 0.2;
    let (lo, hi) = mesh.bounding_box().unwrap();
    assert!(near(lo[2], 0.0, 1e-12) && near(hi[2], top, 1e-12));
    // the pockets: where the letters are (read from the letters written out here), mirrored
    // never: left to right, the top row at the largest y
    let floor = floor_points(&mesh, top);
    assert!(!floor.is_empty());
    let (fx0, fx1) = (floor[0][0], floor[floor.len() - 1][0]);
    let p = (fx1 - fx0) / 35.0;
    assert!(near(p, 0.5, 1e-9), "pitch {p}");
    let fy0 = floor.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min);
    let rects = word_rects([fx0, fy0 - 0.075 * p], p);
    // every pixel boundary on the top and bottom edge of a run is a point of the floor
    let mut expect: Vec<[f64; 2]> = Vec::new();
    for r in &rects {
        let n = ((r[2] - r[0]) / p).round() as usize;
        for k in 0..=n {
            expect.push([r[0] + k as f64 * p, r[1]]);
            expect.push([r[0] + k as f64 * p, r[3]]);
        }
    }
    expect.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    expect.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
    assert_eq!(floor.len(), expect.len());
    for (g, e) in floor.iter().zip(&expect) {
        assert!(
            near(g[0], e[0], 1e-9) && near(g[1], e[1], 1e-9),
            "{g:?} vs {e:?}"
        );
    }
    // the word lies in the free margin: below the footprint (y 85 to 115, x 90 to 110) and
    // inside the pad (0.4 from its edge and from the footprint)
    let fy1 = floor.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max);
    assert!(
        fy1 + 0.4 <= 85.0 + 1e-9 && fy0 - 0.4 >= 80.0 - 1e-9,
        "{fy0} {fy1}"
    );
    // volume: the ring's area times 0.2 less the pockets
    let area = 2.0 * 5.0 * 50.0 + ngon(5.0, 48);
    let cut = 0.1 * pixels() as f64 * p * 0.85 * p;
    assert!(
        near(mesh.signed_volume(), area * top - cut, 1e-6),
        "{} vs {} - {cut}",
        mesh.signed_volume(),
        area * top
    );
    assert!(near(f(&s["volume_mm3"]), area * top - cut, 1e-3));
    // the pad never overlaps the footprint: no point of it inside the box, and it touches it
    for q in &mesh.points {
        assert!(
            !(q[0] > 90.0 + 1e-9
                && q[0] < 110.0 - 1e-9
                && q[1] > 85.0 + 1e-9
                && q[1] < 115.0 - 1e-9),
            "{q:?} is under the model"
        );
    }
    // the same every time, and undo / save / open carry it
    let a1 = std::fs::read(rig.dir.join("pad.3mf")).unwrap();
    rig.ok("print.export", json!({"path": "pad2", "overwrite": true}));
    assert_eq!(a1, std::fs::read(rig.dir.join("pad2.3mf")).unwrap());
    let want = list(&mut rig);
    rig.ok("print.support_set", json!({"id": 1, "mode": "ring"}));
    assert_eq!(list(&mut rig)[0]["mode"], json!("ring"));
    rig.s.undo().unwrap();
    assert_eq!(list(&mut rig), want);
    rig.ok("document.save", json!({"path": "pad.sforge"}));
    let mut other = Rig::new("pad-box2");
    other.s.project_dir = Some(rig.dir.clone());
    other.ok("document.open", json!({"path": "pad.sforge"}));
    assert_eq!(list(&mut other), want);
}

#[test]
fn the_word_takes_a_bigger_pitch_where_the_margin_allows_and_is_left_out_where_it_does_not() {
    // a 12 mm margin: pitch 0.8 (5.6 high, 28 wide) fits below the footprint
    let mut rig = Rig::new("pad-wide");
    boxed(&mut rig, 40.0, 30.0);
    rig.ok(
        "print.support_add",
        json!({"type": "brim", "mode": "single_pad", "width": 12}),
    );
    let m = export(&mut rig, "wide");
    let mesh = placed_mesh(&m, "Solid1 brim 1");
    closed(&mesh);
    let floor = floor_points(&mesh, 0.2);
    let p = (floor[floor.len() - 1][0] - floor[0][0]) / 35.0;
    assert!(near(p, 0.8, 1e-9), "{p}");
    let area = 2.0 * 12.0 * 70.0 + ngon(12.0, 48);
    let cut = 0.1 * pixels() as f64 * p * 0.85 * p;
    assert!(near(mesh.signed_volume(), area * 0.2 - cut, 1e-6));
    // a small body: the pad is 14 wide, the word 17.5: no word, and the notes say so
    let mut rig = Rig::new("pad-small");
    boxed(&mut rig, 4.0, 4.0);
    let a = rig.ok(
        "print.support_add",
        json!({"type": "brim", "mode": "single_pad"}),
    );
    let s = &a["supports"][0];
    assert_eq!(s["status"], json!("built"));
    assert!(
        s["detail"].as_str().unwrap().contains("left out"),
        "{}",
        s["detail"]
    );
    let m = export(&mut rig, "small");
    let mesh = placed_mesh(&m, "Solid1 brim 1");
    closed(&mesh);
    let area = 2.0 * 5.0 * 8.0 + ngon(5.0, 48);
    assert!(near(mesh.signed_volume(), area * 0.2, 1e-6));
    assert!(floor_points(&mesh, 0.2).is_empty());
    // a pad lower than 0.2 is too thin to press 0.1 into: no word, and it says so
    let a = rig.ok("print.support_set", json!({"id": 1, "height": 0.15}));
    assert!(
        a["supports"][0]["detail"]
            .as_str()
            .unwrap()
            .contains("lower than")
    );
}

#[test]
fn the_pad_fills_the_notch_of_an_l_shaped_footprint_that_the_ring_leaves_open() {
    let mut rig = Rig::new("pad-l");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 30, "b": 10, "c": 10}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 30, "c": 10}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
    rig.ok("print.support_add", json!({"type": "brim", "width": 8}));
    let ring = f(&list(&mut rig)[0]["volume_mm3"]);
    rig.ok("print.support_remove", json!({"all": true}));
    rig.ok(
        "print.support_add",
        json!({"type": "brim", "mode": "single_pad", "width": 8, "height": 0.2}),
    );
    let s = list(&mut rig)[0].clone();
    assert_eq!(s["status"], json!("built"), "{s}");
    let m = export(&mut rig, "l");
    let mesh = placed_mesh(&m, "Solid1 brim 1");
    closed(&mesh);
    // the ring is (grown hull - hull) x 0.2; the pad (grown hull - L) x 0.2 less the word. The
    // L is 30 x 10 and 10 x 20 more = 500 mm2; the hull 700 mm2 (pentagon (0,0) (30,0) (30,10)
    // (10,30) (0,30)): the notch is 200 mm2
    let floor = floor_points(&mesh, 0.2);
    assert!(!floor.is_empty(), "the word fits in the L's margin");
    let word = if floor.is_empty() {
        0.0
    } else {
        let p = (floor[floor.len() - 1][0] - floor[0][0]) / 35.0;
        0.1 * pixels() as f64 * p * 0.85 * p
    };
    assert!(
        near(mesh.signed_volume() + word - ring, 200.0 * 0.2, 1e-3),
        "pad {} + word {word} - ring {ring}",
        mesh.signed_volume()
    );
    // nothing of the pad over the L
    for q in &mesh.points {
        let in_l =
            (q[0] > 85.0 + 1e-9 && q[0] < 115.0 - 1e-9 && q[1] > 85.0 + 1e-9 && q[1] < 95.0 - 1e-9)
                || (q[0] > 85.0 + 1e-9
                    && q[0] < 95.0 - 1e-9
                    && q[1] > 85.0 + 1e-9
                    && q[1] < 115.0 - 1e-9);
        assert!(!in_l, "{q:?}");
    }
}

#[test]
fn the_mouse_ear_mode_puts_an_ear_on_every_sharp_corner_and_never_touches_the_model() {
    let mut rig = Rig::new("brim-ears");
    boxed(&mut rig, 20.0, 30.0);
    let a = rig.ok(
        "print.support_add",
        json!({"type": "brim", "mode": "mouse_ears"}),
    );
    let s = &a["supports"][0];
    assert_eq!(s["status"], json!("built"), "{s}");
    assert_eq!(s["pieces"], json!(4));
    // each ear: the fan from the corner round 270 degrees in 36 steps of 7.5 degrees, 0.2 high
    let ear = 36.0 * 0.5 * 36.0 * (7.5f64.to_radians()).sin();
    assert!(near(f(&s["volume_mm3"]), 4.0 * ear * 0.2, 1e-4), "{s}");
    let m = export(&mut rig, "ears");
    let mesh = placed_mesh(&m, "Solid1 brim 1");
    closed(&mesh);
    for q in &mesh.points {
        assert!(
            !(q[0] > 90.0 + 1e-9
                && q[0] < 110.0 - 1e-9
                && q[1] > 85.0 + 1e-9
                && q[1] < 115.0 - 1e-9),
            "{q:?}"
        );
    }
    // a corner of 100 degrees or more gets none: a body with only such corners is refused
    // (a cylinder has no corner on the plate)
    let mut rig = Rig::new("brim-ears-none");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 10}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
    let a = rig.ok(
        "print.support_add",
        json!({"type": "brim", "mode": "mouse_ears"}),
    );
    assert_eq!(a["supports"][0]["status"], json!("no_corner"));
}

#[test]
fn a_ring_brim_is_written_without_a_mode_and_a_wrong_mode_is_refused() {
    use sf_print::support::model::{Brim, BrimMode};
    let old = json!({"type": "brim", "width": 5.0, "height": 0.2});
    let b: sf_print::support::model::Kind = serde_json::from_value(old.clone()).unwrap();
    assert!(matches!(
        &b,
        sf_print::support::model::Kind::Brim(Brim {
            mode: BrimMode::Ring,
            ..
        })
    ));
    assert_eq!(serde_json::to_value(&b).unwrap(), old);
    let mut rig = Rig::new("brim-mode-err");
    boxed(&mut rig, 20.0, 20.0);
    let (code, _) = rig.err(
        "print.support_add",
        json!({"type": "brim", "mode": "fancy"}),
    );
    assert_eq!(code, "invalid_input");
    let (code, _) = rig.err(
        "print.support_add",
        json!({"type": "shark_fin", "at": [100, 100], "mode": "ring"}),
    );
    assert!(code == "invalid_input");
}

#[test]
fn a_footprint_wider_above_the_plate_makes_the_pad_follow_the_convex_outline() {
    // a plate 20 x 20 x 0.1 under a block 30 x 30 x 10 from z = 0.1: what rests on the plate is
    // 20 x 20, but the model fills 30 x 30 within 0.2 of it, so the pad must go round 30 x 30
    let mut rig = Rig::new("pad-flare");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 20, "b": 20, "c": 0.1, "origin": [5, 5, 0]}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 30, "b": 30, "c": 10, "origin": [0, 0, 0.1]}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
    let a = rig.ok(
        "print.support_add",
        json!({"type": "brim", "mode": "single_pad"}),
    );
    let s = &a["supports"][0];
    assert_eq!(s["status"], json!("built"), "{s}");
    assert!(
        s["detail"].as_str().unwrap().contains("convex outline"),
        "{s}"
    );
    let m = export(&mut rig, "flare");
    let mesh = placed_mesh(&m, "Solid1 brim 1");
    closed(&mesh);
    let floor = floor_points(&mesh, 0.2);
    let word = if floor.is_empty() {
        0.0
    } else {
        let p = (floor[floor.len() - 1][0] - floor[0][0]) / 35.0;
        0.1 * pixels() as f64 * p * 0.85 * p
    };
    let area = 2.0 * 5.0 * 60.0 + ngon(5.0, 48);
    assert!(near(mesh.signed_volume() + word, area * 0.2, 1e-6));
    // nothing of the pad inside the 30 x 30 the model fills
    for q in &mesh.points {
        assert!(
            !(q[0] > 85.0 + 1e-9
                && q[0] < 115.0 - 1e-9
                && q[1] > 85.0 + 1e-9
                && q[1] < 115.0 - 1e-9),
            "{q:?}"
        );
    }
}

#[test]
fn a_sphere_rests_on_a_point_so_its_pad_goes_round_the_little_cap_and_is_closed() {
    let mut rig = Rig::new("pad-sphere");
    rig.ok("part.new", json!({}));
    rig.ok("feature.add_primitive", json!({"kind": "sphere", "a": 10}));
    rig.ok("print.place", json!({"at": [100, 100]}));
    let a = rig.ok(
        "print.support_add",
        json!({"type": "brim", "mode": "single_pad"}),
    );
    assert_eq!(
        a["supports"][0]["status"],
        json!("built"),
        "{}",
        a["supports"][0]
    );
    let m = export(&mut rig, "sphere");
    closed(&placed_mesh(&m, "Solid1 brim 1"));
}

#[test]
fn ears_closer_than_an_ears_width_are_left_without_one_and_the_notes_say_so() {
    let mut rig = Rig::new("brim-ears-close");
    boxed(&mut rig, 10.0, 10.0);
    let a = rig.ok(
        "print.support_add",
        json!({"type": "brim", "mode": "mouse_ears"}),
    );
    let s = &a["supports"][0];
    // (0,0) gets one; (10,0) and (0,10) are 10 from it (less than 12); (10,10) is 14.1 away
    assert_eq!(s["pieces"], json!(2), "{s}");
    assert_eq!(s["status"], json!("trimmed"));
    assert_eq!(
        s["detail"]
            .as_str()
            .unwrap()
            .matches("left without one")
            .count(),
        2,
        "{s}"
    );
    let ear = 36.0 * 0.5 * 36.0 * (7.5f64.to_radians()).sin();
    assert!(near(f(&s["volume_mm3"]), 2.0 * ear * 0.2, 1e-4), "{s}");
}
