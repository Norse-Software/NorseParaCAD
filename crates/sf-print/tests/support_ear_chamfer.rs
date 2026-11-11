#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Mouse ears with a chamfer (the "Mouse ear + chamfer" option): the model's two
//! bottom edges at the ear's corner are chamfered 0.5 mm x 45 degrees and the ear fills the
//! chamfer up to its height as well as lying round the corner, so it meets the chamfer and breaks
//! off inside the model's outline. Every number is worked out here. At height z the chamfer has
//! cut `c - z` into a wall, so the ear's strip along a wall is `w = c - z` wide; for a corner of
//! 90 degrees the two strips of radius `r` overlap in a `w x w` square, so the ear's area at z is
//! `fan + 2 r w - w^2` (the fan being the disc the model leaves free, `n` triangles of
//! `r^2 sin(step) / 2`) and its volume is the integral over z from 0 to the height `h`:
//! `h fan + r (c^2 - (c-h)^2) - (c^3 - (c-h)^3) / 3`.

mod common;

use std::f64::consts::TAU;

use common::{Rig, f, near};
use serde_json::{Value, json};
use sf_print::threemf;
use sf_sculpt::export::{Mesh, health};

const C: f64 = 0.5;
const H: f64 = 0.24;
const R: f64 = 6.0;

/// The disc the model leaves free round a corner of 90 degrees: 270 degrees in 36 steps.
fn fan() -> f64 {
    36.0 * 0.5 * R * R * (TAU / 48.0).sin()
}

