#![allow(clippy::unwrap_used, clippy::expect_used)]
//! "Use sculpt shape" (F16): a body that has a sculpt skin is printed as its sculpted shape
//! (the closed outward mesh of `sculpt.mesh`), not as the CAD body. The expected numbers are
//! worked out here: the plate is 60 x 40 x 10, the stroke lifts the top face, and the volume
//! it adds is the area seen from above times the mean lift of each triangle's corners
//! (computed from the points of `sculpt.mesh`, not by the code under test), near the
//! continuum value depth * pi R^2 / 3 of the brush profile.

mod common;

use common::{Rig, f, near};
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_print::threemf;
use sf_sculpt::export::health;
use std::rc::Rc;

fn rig(label: &str) -> Rig {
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
    let dir = common::scratch(label);
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    s.attach_registry(Rc::clone(&r));
    Rig { r, s, dir }
}

/// A plate `w` wide (a parameter), 40 deep and 10 thick, with a sculpt on the body and a bump
/// of depth `depth` on its top face at (30, 20).
fn bumped(label: &str, depth: f64) -> Rig {
    let mut rig = rig(label);
    rig.ok("part.new", json!({"title": "Plate"}));
    rig.ok("param.set", json!({"name": "w", "expression": 60}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": "w", "b": 40, "c": 10}),
    );
    rig.ok(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body"}, "resolution": 24}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "dents"}));
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [30, 20, 10], "radius": 8, "depth": depth}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
    rig
}

fn sculpt_mesh(rig: &mut Rig) -> Value {
    rig.ok("sculpt.mesh", json!({"include_mesh": true}))
}

/// The change of volume a height field on the flat top (z = `top`) makes, worked out from the
/// points and triangles: for every triangle of the top the area seen from above times the mean
/// lift of its corners.
fn top_lift_volume(m: &Value, top: f64) -> f64 {
    let pts: Vec<[f64; 3]> = serde_json::from_value(m["points"].clone()).unwrap();
    let tris: Vec<[usize; 3]> = serde_json::from_value(m["triangle_indices"].clone()).unwrap();
    let mut v = 0.0;
    for t in tris {
        let p = t.map(|i| pts[i]);
        if p.iter().all(|q| q[2] >= top - 3.0) {
            let area = 0.5
                * ((p[1][0] - p[0][0]) * (p[2][1] - p[0][1])
                    - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]));
            v += area * ((p[0][2] + p[1][2] + p[2][2]) / 3.0 - top);
        }
    }
    v
}

fn body<'a>(v: &'a Value, name: &str) -> &'a Value {
    Rig::body(v, name)
}

fn export(rig: &mut Rig, name: &str) -> threemf::ThreeMf {
    rig.ok(
        "print.export",
        json!({"path": name, "writer": "norse_paracad"}),
    );
    threemf::read(&std::fs::read(rig.dir.join(format!("{name}.3mf"))).unwrap()).unwrap()
}

fn placed_volume(t: &threemf::ThreeMf) -> f64 {
    let item = &t.items[0];
    t.placed_mesh(item).unwrap().signed_volume()
}

#[test]
fn a_body_with_a_sculpt_is_printed_as_the_sculpted_shape_by_default() {
    let mut rig = bumped("sc-default", 2.0);
    let m = sculpt_mesh(&mut rig);
    let exact = 24000.0 + top_lift_volume(&m, 10.0);
    // the continuum value of the brush: depth * pi R^2 / 3
    let ideal = 24000.0 + 2.0 * std::f64::consts::PI * 64.0 / 3.0;
    assert!(
        near(exact, ideal, 0.08 * (ideal - 24000.0)),
        "{exact} {ideal}"
    );
    assert!(exact > 24050.0);

    let got = rig.ok("print.get", json!({}));
    let b = body(&got, "Solid1");
    assert_eq!(b["has_sculpt"], json!(true));
    assert_eq!(b["sculpt"], json!("skin"));
    assert_eq!(b["use_sculpt"], json!(true));
    assert_eq!(b["shape"], json!("sculpt"));
    assert_eq!(
        b["triangles"].as_u64().unwrap(),
        m["triangles"].as_u64().unwrap()
    );
    // the bounding box of the placed body is the sculpt's: the bump makes it taller
    let hi = f(&m["bbox"]["max"][2]);
    let lo = f(&m["bbox"]["min"][2]);
    assert!(hi > 10.0 + 1.0 && hi <= 12.0 + 1e-9, "{hi}");
    assert!(near(f(&b["height"]), hi - lo, 1e-3), "{b}");
    // the footprint is the box's (60 x 40) round (100, 100)
    assert!(near(f(&b["footprint"]["min"][0]), 70.0, 1e-3));
    assert!(near(f(&b["footprint"]["max"][1]), 120.0, 1e-3));

    // the print check measures the sculpted mesh
    let c = rig.ok("print.check", json!({}));
    let cb = body(&c, "Solid1");
    assert_eq!(cb["shape"], json!("sculpt"));
    assert!(near(f(&cb["volume_mm3"]), exact, 1e-2), "{cb} {exact}");
    assert_eq!(cb["watertight"], json!(true));
    assert_eq!(cb["triangles"], b["triangles"]);
    // and the list says the same
    let l = rig.ok("print.list", json!({}));
    assert_eq!(body(&l, "Solid1")["shape"], json!("sculpt"));
}

