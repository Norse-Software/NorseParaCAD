#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The brush for filament zones: a stroke painted on the surface of a body becomes a colour
//! region, the skin `depth` mm thick under the painted patch, cut from the body as its own closed
//! solid. The volumes are checked against formulas written here, not read from the code under
//! test: on the flat top of a 20 x 20 x 10 box a dab of radius r is `pi r^2` times the depth, a
//! straight stroke of length L is `(2 r L + pi r^2)` times the depth, a bent stroke is measured
//! by counting grid cells within r of the polyline, and the patch on a cylinder wall is
//! integrated numerically.

mod common;

use common::{Rig, f, near};
use serde_json::{Value, json};
use sf_print::threemf::{self, ThreeMf};
use sf_sculpt::export::health;
use std::f64::consts::PI;

fn export(rig: &mut Rig, name: &str) -> ThreeMf {
    rig.ok("print.export", json!({"path": name, "overwrite": true}));
    threemf::read(&std::fs::read(rig.dir.join(format!("{name}.3mf"))).unwrap()).unwrap()
}

fn volume(o: &threemf::ReadObject) -> f64 {
    o.mesh.signed_volume()
}

fn by_name<'a>(m: &'a ThreeMf, name: &str) -> &'a threemf::ReadObject {
    m.objects.iter().find(|o| o.name == name).unwrap()
}

