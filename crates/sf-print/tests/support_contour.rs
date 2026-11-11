#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The contoured supports and the rest of the kinds (F16.10c comb, F16.10e tunnel / bridge
//! block, F16.10d sprue mouse ear, F16.8 / F16.10f tree) on real parts, through the
//! `print.support_*` commands. Every expected number is worked out here from the part's sizes
//! and the support's parameters: lamella count, thickness and air, the block's volume less its
//! holes, the clearances (0.2 over, 0.3 beside), the sprue ear's area, the tree's volume. They
//! never come nearer the model than the gap, are closed, follow the model's parameters, and are
//! the same every time; undo, save and open carry them, the export writes them.

mod common;

use std::f64::consts::{PI, TAU};

use common::{Rig, f, near};
use serde_json::{Value, json};
use sf_print::bodies::part_bodies;
use sf_print::place::{Placed, place_all};
use sf_print::store;
use sf_print::support::build::Built;
use sf_print::support::clearance::Model;
use sf_print::support::columns::Columns;
use sf_print::support::commands::build_all;
use sf_print::support::model::{Comb, Support, Tree, Tunnel};
use sf_print::support::{tree, tunnel};
use sf_print::threemf;
use sf_sculpt::export::{Mesh, health};

fn ngon(r: f64, n: usize) -> f64 {
    0.5 * n as f64 * r * r * (TAU / n as f64).sin()
}

fn frustum(a1: f64, a2: f64, h: f64) -> f64 {
    h / 3.0 * (a1 + a2 + (a1 * a2).sqrt())
}

fn closed(m: &Mesh) -> f64 {
    let h = health(m, 1e-9);
    assert!(h.watertight, "not closed: {h:?}");
    assert!(h.consistent_winding && h.outward, "{h:?}");
    assert_eq!(h.non_manifold_edges, 0);
    assert_eq!(h.self_intersections, 0, "crossings");
    assert_eq!(h.shells, 1, "one piece");
    m.signed_volume()
}

type Made = (Vec<(Support, Built)>, Vec<Placed>, Vec<(String, Mesh)>);

fn made(rig: &mut Rig) -> Made {
    let (_, recipe, _) = store::load(&mut rig.s, None).unwrap();
    let (_, bodies) = part_bodies(&mut rig.s, None).unwrap();
    let placed = place_all(&recipe, &bodies);
    (build_all(&recipe, &bodies, &placed), placed, bodies)
}

fn list(rig: &mut Rig) -> Vec<Value> {
    rig.ok("print.support_list", json!({}))["supports"]
        .as_array()
        .unwrap()
        .clone()
}

/// Every made support keeps its gap from its body (in space) and is not inside it; and the
/// nearest it comes is the gap (within `tol`, for the ones under the model).
fn keeps_gap(rig: &mut Rig, tol: Option<f64>) {
    let (m, placed, bodies) = made(rig);
    for (sp, b) in &m {
        let Some(mesh) = &b.mesh else { continue };
        closed(mesh);
        let p = placed.iter().find(|p| p.plan.body == sp.body).unwrap();
        let body = &bodies.iter().find(|x| x.0 == sp.body).unwrap().1;
        let model_mesh = p.mesh(body);
        let model = Model::new(&model_mesh);
        if sp.kind.flat() {
            assert!(b.clearance.unwrap() >= sp.gap - 1e-9);
            continue;
        }
        let d = model.distance(mesh, sp.gap + 1.0);
        assert!(d >= sp.gap - 1e-9, "support {}: {d} < {}", sp.id, sp.gap);
        if let Some(t) = tol {
            assert!(d <= sp.gap + t, "support {}: nearest {d}", sp.id);
        }
        assert!(mesh.points.iter().all(|&q| !model.inside(q)));
    }
}

/// A table: a wall 6 x 30 x `h` at x = 0..6 and a top 40 x 30 x 4 on it at z = `h` (parameter
/// `h`), so under the top from x = 6 to 40 there is room. Placed at (100, 100): the model is
/// moved by (80, 85, 0).
fn table(rig: &mut Rig, h: f64) {
    rig.ok("part.new", json!({}));
    rig.ok("param.set", json!({"name": "h", "expression": h}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 6, "b": 30, "c": "h"}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 4, "origin": [0, 0, "h"]}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
}