#[test]
fn the_3mf_holds_the_sculpted_volume_and_box_and_off_it_holds_the_cad_body() {
    let mut rig = bumped("sc-3mf", 2.0);
    let m = sculpt_mesh(&mut rig);
    let exact = 24000.0 + top_lift_volume(&m, 10.0);
    let back = export(&mut rig, "on");
    assert_eq!(back.objects.len(), 1);
    let o = &back.objects[0];
    assert_eq!(o.meta("paracad:shape"), Some("sculpt"));
    assert_eq!(o.meta("paracad:sculpt"), Some("skin"));
    assert_eq!(
        o.mesh.triangles.len(),
        m["triangles"].as_u64().unwrap() as usize
    );
    let placed = back.placed_mesh(&back.items[0]).unwrap();
    assert!(near(placed.signed_volume(), exact, 1e-2));
    let h = health(&placed, 1e-9);
    assert!(h.watertight && h.outward && h.consistent_winding, "{h:?}");
    assert_eq!(h.self_intersections, 0);
    // the box round it: 60 x 40 and as tall as the skin
    let (lo, hi) = placed.bounding_box().unwrap();
    let top = f(&m["bbox"]["max"][2]) - f(&m["bbox"]["min"][2]);
    for (k, (a, b)) in [(70.0, 130.0), (80.0, 120.0), (0.0, top)]
        .into_iter()
        .enumerate()
    {
        assert!(
            near(lo[k], a, 1e-6) && near(hi[k], b, 1e-6),
            "{lo:?} {hi:?}"
        );
    }

    // switched off: the plain CAD body (a box: 8 points, 12 triangles, 24000 mm3)
    let r = rig.full("print.set_sculpt", json!({"use_sculpt": false}));
    assert_eq!(body(&r["result"], "Solid1")["shape"], json!("cad"));
    assert_eq!(body(&r["result"], "Solid1")["use_sculpt"], json!(false));
    assert_eq!(body(&r["result"], "Solid1")["has_sculpt"], json!(true));
    let back = export(&mut rig, "off");
    let o = &back.objects[0];
    assert_eq!(o.mesh.points.len(), 8);
    assert_eq!(o.mesh.triangles.len(), 12);
    assert!(o.meta("paracad:shape").is_none());
    assert!(near(placed_volume(&back), 24000.0, 1e-6));
    let c = rig.ok("print.check", json!({}));
    assert!(near(f(&body(&c, "Solid1")["volume_mm3"]), 24000.0, 1e-6));
    assert_eq!(body(&c, "Solid1")["shape"], json!("cad"));
}

#[test]
fn a_body_without_a_sculpt_ignores_the_choice() {
    let mut rig = rig("sc-none");
    rig.boxed(10.0, 20.0, 30.0);
    let got = rig.ok("print.get", json!({}));
    let b = body(&got, "Solid1");
    assert_eq!(b["has_sculpt"], json!(false));
    assert_eq!(b["sculpt"], Value::Null);
    assert_eq!(b["use_sculpt"], json!(true));
    assert_eq!(b["shape"], json!("cad"));
    let r = rig.full("print.set_sculpt", json!({"use_sculpt": true}));
    assert!(
        r["warnings"][0]
            .as_str()
            .unwrap()
            .contains("no sculpt skin"),
        "{r}"
    );
    let back = export(&mut rig, "plain");
    assert!(near(placed_volume(&back), 6000.0, 1e-6));
    // a sculpt on a free box frame is not a body of the part
    rig.ok(
        "sculpt.create",
        json!({"name": "free", "shape": "box", "width": 5, "depth": 5, "height": 5, "resolution": 4}),
    );
    assert_eq!(
        body(&rig.ok("print.get", json!({})), "Solid1")["has_sculpt"],
        json!(false)
    );
}

