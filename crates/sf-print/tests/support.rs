#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Supports as real bodies (F16.4-F16.6, F16.10a, b, d) on real parts, through the
//! `print.support_*` commands. Every expected number is worked out here from the part's sizes
//! and the support's parameters: the tip of a thumbtack and the tines of a fin stop exactly the
//! gap under a level face, and keep exactly the gap (in space) from a sloping one; volumes are
//! the prism and frustum formulas; a mouse ear is a disc without the corner's quarter. They
//! follow the model's parameters and its place and turn on the plate, never come nearer the
//! model than the gap, and are the same every time; undo, save and open carry them, and the
//! export writes them as objects with the role `support`.

mod common;

use std::f64::consts::TAU;

use common::{Rig, f, near};
use serde_json::{Value, json};
use sf_print::bodies::part_bodies;
use sf_print::model::{V3, apply};
use sf_print::place::{Placed, place_all};
use sf_print::store;
use sf_print::support::build::Built;
use sf_print::support::clearance::Model;
use sf_print::support::commands::build_all;
use sf_print::support::model::{Fin, Support, Tack};
use sf_print::threemf;
use sf_sculpt::export::{Mesh, health};

fn ngon(r: f64, n: usize) -> f64 {
    0.5 * n as f64 * r * r * (TAU / n as f64).sin()
}

fn frustum(a1: f64, a2: f64, h: f64) -> f64 {
    h / 3.0 * (a1 + a2 + (a1 * a2).sqrt())
}