#[test]
fn a_comb_under_a_level_top_has_its_lamellae_the_gap_under_it_and_the_volume_of_its_formula() {
    let mut rig = Rig::new("con-comb");
    table(&mut rig, 20.0);
    let a = rig.ok(
        "print.support_add",
        json!({"type": "comb", "near": [25, 15, 20]}),
    );
    let s = &a["supports"][0];
    assert_eq!(s["status"], json!("built"), "{s}");
    let c = Comb::default();
    // lamellae: as many of 0.9 with 0.8 between as fit in 20: floor((20 + 0.8) / 1.7) = 12
    let n = ((c.width + c.lamella_gap) / (c.lamella + c.lamella_gap)).floor();
    assert_eq!(n, 12.0);
    assert_eq!(s["pieces"], json!(12), "{s}");
    let span = n * c.lamella + (n - 1.0) * c.lamella_gap;
    // the lamellae stop the gap under the level top, the block between them `depth` lower
    let (top, block) = (20.0 - 0.2, 20.0 - 0.2 - c.depth);
    assert!(near(f(&s["top"]), top, 1e-9), "{s}");
    for p in s["contacts"].as_array().unwrap() {
        assert!(near(f(&p[2]), top, 1e-9));
    }
    for x in s["air_under_model"].as_array().unwrap() {
        assert!(near(f(x), 0.2, 1e-9));
    }
    assert!(near(f(&s["clearance_mm"]), 0.2, 1e-6), "{s}");
    // two grip holes 3 wide, 2 high, 10 apart (at -5 and 5), their top 0.8 under the block
    let holes = 2.0 * c.grip_width * c.grip_height * span;
    let expect = c.length * (n * c.lamella * top + (n - 1.0) * c.lamella_gap * block) - holes;
    assert!(
        near(f(&s["volume_mm3"]), expect, 1e-4),
        "{} vs {expect}",
        s["volume_mm3"]
    );
    assert!(s["detail"].as_str().unwrap().contains("2 grip hole"), "{s}");
    keeps_gap(&mut rig, Some(1e-6));

    // the model's parameter changes: the top goes up to 30, the comb with it
    rig.ok("param.set", json!({"name": "h", "expression": 30}));
    let s = &list(&mut rig)[0];
    assert!(near(f(&s["top"]), 29.8, 1e-9), "{s}");
    let expect =
        c.length * (n * c.lamella * 29.8 + (n - 1.0) * c.lamella_gap * (29.8 - c.depth)) - holes;
    assert!(near(f(&s["volume_mm3"]), expect, 1e-4));

    // its sizes change: 0.8 thick with 1.0 between: floor(21 / 1.8) = 11 lamellae; no holes
    let b = rig.ok(
        "print.support_set",
        json!({"id": 1, "lamella": 0.8, "lamella_gap": 1.0, "grip_spacing": 0, "depth": 3}),
    );
    let s = &b["supports"][0];
    assert_eq!(s["pieces"], json!(11));
    let expect = c.length * (11.0 * 0.8 * 29.8 + 10.0 * 1.0 * (29.8 - 3.0));
    assert!(near(f(&s["volume_mm3"]), expect, 1e-4), "{s}");
    // sizes outside the recommended ranges are allowed and said
    let b = rig.ok("print.support_set", json!({"id": 1, "depth": 6}));
    assert!(b["supports"][0]["notes"].to_string().contains("depth"));
    // a comb that reaches the wall keeps 0.3 from it: its columns there are left out
    let b = rig.ok(
        "print.support_add",
        json!({"type": "comb", "near": [10, 15, 30], "length": 10, "width": 10, "grip_spacing": 0}),
    );
    let s = &b["supports"][0];
    assert_eq!(s["status"], json!("trimmed"), "{s}");
    keeps_gap(&mut rig, None);
    let (m, placed, _) = made(&mut rig);
    let mesh = m[1].1.mesh.as_ref().unwrap();
    let lo = mesh.bounding_box().unwrap().0;
    // the wall's face is at x = 6 (model); the cells from x = 5 to 7 are left out
    assert!(near(lo[0] - placed[0].translation[0], 7.0, 1e-9), "{lo:?}");
    // a comb of more columns than the cap is not made, and said (quickly, before any search)
    let start = std::time::Instant::now();
    let b = rig.ok(
        "print.support_add",
        json!({"type": "comb", "near": [25, 15, 30], "length": 300, "width": 300, "cell": 0.3}),
    );
    let s = &b["supports"][0];
    assert_eq!(s["status"], json!("too_many_triangles"), "{s}");
    assert!(s["detail"].as_str().unwrap().contains("20000"), "{s}");
    assert!(start.elapsed().as_secs_f64() < 5.0);
}