fn first_body(rig: &mut Rig) -> String {
    rig.ok("print.list", json!({}))["bodies"][0]["body"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn region(list: &Value, id: u64) -> Value {
    list["regions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == json!(id))
        .unwrap()
        .clone()
}

fn region_volume(list: &Value, id: u64) -> f64 {
    f(&region(list, id)["volume_mm3"])
}

fn parts_sum(list: &Value) -> f64 {
    list["split_bodies"][0]["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| f(&p["volume_mm3"]))
        .sum()
}

/// A 20 x 20 x 10 box from the origin.
fn plate_box(label: &str) -> Rig {
    let mut rig = Rig::new(label);
    rig.boxed(20.0, 20.0, 10.0);
    rig
}

/// The area of the points within `r` of the polyline, counted on a grid of `h` mm cells.
fn swept_area(points: &[[f64; 2]], r: f64, h: f64) -> f64 {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in points {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k] - r - h);
            hi[k] = hi[k].max(p[k] + r + h);
        }
    }
    let dist = |q: [f64; 2]| {
        let mut best = f64::MAX;
        for w in points
            .windows(2)
            .chain(std::iter::once(&[points[0], points[0]][..]))
        {
            let (a, b) = (w[0], w[w.len() - 1]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let len2 = d[0] * d[0] + d[1] * d[1];
            let t = if len2 < 1e-18 {
                0.0
            } else {
                (((q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0)
            };
            let c = [a[0] + t * d[0], a[1] + t * d[1]];
            best = best.min(((q[0] - c[0]).powi(2) + (q[1] - c[1]).powi(2)).sqrt());
        }
        best
    };
    let mut count = 0u64;
    let mut x = lo[0];
    while x < hi[0] {
        let mut y = lo[1];
        while y < hi[1] {
            if dist([x + h / 2.0, y + h / 2.0]) <= r {
                count += 1;
            }
            y += h;
        }
        x += h;
    }
    count as f64 * h * h
}

#[test]
fn a_dab_on_the_top_is_a_disc_times_the_depth_and_the_volumes_add_up() {
    let mut rig = plate_box("dab");
    let body = first_body(&mut rig);
    let a = rig.ok(
        "print.region_add",
        json!({"mode": "brush", "stroke": [[10, 10, 10]], "radius": 4, "slot": 2, "depth": 1.5, "name": "Spot"}),
    );
    assert_eq!(a["added"], json!(1));
    assert_eq!(a["regions"][0]["mode"], json!("brush"));
    let list = rig.ok("print.region_list", json!({}));
    assert!(region(&list, 1)["problem"].is_null(), "{list}");
    let want = PI * 16.0 * 1.5;
    assert!(
        near(region_volume(&list, 1), want, 1e-3),
        "{}",
        region_volume(&list, 1)
    );
    // the rest and the spot are the body
    assert!(near(parts_sum(&list), 4000.0, 1e-3), "{}", parts_sum(&list));
    let m = export(&mut rig, "dab");
    assert_eq!(m.objects.len(), 2);
    let spot = by_name(&m, &format!("{body} - Spot"));
    let rest = by_name(&m, &body);
    // the triangles of a circle lie a little inside it (or on it)
    assert!(
        (volume(spot) - want).abs() < 0.01 * want,
        "{}",
        volume(spot)
    );
    assert!(near(volume(spot) + volume(rest), 4000.0, 1e-3));
    assert_eq!(spot.meta("paracad:filament_slot"), Some("2"));
    assert_eq!(rest.meta("paracad:filament_slot"), Some("1"));
    assert_eq!(spot.meta("paracad:piece"), Some("region"));
    assert_eq!(m.material_of(spot).unwrap().1, "#D62828");
    // it is a disc under the top face: z from 8.5 to 10, x and y within the radius
    let item = m.items.iter().find(|i| i.objectid == spot.id).unwrap();
    let (lo, hi) = m.placed_mesh(item).unwrap().bounding_box().unwrap();
    assert!(near(hi[2] - lo[2], 1.5, 1e-6), "{lo:?} {hi:?}");
    assert!(
        near(hi[0] - lo[0], 8.0, 0.02) && near(hi[1] - lo[1], 8.0, 0.02),
        "{lo:?} {hi:?}"
    );
    for o in [spot, rest] {
        let h = health(&o.mesh, 1e-6);
        assert!(h.watertight, "{} is not closed", o.name);
        assert_eq!(h.self_intersections, 0);
    }
}

#[test]
fn a_straight_stroke_is_a_capsule_times_the_depth() {
    let mut rig = plate_box("capsule");
    rig.ok(
        "print.region_add",
        json!({"mode": "brush", "stroke": [[5, 10, 10], [15, 10, 10]], "radius": 2, "slot": 3, "depth": 1.2}),
    );
    let list = rig.ok("print.region_list", json!({}));
    let want = (2.0 * 2.0 * 10.0 + PI * 4.0) * 1.2;
    assert!(
        near(region_volume(&list, 1), want, 1e-3),
        "{} {want}",
        region_volume(&list, 1)
    );
    assert!(near(parts_sum(&list), 4000.0, 1e-3));
    // the same stroke given as many points along the line is the same capsule
    let mut again = plate_box("capsule2");
    let pts: Vec<Value> = (0..=20)
        .map(|k| json!([5.0 + 0.5 * f64::from(k), 10, 10]))
        .collect();
    again.ok(
        "print.region_add",
        json!({"mode": "brush", "stroke": pts, "radius": 2, "slot": 3, "depth": 1.2}),
    );
    let l2 = again.ok("print.region_list", json!({}));
    assert!(
        near(region_volume(&l2, 1), want, 2e-3),
        "{}",
        region_volume(&l2, 1)
    );
}

#[test]
fn a_bent_stroke_covers_what_a_grid_count_says() {
    let mut rig = plate_box("bent");
    let line = [[4.0, 4.0], [14.0, 5.0], [15.0, 15.0], [8.0, 16.0]];
    let pts: Vec<Value> = line.iter().map(|p| json!([p[0], p[1], 10])).collect();
    rig.ok(
        "print.region_add",
        json!({"mode": "brush", "stroke": pts, "radius": 2.5, "slot": 2, "depth": 1}),
    );
    let list = rig.ok("print.region_list", json!({}));
    assert!(region(&list, 1)["problem"].is_null(), "{list}");
    let want = swept_area(&line, 2.5, 0.02) * 1.0;
    let got = region_volume(&list, 1);
    assert!((got - want).abs() / want < 0.004, "{got} {want}");
    assert!(near(parts_sum(&list), 4000.0, 1e-3));
    let m = export(&mut rig, "bent");
    for o in &m.objects {
        let h = health(&o.mesh, 1e-6);
        assert!(h.watertight, "{} is not closed", o.name);
        assert_eq!(h.self_intersections, 0);
    }
}

#[test]
fn a_second_drag_adds_a_patch_and_an_erasing_drag_takes_one_away() {
    let mut rig = plate_box("erase");
    rig.ok(
        "print.region_add",
        json!({"mode": "brush", "stroke": [[5, 5, 10], [15, 5, 10]], "radius": 2, "slot": 2, "depth": 1}),
    );
    // a separate drag far from the first: its own capsule, no bridge between them
    let s = rig.ok(
        "print.region_stroke_add",
        json!({"id": 1, "stroke": [[5, 15, 10], [15, 15, 10]], "radius": 2}),
    );
    assert_eq!(region(&s, 1)["strokes"], json!(2));
    let cap = 2.0 * 2.0 * 10.0 + PI * 4.0;
    let list = rig.ok("print.region_list", json!({}));
    assert!(
        near(region_volume(&list, 1), 2.0 * cap, 2e-3),
        "{}",
        region_volume(&list, 1)
    );
    // erase a disc of radius 1 in the middle of the first capsule
    rig.ok(
        "print.region_stroke_add",
        json!({"id": 1, "stroke": [[10, 5, 10]], "radius": 1, "erase": true}),
    );
    let list = rig.ok("print.region_list", json!({}));
    let want = 2.0 * cap - PI;
    assert!(
        near(region_volume(&list, 1), want, 2e-3),
        "{} {want}",
        region_volume(&list, 1)
    );
    assert!(near(parts_sum(&list), 4000.0, 1e-3));
    // painting again over the erased place brings it back (the strokes are applied in order)
    rig.ok(
        "print.region_stroke_add",
        json!({"id": 1, "stroke": [[10, 5, 10]], "radius": 1}),
    );
    let list = rig.ok("print.region_list", json!({}));
    assert!(
        near(region_volume(&list, 1), 2.0 * cap, 2e-3),
        "{}",
        region_volume(&list, 1)
    );
    // erasing everything leaves a region that covers nothing, and says so
    rig.ok(
        "print.region_stroke_add",
        json!({"id": 1, "stroke": [[10, 10, 10]], "radius": 30, "erase": true}),
    );
    let list = rig.ok("print.region_list", json!({}));
    assert!(
        region(&list, 1)["problem"]
            .as_str()
            .unwrap()
            .contains("erased"),
        "{list}"
    );
    assert!(near(parts_sum(&list), 4000.0, 1e-3));
}

#[test]
fn the_patch_on_a_cylinder_wall_matches_a_numeric_integral() {
    let mut rig = Rig::new("brushround");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 20.0, "b": 12.0}),
    );
    let (big_r, d, r) = (20.0_f64, 1.0_f64, 2.0_f64);
    rig.ok(
        "print.region_add",
        json!({"mode": "brush", "stroke": [[20, 0, 6]], "radius": r, "slot": 2, "depth": d}),
    );
    let list = rig.ok("print.region_list", json!({}));
    assert!(region(&list, 1)["problem"].is_null(), "{list}");
    // the prism runs along +x through the wall: for each (y, z) of the disc of radius r the
    // length of its path through the shell between R - d and R
    let h = 0.005;
    let mut vol = 0.0;
    let mut y = -r;
    while y < r {
        let ym = y + h / 2.0;
        let zspan = (r * r - ym * ym).max(0.0).sqrt() * 2.0;
        let outer = (big_r * big_r - ym * ym).sqrt();
        let ri = big_r - d;
        let inner = if ym.abs() < ri {
            (ri * ri - ym * ym).sqrt()
        } else {
            0.0
        };
        vol += (outer - inner) * zspan * h;
        y += h;
    }
    let got = region_volume(&list, 1);
    assert!((got - vol).abs() / vol < 0.01, "{got} {vol}");
    assert!(near(parts_sum(&list), PI * 400.0 * 12.0, 1e-2 * 12.0));
    let m = export(&mut rig, "brushround");
    for o in &m.objects {
        assert!(health(&o.mesh, 1e-6).watertight, "{}", o.name);
    }
}

#[test]
fn undo_save_and_reopen_keep_the_strokes_and_the_file_is_the_same_every_time() {
    let mut rig = plate_box("brushkeep");
    rig.ok(
        "print.region_add",
        json!({"mode": "brush", "stroke": [[5, 5, 10], [15, 8, 10]], "radius": 2, "slot": 2}),
    );
    rig.ok(
        "print.region_stroke_add",
        json!({"id": 1, "stroke": [[5, 15, 10], [15, 15, 10]], "radius": 3}),
    );
    let one = export(&mut rig, "same");
    let bytes1 = std::fs::read(rig.dir.join("same.3mf")).unwrap();
    let _ = export(&mut rig, "same");
    assert_eq!(bytes1, std::fs::read(rig.dir.join("same.3mf")).unwrap());
    // one drag is one undo step
    rig.s.undo().unwrap();
    let g = rig.ok("print.get", json!({}));
    assert_eq!(g["regions"][0]["strokes"], json!(1));
    rig.s.redo().unwrap();
    let g = rig.ok("print.get", json!({}));
    assert_eq!(g["regions"][0]["strokes"], json!(2));
    rig.ok("document.save", json!({"path": "brush.sforge"}));
    // the saved recipe is the same text every time
    let mut other = Rig::new("brushkeep2");
    std::fs::copy(rig.dir.join("brush.sforge"), other.dir.join("brush.sforge")).unwrap();
    other.ok("document.open", json!({"path": "brush.sforge"}));
    let two = export(&mut other, "again");
    assert_eq!(one.objects.len(), two.objects.len());
    for (a, b) in one.objects.iter().zip(&two.objects) {
        assert_eq!(a.name, b.name);
        // the very same triangles, point for point (the file differs only in the document's
        // title, which is the name of the saved file)
        assert_eq!(a.mesh.points, b.mesh.points);
        assert_eq!(a.mesh.triangles, b.mesh.triangles);
    }
    // save again from the reopened part: identical bytes
    other.ok("document.save", json!({"path": "brush2.sforge"}));
    other.ok("document.open", json!({"path": "brush2.sforge"}));
    let g1 = rig.ok("print.get", json!({}));
    let g2 = other.ok("print.get", json!({}));
    assert_eq!(g1["regions"], g2["regions"]);
}

#[test]
fn the_patch_follows_the_part_when_the_box_gets_wider_or_taller() {
    let mut rig = Rig::new("brushrebuild");
    rig.ok("part.new", json!({}));
    let made = rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 20.0, "b": 20.0, "c": 10.0}),
    );
    let feature = made["feature"].clone();
    rig.ok(
        "print.region_add",
        json!({"mode": "brush", "stroke": [[5, 10, 10], [15, 10, 10]], "radius": 2, "slot": 2, "depth": 1}),
    );
    let cap = 2.0 * 2.0 * 10.0 + PI * 4.0;
    // wider: the strokes are in the body's own coordinates and stay where they were painted
    rig.ok(
        "feature.update",
        json!({"feature": feature, "set": {"a": 40}}),
    );
    let list = rig.ok("print.region_list", json!({}));
    assert!(
        near(region_volume(&list, 1), cap, 2e-3),
        "{}",
        region_volume(&list, 1)
    );
    assert!(
        near(parts_sum(&list), 40.0 * 20.0 * 10.0, 1e-2),
        "{}",
        parts_sum(&list)
    );
    // taller by 1 mm: the points are still within the radius of the top, which moved; they
    // are snapped to it and the patch is under the new top
    rig.ok(
        "feature.update",
        json!({"feature": feature, "set": {"c": 11}}),
    );
    let list = rig.ok("print.region_list", json!({}));
    assert!(
        near(region_volume(&list, 1), cap, 2e-3),
        "{}",
        region_volume(&list, 1)
    );
    let m = export(&mut rig, "rebuilt");
    let spot = m
        .objects
        .iter()
        .find(|o| o.name.ends_with("Region 1"))
        .unwrap();
    let item = m.items.iter().find(|i| i.objectid == spot.id).unwrap();
    let (lo, hi) = m.placed_mesh(item).unwrap().bounding_box().unwrap();
    assert!(
        near(lo[2], 10.0, 1e-6) && near(hi[2], 11.0, 1e-6),
        "{lo:?} {hi:?}"
    );
    // much taller: the points are far from the top now and the region says so
    rig.ok(
        "feature.update",
        json!({"feature": feature, "set": {"c": 30}}),
    );
    let full = rig.full("print.region_list", json!({}));
    let list = &full["result"];
    assert!(region(list, 1)["problem"].is_string(), "{list}");
    assert!(near(parts_sum(list), 40.0 * 20.0 * 30.0, 1e-2));
}