/// A T: a column 10 x 10 x `h` from the origin and a shelf 40 x 10 x 4 on it from x = -15,
/// so the shelf's underside is level at z = h over x -15..0 and 10..25 (model). Its height is
/// the parameter `h`, its length `L` (centred on the column). Placed with the middle of its
/// footprint at (100, 100): the model is moved by (95, 95, 0).
fn t_part(rig: &mut Rig, h: f64) {
    rig.ok("part.new", json!({}));
    rig.ok("param.set", json!({"name": "h", "expression": h}));
    rig.ok("param.set", json!({"name": "L", "expression": 40}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": "h"}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": "L", "b": 10, "c": 4, "origin": ["5 - L/2", 0, "h"]}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
}

fn list(rig: &mut Rig) -> Vec<Value> {
    rig.ok("print.support_list", json!({}))["supports"]
        .as_array()
        .unwrap()
        .clone()
}

fn one(rig: &mut Rig, id: u64) -> Value {
    list(rig)
        .into_iter()
        .find(|s| s["id"] == json!(id))
        .unwrap()
}

/// The supports made in this process (not through JSON), with the placed bodies.
type Made = (Vec<(Support, Built)>, Vec<Placed>, Vec<(String, Mesh)>);

fn made(rig: &mut Rig) -> Made {
    let (_, recipe, _) = store::load(&mut rig.s, None).unwrap();
    let (_, bodies) = part_bodies(&mut rig.s, None).unwrap();
    let placed = place_all(&recipe, &bodies);
    (build_all(&recipe, &bodies, &placed), placed, bodies)
}

fn closed(m: &Mesh) {
    let h = health(m, 1e-9);
    assert!(h.watertight && h.outward && h.consistent_winding, "{h:?}");
    assert_eq!(h.self_intersections, 0);
}

#[test]
fn a_thumbtack_stops_the_gap_under_the_shelf_and_follows_its_height_place_and_turn() {
    let mut rig = Rig::new("sup-tack");
    t_part(&mut rig, 20.0);
    let a = rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "at": [87.5, 100]}),
    );
    let s = &a["supports"][0];
    assert_eq!(s["status"], json!("built"), "{s}");
    assert_eq!(s["id"], json!(1));
    // the anchor is the point of the shelf's underside over it, as modelled
    assert_eq!(s["anchor"], json!([-7.5, 5.0, 20.0]));
    // the tip stops the gap (0.2) under the level underside, exactly
    assert!(near(f(&s["top"]), 19.8, 1e-9), "{s}");
    assert!(near(f(&s["air_under_model"][0]), 0.2, 1e-9));
    assert!(near(f(&s["clearance_mm"]), 0.2, 1e-6), "{s}");
    // volume: 48-gon foot, 24-gon stem to 2 mm under the tip, frustum to the tip
    let t = Tack::default();
    let rs = 0.5 * t.stem_diameter;
    let expect = ngon(5.0, 48) * 0.5
        + ngon(rs, 24) * (19.8 - 2.0 - 0.5)
        + frustum(ngon(rs, 24), ngon(0.3, 24), 2.0);
    assert!(
        near(f(&s["volume_mm3"]), expect, 1e-3),
        "{} vs {expect}",
        s["volume_mm3"]
    );

    // the model's parameter changes: the shelf goes up to 30, the thumbtack with it
    rig.ok("param.set", json!({"name": "h", "expression": 30}));
    let s = one(&mut rig, 1);
    assert!(near(f(&s["top"]), 29.8, 1e-9), "{s}");
    assert_eq!(s["at"], json!([87.5, 100.0]));

    // the body is moved on the plate: the support moves with it
    rig.ok("print.place", json!({"at": [60, 70]}));
    let s = one(&mut rig, 1);
    assert_eq!(s["at"], json!([47.5, 70.0]));
    assert!(near(f(&s["top"]), 29.8, 1e-9));

    // turned a quarter about Z: where the anchor goes, by the body's own turn
    rig.ok("print.orient", json!({"rotate": [0, 0, 90]}));
    let (m, placed, _) = made(&mut rig);
    let p = placed[0].point([-7.5, 5.0, 30.0]);
    assert!(near(m[0].1.at[0], p[0], 1e-9) && near(m[0].1.at[1], p[1], 1e-9));
    assert!(near(m[0].1.top.unwrap(), 29.8, 1e-9));
    closed(m[0].1.mesh.as_ref().unwrap());

    // a shelf as short as the column: nothing is over it any more, so it is not made, not
    // exported, and said
    rig.ok("param.set", json!({"name": "L", "expression": 10}));
    let v = rig.full("print.support_list", json!({}));
    assert_eq!(
        v["result"]["supports"][0]["status"],
        json!("no_model_above")
    );
    assert!(v["warnings"].to_string().contains("not made"), "{v}");
    let e = rig.full("print.export", json!({"path": "short.3mf"}));
    assert_eq!(e["result"]["objects"].as_array().unwrap().len(), 1);
    assert!(e["warnings"].to_string().contains("Support 1"), "{e}");
}