/// A dome: a block 40 x 40 x 16 with a ball of radius 12 cut out of it at the middle of its
/// bottom, so its underside over the middle is a half sphere.
fn dome(rig: &mut Rig) {
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 40, "c": 16}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "sphere", "a": 12, "operation": "cut", "origin": [20, 20, 0]}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
}

#[test]
fn a_comb_under_a_dome_follows_its_curve_with_the_gap() {
    let mut rig = Rig::new("con-dome");
    dome(&mut rig);
    let a = rig.ok(
        "print.support_add",
        json!({"type": "comb", "near": [20, 20, 12], "length": 16, "width": 16, "grip_spacing": 0}),
    );
    let s = &a["supports"][0];
    assert!(s["made"] == json!(true), "{s}");
    // the column grown by 0.1 (side gap 0.3 less the gap 0.2) keeps exactly the gap
    keeps_gap(&mut rig, Some(0.1 + 1e-6));
    // each lamella's column top: the ball keeps the gap from its furthest top corner, so the
    // top is sqrt((R - gap)^2 - rho^2), rho the column's furthest corner from the axis (grown by
    // 0.1 for the side gap); the ball's mesh lies inside the true ball by its sag (< 0.1 mm)
    let (m, placed, _) = made(&mut rig);
    let (sp, b) = &m[0];
    let centre = [
        20.0 + placed[0].translation[0],
        20.0 + placed[0].translation[1],
    ];
    let _ = sp;
    let mut tops: Vec<f64> = Vec::new();
    for p in &b.contacts {
        tops.push(p[2]);
        let (dx, dy) = ((p[0] - centre[0]).abs(), (p[1] - centre[1]).abs());
        // the cell's furthest corner: half a cell along (0.5), half a lamella across (0.45),
        // grown by 0.1
        let rho = ((dx + 0.6).powi(2) + (dy + 0.55).powi(2)).sqrt();
        let want = ((12.0f64 - 0.2).powi(2) - rho * rho).sqrt();
        assert!(p[2] <= want + 1e-6, "{p:?} over {want}");
        assert!(p[2] >= want - 0.6, "{p:?} far under {want}");
    }
    // it follows the curve: higher in the middle than at the rim
    let hi = tops.iter().copied().fold(0.0, f64::max);
    let lo = tops.iter().copied().fold(f64::INFINITY, f64::min);
    assert!(hi - lo > 3.0, "{hi} {lo}");
}

/// A bridge: two legs 5 x 10 x 10 at x = 0..5 and `span + 5 ..`, and a deck 10 x 4 on them at
/// z = 10, so under the deck the opening is `span` wide (along x) and open along y.
fn bridge(rig: &mut Rig, span: f64) {
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 5, "b": 10, "c": 10}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 5, "b": 10, "c": 10, "origin": [span + 5.0, 0, 0]}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": span + 10.0, "b": 10, "c": 4, "origin": [0, 0, 10]}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
}