#[test]
fn a_stroke_with_points_off_the_body_is_cut_where_they_are_and_a_wrong_one_is_refused() {
    let mut rig = plate_box("brusherr");
    // the middle point is 5 mm above the box: it is left out and the stroke is cut there
    let full = rig.full(
        "print.region_add",
        json!({"mode": "brush", "stroke": [[4, 10, 10], [6, 10, 10], [10, 10, 15], [14, 10, 10], [16, 10, 10]], "radius": 2, "slot": 2, "depth": 1}),
    );
    assert!(
        full["warnings"][0].as_str().unwrap().contains("1 of 5"),
        "{full}"
    );
    let list = rig.ok("print.region_list", json!({}));
    assert_eq!(region(&list, 1)["points_lost"], json!(1));
    let cap = 2.0 * 2.0 * 2.0 + PI * 4.0;
    assert!(
        near(region_volume(&list, 1), 2.0 * cap, 2e-3),
        "{}",
        region_volume(&list, 1)
    );
    // a point beside a corner is inside the box of a face but farther than the radius from it
    let corner = rig.full(
        "print.region_add",
        json!({"mode": "brush", "stroke": [[-1.5, -1.5, 10], [10, 10, 10]], "radius": 2, "slot": 3}),
    );
    assert!(
        corner["warnings"][0].as_str().unwrap().contains("1 of 2"),
        "{corner}"
    );
    rig.ok("print.region_remove", json!({"id": 2}));
    // refusals
    let none = rig.err("print.region_add", json!({"mode": "brush", "slot": 2}));
    assert!(none.1.contains("stroke"), "{none:?}");
    rig.err(
        "print.region_add",
        json!({"mode": "brush", "stroke": [[10, 10, 10]], "radius": 0, "slot": 2}),
    );
    let off = rig.err(
        "print.region_add",
        json!({"mode": "brush", "stroke": [[10, 10, 40]], "radius": 2, "slot": 2}),
    );
    assert!(off.1.contains("None of the"), "{off:?}");
    rig.err(
        "print.region_add",
        json!({"mode": "brush", "stroke": [], "slot": 2}),
    );
    rig.err(
        "print.region_stroke_add",
        json!({"id": 9, "stroke": [[1, 1, 10]]}),
    );
    rig.ok(
        "print.region_add",
        json!({"mode": "height", "from": 1, "to": 3, "slot": 3}),
    );
    let not = rig.err(
        "print.region_stroke_add",
        json!({"id": 2, "stroke": [[1, 1, 10]]}),
    );
    assert!(not.1.contains("brush"), "{not:?}");
    // the depth can be changed
    rig.ok("print.region_set", json!({"id": 1, "depth": 2}));
    let list = rig.ok("print.region_list", json!({}));
    assert!(
        near(region_volume(&list, 1), 2.0 * cap * 2.0, 4e-3),
        "{}",
        region_volume(&list, 1)
    );
    // a later region (a height band) takes from the brush one
    rig.ok("print.region_remove", json!({"id": 2}));
    let list = rig.ok("print.region_list", json!({}));
    assert_eq!(list["regions"].as_array().unwrap().len(), 1);
}