#[test]
fn a_shark_fin_has_level_tines_the_gap_under_a_level_shelf_and_the_volume_of_its_parts() {
    let mut rig = Rig::new("sup-fin");
    t_part(&mut rig, 20.0);
    let a = rig.ok(
        "print.support_add",
        json!({"type": "shark_fin", "at": [87.5, 100], "length": 10}),
    );
    let s = &a["supports"][0];
    assert_eq!(s["status"], json!("built"), "{s}");
    // 10 mm with tines 0.8 and 0.6 of air: 7 tines, every one 0.2 under the shelf
    assert_eq!(s["pieces"], json!(7));
    for c in s["contacts"].as_array().unwrap() {
        assert!(near(f(&c[2]), 19.8, 1e-9), "{c}");
    }
    // the tines are 0.8 apart along the fin (1.4 from middle to middle), along X
    let xs: Vec<f64> = s["contacts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| f(&c[0]))
        .collect();
    assert!(near(xs[0], 87.5 - 4.6 + 0.4, 1e-9), "{xs:?}");
    for w in xs.windows(2) {
        assert!(near(w[1] - w[0], 1.4, 1e-9));
    }
    // volume: the wall (10 x (19.3 - 0.5) and 7 tines 0.8 x 0.5, 1 thick) and the elliptical
    // foot (48-gon, semi-axes 5 + 1.5 and 3, 0.5 high)
    let fin = Fin::default();
    let wall = 10.0 * (19.3 - fin.foot_height) + 7.0 * 0.8 * 0.5;
    let foot = 24.0 * 6.5 * 3.0 * (TAU / 48.0).sin() * 0.5;
    assert!(near(f(&s["volume_mm3"]), wall * 1.0 + foot, 1e-3), "{s}");
    assert!(near(f(&s["clearance_mm"]), 0.2, 1e-6));
    let (m, _, _) = made(&mut rig);
    let mesh = m[0].1.mesh.as_ref().unwrap();
    closed(mesh);
    // on a level face the first height tried (the face less the gap) keeps the gap: exactly it
    for c in &m[0].1.contacts {
        assert_eq!(c[2], 20.0 - 0.2);
    }
    // the tines' tops are level: every face at the top height points straight up
    for t in 0..mesh.triangles.len() {
        let c = mesh.corners(t);
        if c.iter().all(|p| near(p[2], 19.8, 1e-9)) {
            let n = mesh.unit_normal(t).unwrap();
            assert!(near(n[2], 1.0, 1e-12), "{n:?}");
        }
    }
    // longer than the wing: it is cut where the column is in the way, and says so
    let b = rig.ok(
        "print.support_add",
        json!({"type": "shark_fin", "at": [95, 103], "length": 24, "angle": 0}),
    );
    let s = &b["supports"][0];
    assert_eq!(s["status"], json!("trimmed"), "{s}");
    assert!(f(&s["clearance_mm"]) >= 0.2 - 1e-9);
}

/// The plane of the shelf's underside on the plate (a point and the downward unit normal).
fn underside(placed: &Placed, h: f64) -> (V3, V3) {
    (
        placed.point([-7.5, 5.0, h]),
        apply(&placed.rotation, [0.0, 0.0, -1.0]),
    )
}

#[test]
fn under_a_sloping_shelf_the_fin_and_the_thumbtack_keep_exactly_the_gap_in_space() {
    let mut rig = Rig::new("sup-slope");
    t_part(&mut rig, 20.0);
    // turned 15 degrees about Y: the left wing's underside slopes 15 degrees along X
    rig.ok("print.orient", json!({"set": [0, 15, 0]}));
    let (_, placed, _) = made(&mut rig);
    let (p0, n) = underside(&placed[0], 20.0);
    let under = placed[0].point([-7.5, 5.0, 20.0]);
    rig.ok(
        "print.support_add",
        json!({"type": "shark_fin", "at": [under[0], under[1]], "length": 8}),
    );
    let tack_at = placed[0].point([-11.0, 5.0, 20.0]);
    rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "at": [tack_at[0], tack_at[1]], "gap": 0.3}),
    );
    let (m, _, _) = made(&mut rig);
    for ((sp, b), gap) in m.iter().zip([0.2, 0.3]) {
        assert!(b.status.made(), "{:?}", b.detail);
        let mesh = b.mesh.as_ref().unwrap();
        closed(mesh);
        // distance of every point of the support from the plane, on the plane's open side
        let d: Vec<f64> = mesh
            .points
            .iter()
            .map(|q| (q[0] - p0[0]) * n[0] + (q[1] - p0[1]) * n[1] + (q[2] - p0[2]) * n[2])
            .collect();
        let least = d.iter().copied().fold(f64::INFINITY, f64::min);
        assert!(least >= gap - 1e-7, "support {}: {least}", sp.id);
        assert!(
            least <= gap + 1e-4,
            "support {} is not up to the gap: {least}",
            sp.id
        );
        // straight up the air is more than the gap (gap / cos 15 at the least)
        assert!(b.clearance.unwrap() >= gap - 1e-9);
    }
    // the fin's tines step down the slope: no two at the same height, each level
    let fin = &m[0].1;
    let tops: Vec<f64> = fin.contacts.iter().map(|c| c[2]).collect();
    assert!(tops.len() > 3);
    for w in tops.windows(2) {
        assert!((w[0] - w[1]).abs() > 1e-3, "{tops:?}");
    }
}