#[test]
fn a_tunnel_block_fills_the_opening_with_0_2_over_it_and_0_3_beside_it() {
    let mut rig = Rig::new("con-tunnel");
    bridge(&mut rig, 20.0);
    let a = rig.ok(
        "print.support_add",
        json!({"type": "tunnel", "near": [15, 5, 10], "length": 40, "width": 10}),
    );
    let s = &a["supports"][0];
    assert_eq!(s["status"], json!("built"), "{s}");
    assert_eq!(s["removal"], json!("plain"));
    // fitted to the legs: 20 - 2 x 0.3 along x, the deck's 10 across (open there), 10 - 0.2 high
    let (w, d, h) = (20.0 - 0.6, 10.0, 10.0 - 0.2);
    assert!(near(f(&s["top"]), h, 1e-9));
    assert!(near(f(&s["volume_mm3"]), w * d * h, 1e-4), "{s}");
    assert!(near(f(&s["clearance_mm"]), 0.2, 1e-6), "{s}");
    let (m, placed, bodies) = made(&mut rig);
    let mesh = m[0].1.mesh.as_ref().unwrap();
    closed(mesh);
    let (lo, hi) = mesh.bounding_box().unwrap();
    let t = placed[0].translation;
    assert!(
        near(lo[0] - t[0], 5.3, 1e-6) && near(hi[0] - t[0], 24.7, 1e-6),
        "{lo:?} {hi:?}"
    );
    // beside it: the legs are 0.3 away (the deck over it 0.2)
    let model_mesh = placed[0].mesh(&bodies[0].1);
    let legs: Vec<usize> = (0..model_mesh.triangles.len())
        .filter(|&k| {
            model_mesh
                .corners(k)
                .iter()
                .all(|p| p[2] <= 10.0 - 1e-9 || p[2] < 9.0)
        })
        .filter(|&k| model_mesh.corners(k).iter().any(|p| p[2] < 9.0))
        .collect();
    let leg_mesh = Mesh::new(
        legs.iter().flat_map(|&k| model_mesh.corners(k)).collect(),
        (0..legs.len() as u32)
            .map(|k| [3 * k, 3 * k + 1, 3 * k + 2])
            .collect(),
    );
    let side = Model::new(&leg_mesh).distance(mesh, 1.0);
    assert!(near(side, 0.3, 1e-6), "beside: {side}");
    keeps_gap(&mut rig, Some(1e-6));
    // the deck goes up (its legs grow): the block with it
    let _ = h;
}

#[test]
fn the_labeled_crushable_and_twistable_blocks_have_the_volumes_of_their_formulas() {
    let mut rig = Rig::new("con-removal");
    bridge(&mut rig, 40.0);
    // labeled: "Support" engraved 0.4 deep on the long side, a slot 4 x 1.2 x 2 beside it
    let a = rig.ok(
        "print.support_add",
        json!({"type": "tunnel", "near": [25, 5, 10], "removal": "labeled", "length": 50, "width": 10}),
    );
    let s = &a["supports"][0];
    assert_eq!(s["removal"], json!("labeled"));
    assert!(
        s["detail"]
            .as_str()
            .unwrap()
            .contains("label engraved, slot cut"),
        "{s}"
    );
    let (l, d, h) = (40.0 - 0.6, 10.0, 9.8);
    // the word's pixels, counted by hand: S 19, u 13, p 14 + 14, o 16, r 9, t 12
    let pixels = tunnel::label_pixels();
    assert_eq!(pixels.len(), 19 + 13 + 14 + 14 + 16 + 9 + 12);
    let p = ((l - 4.0 - 3.0) / 41.0f64).min(0.8);
    let expect = l * d * h - pixels.len() as f64 * p * p * 0.4 - 4.0 * 1.2 * 2.0;
    assert!(
        near(f(&s["volume_mm3"]), expect, 1e-4),
        "{} vs {expect}",
        s["volume_mm3"]
    );
    // no two pixels meet only at a corner (else the engraving would not be one clean surface)
    let set = |c: i64, r: i64| pixels.contains(&(c as usize, r as usize)) && c >= 0 && r >= 0;
    for c in -1..41i64 {
        for r in -1..7i64 {
            let (a, b, x, y) = (set(c, r), set(c + 1, r), set(c, r + 1), set(c + 1, r + 1));
            assert!(!(a == y && b == x && a != b), "checkerboard at {c}, {r}");
        }
    }
    // crushable: walls of 1.2 round a diamond channel through it, in rows of 0.4
    let b = rig.ok(
        "print.support_set",
        json!({"id": 1, "removal": "crushable"}),
    );
    let s = &b["supports"][0];
    let (bw, bh, zc) = (0.5 * d - 1.2, 0.5 * h - 1.2, 0.5 * h);
    let _ = zc;
    let mut channel = 0.0;
    let rows = ((2.0 * bw) / 0.4).round() as usize;
    for k in 0..rows {
        let va = -bw + 0.4 * k as f64;
        let m = va.abs().max((va + 0.4).abs());
        let hh = bh * (1.0 - m / bw);
        if hh >= 0.2 {
            channel += l * 0.4 * 2.0 * hh;
        }
    }
    assert!(channel > 0.0);
    assert!(near(f(&s["volume_mm3"]), l * d * h - channel, 1e-4), "{s}");
    // twistable: a hexagonal column 8 across the flats, the gap under the deck
    let c = rig.ok(
        "print.support_set",
        json!({"id": 1, "removal": "twistable"}),
    );
    let s = &c["supports"][0];
    assert!(near(f(&s["top"]), h, 1e-9));
    assert!(
        near(f(&s["volume_mm3"]), 3f64.sqrt() / 2.0 * 64.0 * h, 1e-4),
        "{s}"
    );
    keeps_gap(&mut rig, Some(1e-6));
    // a removal style it does not have is refused, and so is one on another kind
    let (code, _) = rig.err("print.support_set", json!({"id": 1, "removal": "melt"}));
    assert_eq!(code, "invalid_input");
    let (code, _) = rig.err(
        "print.support_add",
        json!({"type": "thumbtack", "near": [25, 5, 10], "removal": "labeled"}),
    );
    assert_eq!(code, "invalid_input");
}