#[test]
fn the_sculpt_follows_a_change_of_the_boxs_dimension() {
    let mut rig = bumped("sc-follow", 2.0);
    let bump0 = {
        let m = sculpt_mesh(&mut rig);
        top_lift_volume(&m, 10.0)
    };
    let c0 = rig.ok("print.check", json!({}));
    assert!(near(
        f(&body(&c0, "Solid1")["volume_mm3"]),
        24000.0 + bump0,
        1e-2
    ));
    // the width grows by half; the bump rides on the top and grows by the same factor
    rig.ok("param.set", json!({"name": "w", "expression": 90}));
    let c1 = rig.ok("print.check", json!({}));
    let v1 = f(&body(&c1, "Solid1")["volume_mm3"]);
    assert!(near(v1, 36000.0 + 1.5 * bump0, 2e-3), "{v1}");
    let back = export(&mut rig, "wide");
    let placed = back.placed_mesh(&back.items[0]).unwrap();
    assert!(near(placed.signed_volume(), v1, 1e-2));
    let (lo, hi) = placed.bounding_box().unwrap();
    assert!(near(hi[0] - lo[0], 90.0, 1e-6));
}

#[test]
fn the_lowest_point_of_the_sculpted_shape_drops_to_the_plate_when_it_is_turned() {
    let mut rig = bumped("sc-turn", 2.0);
    let m = sculpt_mesh(&mut rig);
    let (zlo, zhi) = (f(&m["bbox"]["min"][2]), f(&m["bbox"]["max"][2]));
    // turned 90 degrees about X: z' = y, y' = -z, so the 40 mm depth stands up and the
    // footprint is as deep as the skin is thick (the bump included, which the CAD body lacks)
    rig.ok("print.orient", json!({"rotate": [90, 0, 0]}));
    let got = rig.ok("print.get", json!({}));
    let b = body(&got, "Solid1");
    assert!(near(f(&b["height"]), 40.0, 1e-6), "{b}");
    let depth = f(&b["footprint"]["max"][1]) - f(&b["footprint"]["min"][1]);
    assert!(near(depth, zhi - zlo, 1e-6), "{depth} {}", zhi - zlo);
    assert!(depth > 11.0, "the bump is in the footprint: {depth}");
    let back = export(&mut rig, "turned");
    let placed = back.placed_mesh(&back.items[0]).unwrap();
    let (lo, hi) = placed.bounding_box().unwrap();
    assert!(near(lo[2], 0.0, 1e-9), "{lo:?}");
    assert!(near(hi[2], 40.0, 1e-9));
    // off: the CAD body, 10 deep
    rig.ok("print.set_sculpt", json!({"use_sculpt": false}));
    let got = rig.ok("print.get", json!({}));
    let b = body(&got, "Solid1");
    let depth = f(&b["footprint"]["max"][1]) - f(&b["footprint"]["min"][1]);
    assert!(near(depth, 10.0, 1e-6), "{depth}");
}

#[test]
fn undo_save_and_reopen_carry_the_choice_and_an_old_recipe_reads_as_on() {
    let mut rig = bumped("sc-undo", 2.0);
    rig.ok("print.set_sculpt", json!({"use_sculpt": false}));
    assert_eq!(
        body(&rig.ok("print.get", json!({})), "Solid1")["shape"],
        json!("cad")
    );
    assert_eq!(rig.s.undo().unwrap(), "print.set_sculpt");
    assert_eq!(
        body(&rig.ok("print.get", json!({})), "Solid1")["shape"],
        json!("sculpt")
    );
    assert_eq!(rig.s.redo().unwrap(), "print.set_sculpt");
    assert_eq!(
        body(&rig.ok("print.get", json!({})), "Solid1")["shape"],
        json!("cad")
    );
    rig.ok("document.save", json!({"path": "off.sforge"}));
    // the member holds the choice
    let member = rig.s.entry(None).unwrap().1.doc.extra["print.json"].clone();
    assert_eq!(member["bodies"][0]["use_sculpt"], json!(false));
    // with it on again, a recipe written before the option existed (no field) reads as on
    rig.ok("print.set_sculpt", json!({"use_sculpt": true}));
    rig.ok("document.save", json!({"path": "on.sforge"}));

    let mut other = self::rig("sc-undo2");
    other.s.project_dir = Some(rig.dir.clone());
    other.ok("document.open", json!({"path": "off.sforge"}));
    assert_eq!(
        body(&other.ok("print.get", json!({})), "Solid1")["shape"],
        json!("cad")
    );
    other.ok("document.open", json!({"path": "on.sforge"}));
    let got = other.ok("print.get", json!({}));
    assert_eq!(body(&got, "Solid1")["shape"], json!("sculpt"));
    let c = other.ok("print.check", json!({}));
    assert!(f(&body(&c, "Solid1")["volume_mm3"]) > 24050.0);

    // a recipe without the field (written before this option) reads as on
    let doc = other.s.document_mut(None).unwrap();
    let mut member = doc.extra["print.json"].clone();
    member["bodies"][0]
        .as_object_mut()
        .unwrap()
        .remove("use_sculpt");
    doc.extra.insert("print.json".to_owned(), member);
    assert_eq!(
        body(&other.ok("print.get", json!({})), "Solid1")["use_sculpt"],
        json!(true)
    );
}