#[test]
fn mouse_ears_go_on_the_sharp_corners_and_are_a_disc_without_the_corner() {
    let mut rig = Rig::new("sup-ear");
    rig.boxed(20.0, 20.0, 10.0);
    rig.ok("print.place", json!({"at": [100, 100]}));
    let v = rig.ok("print.support_suggest", json!({}));
    let ears = v["supports"].as_array().unwrap();
    assert_eq!(ears.len(), 4, "{v}");
    let r = 6.0;
    // a quarter is the box's: 270 degrees in 36 steps of 7.5
    let area = 36.0 * 0.5 * r * r * (7.5f64.to_radians()).sin();
    let mut corners: Vec<(f64, f64)> = Vec::new();
    for e in ears {
        assert_eq!(e["type"], json!("mouse_ear"));
        assert_eq!(e["status"], json!("built"));
        assert!(near(f(&e["volume_mm3"]), area * 0.24, 1e-4), "{e}");
        corners.push((f(&e["at"][0]), f(&e["at"][1])));
    }
    corners.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(
        corners,
        vec![(90.0, 90.0), (90.0, 110.0), (110.0, 90.0), (110.0, 110.0)]
    );
    // no point of an ear is inside the box's footprint
    let (m, _, _) = made(&mut rig);
    for (_, b) in &m {
        let mesh = b.mesh.as_ref().unwrap();
        closed(mesh);
        for q in &mesh.points {
            let inside = q[0] > 90.0 + 1e-9
                && q[0] < 110.0 - 1e-9
                && q[1] > 90.0 + 1e-9
                && q[1] < 110.0 - 1e-9;
            assert!(!inside, "{q:?}");
        }
    }
    // a click near a corner snaps to it; far from one is refused
    rig.ok("print.support_remove", json!({"all": true}));
    let a = rig.ok(
        "print.support_add",
        json!({"type": "mouse_ear", "at": [92, 88], "gap": 0.3}),
    );
    assert_eq!(a["supports"][0]["at"], json!([90.0, 90.0]));
    assert!(f(&a["supports"][0]["clearance_mm"]) >= 0.3 - 1e-9);
    let (code, _) = rig.err(
        "print.support_add",
        json!({"type": "mouse_ear", "at": [100, 130]}),
    );
    assert_eq!(code, "no_corner");
    // a corner of 100 degrees or more gets no ear from the suggestion
    let v = rig.ok(
        "print.support_suggest",
        json!({"corner_angle": 90, "apply": false}),
    );
    assert_eq!(v["count"], json!(0));
}

#[test]
fn a_brim_is_a_ring_round_the_footprint_with_the_area_of_its_formula() {
    let mut rig = Rig::new("sup-brim");
    rig.boxed(20.0, 20.0, 10.0);
    rig.ok("print.place", json!({"at": [100, 100]}));
    let a = rig.ok("print.support_add", json!({"type": "brim"}));
    let s = &a["supports"][0];
    // the square grown by 5, less the square: 2 x 5 x (20 + 20) + the four quarter arcs
    let ring = 2.0 * 5.0 * 40.0 + ngon(5.0, 48);
    assert!(near(f(&s["volume_mm3"]), ring * 0.2, 1e-4), "{s}");
    let b = rig.ok(
        "print.support_set",
        json!({"id": 1, "gap": 0.5, "width": 4}),
    );
    let s = &b["supports"][0];
    let outer = 400.0 + 2.0 * 4.5 * 40.0 + ngon(4.5, 48);
    // the inner edge keeps the 0.5: its corners are on a circle of 0.5 / cos(3.75 degrees)
    let ri = 0.5 / (3.75f64.to_radians()).cos();
    let inner = 400.0 + 2.0 * ri * 40.0 + ngon(ri, 48);
    assert!(
        near(f(&s["volume_mm3"]), (outer - inner) * 0.2, 1e-4),
        "{s}"
    );
    assert!(f(&s["clearance_mm"]) >= 0.5 - 1e-9, "{s}");
    assert!(near(f(&s["clearance_mm"]), 0.5, 1e-6), "{s}");
    let (code, _) = rig.err("print.support_move", json!({"id": 1, "by": [1, 0]}));
    assert_eq!(code, "invalid_input");
}

