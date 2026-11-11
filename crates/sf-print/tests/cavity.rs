#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The three internal-cavity switches (F16.10k, experimental), through `print.cavity_add`,
//! `print.cavity_set`, `print.cavity_remove` and `print.cavity_list`. Every expected number is
//! worked out here from the part's sizes and the option's numbers, and read back from the
//! exported 3MF's triangles:
//!
//! * the checkerboard of a box A x B: `ceil(A / pitch)` squares along X give `nx - 1` slits
//!   across the footprint, likewise `ny - 1` along Y; every slit is `sw` wide, `h` high and
//!   keeps `wall` from the outer wall, so it is `B - 2 wall` (or `A - 2 wall`) long, and the
//!   crossings are counted once: `h (sw ((nx-1)(B-2w) + (ny-1)(A-2w)) - (nx-1)(ny-1) sw^2)`;
//! * a stress breaker is a cylinder of volume `pi r^2 L`, `L` = the height less the two margins;
//! * a groove is `depth x width x height` of the wall it is cut in;
//! * the body afterwards has the volume of the box less what was cut, within 1e-6 relative.

mod common;

use std::f64::consts::PI;

use common::{Rig, f, near};
use serde_json::{Value, json};
use sf_print::threemf::{self, ThreeMf};
use sf_sculpt::export::{Mesh, health};

fn export(rig: &mut Rig, name: &str) -> ThreeMf {
    rig.ok("print.export", json!({"path": name, "overwrite": true}));
    let dir = rig.s.project_dir.clone().unwrap();
    threemf::read(&std::fs::read(dir.join(format!("{name}.3mf"))).unwrap()).unwrap()
}

fn by_name<'a>(m: &'a ThreeMf, name: &str) -> &'a threemf::ReadObject {
    m.objects
        .iter()
        .find(|o| o.name == name)
        .unwrap_or_else(|| {
            panic!(
                "no object {name} in {:?}",
                m.objects.iter().map(|o| &o.name).collect::<Vec<_>>()
            )
        })
}

fn placed(m: &ThreeMf, name: &str) -> Mesh {
    let o = by_name(m, name);
    let item = m.items.iter().find(|i| i.objectid == o.id).unwrap();
    m.placed_mesh(item).unwrap()
}

fn worked(v: &Value, body: &str, kind: &str) -> Value {
    v["worked_out"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["body"] == json!(body))
        .unwrap_or_else(|| panic!("nothing worked out for {body}: {v}"))["cavities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type"] == json!(kind))
        .unwrap_or_else(|| panic!("no {kind} for {body}: {v}"))
        .clone()
}

fn strength(v: &Value, body: &str) -> Value {
    v["worked_out"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["body"] == json!(body))
        .unwrap()["strength"]
        .clone()
}

fn closed(m: &Mesh) {
    let h = health(m, 1e-7);
    assert!(h.watertight && h.outward, "{h:?}");
}

/// Equal within 1e-6 relative (and 1.5e-4 absolute: the answers round to 4 decimals and the
/// kernel's volumes carry a little round-off).
fn rel(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * b.abs().max(a.abs()) + 1.5e-4
}

/// The body in the file, `whole` mm3 before, lost `expected` mm3: its signed volume is
/// `whole - expected` within 1e-6 of what was cut (flat cavities: the mesh is exact).
fn lost_flat(mesh_volume: f64, whole: f64, expected: f64) -> bool {
    ((whole - mesh_volume) - expected).abs() <= 1e-6 * expected + 1e-6
}

/// The same with round cavities: a polygon of the cylinder's wall (the tessellation) is a
/// little smaller than the circle, so the mesh loses up to half a percent less.
fn lost_round(mesh_volume: f64, whole: f64, expected: f64) -> bool {
    ((whole - mesh_volume) - expected).abs() <= 0.005 * expected
}

/// A box `a` x `b` x `c` standing at (100, 100) on the plate.
fn boxed(label: &str, a: f64, b: f64, c: f64) -> Rig {
    let mut rig = Rig::new(label);
    rig.boxed(a, b, c);
    rig.ok("print.place", json!({"at": [100, 100]}));
    rig
}

/// The slits' volume: see the header.
fn slit_volume(a: f64, b: f64, nx: usize, ny: usize, sw: f64, h: f64, wall: f64) -> f64 {
    let (px, py) = ((nx - 1) as f64, (ny - 1) as f64);
    h * (sw * (px * (b - 2.0 * wall) + py * (a - 2.0 * wall)) - px * py * sw * sw)
}