/// The volume of the ear with chamfer at a corner of 90 degrees.
fn chamfered_ear() -> f64 {
    H * fan() + R * (C * C - (C - H) * (C - H)) - (C.powi(3) - (C - H).powi(3)) / 3.0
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

fn placed(m: &threemf::ThreeMf, name: &str) -> Mesh {
    let o = m
        .objects
        .iter()
        .find(|o| o.name == name)
        .unwrap_or_else(|| panic!("no {name}"));
    let item = m.items.iter().find(|i| i.objectid == o.id).unwrap();
    m.placed_mesh(item).unwrap()
}

fn list(rig: &mut Rig) -> Vec<Value> {
    rig.ok("print.support_list", json!({}))["supports"]
        .as_array()
        .unwrap()
        .clone()
}

/// A box 20 x 30 x 10 with its footprint at x 90..110, y 85..115.
fn boxed(rig: &mut Rig) {
    rig.boxed(20.0, 30.0, 10.0);
    rig.ok("print.place", json!({"at": [100, 100]}));
}

/// Whether a point is strictly inside the box 90..110 x 85..115 with every bottom edge
/// chamfered by `C`, or only the edges listed (by the walls: 0 x = 90, 1 x = 110, 2 y = 85,
/// 3 y = 115).
fn inside_chamfered(q: &[f64; 3], walls: [bool; 4], eps: f64) -> bool {
    let (x, y, z) = (q[0], q[1], q[2]);
    if z <= eps {
        return false;
    }
    let cut = C - z;
    let insets = [x - 90.0, 110.0 - x, y - 85.0, 115.0 - y];
    // strictly inside: past each wall, and past the chamfer's plane where that wall is chamfered
    (0..4).all(|k| insets[k] > if walls[k] { cut.max(0.0) } else { 0.0 } + eps)
}

#[test]
fn an_ear_with_chamfer_fills_the_chamfer_of_the_two_edges_of_its_corner() {
    let mut rig = Rig::new("ear-chamfer");
    boxed(&mut rig);
    let a = rig.ok(
        "print.support_add",
        json!({"type": "mouse_ear", "at": [90, 85], "chamfer": true}),
    );
    let s = &a["supports"][0];
    assert_eq!(s["status"], json!("built"), "{s}");
    assert_eq!(s["chamfer"], json!(true));
    assert!(near(f(&s["top"]), H, 1e-12));
    assert!(
        near(f(&s["volume_mm3"]), chamfered_ear(), 2e-4),
        "{} vs {}",
        s["volume_mm3"],
        chamfered_ear()
    );
    // the same ear without the chamfer is the fan prism
    let plain = rig.ok("print.support_set", json!({"id": 1, "chamfer": false}));
    assert!(near(
        f(&plain["supports"][0]["volume_mm3"]),
        H * fan(),
        2e-4
    ));
    rig.ok("print.support_set", json!({"id": 1, "chamfer": true}));
    // in the file: the body has lost the chamfer of its two edges at that corner (the wedge of
    // each edge is c^2 / 2 per mm, the two overlap in c^3 / 3), the ear is closed and top at h
    let m = export(&mut rig, "one");
    let body = placed(&m, "Solid1");
    closed(&body);
    let lost = C * C / 2.0 * (20.0 + 30.0) - C.powi(3) / 3.0;
    assert!(
        near(body.signed_volume(), 6000.0 - lost, 1e-6),
        "{} vs {}",
        body.signed_volume(),
        6000.0 - lost
    );
    let ear = placed(&m, "Solid1 mouse ear 1");
    closed(&ear);
    assert!(near(ear.signed_volume(), chamfered_ear(), 2e-4));
    let (lo, hi) = ear.bounding_box().unwrap();
    assert!(
        near(lo[2], 0.0, 1e-12) && near(hi[2], H, 1e-12),
        "{lo:?} {hi:?}"
    );
    // the model is never entered: no point of the ear is inside the chamfered body, and the
    // ear touches the chamfer (points on its plane)
    let walls = [true, false, true, false];
    let mut touching = 0;
    for q in &ear.points {
        assert!(
            !inside_chamfered(q, walls, 1e-6),
            "{q:?} is inside the model"
        );
        let (dx, dy) = (q[0] - 90.0, q[1] - 85.0);
        if dx > 1e-9 && dy > 1e-9 && near(dx.min(dy), C - q[2], 1e-9) {
            touching += 1;
        }
    }
    assert!(touching >= 4, "{touching} points on the chamfer");
    // it breaks off inside the outline: the ear's top meets the model C - h = 0.26 inside
    let inner: Vec<f64> = ear
        .points
        .iter()
        .filter(|q| near(q[2], H, 1e-9) && q[0] > 90.0 + 1e-9 && q[1] > 85.0 + 1e-9)
        .map(|q| (q[0] - 90.0).min(q[1] - 85.0))
        .collect();
    assert!(inner.iter().any(|d| near(*d, C - H, 1e-9)), "{inner:?}");
    // the same bytes every time, undo / save / open carry the flag
    let b1 = std::fs::read(rig.dir.join("one.3mf")).unwrap();
    rig.ok("print.export", json!({"path": "one2", "overwrite": true}));
    assert_eq!(b1, std::fs::read(rig.dir.join("one2.3mf")).unwrap());
    let want = list(&mut rig);
    rig.s.undo().unwrap();
    assert_eq!(list(&mut rig)[0]["chamfer"], json!(false));
    rig.s.redo().unwrap();
    assert_eq!(list(&mut rig), want);
    rig.ok("document.save", json!({"path": "e.sforge"}));
    let mut other = Rig::new("ear-chamfer2");
    other.s.project_dir = Some(rig.dir.clone());
    other.ok("document.open", json!({"path": "e.sforge"}));
    assert_eq!(list(&mut other), want);
}

#[test]
fn suggest_with_chamfer_chamfers_all_four_corners_and_a_plain_ear_leaves_the_body_whole() {
    let mut rig = Rig::new("ear-chamfer-all");
    boxed(&mut rig);
    let v = rig.ok("print.support_suggest", json!({"chamfer": true}));
    assert_eq!(v["count"], json!(4), "{v}");
    assert_eq!(v["options"]["chamfer"], json!(true));
    for s in v["supports"].as_array().unwrap() {
        assert_eq!(s["type"], json!("mouse_ear"));
        assert_eq!(s["chamfer"], json!(true));
        assert!(near(f(&s["volume_mm3"]), chamfered_ear(), 2e-4), "{s}");
    }
    let m = export(&mut rig, "all");
    // every bottom edge is chamfered: (a + b) c^2 less 4 c^3 / 3 (the existing chamfer test)
    let lost = (20.0 + 30.0) * C * C - 4.0 * C.powi(3) / 3.0;
    let body = placed(&m, "Solid1");
    closed(&body);
    assert!(near(body.signed_volume(), 6000.0 - lost, 1e-6));
    for k in 1..=4 {
        let ear = placed(&m, &format!("Solid1 mouse ear {k}"));
        closed(&ear);
        for q in &ear.points {
            assert!(!inside_chamfered(q, [true; 4], 1e-6), "{k}: {q:?}");
        }
    }
    // without the option the ears are plain and the body is whole
    let v = rig.ok("print.support_suggest", json!({}));
    assert!(
        v["supports"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["chamfer"] == json!(false))
    );
    let m = export(&mut rig, "plain");
    assert!(near(placed(&m, "Solid1").signed_volume(), 6000.0, 1e-9));
}

#[test]
fn a_corner_that_cannot_take_the_chamfer_is_refused_and_suggest_makes_a_plain_ear() {
    // a block 20 x 30 on a plate 0.3 thick: above 0.3 the walls stand 2 mm further out, so the
    // chamfer would cut air (and the ear's strip would not meet the model)
    let mut rig = Rig::new("ear-chamfer-step");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 20, "b": 30, "c": 0.3}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 24, "b": 34, "c": 10, "origin": [-2, -2, 0.3]}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
    // the ear is kept but not made, and says why
    let a = rig.ok(
        "print.support_add",
        json!({"type": "mouse_ear", "at": [90, 85], "chamfer": true}),
    );
    let s = &a["supports"][0];
    assert_eq!(s["status"], json!("blocked"), "{s}");
    assert!(s["detail"].as_str().unwrap().contains("upright walls"));
    rig.ok("print.support_remove", json!({"all": true}));
    // and without the chamfer it is made
    let a = rig.ok(
        "print.support_add",
        json!({"type": "mouse_ear", "at": [90, 85]}),
    );
    assert_eq!(a["supports"][0]["status"], json!("built"));
    let v = rig.ok("print.support_suggest", json!({"chamfer": true}));
    assert!(v["count"].as_u64().unwrap() >= 1, "{v}");
    for s in v["supports"].as_array().unwrap() {
        assert_eq!(s["chamfer"], json!(false), "{s}");
    }
    assert!(v["notes"].to_string().contains("has no chamfer"), "{v}");
}