#[test]
fn the_export_is_the_same_every_time() {
    let mut rig = bumped("sc-det", 2.0);
    rig.ok(
        "print.export",
        json!({"path": "a", "writer": "norse_paracad"}),
    );
    rig.ok(
        "print.export",
        json!({"path": "b", "writer": "norse_paracad"}),
    );
    let a = std::fs::read(rig.dir.join("a.3mf")).unwrap();
    let b = std::fs::read(rig.dir.join("b.3mf")).unwrap();
    assert_eq!(a, b);
    // and so is a fresh session building the same part
    let mut other = bumped("sc-det2", 2.0);
    other.ok(
        "print.export",
        json!({"path": "a", "writer": "norse_paracad"}),
    );
    let c = std::fs::read(other.dir.join("a.3mf")).unwrap();
    let ta = threemf::read(&a).unwrap();
    let tc = threemf::read(&c).unwrap();
    assert_eq!(
        ta.objects[0].mesh.points.len(),
        tc.objects[0].mesh.points.len()
    );
    assert!(near(
        ta.placed_mesh(&ta.items[0]).unwrap().signed_volume(),
        tc.placed_mesh(&tc.items[0]).unwrap().signed_volume(),
        1e-9
    ));
}

#[test]
fn colour_regions_chamfer_brims_and_rafts_are_left_out_for_a_sculpted_shape() {
    let mut rig = bumped("sc-regions", 2.0);
    let e = rig.err(
        "print.region_add",
        json!({"mode": "height", "from": 0, "to": 5, "slot": 2}),
    );
    assert_eq!(e.0, "sculpt_no_regions", "{e:?}");
    assert!(e.1.contains("sculpted shape"));
    // with the CAD body it works; turning the sculpt back on leaves the region out, said so
    rig.ok("print.set_sculpt", json!({"use_sculpt": false}));
    rig.ok(
        "print.region_add",
        json!({"mode": "height", "from": 0, "to": 5, "slot": 2}),
    );
    let back = export(&mut rig, "cad-regions");
    assert_eq!(back.objects.len(), 2);
    rig.ok("print.set_sculpt", json!({"use_sculpt": true}));
    let out = rig.full(
        "print.export",
        json!({"path": "sc-regions", "writer": "norse_paracad"}),
    );
    let warn = out["warnings"].to_string();
    assert!(warn.contains("colour regions"), "{warn}");
    let t = threemf::read(&std::fs::read(rig.dir.join("sc-regions.3mf")).unwrap()).unwrap();
    assert_eq!(t.objects.len(), 1);
    let list = rig.ok("print.region_list", json!({}));
    assert!(
        list["regions"][0]["problem"]
            .as_str()
            .unwrap()
            .contains("sculpted shape"),
        "{list}"
    );
    // a raft is not lifted under a sculpted shape: it stands on the plate
    rig.ok("print.raft", json!({"body": "Solid1", "type": "anti_warp"}));
    let got = rig.ok("print.get", json!({}));
    let b = body(&got, "Solid1");
    let m = sculpt_mesh(&mut rig);
    assert!(
        near(
            f(&b["height"]),
            f(&m["bbox"]["max"][2]) - f(&m["bbox"]["min"][2]),
            1e-6
        ),
        "{b}"
    );
}

/// The T of the support tests: a column 10 x 10 x 20 and a shelf 40 x 10 x 4 on it from
/// x = -15, so the shelf's underside is level at z = 20 over x -15..0.
fn t_part(rig: &mut Rig) {
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 20}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 10, "c": 4, "origin": [-15, 0, 20]}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
}