#[test]
fn the_checkerboard_cuts_slits_by_formula_inside_the_body_and_keeps_the_bottom_and_the_walls() {
    // 60 x 50 x 10: squares of at most 25 mm: 3 along X (lines at 20 and 40), 2 along Y (at 25)
    let mut rig = boxed("cb", 60.0, 50.0, 10.0);
    let v = rig.full("print.cavity_add", json!({"type": "checkerboard"}));
    assert_eq!(v["result"]["cavities"][0]["type"], json!("checkerboard"));
    assert_eq!(v["result"]["cavities"][0]["experimental"], json!(true));
    let w = worked(&v["result"], "Solid1", "checkerboard");
    assert_eq!(w["problem"], Value::Null, "{w}");
    assert_eq!(w["count"], json!(3));
    assert_eq!(w["details"]["squares"], json!([3, 2]));
    assert_eq!(w["details"]["lines_x"], json!([90.0, 110.0]));
    assert_eq!(w["details"]["lines_y"], json!([100.0]));
    let expect = slit_volume(60.0, 50.0, 3, 2, 0.6, 0.5, 1.2);
    assert!(rel(f(&w["removed_mm3"]), expect), "{w} vs {expect}");
    // the slits stand at z 0.5 to 1.0 over the bottom
    assert_eq!(w["band_mm"], json!([0.5, 1.0]));
    // in the file: one object, the body less the slits, tagged with the kind
    let m = export(&mut rig, "cb");
    assert_eq!(m.objects.len(), 1, "one object");
    let o = by_name(&m, "Solid1");
    assert_eq!(o.meta("paracad:cavity"), Some("checkerboard"));
    let body = placed(&m, "Solid1");
    closed(&body);
    assert!(
        lost_flat(body.signed_volume(), 30_000.0, expect),
        "{} vs {}",
        body.signed_volume(),
        30_000.0 - expect
    );
    // nothing under 0.5: the first layers are whole; the slit stands between 0.5 and 1.0
    let (lo, hi) = body.bounding_box().unwrap();
    assert!(near(lo[2], 0.0, 1e-9) && near(hi[2], 10.0, 1e-9));
    for p in &body.points {
        assert!(
            p[2] < 1e-9 || (p[2] - 0.5).abs() < 1e-6 || (p[2] - 1.0).abs() < 1e-6 || p[2] > 9.999,
            "a vertex at z {}",
            p[2]
        );
    }
    // the slits never come nearer the outer wall than `wall`: a vertex at z 0.5 or 1.0 that is
    // not on the outer wall lies 1.2 or more inside it
    let (x0, x1, y0, y1) = (70.0, 130.0, 75.0, 125.0);
    let mut inner = 0;
    for p in body
        .points
        .iter()
        .filter(|p| (p[2] - 0.5).abs() < 1e-6 || (p[2] - 1.0).abs() < 1e-6)
    {
        let on_wall = [x0, x1].iter().any(|x| (p[0] - x).abs() < 1e-6)
            || [y0, y1].iter().any(|y| (p[1] - y).abs() < 1e-6);
        if on_wall {
            continue;
        }
        inner += 1;
        assert!(
            p[0] >= x0 + 1.2 - 1e-6
                && p[0] <= x1 - 1.2 + 1e-6
                && p[1] >= y0 + 1.2 - 1e-6
                && p[1] <= y1 - 1.2 + 1e-6,
            "{p:?}"
        );
    }
    assert!(inner > 8, "the slits' corners are in the mesh: {inner}");
}

