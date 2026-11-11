#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The bottom switches (F16.10i, F16.10j) on real parts, through `print.chamfer_brim` and
//! `print.raft`. Every expected number is worked out here from the part's sizes and the
//! option's numbers, and read back from the exported 3MF's triangles:
//!
//! * a box a x b x c with a chamfer d on its bottom edges loses `(a + b) d^2 - 4 d^3 / 3` (at
//!   height z the bottom is the box shrunk by `d - z` on every side); the brim h high and w wide
//!   is `h (a b + 2 w (a + b) + pi w^2)` less the box within it, `int_{d-h}^{d} (a - 2u)(b - 2u) du`,
//!   and its top meets the box `d - h` inside the wall;
//! * the anti-warp raft is the footprint grown by m (`a b + 2 m (a + b) + pi m^2`) times its
//!   thickness, less the cut-out (a circle R and four arms w wide to `reach - rim` along the
//!   diagonals: `pi R^2 + 4 (w L - (w/2) sqrt(R^2 - w^2/4) - R^2 asin(w / 2R))`) times its depth,
//!   plus four struts `pi r^2 g` whose middles are r from both walls at each corner;
//! * the velcro raft is the grown footprint times its thickness plus the ribs inside the
//!   footprint (`floor` of how many fit) times their width, length and height;
//! * the body is lifted by the raft and its gap; the zero-gap interface on the raft is the
//!   footprint times its thickness, in its own slot.

mod common;

use std::f64::consts::PI;

use common::{Rig, f, near};
use serde_json::{Value, json};
use sf_print::threemf::{self, ThreeMf};
use sf_sculpt::export::{Mesh, health};