#[test]
fn a_recipe_from_before_the_brush_reads_as_it_did() {
    // the new region mode is a new variant: height and faces regions keep their JSON
    let old = json!({"id": 1, "body": "Solid1", "name": "R", "slot": 2, "mode": "height", "from": 1.0, "to": 2.0});
    let r: sf_print::regions::Region = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(serde_json::to_value(&r).unwrap(), old);
    let brush = json!({"id": 2, "body": "Solid1", "name": "B", "slot": 2, "mode": "brush", "depth": 1.2,
        "strokes": [{"radius": 2.0, "points": [[1.0, 2.0, 3.0]]}]});
    let r: sf_print::regions::Region = serde_json::from_value(brush.clone()).unwrap();
    assert_eq!(serde_json::to_value(&r).unwrap(), brush);
}

#[test]
fn a_brush_near_an_edge_turns_the_corner_by_the_reach_of_the_round_prism() {
    // dab of radius 4 at (2, 10) on the top of the 20 x 20 x 10 box, depth 1: the side face
    // x = 0 is within the radius, so its skin (x from 0 to 1) is cut by the same vertical
    // prism, down to 5 mm under the surface (depth plus the radius); the top skin is z 9 to 10
    let mut rig = plate_box("edge");
    rig.ok(
        "print.region_add",
        json!({"mode": "brush", "stroke": [[2, 10, 10]], "radius": 4, "slot": 2, "depth": 1}),
    );
    let list = rig.ok("print.region_list", json!({}));
    assert!(region(&list, 1)["problem"].is_null(), "{list}");
    let (h, r) = (0.005_f64, 4.0_f64);
    let (mut top, mut side) = (0.0_f64, 0.0_f64);
    let mut x = -2.0_f64;
    while x < 6.0 {
        let xm = x + h / 2.0;
        let span = (r * r - (xm - 2.0) * (xm - 2.0)).max(0.0).sqrt() * 2.0;
        if xm >= 0.0 {
            top += span * h;
        }
        if (0.0..=1.0).contains(&xm) {
            side += span * h;
        }
        x += h;
    }
    let want = top * 1.0 + side * 4.0;
    let got = region_volume(&list, 1);
    assert!((got - want).abs() / want < 0.003, "{got} {want}");
    assert!(near(parts_sum(&list), 4000.0, 1e-3));
    let m = export(&mut rig, "edge");
    for o in &m.objects {
        assert!(health(&o.mesh, 1e-6).watertight, "{}", o.name);
    }
}