#[test]
fn a_footprint_not_larger_than_a_square_gets_no_slits_and_a_thin_body_is_refused() {
    let mut rig = boxed("cb-small", 20.0, 20.0, 10.0);
    let v = rig.ok("print.cavity_add", json!({"type": "checkerboard"}));
    let w = worked(&v, "Solid1", "checkerboard");
    assert_eq!(w["count"], json!(0));
    assert!(
        w["notes"][0]
            .as_str()
            .unwrap()
            .contains("nothing to divide")
    );
    let m = export(&mut rig, "small");
    assert!(rel(placed(&m, "Solid1").signed_volume(), 4000.0));
    assert_eq!(by_name(&m, "Solid1").meta("paracad:cavity"), None);
    // 2 mm high: 0.5 + 0.5 of slit and 1.2 of material over it does not fit
    let mut thin = boxed("cb-thin", 60.0, 60.0, 2.0);
    let v = thin.full("print.cavity_add", json!({"type": "checkerboard"}));
    let w = worked(&v["result"], "Solid1", "checkerboard");
    assert!(w["problem"].as_str().unwrap().contains("need"), "{w}");
    assert_eq!(w["applied"], json!(false));
    assert!(
        v["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x.as_str().unwrap().contains("left out"))
    );
    let m = export(&mut thin, "thin");
    assert!(rel(placed(&m, "Solid1").signed_volume(), 7200.0));
}

#[test]
fn the_checkerboard_follows_its_numbers_and_the_turn_on_the_plate() {
    let mut rig = boxed("cb-nums", 100.0, 30.0, 8.0);
    rig.ok(
        "print.cavity_add",
        json!({"type": "checkerboard", "slit_width": 0.8, "pitch": 20, "height": 0.5, "start_z": 0.5, "wall": 2.0}),
    );
    let v = rig.ok("print.cavity_list", json!({}));
    let w = worked(&v, "Solid1", "checkerboard");
    // 100 / 20 = 5 squares (exactly: 4 lines), 30 / 20 -> 2 (1 line)
    assert_eq!(w["details"]["squares"], json!([5, 2]));
    let expect = slit_volume(100.0, 30.0, 5, 2, 0.8, 0.5, 2.0);
    assert!(rel(f(&w["removed_mm3"]), expect), "{w} vs {expect}");
    // turned on its side the footprint (and so the lines) are another: 30 x 8 -> 2 x 1
    rig.ok("print.orient", json!({"rotate": [90, 0, 0]}));
    let v = rig.ok("print.cavity_list", json!({}));
    let w = worked(&v, "Solid1", "checkerboard");
    // the footprint is 100 x 8 and the body 30 high: 5 x 1 squares, lines across only
    assert_eq!(w["details"]["squares"], json!([5, 1]));
    // 8 mm across leaves 8 - 2 * 2 = 4 mm; each of the 4 slits is 4 long
    let expect = slit_volume(100.0, 8.0, 5, 1, 0.8, 0.5, 2.0);
    assert!(rel(f(&w["removed_mm3"]), expect), "{w} vs {expect}");
    assert!(rel(
        placed(&export(&mut rig, "turned"), "Solid1").signed_volume(),
        24_000.0 - expect
    ));
}

#[test]
fn stress_breakers_are_closed_hidden_cylinders_by_formula() {
    let mut rig = boxed("sb", 40.0, 40.0, 20.0);
    let v = rig.ok("print.cavity_add", json!({"type": "stress_breakers"}));
    let w = worked(&v, "Solid1", "stress_breakers");
    assert_eq!(w["problem"], Value::Null, "{w}");
    assert_eq!(w["count"], json!(4));
    // 20 high, 1.5 over the bottom and 1.5 under the top: 17 long
    let one = PI * 0.75 * 0.75 * 17.0;
    assert!(rel(f(&w["removed_mm3"]), 4.0 * one), "{w} vs {}", 4.0 * one);
    let cyl = w["details"]["cylinders"].as_array().unwrap();
    let at: Vec<(f64, f64)> = cyl.iter().map(|c| (f(&c["x"]), f(&c["y"]))).collect();
    assert_eq!(
        at,
        vec![(90.0, 90.0), (110.0, 90.0), (90.0, 110.0), (110.0, 110.0)]
    );
    for c in cyl {
        assert!(near(f(&c["z_from_mm"]), 1.5, 1e-9) && near(f(&c["z_to_mm"]), 18.5, 1e-9));
    }
    let m = export(&mut rig, "sb");
    assert_eq!(m.objects.len(), 1);
    assert_eq!(
        by_name(&m, "Solid1").meta("paracad:cavity"),
        Some("stress_breakers")
    );
    let body = placed(&m, "Solid1");
    closed(&body);
    assert!(
        lost_round(body.signed_volume(), 32_000.0, 4.0 * one),
        "{}",
        body.signed_volume()
    );
    // hidden: the outer box is the same box (its extremes and every vertex on its faces), and
    // the cylinders' vertices are all inside, 1.5 from the bottom and the top
    let (lo, hi) = body.bounding_box().unwrap();
    assert!(near(lo[2], 0.0, 1e-9) && near(hi[2], 20.0, 1e-9));
    let inner: Vec<&[f64; 3]> = body
        .points
        .iter()
        .filter(|p| p[2] > 1e-9 && p[2] < 20.0 - 1e-9)
        .collect();
    assert!(!inner.is_empty());
    for p in inner {
        assert!(near(p[2], 1.5, 1e-6) || near(p[2], 18.5, 1e-6), "{p:?}");
        assert!(p[0] > 70.0 + 1.0 && p[0] < 130.0 - 1.0, "{p:?}");
    }
}

#[test]
fn stress_breakers_take_a_count_a_diameter_and_positions_and_leave_out_places_without_room() {
    let mut rig = boxed("sb-n", 60.0, 60.0, 12.0);
    let v = rig.ok(
        "print.cavity_add",
        json!({"type": "stress_breakers", "count": 9, "diameter": 1.2}),
    );
    let w = worked(&v, "Solid1", "stress_breakers");
    assert_eq!(w["count"], json!(9));
    let l = 12.0 - 3.0;
    assert!(rel(f(&w["removed_mm3"]), 9.0 * PI * 0.6 * 0.6 * l));
    // set positions (offsets from the middle): one is outside the body, one near the wall
    let v = rig.full(
        "print.cavity_set",
        json!({"type": "stress_breakers", "positions": [[0, 0], [29.5, 0], [100, 0]]}),
    );
    let w = worked(&v["result"], "Solid1", "stress_breakers");
    assert_eq!(w["count"], json!(1), "{w}");
    assert_eq!(w["notes"].as_array().unwrap().len(), 2, "{w}");
    assert!(v["warnings"].to_string().contains("was left out"));
    // a body too low for the margins: no cylinder at all
    let mut low = boxed("sb-low", 40.0, 40.0, 3.5);
    let v = low.ok("print.cavity_add", json!({"type": "stress_breakers"}));
    let w = worked(&v, "Solid1", "stress_breakers");
    assert!(
        w["problem"].as_str().unwrap().contains("none of the 4"),
        "{w}"
    );
}

#[test]
fn corrugated_walls_get_grooves_by_formula_on_the_outside() {
    let mut rig = boxed("cw", 100.0, 60.0, 20.0);
    let v = rig.ok("print.cavity_add", json!({"type": "corrugated"}));
    let w = worked(&v, "Solid1", "corrugated");
    assert_eq!(w["problem"], Value::Null, "{w}");
    // along 100: (100 - 2 * 5) / 10 + 1 = 10 grooves; along 60: 50 / 10 + 1 = 6; two walls each
    assert_eq!(w["count"], json!(2 * 10 + 2 * 6));
    let each = 0.6 * 0.8 * 20.0;
    assert!(
        rel(f(&w["removed_mm3"]), 32.0 * each),
        "{w} vs {}",
        32.0 * each
    );
    let m = export(&mut rig, "cw");
    assert_eq!(m.objects.len(), 1);
    assert_eq!(
        by_name(&m, "Solid1").meta("paracad:cavity"),
        Some("corrugated")
    );
    let body = placed(&m, "Solid1");
    closed(&body);
    assert!(lost_flat(body.signed_volume(), 120_000.0, 32.0 * each));
    // the grooves are on the walls: the bounding box is the box's, and the first groove on the
    // wall at x = 50 (its middle at y = 70 + 5 + ... centred: first = (60 - 50) / 2 = 5)
    let (lo, hi) = body.bounding_box().unwrap();
    assert!(near(lo[0], 50.0, 1e-6) && near(hi[0], 150.0, 1e-6));
    let on_wall: Vec<f64> = body
        .points
        .iter()
        .filter(|p| (p[0] - 50.6).abs() < 1e-6 && p[2] < 1e-6)
        .map(|p| p[1])
        .collect();
    assert!(
        on_wall.iter().any(|y| near(*y, 70.0 + 5.0 - 0.4, 1e-6)),
        "{on_wall:?}"
    );
    // short walls are left alone: a 25 mm wall is under `min_length`
    let mut small = boxed("cw-short", 25.0, 25.0, 10.0);
    let v = small.full("print.cavity_add", json!({"type": "corrugated"}));
    let w = worked(&v["result"], "Solid1", "corrugated");
    assert!(
        w["problem"].as_str().unwrap().contains("no long straight"),
        "{w}"
    );
}

#[test]
fn corrugated_grooves_go_in_pockets_when_asked_and_leave_a_wall_behind() {
    // a block with a rectangular pocket 40 x 40 (from z 2 up): walls 40 long, 4 mm thick
    let mut rig = Rig::new("cw-in");
    rig.boxed(48.0, 48.0, 12.0);
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 12, "operation": "cut", "origin": [4, 4, 2]}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
    // inside: the pocket's four walls, 40 long: (40 - 10) / 10 + 1 = 4 grooves each; they leave
    // 4 - 0.6 = 3.4 mm
    let v = rig.ok(
        "print.cavity_add",
        json!({"type": "corrugated", "side": "inside"}),
    );
    let w = worked(&v, "Solid1", "corrugated");
    assert_eq!(w["problem"], Value::Null, "{w}");
    assert_eq!(w["count"], json!(16));
    // the pocket is 10 deep from z 2 to 12: the grooves go from the pocket floor to the top
    let each = 0.6 * 0.8 * 10.0;
    assert!(
        rel(f(&w["removed_mm3"]), 16.0 * each),
        "{w} vs {}",
        16.0 * each
    );
    // too deep for the 4 mm wall with 1.2 left behind: refused groove by groove
    let v = rig.full(
        "print.cavity_set",
        json!({"type": "corrugated", "depth": 3.0, "side": "inside"}),
    );
    let w = worked(&v["result"], "Solid1", "corrugated");
    assert!(w["problem"].is_string(), "{w}");
    // outside: the 48 mm outer walls (long enough), 4 mm walls: the same refusal for depth 3
    let v = rig.ok(
        "print.cavity_set",
        json!({"type": "corrugated", "depth": 1.0, "side": "outside"}),
    );
    let w = worked(&v, "Solid1", "corrugated");
    // along 48: (48 - 10) / 10 + 1 = 4 grooves, four walls
    assert_eq!(w["count"], json!(16), "{w}");
    assert!(rel(f(&w["removed_mm3"]), 16.0 * 1.0 * 0.8 * 12.0), "{w}");
}