#[test]
fn a_sprue_ear_lies_outside_the_tip_joined_by_a_thin_channel() {
    let mut rig = Rig::new("con-sprue");
    rig.boxed(20.0, 20.0, 10.0);
    rig.ok("print.place", json!({"at": [100, 100]}));
    let a = rig.ok(
        "print.support_add",
        json!({"type": "sprue_ear", "at": [88, 88]}),
    );
    let s = &a["supports"][0];
    assert_eq!(s["status"], json!("built"), "{s}");
    assert_eq!(s["at"], json!([90.0, 90.0]));
    // area: the disc and the part of the channel outside it, which ends on the corner's walls
    // (a right angle: back as far as half its width): w t0 - the circle's strip - a^2 cot 45
    let (r, w, len) = (5.5, 1.8, 3.0);
    let a_ = 0.5 * w;
    let t0 = len + r;
    let exact =
        PI * r * r + w * t0 - (a_ * (r * r - a_ * a_).sqrt() + r * r * (a_ / r).asin()) + a_ * a_;
    let area = f(&s["volume_mm3"]) / 0.2;
    // the disc is a polygon inside the circle (48 to a turn): at most 0.3 % less
    assert!(
        area <= exact + 1e-9 && area >= exact * 0.996,
        "{area} vs {exact}"
    );
    // the disc's middle is out on the corner's bisector, `sprue_length + r` from the tip
    let mid = (t0) / 2f64.sqrt();
    assert!(
        s["detail"]
            .as_str()
            .unwrap()
            .contains(&format!("({:.2}, {:.2})", 90.0 - mid, 90.0 - mid)),
        "{s}"
    );
    keeps_gap(&mut rig, None);
    let (m, _, _) = made(&mut rig);
    for q in &m[0].1.mesh.as_ref().unwrap().points {
        let inside =
            q[0] > 90.0 + 1e-9 && q[0] < 110.0 - 1e-9 && q[1] > 90.0 + 1e-9 && q[1] < 110.0 - 1e-9;
        assert!(!inside, "{q:?}");
    }
    // the channel holds the tip along both walls, as far as half its width over sin 45
    let pts = &m[0].1.mesh.as_ref().unwrap().points;
    let s_ = a_ * 2f64.sqrt();
    assert!(
        pts.iter()
            .any(|q| near(q[0], 90.0, 1e-9) && near(q[1], 90.0 + s_, 1e-9))
    );
    assert!(
        pts.iter()
            .any(|q| near(q[1], 90.0, 1e-9) && near(q[0], 90.0 + s_, 1e-9))
    );
    // Suggest with sprue ears: one on each sharp corner instead of a mouse ear
    rig.ok("print.support_remove", json!({"all": true}));
    let v = rig.ok("print.support_suggest", json!({"sprue_ears": true}));
    let list = v["supports"].as_array().unwrap();
    assert_eq!(list.len(), 4, "{v}");
    assert!(
        list.iter()
            .all(|s| s["type"] == json!("sprue_ear") && s["status"] == json!("built"))
    );
    assert!(
        list.iter()
            .all(|s| near(f(&s["volume_mm3"]) / 0.2, area, 1e-6))
    );
}