#[test]
fn supports_are_made_against_the_sculpted_shape() {
    let mut rig = rig("sc-support");
    t_part(&mut rig);
    rig.ok(
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body"}, "resolution": 40}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "lump"}));
    // a plateau 1 mm deep (down) under the shelf, round (-7.5, 5): the underside is at 19 there
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "lump", "at_point": [-7.5, 5, 20], "radius": 3, "depth": 1,
               "brush": {"falloff": "constant"}}),
    );
    let m = sculpt_mesh(&mut rig);
    let low = m["bbox"]["min"][2].as_f64().unwrap();
    assert!(near(low, 0.0, 1e-9));
    let add = json!({"type": "thumbtack", "at": [87.5, 100]});
    // the tip stops the gap (0.2) under the sculpted underside
    let a = rig.ok("print.support_add", add.clone());
    let s = &a["supports"][0];
    assert_eq!(s["status"], json!("built"), "{s}");
    assert!(near(f(&s["top"]), 19.0 - 0.2, 1e-6), "{s}");
    // off: under the CAD underside at 20
    rig.ok("print.set_sculpt", json!({"use_sculpt": false}));
    let s = rig.ok("print.support_list", json!({}))["supports"][0].clone();
    assert!(near(f(&s["top"]), 20.0 - 0.2, 1e-6), "{s}");
    // and the export writes the support too
    rig.ok("print.set_sculpt", json!({"use_sculpt": true}));
    let back = export(&mut rig, "sup");
    assert_eq!(back.objects.len(), 2);
    assert!(back.objects.iter().any(|o| o.kind == "model"));
}

// 131 072 triangles through the whole check: about 2.5 minutes in a debug build, so it runs
// only on request (`cargo test -p sf-print --test sculpt -- --ignored`).
#[test]
#[ignore = "slow: a 131 072-triangle skin through the whole check"]
fn a_skin_finer_than_the_support_cap_is_said_plainly_and_gets_no_support() {
    let mut rig = rig("sc-cap");
    rig.boxed(60.0, 60.0, 30.0);
    // a fine skin (96 asked for: 128 cells along the long edges) is over the 100 000 cap
    rig.ok(
        "sculpt.create",
        json!({"name": "fine", "frame": {"kind": "body"}, "resolution": 96}),
    );
    let tris = rig.ok("sculpt.list", json!({}))["sculpts"][0]["triangles"]
        .as_u64()
        .unwrap();
    assert!(tris > 100_000, "{tris}");
    rig.ok("print.place", json!({"at": [100, 100]}));
    let c = rig.full("print.check", json!({}));
    let w = c["warnings"].to_string();
    assert!(
        w.contains(&tris.to_string()) && w.contains("sculpt.remesh"),
        "{w}"
    );
    assert_eq!(c["result"]["bodies"][0]["triangles"], json!(tris));
    // a coarser skin (the layers are carried over) is under the cap: no such warning
    rig.ok("sculpt.remesh", json!({"resolution": 30}));
    let c = rig.full("print.check", json!({}));
    assert!(!c["warnings"].to_string().contains("sculpt.remesh"));
}

#[test]
fn the_preview_draws_the_printed_shape_of_a_body_with_a_sculpt() {
    let mut rig = bumped("sc-preview", 2.0);
    let m = sculpt_mesh(&mut rig);
    let part = |rig: &mut Rig| {
        let p = rig.ok("print.region_preview", json!({}));
        let parts = p["parts"].as_array().unwrap().clone();
        assert_eq!(parts.len(), 1, "{p}");
        parts[0].clone()
    };
    let p = part(&mut rig);
    assert_eq!(p["kind"], json!("sculpt"));
    let face = &p["faces"][0];
    // the points of sculpt.mesh, smooth normals of unit length, all the triangles
    assert_eq!(
        face["positions"].as_array().unwrap().len(),
        3 * m["vertices"].as_u64().unwrap() as usize
    );
    assert_eq!(
        face["indices"].as_array().unwrap().len(),
        3 * m["triangles"].as_u64().unwrap() as usize
    );
    let n: Vec<f64> = face["normals"].as_array().unwrap().iter().map(f).collect();
    for c in n.chunks(3) {
        assert!(near(
            (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt(),
            1.0,
            1e-3
        ));
    }
    // off: the CAD body (8 corners), kind cad
    rig.ok("print.set_sculpt", json!({"use_sculpt": false}));
    let p = part(&mut rig);
    assert_eq!(p["kind"], json!("cad"));
    assert_eq!(p["faces"][0]["positions"].as_array().unwrap().len(), 24);
}