/// A C: a base 30 x 10 x 4, a wall 4 x 10 x 24 at its left end and a top 30 x 10 x 4 at
/// z = 20, so between z = 4 and 20 there is room over the base.
fn c_part(rig: &mut Rig) {
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 30, "b": 10, "c": 4}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 4, "b": 10, "c": 24}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 30, "b": 10, "c": 4, "origin": [0, 0, 20]}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
}

#[test]
fn a_pillar_stands_on_the_model_below_the_overhang_and_a_thumbtack_there_is_refused() {
    let mut rig = Rig::new("sup-pillar");
    c_part(&mut rig);
    // the model is moved by (85, 95): x = 20 (model) is 105 on the plate
    let a = rig.ok(
        "print.support_add",
        json!({"type": "pillar", "at": [105, 100]}),
    );
    let s = &a["supports"][0];
    assert_eq!(s["status"], json!("built"), "{s}");
    assert_eq!(s["on_model"], json!(true));
    assert!(near(f(&s["top"]), 19.8, 1e-9));
    // from 4.2 (the base's top and the gap) to 19.8; the cone from 18.3 (1.5 under the tip)
    let p = sf_print::support::model::Pillar::default();
    let (r, rt) = (0.5 * p.diameter, 0.5 * p.tip_diameter);
    let expect = ngon(r, 24) * (18.3 - 4.2) + frustum(ngon(r, 24), ngon(rt, 24), 1.5);
    assert!(near(f(&s["volume_mm3"]), expect, 1e-3), "{s} vs {expect}");
    assert!(near(f(&s["clearance_mm"]), 0.2, 1e-6), "{s}");
    // a thumbtack needs the plate: the base is in the way
    let b = rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "at": [110, 100]}),
    );
    assert_eq!(b["supports"][0]["status"], json!("blocked"), "{b}");
}

#[test]
fn the_suggestion_supports_the_wings_keeps_the_gap_and_the_supports_apart() {
    let mut rig = Rig::new("sup-suggest");
    t_part(&mut rig, 20.0);
    let v = rig.ok("print.support_suggest", json!({}));
    let list = v["supports"].as_array().unwrap();
    let fins: Vec<&Value> = list
        .iter()
        .filter(|s| s["type"] == json!("shark_fin"))
        .collect();
    assert_eq!(fins.len(), 2, "one fin under each wing: {v}");
    for s in &fins {
        assert_eq!(s["status"], json!("built"));
        for c in s["contacts"].as_array().unwrap() {
            assert!(near(f(&c[2]), 19.8, 1e-9));
        }
    }
    assert!(list.iter().all(|s| s["suggested"] == json!(true)));
    let (m, _, bodies) = made(&mut rig);
    let (_, recipe, _) = store::load(&mut rig.s, None).unwrap();
    let placed = place_all(&recipe, &bodies);
    let model_mesh = placed[0].mesh(&bodies[0].1);
    let model = Model::new(&model_mesh);
    for (i, (sp, b)) in m.iter().enumerate() {
        let mesh = b.mesh.as_ref().unwrap();
        closed(mesh);
        // never nearer the model than the gap (flat ones: not overlapping it)
        if sp.kind.flat() {
            assert!(b.clearance.unwrap() >= sp.gap - 1e-9);
        } else {
            assert!(model.distance(mesh, sp.gap + 1.0) >= sp.gap - 1e-9);
            // and no point of it inside the model
            assert!(mesh.points.iter().all(|&q| !model.inside(q)));
        }
        // and apart from the others
        for (_, o) in &m[i + 1..] {
            let om = o.mesh.as_ref().unwrap();
            assert!(Model::new(om).distance(mesh, 0.1) > 0.0);
        }
    }
    // the same suggestion again replaces the first (new ids), and keeps a changed one
    let first_ids: Vec<u64> = list.iter().map(|s| s["id"].as_u64().unwrap()).collect();
    rig.ok("print.support_set", json!({"id": first_ids[0], "gap": 0.3}));
    let again = rig.ok("print.support_suggest", json!({}));
    let now = self::list(&mut rig);
    assert_eq!(
        now.len(),
        list.len(),
        "the changed one stands for its new twin: {again}"
    );
    assert!(
        now.iter()
            .any(|s| s["id"] == json!(first_ids[0]) && s["suggested"] == json!(false))
    );
    // apply: false only answers
    let before = self::list(&mut rig);
    let dry = rig.ok("print.support_suggest", json!({"apply": false}));
    assert_eq!(dry["applied"], json!(false));
    assert_eq!(self::list(&mut rig), before);
    // with pillars instead
    let p = rig.ok(
        "print.support_suggest",
        json!({"pillars": true, "mouse_ears": false, "apply": false}),
    );
    let ps = p["supports"].as_array().unwrap();
    assert!(!ps.is_empty());
    assert!(
        ps.iter()
            .all(|s| s["type"] == json!("pillar") && near(f(&s["top"]), 19.8, 1e-9))
    );
}