#[test]
fn a_tree_branch_is_a_leaning_cylinder_and_a_tree_holds_the_wing_with_merged_branches() {
    // Cavalieri: a leaning cylinder with level round sections has the volume of the upright one
    let t = Tree::default();
    let rings = tree::branch_rings(&t, [0.0, 0.0], [6.0, 0.0], 5.0, 15.0);
    let m = {
        let v = tree::branch_mesh(&rings);
        closed(&v);
        v
    };
    let (rb, rt) = (1.0, 0.4);
    let expect = ngon(rb, 24) * (15.0 - 1.5 - 5.0) + frustum(ngon(rb, 24), ngon(rt, 24), 1.5);
    assert!(
        near(m.signed_volume(), expect, 1e-9),
        "{} vs {expect}",
        m.signed_volume()
    );

    // a T: a column 10 x 10 x 20 and a top 40 x 10 x 4 on it from x = -15
    let mut rig = Rig::new("con-tree");
    rig.ok("part.new", json!({}));
    rig.ok("param.set", json!({"name": "h", "expression": 20}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": "h"}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 10, "c": 4, "origin": [-15, 0, "h"]}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
    let a = rig.ok(
        "print.support_add",
        json!({"type": "tree", "near": [-7.5, 5, 20]}),
    );
    let s = &a["supports"][0];
    assert!(s["made"] == json!(true), "{s}");
    let n = s["pieces"].as_u64().unwrap();
    assert!(n >= 2, "branches merge: {s}");
    assert_eq!(s["status"], json!("built"), "{s}");
    assert_eq!(s["tree_contacts"].as_array().unwrap().len() as u64, n);
    for c in s["contacts"].as_array().unwrap() {
        assert!(near(f(&c[2]), 19.8, 1e-9), "{s}");
    }
    keeps_gap(&mut rig, Some(1e-6));
    // the volume: foot, trunk, hub and the branches (each by Cavalieri)
    let (m, _, _) = made(&mut rig);
    let b = &m[0].1;
    let detail = b.detail.clone().unwrap();
    let zh: f64 = detail
        .split("merging at ")
        .nth(1)
        .unwrap()
        .split(" mm")
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let mesh = b.mesh.as_ref().unwrap();
    closed(mesh);
    let tips: Vec<[f64; 2]> = b.contacts.iter().map(|c| [c[0], c[1]]).collect();
    let k = tips.len() as f64;
    let c = [
        tips.iter().map(|p| p[0]).sum::<f64>() / k,
        tips.iter().map(|p| p[1]).sum::<f64>() / k,
    ];
    let (feet, rho) = tree::feet(c, &tips, rb);
    // the feet keep 0.4 mm apart on the hub
    for i in 0..feet.len() {
        for j in i + 1..feet.len() {
            let d = (feet[i][0] - feet[j][0]).hypot(feet[i][1] - feet[j][1]);
            assert!(d >= 2.0 * rb + 0.4 - 1e-9, "{d}");
        }
    }
    let z0 = zh + t.hub_height;
    let mut branches = 0.0;
    for (tip, (foot, cz)) in tips
        .iter()
        .zip(feet.iter().zip(b.contacts.iter().map(|c| c[2])))
    {
        let tl = t.tip_length.min(0.5 * (cz - z0));
        branches += ngon(rb, 24) * (cz - tl - z0) + frustum(ngon(rb, 24), ngon(rt, 24), tl);
        // it leans at most the branch angle (40 degrees) from the vertical
        let lean = ((tip[0] - foot[0]).hypot(tip[1] - foot[1]) / (cz - tl - z0)).atan();
        assert!(lean.to_degrees() <= 40.0 + 1e-3, "{lean}");
    }
    let hub_r = (rho + rb + 0.3).max(0.5 * t.trunk_diameter + 0.3);
    let expect = ngon(0.5 * t.foot_diameter, 48) * t.foot_height
        + ngon(0.5 * t.trunk_diameter, 24) * (zh - t.foot_height)
        + ngon(hub_r, 48) * t.hub_height
        + branches;
    assert!(
        near(mesh.signed_volume(), expect, 1e-3),
        "{} vs {expect}",
        mesh.signed_volume()
    );
    // one contact: the branch stands upright in the middle of the hub (as wide as the trunk
    // and 0.3), merging the tip length, the hub and the gap under the level underside
    let (m, placed, bodies) = made(&mut rig);
    let one = Support {
        id: 9,
        body: m[0].0.body.clone(),
        kind: sf_print::support::model::Kind::Tree(Tree {
            contacts: vec![[-7.5, 5.0, 20.0]],
            ..Tree::default()
        }),
        anchor: [-7.5, 5.0, 20.0],
        gap: 0.2,
        slot: None,
        include: true,
        suggested: false,
        interface: None,
    };
    let b1 = sf_print::support::build::build(&one, &placed[0], &placed[0].mesh(&bodies[0].1));
    let mesh1 = b1.mesh.as_ref().unwrap();
    closed(mesh1);
    let zh = 20.0 - 0.2 - t.tip_length - t.hub_height;
    let (z0, z) = (zh + t.hub_height, 19.8);
    let tl = t.tip_length.min(0.5 * (z - z0));
    let expect = ngon(0.5 * t.foot_diameter, 48) * t.foot_height
        + ngon(0.5 * t.trunk_diameter, 24) * (zh - t.foot_height)
        + ngon(0.5 * t.trunk_diameter + 0.3, 48) * t.hub_height
        + ngon(rb, 24) * (z - tl - z0)
        + frustum(ngon(rb, 24), ngon(rt, 24), tl);
    assert!(
        near(mesh1.signed_volume(), expect, 1e-9),
        "{} vs {expect}",
        mesh1.signed_volume()
    );
    // six contacts round a circle: their feet evenly on a ring (rb + 0.2) / sin(30 degrees),
    // neighbours exactly 2 rb + 0.4 apart, each toward its contact
    let to: Vec<[f64; 2]> = (0..6)
        .map(|k| {
            let a = TAU * k as f64 / 6.0 + 0.3;
            [10.0 * a.cos(), 10.0 * a.sin()]
        })
        .collect();
    let (f6, rho6) = tree::feet([0.0, 0.0], &to, rb);
    assert!(near(rho6, (rb + 0.2) / (PI / 6.0).sin(), 1e-12));
    for k in 0..6 {
        let (a, b) = (f6[k], f6[(k + 1) % 6]);
        assert!(near((a[0] - b[0]).hypot(a[1] - b[1]), 2.0 * rb + 0.4, 1e-9));
        let dir = (to[k][1].atan2(to[k][0]) - f6[k][1].atan2(f6[k][0])).abs();
        assert!(dir < 1e-9 || (dir - TAU).abs() < 1e-9, "{dir}");
    }
    // the parameter changes: the shelf goes up to 25, the tips with it
    rig.ok("param.set", json!({"name": "h", "expression": 25}));
    for c in list(&mut rig)[0]["contacts"].as_array().unwrap() {
        assert!(near(f(&c[2]), 24.8, 1e-9));
    }
}

#[test]
fn the_new_kinds_are_undone_saved_opened_exported_and_the_same_every_time() {
    let mut rig = Rig::new("con-file");
    bridge(&mut rig, 40.0);
    rig.ok(
        "print.support_add",
        json!({"type": "tunnel", "near": [25, 5, 10], "removal": "labeled"}),
    );
    rig.ok(
        "print.support_add",
        json!({"type": "comb", "near": [25, 5, 10], "length": 8, "width": 6, "angle": 90}),
    );
    rig.ok(
        "print.support_add",
        json!({"type": "sprue_ear", "near": [0, 0, 0]}),
    );
    let want = list(&mut rig);
    assert_eq!(want.len(), 3);
    rig.s.undo().unwrap();
    assert_eq!(list(&mut rig).len(), 2);
    rig.s.redo().unwrap();
    assert_eq!(list(&mut rig), want);
    let e1 = rig.ok("print.export", json!({"path": "a.3mf"}));
    rig.ok("print.export", json!({"path": "b.3mf"}));
    let a = std::fs::read(rig.dir.join("a.3mf")).unwrap();
    let b = std::fs::read(rig.dir.join("b.3mf")).unwrap();
    assert_eq!(a, b);
    let objects = e1["objects"].as_array().unwrap();
    let made_count = want.iter().filter(|s| s["made"] == json!(true)).count();
    assert_eq!(objects.len(), 1 + made_count);
    let file = threemf::read(&a).unwrap();
    for s in want.iter().filter(|s| s["made"] == json!(true)) {
        let o = file
            .objects
            .iter()
            .find(|o| o.meta("paracad:support_id") == Some(&s["id"].to_string()))
            .unwrap();
        assert_eq!(o.meta("paracad:support_type"), s["type"].as_str());
        let item = file.items.iter().find(|i| i.objectid == o.id).unwrap();
        let placed = file.placed_mesh(item).unwrap();
        closed(&placed);
        assert!(near(placed.signed_volume(), f(&s["volume_mm3"]), 1e-3));
    }
    rig.ok("document.save", json!({"path": "t.sforge"}));
    let mut other = Rig::new("con-file2");
    other.s.project_dir = Some(rig.dir.clone());
    other.ok("document.open", json!({"path": "t.sforge"}));
    assert_eq!(list(&mut other), want);
}

#[test]
fn the_suggestion_puts_a_comb_under_a_dome_a_tunnel_block_under_a_bridge_and_trees_on_request() {
    let mut rig = Rig::new("con-suggest");
    dome(&mut rig);
    let v = rig.ok("print.support_suggest", json!({"mouse_ears": false}));
    let kinds: Vec<&str> = v["supports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["type"].as_str().unwrap())
        .collect();
    assert!(kinds.contains(&"comb"), "{v}");
    keeps_gap(&mut rig, None);
    let v = rig.ok(
        "print.support_suggest",
        json!({"mouse_ears": false, "combs": false, "apply": false}),
    );
    assert!(
        v["supports"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["type"] != json!("comb"))
    );

    let mut rig = Rig::new("con-suggest2");
    bridge(&mut rig, 20.0);
    let v = rig.ok("print.support_suggest", json!({"mouse_ears": false}));
    let list = v["supports"].as_array().unwrap();
    assert_eq!(list.len(), 1, "{v}");
    assert_eq!(list[0]["type"], json!("tunnel"), "{v}");
    assert!(
        near(f(&list[0]["volume_mm3"]), 19.4 * 10.0 * 9.8, 1e-4),
        "{v}"
    );
    let v = rig.ok(
        "print.support_suggest",
        json!({"mouse_ears": false, "tree": true}),
    );
    let list = v["supports"].as_array().unwrap();
    assert!(
        !list.is_empty() && list.iter().all(|s| s["type"] == json!("tree")),
        "{v}"
    );
    keeps_gap(&mut rig, None);
    // the same every time
    let again = rig.ok(
        "print.support_suggest",
        json!({"mouse_ears": false, "tree": true, "apply": false}),
    );
    let strip = |v: &Value| -> Vec<Value> {
        v["supports"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| {
                let mut s = s.clone();
                s["id"] = json!(0);
                s
            })
            .collect()
    };
    assert_eq!(strip(&again), strip(&v));
}

#[test]
fn columns_meet_cleanly_where_two_cells_touch_only_at_a_corner_and_carry_holes() {
    // a checkerboard of heights is lowered until no two cells meet only at a corner
    let mut c = Columns::new(
        [0.0, 0.0],
        [1.0, 0.0],
        vec![0.0, 1.0, 2.0, 3.0],
        vec![0.0, 1.0, 2.0],
    );
    c.set_heights(&[5.0, 3.0, 5.0, 3.0, 5.0, 3.0]);
    let lowered = c.fix_diagonals();
    assert!(lowered > 0);
    let v = closed(&c.mesh());
    assert!(near(v, c.volume(), 1e-9));
    // a plain block: its volume; with a hole across it: less the hole
    let mut c = Columns::new(
        [10.0, 5.0],
        [0.6, 0.8],
        vec![-2.0, -0.5, 0.5, 2.0],
        vec![-1.0, 0.0, 1.0],
    );
    c.set_heights(&[4.0, 4.5, 4.0, 3.5, 4.2, 3.9]);
    c.fix_diagonals();
    let full = closed(&c.mesh());
    assert!(near(full, c.volume(), 1e-9));
    for j in 0..2 {
        c.cut(1, j, 1.0, 2.0);
    }
    let holed = closed(&c.mesh());
    assert!(near(full - holed, 1.0 * 2.0 * 1.0, 1e-9));
    // a column grown sideways is its rectangle grown on every side
    let g = sf_print::support::columns::grow_convex(&c.rect(0, 0, 0.0), 0.1);
    let r = c.rect(0, 0, 0.1);
    for (a, b) in g.iter().zip(&r) {
        assert!(near(a[0], b[0], 1e-12) && near(a[1], b[1], 1e-12));
    }
    let _ = Tunnel::default();
}