#[test]
fn the_chamfer_has_rules_a_low_enough_ear_no_gap_and_a_body_that_takes_it() {
    let mut rig = Rig::new("ear-chamfer-rules");
    boxed(&mut rig);
    // the ear must be lower than the chamfer less 0.1
    let (code, _) = rig.err(
        "print.support_add",
        json!({"type": "mouse_ear", "at": [90, 85], "chamfer": true, "height": 0.45}),
    );
    assert_eq!(code, "invalid_input");
    rig.ok(
        "print.support_add",
        json!({"type": "mouse_ear", "at": [90, 85], "chamfer": true, "height": 0.4}),
    );
    // it meets the chamfer: a gap is refused
    let (code, _) = rig.err("print.support_set", json!({"id": 1, "gap": 0.1}));
    assert_eq!(code, "invalid_input");
    // `chamfer` is for a mouse ear
    let (code, _) = rig.err(
        "print.support_add",
        json!({"type": "shark_fin", "at": [100, 100], "chamfer": true}),
    );
    assert_eq!(code, "invalid_input");
    // a body with a chamfer with brim has its own chamfer on every edge: no ear chamfer on it
    rig.ok("print.support_remove", json!({"all": true}));
    rig.ok(
        "print.chamfer_brim",
        json!({"body": "Solid1", "enabled": true}),
    );
    let (code, _) = rig.err(
        "print.support_add",
        json!({"type": "mouse_ear", "at": [90, 85], "chamfer": true}),
    );
    assert_eq!(code, "invalid_input");
    // an ear that had the flag before the chamfer with brim came is made plain
    rig.ok(
        "print.chamfer_brim",
        json!({"body": "Solid1", "enabled": false}),
    );
    rig.ok(
        "print.support_add",
        json!({"type": "mouse_ear", "at": [90, 85], "chamfer": true}),
    );
    rig.ok(
        "print.chamfer_brim",
        json!({"body": "Solid1", "enabled": true}),
    );
    let s = list(&mut rig)[0].clone();
    assert!(near(f(&s["volume_mm3"]), H * fan(), 2e-4), "{s}");
    // an old ear is written as before, without the flag
    let kind: sf_print::support::model::Kind =
        serde_json::from_value(json!({"type": "mouse_ear", "diameter": 12.0, "height": 0.24}))
            .unwrap();
    assert_eq!(
        serde_json::to_value(&kind).unwrap(),
        json!({"type": "mouse_ear", "diameter": 12.0, "height": 0.24})
    );
}