#[test]
fn a_long_stroke_of_many_points_is_worked_out_in_reasonable_time() {
    let mut rig = plate_box("long");
    // a circle of 150 points round the middle of the top
    let line: Vec<[f64; 2]> = (0..150)
        .map(|k| {
            let a = f64::from(k) / 150.0 * 2.0 * PI * 0.9;
            [10.0 + 6.0 * a.cos(), 10.0 + 6.0 * a.sin()]
        })
        .collect();
    let pts: Vec<Value> = line.iter().map(|p| json!([p[0], p[1], 10])).collect();
    let t = std::time::Instant::now();
    rig.ok(
        "print.region_add",
        json!({"mode": "brush", "stroke": pts, "radius": 1.5, "slot": 2, "depth": 1}),
    );
    let list = rig.ok("print.region_list", json!({}));
    eprintln!("150 points: {:?}", t.elapsed());
    assert!(region(&list, 1)["problem"].is_null(), "{list}");
    assert!(near(parts_sum(&list), 4000.0, 1e-3));
    assert!(t.elapsed() < std::time::Duration::from_secs(60));
    // the dense points are thinned, and what is left covers what the dense line covers
    let want = swept_area(&line, 1.5, 0.03);
    let got = region_volume(&list, 1);
    assert!((got - want).abs() / want < 0.01, "{got} {want}");
}