#[test]
fn supports_are_undone_saved_opened_exported_as_support_objects_and_the_same_every_time() {
    let mut rig = Rig::new("sup-file");
    t_part(&mut rig, 20.0);
    rig.ok("print.support_suggest", json!({"mouse_ears": false}));
    rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "at": [112, 100], "count": 4, "spacing": 4}),
    );
    let want = list(&mut rig);
    let tack = want.last().unwrap();
    assert_eq!(tack["pieces"], json!(4), "a cluster of four: {tack}");
    // it stands where the suggested fin under that wing is: both are told, and so is the export
    let fin = want
        .iter()
        .find(|s| s["type"] == json!("shark_fin") && f(&s["at"][0]) > 100.0)
        .unwrap();
    assert_eq!(tack["touches"], json!([fin["id"]]), "{tack}");
    assert_eq!(fin["touches"], json!([tack["id"]]));
    let v = rig.full("print.support_list", json!({}));
    assert!(v["warnings"].to_string().contains("touch"), "{v}");
    assert!(
        tack["contacts"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| near(f(&c[2]), 19.8, 1e-9))
    );
    // undo takes the last one away, redo brings it back
    rig.s.undo().unwrap();
    assert_eq!(list(&mut rig).len(), want.len() - 1);
    rig.s.redo().unwrap();
    assert_eq!(list(&mut rig), want);
    // the same every time: two exports are the same bytes
    let e1 = rig.ok("print.export", json!({"path": "a.3mf"}));
    rig.ok("print.export", json!({"path": "b.3mf"}));
    let a = std::fs::read(rig.dir.join("a.3mf")).unwrap();
    let b = std::fs::read(rig.dir.join("b.3mf")).unwrap();
    assert_eq!(a, b);
    // in the file: the body and one object per support, role support, closed, where it was made
    let objects = e1["objects"].as_array().unwrap();
    assert_eq!(objects.len(), 1 + want.len());
    let file = threemf::read(&a).unwrap();
    let (m, _, _) = made(&mut rig);
    for (sp, built) in &m {
        let o = file
            .objects
            .iter()
            .find(|o| o.meta("paracad:support_id") == Some(&sp.id.to_string()))
            .unwrap_or_else(|| panic!("support {} is not in the file", sp.id));
        assert_eq!(o.meta("paracad:role"), Some("support"));
        assert_eq!(o.meta("paracad:parent_body"), Some(sp.body.as_str()));
        let item = file.items.iter().find(|i| i.objectid == o.id).unwrap();
        let placed = file.placed_mesh(item).unwrap();
        closed(&placed);
        let (lo, hi) = placed.bounding_box().unwrap();
        let (wlo, whi) = built.mesh.as_ref().unwrap().bounding_box().unwrap();
        for k in 0..3 {
            assert!(near(lo[k], wlo[k], 1e-6) && near(hi[k], whi[k], 1e-6));
        }
        assert!(
            (placed.signed_volume() - built.mesh.as_ref().unwrap().signed_volume()).abs() < 1e-6
        );
    }
    // saved and opened in another session: the same supports, made the same
    rig.ok("document.save", json!({"path": "t.sforge"}));
    let mut other = Rig::new("sup-file2");
    other.s.project_dir = Some(rig.dir.clone());
    other.ok("document.open", json!({"path": "t.sforge"}));
    assert_eq!(list(&mut other), want);
}