fn export(rig: &mut Rig, name: &str) -> ThreeMf {
    rig.ok("print.export", json!({"path": name, "overwrite": true}));
    threemf::read(&std::fs::read(rig.dir.join(format!("{name}.3mf"))).unwrap()).unwrap()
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

/// The object as the file places it on the plate.
fn placed(m: &ThreeMf, name: &str) -> Mesh {
    let o = by_name(m, name);
    let item = m.items.iter().find(|i| i.objectid == o.id).unwrap();
    m.placed_mesh(item).unwrap()
}

fn closed(m: &Mesh) {
    let h = health(m, 1e-7);
    assert!(h.watertight && h.outward, "{h:?}");
}

fn worked(v: &Value, body: &str) -> Value {
    v["worked_out"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["body"] == json!(body))
        .unwrap_or_else(|| panic!("nothing worked out for {body}: {v}"))
        .clone()
}

/// The chamfer's loss on a box a x b: `(a + b) d^2 - 4 d^3 / 3`.
fn chamfer_loss(a: f64, b: f64, d: f64) -> f64 {
    (a + b) * d * d - 4.0 / 3.0 * d.powi(3)
}

/// The brim h high, w wide round a box a x b with a chamfer d.
fn brim_volume(a: f64, b: f64, d: f64, h: f64, w: f64) -> f64 {
    let body = |u: f64| a * b * u - (a + b) * u * u + 4.0 / 3.0 * u.powi(3);
    h * (a * b + 2.0 * w * (a + b) + PI * w * w) - (body(d) - body(d - h))
}

#[test]
fn a_box_gets_its_bottom_edges_chamfered_and_a_brim_that_meets_it_inside_the_wall() {
    let mut rig = Rig::new("chamfer");
    rig.boxed(20.0, 30.0, 10.0);
    rig.ok("print.place", json!({"at": [100, 100]}));
    let v = rig.ok("print.chamfer_brim", json!({}));
    let w = worked(&v, "Solid1");
    assert_eq!(w["problem"], Value::Null, "{w}");
    let loss = chamfer_loss(20.0, 30.0, 0.5);
    assert!(near(f(&w["removed_mm3"]), loss, 1e-3), "{w} vs {loss}");
    let brim = brim_volume(20.0, 30.0, 0.5, 0.2, 5.0);
    assert!(near(f(&w["brim_mm3"]), brim, 1e-3), "{w} vs {brim}");
    assert_eq!(v["chamfer_brims"][0]["meets_inside_mm"], json!(0.3));
    // in the file: the box chamfered, the brim its own support object in the body's slot
    let m = export(&mut rig, "cb");
    let body = placed(&m, "Solid1");
    let ring = placed(&m, "Solid1 - Brim");
    closed(&body);
    closed(&ring);
    assert!(
        near(body.signed_volume(), 6000.0 - loss, 0.05),
        "{}",
        body.signed_volume()
    );
    assert!(
        near(ring.signed_volume(), brim, 0.05),
        "{}",
        ring.signed_volume()
    );
    let o = by_name(&m, "Solid1 - Brim");
    assert_eq!(o.meta("paracad:role"), Some("support"));
    assert_eq!(o.meta("paracad:piece"), Some("brim"));
    assert_eq!(o.meta("paracad:filament_slot"), Some("1"));
    // the footprint is x 90..110, y 85..115: the box's bottom is 0.5 in from the walls
    let low: Vec<_> = body.points.iter().filter(|p| p[2].abs() < 1e-6).collect();
    let min_x = low.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    assert!(near(min_x, 90.5, 1e-6), "{min_x}");
    // the brim reaches 5 out and lies from 0 to 0.2
    let (lo, hi) = ring.bounding_box().unwrap();
    assert!(
        near(lo[0], 85.0, 1e-3) && near(hi[1], 120.0, 1e-3),
        "{lo:?} {hi:?}"
    );
    assert!(near(lo[2], 0.0, 1e-9) && near(hi[2], 0.2, 1e-9));
    // its top meets the box 0.3 inside the wall, its bottom 0.5 inside: never further in
    for p in &ring.points {
        let inside = (p[0] - 90.0)
            .min(110.0 - p[0])
            .min(p[1] - 85.0)
            .min(115.0 - p[1]);
        let deepest = 0.5 - p[2];
        assert!(inside <= deepest + 1e-6, "{p:?} is {inside} inside");
    }
    assert!(
        ring.points
            .iter()
            .any(|p| near(p[2], 0.2, 1e-9) && near(p[0], 90.3, 1e-6))
    );
    // the brim fills the chamfer up to its own top: box and brim together are the box, the
    // brim outside the wall, less the chamfer left over the brim (a chamfer of 0.5 - 0.2)
    let outside = 0.2 * (2.0 * 5.0 * 50.0 + PI * 25.0);
    assert!(near(
        body.signed_volume() + ring.signed_volume(),
        6000.0 + outside - chamfer_loss(20.0, 30.0, 0.3),
        0.1
    ));
    // off: the box is whole again, no brim
    rig.ok("print.chamfer_brim", json!({"enabled": false}));
    let m = export(&mut rig, "cb_off");
    assert_eq!(m.objects.len(), 1);
    assert!(near(placed(&m, "Solid1").signed_volume(), 6000.0, 1e-6));
}

#[test]
fn the_chamfer_follows_the_turn_on_the_plate_and_its_sizes() {
    let mut rig = Rig::new("chamfer-turn");
    rig.boxed(20.0, 30.0, 10.0);
    // on its side: the footprint is 20 x 10, the bottom edges are other edges of the box
    rig.ok("print.orient", json!({"rotate": [90, 0, 0]}));
    let v = rig.ok(
        "print.chamfer_brim",
        json!({"chamfer": 0.8, "brim_height": 0.3, "brim_width": 4, "slot": 2}),
    );
    let w = worked(&v, "Solid1");
    assert!(
        near(f(&w["removed_mm3"]), chamfer_loss(20.0, 10.0, 0.8), 1e-3),
        "{w}"
    );
    assert!(near(
        f(&w["brim_mm3"]),
        brim_volume(20.0, 10.0, 0.8, 0.3, 4.0),
        1e-3
    ));
    assert_eq!(v["chamfer_brims"][0]["meets_inside_mm"], json!(0.5));
    let m = export(&mut rig, "turned");
    assert_eq!(
        by_name(&m, "Solid1 - Brim").meta("paracad:filament_slot"),
        Some("2")
    );
    let (lo, hi) = placed(&m, "Solid1 - Brim").bounding_box().unwrap();
    assert!(near(hi[2] - lo[2], 0.3, 1e-9) && near(lo[2], 0.0, 1e-9));
    // mistakes are refused and change nothing
    for bad in [
        json!({"brim_height": 0.8}),
        json!({"chamfer": 0.0}),
        json!({"brim_width": 100}),
        json!({"slot": 17}),
        json!({"nonsense": 1}),
    ] {
        assert_eq!(
            rig.err("print.chamfer_brim", bad.clone()).0,
            "invalid_input",
            "{bad}"
        );
    }
    let g = rig.ok("print.get", json!({}));
    assert_eq!(g["chamfer_brims"][0]["sizes"]["chamfer"], json!(0.8));
    // undo takes the change back; remove takes it out
    rig.ok("print.chamfer_brim", json!({"remove": true}));
    assert!(
        rig.ok("print.get", json!({}))["chamfer_brims"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    rig.s.undo().unwrap();
    assert_eq!(
        rig.ok("print.get", json!({}))["chamfer_brims"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

/// The anti-warp raft's cut-out area: a circle R and four arms w wide reaching L.
fn star(r: f64, w: f64, l: f64) -> f64 {
    let inside = 0.5 * w * (r * r - 0.25 * w * w).sqrt() + r * r * (0.5 * w / r).asin();
    PI * r * r + 4.0 * (w * l - inside)
}

/// The footprint a x b grown by m.
fn grown(a: f64, b: f64, m: f64) -> f64 {
    a * b + 2.0 * m * (a + b) + PI * m * m
}

#[test]
fn an_anti_warp_raft_has_round_corners_a_star_cut_from_below_and_struts_under_the_corners() {
    let mut rig = Rig::new("antiwarp");
    rig.boxed(20.0, 20.0, 10.0);
    rig.ok("print.place", json!({"at": [100, 100]}));
    let v = rig.ok("print.raft", json!({"type": "anti_warp"}));
    let w = worked(&v, "Solid1");
    assert_eq!(w["problem"], Value::Null, "{w}");
    // the body stands on the raft: 1.0 thick and 0.2 of air
    assert!(near(f(&w["lift_mm"]), 1.2, 1e-12));
    let g = rig.ok("print.get", json!({}));
    let b = Rig::body(&g, "Solid1");
    assert!(near(f(&b["height"]), 11.2, 1e-9), "{b}");
    assert!(near(f(&b["translation"][2]), 1.2, 1e-9));
    // the outline: 20 x 20 grown by 3, round corners
    assert!(near(
        f(&w["outline_area_mm2"]),
        grown(20.0, 20.0, 3.0),
        1e-4
    ));
    // the cut-out: R 5 in the middle, arms to 2 mm from the edge along the diagonals, where
    // the edge is the corner's arc: 10 sqrt 2 + 3 from the middle
    let l = 10.0 * 2f64.sqrt() + 3.0 - 2.0;
    assert_eq!(w["cut_centre"], json!([100.0, 100.0]));
    assert!(near(f(&w["cut_radius_mm"]), 5.0, 1e-12));
    for a in w["arms_mm"].as_array().unwrap() {
        assert!(near(f(a), l, 1e-4), "{a} vs {l}");
    }
    // a strut at each corner, its middle 0.5 from both walls
    assert_eq!(
        w["struts"],
        json!([[90.5, 90.5], [90.5, 109.5], [109.5, 90.5], [109.5, 109.5]])
    );
    let expect = grown(20.0, 20.0, 3.0) * 1.0 - star(5.0, 2.0, l) * 0.2 + 4.0 * PI * 0.25 * 0.2;
    assert!(near(f(&w["raft_mm3"]), expect, 1e-3), "{w} vs {expect}");
    // in the file: the raft from 0 to 1.2, the body from 1.2, the raft a support object
    let m = export(&mut rig, "aw");
    let raft = placed(&m, "Solid1 - Raft");
    closed(&raft);
    // the file's triangles: the round corners and circle are made of short segments
    assert!(
        near(raft.signed_volume(), expect, 0.5),
        "{}",
        raft.signed_volume()
    );
    let (lo, hi) = raft.bounding_box().unwrap();
    assert!(
        near(lo[2], 0.0, 1e-9) && near(hi[2], 1.2, 1e-9),
        "{lo:?} {hi:?}"
    );
    assert!(near(lo[0], 87.0, 1e-3) && near(hi[0], 113.0, 1e-3));
    let body = placed(&m, "Solid1");
    let (blo, _) = body.bounding_box().unwrap();
    assert!(near(blo[2], 1.2, 1e-9));
    assert_eq!(
        by_name(&m, "Solid1 - Raft").meta("paracad:role"),
        Some("support")
    );
    // the cut-out is open from below: no raft at the middle under 0.2, raft over it
    assert!(
        !raft
            .points
            .iter()
            .any(|p| p[2] < 0.2 - 1e-9 && (p[0] - 100.0).hypot(p[1] - 100.0) < 4.9)
    );
}

#[test]
fn a_velcro_raft_is_thick_with_ribs_under_the_model_only() {
    let mut rig = Rig::new("velcro");
    rig.boxed(20.0, 20.0, 10.0);
    rig.ok("print.place", json!({"at": [100, 100]}));
    let v = rig.full("print.raft", json!({"type": "velcro", "rib_width": 0.6}));
    // outside the recommended 0.4 to 0.5: allowed, said
    assert!(
        v["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x.as_str().unwrap().contains("rib_width")),
        "{v}"
    );
    let v = rig.ok("print.raft", json!({"rib_width": 0.45}));
    let w = worked(&v, "Solid1");
    // ribs every 2 mm through the middle that fit in 20 mm: |2 k| + 0.225 <= 10, k = -4..4
    assert_eq!(w["ribs"], json!(9));
    assert!(near(f(&w["lift_mm"]), 5.0, 1e-12));
    let expect = grown(20.0, 20.0, 3.0) * 4.0 + 9.0 * 20.0 * 0.45 * 1.0;
    assert!(near(f(&w["raft_mm3"]), expect, 1e-3), "{w} vs {expect}");
    let m = export(&mut rig, "vel");
    let raft = placed(&m, "Solid1 - Raft");
    closed(&raft);
    // the ribs reach the body's bottom (gap 0) and stay inside its footprint
    let (lo, hi) = raft.bounding_box().unwrap();
    assert!(near(hi[2], 5.0, 1e-9) && near(lo[2], 0.0, 1e-9));
    for p in raft.points.iter().filter(|p| p[2] > 4.0 + 1e-9) {
        assert!(
            p[0] >= 90.0 - 1e-6
                && p[0] <= 110.0 + 1e-6
                && p[1] >= 90.0 - 1e-6
                && p[1] <= 110.0 + 1e-6,
            "{p:?}"
        );
    }
    // a rib turned 90 degrees: the same count across x
    let w = worked(
        &rig.ok("print.raft", json!({"rib_angle": 90, "gap": 0.1})),
        "Solid1",
    );
    assert_eq!(w["ribs"], json!(9));
    assert!(near(f(&w["lift_mm"]), 5.1, 1e-12));
    // a chamfer with brim switches the raft off (a body on a raft has no edge on the plate)
    let c = rig.full("print.chamfer_brim", json!({}));
    assert!(c["result"]["rafts"][0]["enabled"] == json!(false), "{c}");
    let g = rig.ok("print.get", json!({}));
    assert!(near(
        f(&Rig::body(&g, "Solid1")["translation"][2]),
        0.0,
        1e-12
    ));
    // a raft with no type yet is refused
    rig.ok("print.raft", json!({"remove": true}));
    assert_eq!(rig.err("print.raft", json!({})).0, "invalid_input");
    assert_eq!(
        rig.err("print.raft", json!({"type": "mattress"})).0,
        "invalid_input"
    );
    assert_eq!(
        rig.err("print.raft", json!({"type": "velcro", "cut_width": 2}))
            .0,
        "invalid_input"
    );
}

#[test]
fn a_zero_gap_interface_on_the_raft_meets_the_model_and_has_its_own_slot() {
    let mut rig = Rig::new("raft-zero");
    rig.boxed(20.0, 20.0, 10.0);
    rig.ok("print.place", json!({"at": [100, 100]}));
    rig.ok("print.raft", json!({"type": "anti_warp"}));
    let i = rig.ok(
        "print.region_interface",
        json!({"target": "raft", "slot": 3}),
    );
    assert_eq!(i["interfaces"][0]["target"], json!("raft"));
    let g = rig.ok("print.get", json!({}));
    // zero gap: the body stands right on the raft, no struts
    assert!(near(
        f(&Rig::body(&g, "Solid1")["translation"][2]),
        1.0,
        1e-12
    ));
    let m = export(&mut rig, "rz");
    // body, raft and interface are one object of components with one build item, so a slicer
    // keeps the body on its raft (it drops an object that floats onto the plate)
    assert_eq!(m.groups.len(), 1);
    assert_eq!(m.groups[0].name, "Solid1");
    assert_eq!(m.groups[0].components.len(), 3);
    let raw = {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(
            std::fs::read(rig.dir.join("rz.3mf")).unwrap(),
        ))
        .unwrap();
        let mut t = String::new();
        std::io::Read::read_to_string(&mut z.by_name("3D/3dmodel.model").unwrap(), &mut t).unwrap();
        t
    };
    assert_eq!(raw.matches("<item ").count(), 1, "{raw}");
    let settings = {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(
            std::fs::read(rig.dir.join("rz.3mf")).unwrap(),
        ))
        .unwrap();
        let mut t = String::new();
        std::io::Read::read_to_string(
            &mut z.by_name("Metadata/model_settings.config").unwrap(),
            &mut t,
        )
        .unwrap();
        t
    };
    // one object with a part per piece, each in its own filament
    assert_eq!(settings.matches("<object ").count(), 1, "{settings}");
    assert_eq!(settings.matches("<part ").count(), 3);
    assert!(settings.contains("<metadata key=\"name\" value=\"Solid1 - Raft interface\"/>\n      <metadata key=\"extruder\" value=\"3\"/>"));
    let band = placed(&m, "Solid1 - Raft interface");
    let rest = placed(&m, "Solid1 - Raft");
    closed(&band);
    closed(&rest);
    // the top 0.4 of the raft under the 20 x 20 footprint
    assert!(
        near(band.signed_volume(), 400.0 * 0.4, 1e-6),
        "{}",
        band.signed_volume()
    );
    let (lo, hi) = band.bounding_box().unwrap();
    assert!(near(lo[2], 0.6, 1e-9) && near(hi[2], 1.0, 1e-9));
    assert!(near(lo[0], 90.0, 1e-6) && near(hi[0], 110.0, 1e-6));
    let o = by_name(&m, "Solid1 - Raft interface");
    assert_eq!(o.meta("paracad:filament_slot"), Some("3"));
    assert_eq!(o.meta("paracad:piece"), Some("interface"));
    assert_eq!(o.meta("paracad:interface_gap_mm"), Some("0"));
    assert_eq!(o.meta("paracad:role"), Some("support"));
    // raft and interface together are the raft without struts
    let l = 10.0 * 2f64.sqrt() + 1.0;
    let whole = grown(20.0, 20.0, 3.0) - star(5.0, 2.0, l) * 0.2;
    assert!(near(
        band.signed_volume() + rest.signed_volume(),
        whole,
        0.5
    ));
    let w = worked(&rig.ok("print.raft", json!({})), "Solid1");
    assert!(
        near(f(&w["raft_mm3"]) + f(&w["interface_mm3"]), whole, 1e-3),
        "{w}"
    );
    assert!(w["struts"].as_array().unwrap().is_empty());
}

#[test]
fn a_round_footprint_gets_a_round_chamfer_and_brim_by_pappus() {
    let mut rig = Rig::new("chamfer-round");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 8.0, "b": 12.0}),
    );
    let v = rig.ok("print.chamfer_brim", json!({}));
    let w = worked(&v, "Solid1");
    let (r, d, h, wd) = (8.0, 0.5, 0.2, 5.0);
    // the chamfer turned round the axis: its triangle d^2/2 at radius r - d/3
    let loss = PI * d * d * (r - d / 3.0);
    assert!(near(f(&w["removed_mm3"]), loss, 1e-3), "{w} vs {loss}");
    // the brim: a disc r + w across, h high, less the cylinder shrunk by d - z at height z
    let body = PI / 3.0 * ((r - d + h).powi(3) - (r - d).powi(3));
    let brim = h * PI * (r + wd).powi(2) - body;
    assert!(near(f(&w["brim_mm3"]), brim, 1e-3), "{w} vs {brim}");
    // a round footprint has no corner: an anti-warp raft under it gets no strut
    rig.ok("print.chamfer_brim", json!({"remove": true}));
    let w = worked(
        &rig.ok("print.raft", json!({"type": "anti_warp"})),
        "Solid1",
    );
    assert!(w["struts"].as_array().unwrap().is_empty(), "{w}");
    // its outline: the circle grown by the margin (from the triangles' hull, within their sag)
    assert!(
        near(f(&w["outline_area_mm2"]), PI * 11.0 * 11.0, 0.2),
        "{w}"
    );
}

#[test]
fn a_hole_through_the_bottom_keeps_its_sharp_edge_and_no_brim() {
    let mut rig = Rig::new("chamfer-hole");
    rig.boxed(20.0, 30.0, 10.0);
    // a hole 6 across through the middle of the 20 x 30 bottom
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 3, "b": 10, "origin": [10, 15, 0], "operation": "cut"}),
    );
    let v = rig.ok("print.chamfer_brim", json!({}));
    let w = worked(&v, "Solid1");
    // only the outer edges are chamfered: the box's loss, not the hole's
    assert!(
        near(f(&w["removed_mm3"]), chamfer_loss(20.0, 30.0, 0.5), 1e-3),
        "{w}"
    );
    // the brim goes round the outside only: nothing of it in the hole
    assert!(
        near(
            f(&w["brim_mm3"]),
            brim_volume(20.0, 30.0, 0.5, 0.2, 5.0),
            1e-3
        ),
        "{w}"
    );
}