#[test]
fn all_three_together_and_the_body_volume_is_the_volume_less_what_was_cut() {
    let mut rig = boxed("all", 80.0, 60.0, 20.0);
    for t in ["checkerboard", "stress_breakers", "corrugated"] {
        rig.ok("print.cavity_add", json!({"type": t}));
    }
    let v = rig.ok("print.cavity_list", json!({}));
    let total: f64 = ["checkerboard", "stress_breakers", "corrugated"]
        .iter()
        .map(|k| f(&worked(&v, "Solid1", k)["removed_mm3"]))
        .sum();
    assert!(total > 100.0);
    let b = &v["worked_out"][0];
    assert!(rel(
        f(&b["volume_before_mm3"]) - f(&b["volume_after_mm3"]),
        total
    ));
    let m = export(&mut rig, "all");
    assert_eq!(m.objects.len(), 1);
    assert_eq!(
        by_name(&m, "Solid1").meta("paracad:cavity"),
        Some("checkerboard,stress_breakers,corrugated")
    );
    let body = placed(&m, "Solid1");
    closed(&body);
    assert!(
        lost_round(body.signed_volume(), 96_000.0, total),
        "{} vs {}",
        body.signed_volume(),
        96_000.0 - total
    );
}

#[test]
fn the_strength_is_the_share_of_the_cross_section_left_at_the_weakest_layer() {
    let mut rig = boxed("str", 60.0, 50.0, 10.0);
    rig.ok("print.cavity_add", json!({"type": "checkerboard"}));
    let v = rig.ok("print.cavity_list", json!({}));
    let s = strength(&v, "Solid1");
    let lost = slit_volume(60.0, 50.0, 3, 2, 0.6, 0.5, 1.2) / 0.5 / 3000.0;
    assert!(
        near(f(&s["remaining_fraction"]), 1.0 - lost, 2e-4),
        "{s} vs {}",
        1.0 - lost
    );
    assert!(near(f(&s["weakest_z_mm"]), 0.75, 1e-9), "{s}");
    // print.check carries it and says nothing against 97 %
    let c = rig.ok("print.check", json!({}));
    let b = Rig::body(&c, "Solid1");
    assert!(near(
        f(&b["cavities"]["strength"]["remaining_fraction"]),
        1.0 - lost,
        2e-4
    ));
    assert!(!c["attention"].to_string().contains("cross-section"), "{c}");
    // a thin bar with grooves on both sides loses a quarter of its section: a warning
    let mut bar = boxed("str-bar", 31.0, 4.0, 10.0);
    let v = bar.ok(
        "print.cavity_add",
        json!({"type": "corrugated", "depth": 1.0, "width": 1.0, "pitch": 2.0, "end_margin": 0, "min_length": 30}),
    );
    let w = worked(&v, "Solid1", "corrugated");
    assert_eq!(w["problem"], Value::Null, "{w}");
    let s = strength(&v, "Solid1");
    // 16 grooves of 1 x 1 on each long side of 31 x 4
    let left = 1.0 - 32.0 / 124.0;
    assert!(
        near(f(&s["remaining_fraction"]), left, 2e-4),
        "{s} vs {left}"
    );
    let c = bar.ok("print.check", json!({}));
    assert_eq!(c["status"], json!("needs_attention"), "{c}");
    assert!(
        c["attention"]
            .to_string()
            .contains("of the cross-section at the weakest layer"),
        "{c}"
    );
}