#[test]
fn moving_resizing_and_removing_a_support_and_the_mistakes_that_are_refused() {
    let mut rig = Rig::new("sup-edit");
    t_part(&mut rig, 20.0);
    rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "at": [87.5, 100]}),
    );
    let m = rig.ok("print.support_move", json!({"id": 1, "by": [-3, 2]}));
    assert_eq!(m["supports"][0]["at"], json!([84.5, 102.0]));
    assert_eq!(m["supports"][0]["anchor"], json!([-10.5, 7.0, 20.0]));
    let s = rig.ok(
        "print.support_set",
        json!({"id": 1, "foot_diameter": 12, "stem_diameter": 3, "gap": 0.15}),
    );
    assert!(near(f(&s["supports"][0]["top"]), 19.85, 1e-9));
    assert_eq!(s["supports"][0]["sizes"]["foot_diameter"], json!(12.0));
    // outside the recommended range: allowed, and noted
    let s = rig.ok("print.support_set", json!({"id": 1, "foot_diameter": 7}));
    assert_eq!(s["supports"][0]["notes"].as_array().unwrap().len(), 1);
    // refused
    for (args, code) in [
        (json!({"type": "spike", "at": [87.5, 100]}), "invalid_input"),
        (
            json!({"type": "thumbtack", "at": [87.5, 100], "length": 3}),
            "invalid_input",
        ),
        (
            json!({"type": "thumbtack", "at": [87.5, 100], "angle": 3}),
            "invalid_input",
        ),
        (
            json!({"type": "thumbtack", "at": [10, 10]}),
            "no_model_above",
        ),
        (
            json!({"type": "thumbtack", "at": [100, 100], "gap": 0}),
            "invalid_input",
        ),
        (
            json!({"type": "shark_fin", "at": [87.5, 100], "thickness": 9}),
            "invalid_input",
        ),
        (
            json!({"type": "thumbtack", "at": [87.5, 100], "colour": 1}),
            "invalid_input",
        ),
    ] {
        let (c, msg) = rig.err("print.support_add", args.clone());
        assert_eq!(c, code, "{args}: {msg}");
    }
    let (c, _) = rig.err("print.support_move", json!({"id": 9, "by": [1, 0]}));
    assert_eq!(c, "unknown_support");
    let (c, _) = rig.err("print.support_move", json!({"id": 1, "at": [10, 10]}));
    assert_eq!(c, "no_model_above");
    // a failed command changes nothing
    assert_eq!(one(&mut rig, 1)["at"], json!([84.5, 102.0]));
    // left out: kept but not made or exported
    rig.ok("print.support_set", json!({"id": 1, "include": false}));
    assert_eq!(one(&mut rig, 1)["status"], json!("left_out"));
    let e = rig.ok("print.export", json!({"path": "x.3mf"}));
    assert_eq!(e["objects"].as_array().unwrap().len(), 1);
    let r = rig.ok("print.support_remove", json!({"id": 1}));
    assert_eq!(r["removed"], json!([1]));
    assert!(list(&mut rig).is_empty());
    let (c, _) = rig.err("print.support_remove", json!({}));
    assert_eq!(c, "invalid_input");
}