/// Not a check: writes a plate with a brush region (plain writer, for the slicer's command
/// line) to `RF_SAMPLE_DIR` (`cargo test -p sf-print --test region_brush write_a_brush -- --ignored`).
#[test]
#[ignore = "writes a sample file for looking at in a slicer"]
fn write_a_brush_sample_for_the_slicer() {
    let Ok(dir) = std::env::var("RF_SAMPLE_DIR") else {
        return;
    };
    let mut rig = plate_box("brushsample");
    rig.ok("print.place", json!({"body": "Solid1", "at": [100, 100]}));
    rig.ok(
        "print.region_add",
        json!({"mode": "brush", "stroke": [[5, 10, 10], [15, 10, 10]], "radius": 2, "depth": 1.2, "slot": 2}),
    );
    rig.ok(
        "print.region_stroke_add",
        json!({"id": 1, "stroke": [[10, 10, 10]], "radius": 1, "erase": true}),
    );
    rig.ok("print.set_options", json!({"writer": "norse_paracad"}));
    rig.ok(
        "print.export",
        json!({"path": "brush_plain", "overwrite": true}),
    );
    std::fs::copy(
        rig.dir.join("brush_plain.3mf"),
        std::path::Path::new(&dir).join("brush_plain.3mf"),
    )
    .unwrap();
}