#[test]
fn numbers_outside_recommended_ranges_warn_and_nonsense_is_refused() {
    let mut rig = boxed("val", 60.0, 50.0, 10.0);
    let v = rig.full(
        "print.cavity_add",
        json!({"type": "checkerboard", "slit_width": 0.3, "pitch": 30}),
    );
    let text = v["warnings"].to_string();
    assert!(
        text.contains("`slit_width` 0.3 is outside the recommended range 0.4 to 0.8"),
        "{text}"
    );
    assert!(
        text.contains("`pitch` 30 is outside the recommended range 20 to 25"),
        "{text}"
    );
    assert!(text.contains("experimental"), "{text}");
    for (args, what) in [
        (
            json!({"type": "checkerboard", "slit_width": 0.05}),
            "slit_width",
        ),
        (
            json!({"type": "checkerboard", "slit_width": 4}),
            "slit_width",
        ),
        (json!({"type": "checkerboard", "height": -1}), "height"),
        (json!({"type": "checkerboard", "pitch": 2}), "pitch"),
        (json!({"type": "checkerboard", "wall": 0}), "wall"),
        (
            json!({"type": "checkerboard", "diameter": 1}),
            "no `diameter`",
        ),
        (
            json!({"type": "checkerboard", "side": "both"}),
            "only for corrugated",
        ),
        (
            json!({"type": "checkerboard", "positions": []}),
            "only for stress",
        ),
        (json!({"type": "gap"}), "`type` must be one of"),
        (json!({"slit_width": 0.5}), "Say which cavity"),
        (
            json!({"type": "checkerboard", "nonsense": 1}),
            "unknown field",
        ),
    ] {
        // `set` on the existing one: nothing changes when it is refused
        let (code, msg) = rig.err("print.cavity_set", args.clone());
        assert!(
            code == "invalid_input" || code.contains("invalid"),
            "{args}: {code} {msg}"
        );
        assert!(msg.contains(what), "{args}: {msg}");
    }
    let (_, m) = rig.err("print.cavity_add", json!({"type": "checkerboard"}));
    assert!(m.contains("already has"), "{m}");
    let (_, m) = rig.err("print.cavity_set", json!({"type": "corrugated"}));
    assert!(m.contains("has no corrugated cavity yet"), "{m}");
    let (_, m) = rig.err("print.cavity_remove", json!({"type": "corrugated"}));
    assert!(m.contains("no corrugated cavity to remove"), "{m}");
    let (_, m) = rig.err(
        "print.cavity_add",
        json!({"type": "stress_breakers", "count": 4.5}),
    );
    assert!(m.contains("whole number"), "{m}");
    let (_, m) = rig.err(
        "print.cavity_add",
        json!({"type": "corrugated", "width": 3, "pitch": 4}),
    );
    assert!(m.contains("pitch"), "{m}");
    let (_, m) = rig.err(
        "print.cavity_add",
        json!({"type": "corrugated", "side": "up"}),
    );
    assert!(m.contains("`side` must be"), "{m}");
    // what was refused changed nothing: the checkerboard still has its set values
    let g = rig.ok("print.get", json!({}));
    assert_eq!(g["cavities"].as_array().unwrap().len(), 1);
    assert_eq!(g["cavities"][0]["sizes"]["slit_width"], json!(0.3));
}