#[test]
fn a_suggestion_is_the_same_every_time_and_a_lost_body_or_no_recipe_is_said_not_a_crash() {
    let mut rig = Rig::new("sup-same");
    // no recipe yet: an empty list
    rig.boxed(10.0, 10.0, 10.0);
    let v = rig.ok("print.support_list", json!({}));
    assert_eq!(v["exists"], json!(false));
    assert_eq!(v["count"], json!(0));
    t_part(&mut rig, 20.0);
    let a = rig.ok("print.support_suggest", json!({"apply": false}));
    let b = rig.ok("print.support_suggest", json!({"apply": false}));
    assert_eq!(a, b);
    // a support of a second body; the body goes away (its feature suppressed)
    let peg = rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 30, "b": 5, "c": 3, "origin": [40, 0, 12], "operation": "new", "body_name": "Peg"}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 3, "b": 5, "c": 12, "origin": [40, 0, 0], "operation": "join"}),
    );
    rig.ok("print.place", json!({"body": "Peg", "at": [180, 60]}));
    let s = rig.ok(
        "print.support_add",
        json!({"body": "Peg", "type": "pillar", "near": [60, 2.5, 12]}),
    );
    assert_eq!(s["supports"][0]["status"], json!("built"), "{s}");
    rig.ok("feature.suppress", json!({"feature": peg["feature"]}));
    let v = rig.full("print.support_list", json!({}));
    assert!(v["warnings"].to_string().contains("no longer has"), "{v}");
    rig.ok("print.export", json!({"path": "lost.3mf"}));
}

#[test]
fn on_a_body_turned_on_the_plate_the_suggested_fins_run_along_the_long_side_of_the_overhang() {
    let mut rig = Rig::new("sup-turned");
    t_part(&mut rig, 20.0);
    rig.ok("print.orient", json!({"set": [0, 0, 30]}));
    rig.ok("print.support_suggest", json!({"mouse_ears": false}));
    let (m, placed, _) = made(&mut rig);
    assert_eq!(m.len(), 2);
    for (sp, b) in &m {
        let sf_print::support::model::Kind::SharkFin(fin) = &sp.kind else {
            panic!("{sp:?}");
        };
        // each wing is 15 x 10: the fin runs along the 15, which is the body's X, turned 30
        // degrees on the plate
        assert!(
            near(fin.along[0].abs(), 1.0, 1e-9) && near(fin.along[1], 0.0, 1e-9),
            "{fin:?}"
        );
        let d = sf_print::support::build::fin_direction(&placed[0], fin.along);
        let a = 30f64.to_radians();
        assert!(
            near(d[0].abs(), a.cos(), 1e-9) && near(d[1].abs(), a.sin(), 1e-9),
            "{d:?}"
        );
        // 15 less room for the foot and the gap at both ends: 15 - 2 (1.5 + 0.2 + 0.5)
        assert!(near(fin.length, 10.6, 1e-9), "{}", fin.length);
        assert_eq!(b.status, sf_print::support::build::Status::Built);
    }
}

#[test]
fn a_recipe_with_a_damaged_support_is_refused_when_read() {
    let mut rig = Rig::new("sup-bad");
    t_part(&mut rig, 20.0);
    rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "at": [87.5, 100]}),
    );
    let doc = rig.s.document_mut(None).unwrap();
    let mut v = doc.extra.get(store::MEMBER).unwrap().clone();
    v["supports"][0]["gap"] = json!(-1.0);
    doc.extra.insert(store::MEMBER.to_owned(), v);
    let (code, msg) = rig.err("print.support_list", json!({}));
    assert_eq!(code, "bad_print_data", "{msg}");
    assert!(msg.contains("gap"), "{msg}");
}