/// Not a check: writes plates with the bottom options and the zero-gap interfaces to the folder
/// in `RF_SAMPLE_DIR`, to be opened in a slicer by hand
/// (`cargo test -p sf-print --test bottom write_samples -- --ignored`).
#[test]
#[ignore = "writes sample files for looking at in a slicer"]
fn write_samples_for_the_slicer() {
    let Ok(dir) = std::env::var("RF_SAMPLE_DIR") else {
        return;
    };
    let mut rig = Rig::new("bottom-sample");
    // a T (Solid1) with a fin and a thumbtack under its wings, and three boxes
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 20}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 10, "c": 4, "origin": [-15, 0, 20]}),
    );
    for (name, x) in [("AntiWarp", 60), ("Velcro", 120), ("Chamfered", 180)] {
        rig.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": 30, "b": 20, "c": 10, "operation": "new", "body_name": name, "origin": [x, 0, 0]}),
        );
    }
    rig.ok("print.place", json!({"body": "AntiWarp", "at": [60, 70]}));
    rig.ok("print.place", json!({"body": "Velcro", "at": [140, 70]}));
    rig.ok("print.place", json!({"body": "Chamfered", "at": [60, 170]}));
    rig.ok("print.place", json!({"body": "Solid1", "at": [160, 170]}));
    rig.ok(
        "print.raft",
        json!({"body": "AntiWarp", "type": "anti_warp"}),
    );
    rig.ok("print.raft", json!({"body": "Velcro", "type": "velcro"}));
    rig.ok(
        "print.chamfer_brim",
        json!({"body": "Chamfered", "slot": 3}),
    );
    rig.ok(
        "print.support_add",
        json!({"body": "Solid1", "type": "shark_fin", "at": [147.5, 170], "length": 10}),
    );
    rig.ok(
        "print.support_add",
        json!({"body": "Solid1", "type": "thumbtack", "at": [172.5, 170]}),
    );
    rig.ok(
        "print.region_interface",
        json!({"body": "Solid1", "target": "supports", "slot": 2}),
    );
    rig.ok(
        "print.region_interface",
        json!({"body": "Velcro", "target": "raft", "slot": 4}),
    );
    eprintln!("{}", rig.ok("print.check", json!({})));
    for (name, writer) in [
        ("bottom_bambu", "bambu_studio"),
        ("bottom_plain", "norse_paracad"),
    ] {
        rig.ok("print.set_options", json!({"writer": writer}));
        let out = rig.ok("print.export", json!({"path": name, "overwrite": true}));
        std::fs::copy(
            rig.dir.join(format!("{name}.3mf")),
            std::path::Path::new(&dir).join(format!("{name}.3mf")),
        )
        .unwrap();
        eprintln!("{out}");
    }
}