/// The ear with chamfer at a corner of `alpha` degrees: the disc the model leaves free (360 -
/// alpha degrees in steps of 7.5, rounded up) and, inside the wedge, the pentagon
/// O, P_b, P_b', A, P_a', P_a of the strips at depth w = c - z, integrated over the ear's
/// height (the area is quadratic in w, so Simpson's rule is exact).
fn ear_at_angle(alpha_deg: f64, segs: f64) -> f64 {
    let a = alpha_deg.to_radians();
    let span = TAU - a;
    let fan = segs * 0.5 * R * R * (span / segs).sin();
    // wall 1 along +x, the other wall at angle alpha; the wedge between them
    let strips = |w: f64| -> f64 {
        let p_b = [R, 0.0];
        let p_b2 = [R, w];
        let apex = [w / (0.5 * a).tan(), w];
        let u2 = [a.cos(), a.sin()];
        let p_a = [R * u2[0], R * u2[1]];
        let p_a2 = [p_a[0] + w * a.sin(), p_a[1] - w * a.cos()];
        let poly = [[0.0, 0.0], p_b, p_b2, apex, p_a2, p_a];
        let mut s = 0.0;
        for i in 0..poly.len() {
            let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
            s += p[0] * q[1] - q[0] * p[1];
        }
        0.5 * s.abs()
    };
    let area = |w: f64| fan + strips(w);
    H / 6.0 * (area(C) + 4.0 * area(C - 0.5 * H) + area(C - H))
}

#[test]
fn an_ear_with_chamfer_at_a_corner_of_sixty_degrees_has_the_volume_of_its_strips() {
    let mut rig = Rig::new("ear-chamfer-60");
    rig.ok("part.new", json!({}));
    let sk = rig.ok("sketch.new", json!({"plane": "XY", "name": "Triangle"}));
    let s = sk["sketch"].as_i64().unwrap();
    let h = 20.0 * 3f64.sqrt();
    rig.ok(
        "sketch.add_polyline",
        json!({"sketch": s, "points": [[0, 0], [40, 0], [20, h]], "closed": true}),
    );
    rig.ok(
        "feature.add_extrude",
        json!({"sketch_id": s, "regions": [0], "distance": 10}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
    let v = rig.ok("print.support_suggest", json!({"chamfer": true}));
    assert_eq!(v["count"], json!(3), "{v}");
    // 300 degrees in 40 steps of 7.5 degrees; a corner whose angle the mesh rounds to just over
    // that gets 41 steps (the number of steps is the angle over 7.5 rounded up)
    let (want40, want41) = (ear_at_angle(60.0, 40.0), ear_at_angle(60.0, 41.0));
    for s in v["supports"].as_array().unwrap() {
        assert_eq!(s["chamfer"], json!(true));
        let got = f(&s["volume_mm3"]);
        assert!(
            near(got, want40, 2e-4) || near(got, want41, 2e-4),
            "{got} vs {want40} or {want41}"
        );
    }
    let m = export(&mut rig, "tri");
    let body = placed(&m, "Solid1");
    closed(&body);
    // the three corners lose their two edges' wedges: less than the prism
    assert!(body.signed_volume() < 0.5 * 40.0 * h * 10.0 - 0.5);
    for k in 1..=3 {
        closed(&placed(&m, &format!("Solid1 mouse ear {k}")));
    }
}

#[test]
fn a_body_printed_as_its_sculpted_shape_takes_no_ear_chamfer() {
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
    let dir = common::scratch("ear-chamfer-sculpt");
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    s.attach_registry(Rc::clone(&r));
    let mut rig = Rig { r, s, dir };
    rig.boxed(60.0, 40.0, 10.0);
    rig.ok(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body"}, "resolution": 24}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
    // the sculpted shape is printed by default: the chamfer is cut on the CAD solid, so no
    let (code, msg) = rig.err(
        "print.support_add",
        json!({"type": "mouse_ear", "at": [70, 80], "chamfer": true}),
    );
    assert_eq!(code, "invalid_input");
    assert!(msg.contains("sculpted shape"), "{msg}");
    // the suggestion makes plain ears and says why
    let v = rig.full("print.support_suggest", json!({"chamfer": true}));
    assert!(v["warnings"].to_string().contains("no chamfer"), "{v}");
    for s in v["result"]["supports"].as_array().unwrap() {
        if s["type"] == json!("mouse_ear") {
            assert_eq!(s["chamfer"], json!(false), "{s}");
        }
    }
    // with the CAD body printed instead the chamfer is allowed
    rig.ok(
        "print.set_sculpt",
        json!({"body": "Solid1", "use_sculpt": false}),
    );
    rig.ok(
        "print.support_add",
        json!({"type": "mouse_ear", "at": [70, 80], "chamfer": true}),
    );
}