#[test]
fn cavities_are_undone_removed_saved_opened_exported_the_same_every_time_and_old_files_read() {
    let mut rig = boxed("keep", 60.0, 50.0, 10.0);
    rig.ok("print.cavity_add", json!({"type": "checkerboard"}));
    rig.ok(
        "print.cavity_add",
        json!({"type": "stress_breakers", "positions": [[0, 0], [10, 10]]}),
    );
    let g = rig.ok("print.get", json!({}));
    let want = g["cavities"].clone();
    assert_eq!(want.as_array().unwrap().len(), 2);
    assert_eq!(want[1]["positions"], json!([[0.0, 0.0], [10.0, 10.0]]));
    // the same numbers and the same triangles every time
    let a = placed(&export(&mut rig, "a"), "Solid1");
    let b = placed(&export(&mut rig, "b"), "Solid1");
    assert_eq!(a.points, b.points);
    assert_eq!(a.triangles, b.triangles);
    // switched off: the plain box; on again: the same
    rig.ok(
        "print.cavity_set",
        json!({"type": "checkerboard", "enabled": false}),
    );
    rig.ok(
        "print.cavity_set",
        json!({"type": "stress_breakers", "enabled": false}),
    );
    let off = placed(&export(&mut rig, "off"), "Solid1");
    assert!(rel(off.signed_volume(), 30_000.0));
    rig.ok(
        "print.cavity_set",
        json!({"type": "checkerboard", "enabled": true}),
    );
    rig.ok(
        "print.cavity_set",
        json!({"type": "stress_breakers", "enabled": true}),
    );
    let again = placed(&export(&mut rig, "again"), "Solid1");
    assert_eq!(again.points, a.points);
    // save and open in another session
    rig.ok("document.save", json!({"path": "t.sforge"}));
    let mut other = Rig::new("keep2");
    other.s.project_dir = Some(rig.dir.clone());
    other.ok("document.open", json!({"path": "t.sforge"}));
    assert_eq!(other.ok("print.get", json!({}))["cavities"], want);
    let c = placed(&export(&mut other, "c"), "Solid1");
    assert_eq!(c.points, a.points);
    // undo takes a step back, remove takes one out
    rig.ok("print.cavity_remove", json!({"type": "stress_breakers"}));
    assert_eq!(
        rig.ok("print.get", json!({}))["cavities"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    rig.s.undo().unwrap();
    assert_eq!(
        rig.ok("print.get", json!({}))["cavities"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // one step further back is the step before it: the stress breakers switched on again
    rig.s.undo().unwrap();
    assert_eq!(
        rig.ok("print.get", json!({}))["cavities"][1]["enabled"],
        json!(false)
    );
    // a recipe from before cavities reads as it did, and writes no `cavities` member
    let old: sf_print::model::Recipe = serde_json::from_value(json!({
        "version": 1,
        "plate": {"width": 256.0, "depth": 256.0, "height": 256.0},
        "filaments": [], "bodies": [],
    }))
    .unwrap();
    assert!(old.cavities.is_empty());
    assert!(
        serde_json::to_value(&old)
            .unwrap()
            .get("cavities")
            .is_none()
    );
}

#[test]
fn a_cavity_sits_over_the_bottom_of_a_body_on_a_raft_and_works_with_colour_regions() {
    // on a raft the body is lifted: the slits are still 0.5 over the body's own bottom
    let mut rig = boxed("raft", 60.0, 50.0, 10.0);
    rig.ok("print.raft", json!({"type": "anti_warp"}));
    rig.ok("print.cavity_add", json!({"type": "checkerboard"}));
    let v = rig.ok("print.cavity_list", json!({}));
    let w = worked(&v, "Solid1", "checkerboard");
    assert_eq!(w["band_mm"], json!([0.5, 1.0]));
    let m = export(&mut rig, "raft");
    let body = by_name(&m, "Solid1");
    assert_eq!(body.meta("paracad:cavity"), Some("checkerboard"));
    let low = placed(&m, "Solid1");
    let (lo, _) = low.bounding_box().unwrap();
    assert!(near(lo[2], 1.2, 1e-9), "{lo:?}");
    let z: Vec<f64> = low.points.iter().map(|p| p[2]).collect();
    assert!(z.iter().any(|z| near(*z, 1.7, 1e-6)) && z.iter().any(|z| near(*z, 2.2, 1e-6)));
    // a height region splits the cut body: the volumes still add up
    let mut r2 = boxed("reg", 60.0, 50.0, 10.0);
    r2.ok("print.cavity_add", json!({"type": "checkerboard"}));
    r2.ok(
        "print.region_add",
        json!({"mode": "height", "from": 5, "to": 10, "slot": 2}),
    );
    let m = export(&mut r2, "reg");
    let total: f64 = m
        .objects
        .iter()
        .filter(|o| o.name.starts_with("Solid1"))
        .map(|o| placed(&m, &o.name).signed_volume())
        .sum();
    let expect = 30_000.0 - slit_volume(60.0, 50.0, 3, 2, 0.6, 0.5, 1.2);
    assert!(rel(total, expect), "{total} vs {expect}");
    assert!(
        m.objects
            .iter()
            .all(|o| o.meta("paracad:cavity") == Some("checkerboard"))
    );
}

#[test]
fn the_check_and_the_listing_name_a_cut_object_and_a_two_body_part_keeps_one_body_whole() {
    let mut rig = Rig::new("two");
    rig.boxed(60.0, 50.0, 10.0);
    rig.add_box("Cube", 10.0, 10.0, 10.0, [100.0, 0.0, 0.0]);
    rig.ok("print.place", json!({"body": "Solid1", "at": [60, 100]}));
    rig.ok("print.place", json!({"body": "Cube", "at": [160, 100]}));
    // the body must be named when the part has two
    let (code, _) = rig.err("print.cavity_add", json!({"type": "checkerboard"}));
    assert_eq!(code, "ambiguous_body");
    rig.ok(
        "print.cavity_add",
        json!({"body": "Solid1", "type": "checkerboard"}),
    );
    let m = export(&mut rig, "two");
    assert_eq!(
        by_name(&m, "Solid1").meta("paracad:cavity"),
        Some("checkerboard")
    );
    assert_eq!(by_name(&m, "Cube").meta("paracad:cavity"), None);
    assert!(rel(placed(&m, "Cube").signed_volume(), 1000.0));
    let c = rig.ok("print.check", json!({}));
    assert!(Rig::body(&c, "Cube").get("cavities").is_none());
    assert!(Rig::body(&c, "Solid1").get("cavities").is_some());
}

/// The integral of the chord `2 sqrt(R^2 - x^2)` from `a` to `b`.
fn chord_area(r: f64, a: f64, b: f64) -> f64 {
    let g = |x: f64| x * (r * r - x * x).sqrt() + r * r * (x / r).asin();
    g(b) - g(a)
}

#[test]
fn a_round_body_keeps_its_wall_the_slits_stop_on_the_inset_circle() {
    // a disc of radius 40 and 10 high: the slits stop on the circle of radius 40 - 1.2
    let mut rig = Rig::new("disc");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 40, "b": 10}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
    let v = rig.ok("print.cavity_add", json!({"type": "checkerboard"}));
    let w = worked(&v, "Solid1", "checkerboard");
    assert_eq!(w["problem"], Value::Null, "{w}");
    // 80 / 25: 4 squares, three lines at -20, 0, 20 (each way); the chord of each strip within the
    // inset circle (R = 38.8), the nine crossings counted once
    let (r, hw, h) = (38.8_f64, 0.3, 0.5);
    let strips: f64 = [-20.0, 0.0, 20.0]
        .iter()
        .map(|c| chord_area(r, c - hw, c + hw))
        .sum();
    let expect = h * (2.0 * strips - 9.0 * 0.6 * 0.6);
    assert_eq!(w["details"]["squares"], json!([4, 4]));
    assert!(
        (f(&w["removed_mm3"]) - expect).abs() <= 1e-6 * expect + 2e-4,
        "{} vs {expect}",
        w["removed_mm3"]
    );
    // in the file: every vertex of a slit is inside the circle of radius 38.8
    let body = placed(&export(&mut rig, "disc"), "Solid1");
    let mut n = 0;
    for p in body
        .points
        .iter()
        .filter(|p| (p[2] - 0.5).abs() < 1e-6 || (p[2] - 1.0).abs() < 1e-6)
    {
        n += 1;
        let d = (p[0] - 100.0).hypot(p[1] - 100.0);
        assert!(d <= 38.8 + 1e-6, "{p:?} is {d} from the axis");
    }
    assert!(n > 20, "{n}");
}

#[test]
fn a_sculpted_body_is_refused_with_a_message() {
    use sf_core::command::{CommandRegistry, register_core};
    use sf_core::session::Session;
    use std::rc::Rc;
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_sculpt::commands::register(&mut r);
    sf_sculpt_brep::install();
    sf_sculpt_brep::register_hooks(&mut r);
    sf_print::commands::register(&mut r);
    let r = Rc::new(r);
    let dir = common::scratch("sculpt-cavity");
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    s.attach_registry(Rc::clone(&r));
    let mut rig = Rig { r, s, dir };
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 50, "c": 10}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
    rig.ok(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body"}, "resolution": 16}),
    );
    let (code, msg) = rig.err("print.cavity_add", json!({"type": "checkerboard"}));
    assert_eq!(code, "sculpt_body");
    assert!(msg.contains("sculpted shape"), "{msg}");
    // with the sculpt shape off it is accepted; switching it on again warns at export and
    // cuts nothing
    rig.ok("print.set_sculpt", json!({"use_sculpt": false}));
    rig.ok("print.cavity_add", json!({"type": "checkerboard"}));
    rig.ok("print.set_sculpt", json!({"use_sculpt": true}));
    let v = rig.full("print.cavity_list", json!({}));
    assert!(v["warnings"].to_string().contains("cavities"), "{v}");
    let w = worked(&v["result"], "Solid1", "checkerboard");
    assert_eq!(w["applied"], json!(false));
    assert!(w["problem"].as_str().unwrap().contains("sculpted shape"));
}
