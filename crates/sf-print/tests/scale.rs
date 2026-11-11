#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The print scale of a body (`print.scale`): one factor all round about the model origin. The
//! expected numbers are worked out from the box formulas in each test: the volume goes with
//! s^3, the area of a section with s^2 and every length with s.

mod common;

use common::{Rig, f, near};
use serde_json::json;
use sf_print::threemf;

fn box_rig(label: &str) -> (Rig, String) {
    let mut rig = Rig::new(label);
    rig.boxed(10.0, 20.0, 30.0);
    rig.ok("print.create", json!({}));
    let name = rig.ok("print.get", json!({}))["bodies"][0]["body"]
        .as_str()
        .unwrap()
        .to_owned();
    rig.ok("print.place", json!({"body": name, "at": [100, 100]}));
    (rig, name)
}

fn size(v: &serde_json::Value) -> [f64; 3] {
    [
        f(&v["footprint"]["max"][0]) - f(&v["footprint"]["min"][0]),
        f(&v["footprint"]["max"][1]) - f(&v["footprint"]["min"][1]),
        f(&v["height"]),
    ]
}

#[test]
fn the_size_goes_with_the_factor_the_volume_with_its_cube_and_the_body_still_rests_on_the_plate() {
    for s in [0.1, 0.5, 1.0, 2.5, 10.0] {
        let (mut rig, name) = box_rig("scale-formula");
        let a = rig.ok("print.scale", json!({"body": name, "factor": s}));
        let b = Rig::body(&a, &name);
        assert!(near(f(&b["scale"]), s, 1e-12));
        let [w, d, h] = size(b);
        assert!(
            near(w, 10.0 * s, 1e-6) && near(d, 20.0 * s, 1e-6) && near(h, 30.0 * s, 1e-6),
            "s = {s}: {w} x {d} x {h}"
        );
        // the middle of the footprint stays where it was put, and it rests on the plate
        assert!(near(f(&b["centre"][0]), 100.0, 1e-6) && near(f(&b["centre"][1]), 100.0, 1e-6));
        assert!(near(f(&b["translation"][2]), 0.0, 1e-6));
        // the exported mesh: its volume is 10 x 20 x 30 x s^3, its box is s times the box
        rig.ok("print.export", json!({"path": "p.3mf"}));
        let back = threemf::read(&std::fs::read(rig.dir.join("p.3mf")).unwrap()).unwrap();
        let item = &back.items[0];
        let mesh = back.placed_mesh(item).unwrap();
        assert!(
            near(
                mesh.signed_volume(),
                6000.0 * s * s * s,
                1e-6 * 6000.0 * s * s * s
            ),
            "s = {s}: volume {}",
            mesh.signed_volume()
        );
        let (lo, hi) = bounds(&mesh.points);
        for (k, len) in [10.0, 20.0, 30.0].into_iter().enumerate() {
            assert!(near(hi[k] - lo[k], len * s, 1e-6), "s = {s}, axis {k}");
        }
        assert!(near(lo[2], 0.0, 1e-6));
    }
}

fn bounds(points: &[[f64; 3]]) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

#[test]
fn layers_and_sections_are_of_the_scaled_body() {
    let (mut rig, name) = box_rig("scale-layers");
    // 30 mm at 0.2 mm is 150 layers; scaled by 2: 60 mm, 300 layers
    let one = rig.ok("print.layers", json!({"layer_height": 0.2}));
    assert_eq!(one["count"], json!(150));
    rig.ok("print.scale", json!({"body": name, "factor": 2.0}));
    let two = rig.ok("print.layers", json!({"layer_height": 0.2}));
    assert_eq!(two["count"], json!(300));
    // a layer cuts the footprint: 20 x 40 = 800 mm2 (it was 200)
    let sec = rig.ok("print.layer_section", json!({"layer": 10}));
    let piece = sec["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["kind"] == json!("body"))
        .unwrap();
    assert!(near(f(&piece["area_mm2"]), 800.0, 1e-6), "{piece}");
}

#[test]
fn the_check_uses_the_scaled_size_against_the_plate() {
    let (mut rig, name) = box_rig("scale-check");
    rig.ok("print.place", json!({"body": name, "at": [50, 50]}));
    rig.ok(
        "print.set_plate",
        json!({"width": 100, "depth": 100, "height": 100}),
    );
    let ok = rig.ok("print.check", json!({}));
    assert_eq!(ok["status"], json!("ready"), "{ok}");
    // 30 x 3 = 90 high fits; 20 x 6 = 120 deep does not fit a 100 mm plate
    rig.ok("print.scale", json!({"body": name, "factor": 6.0}));
    let bad = rig.ok("print.check", json!({}));
    assert_eq!(bad["status"], json!("stopped"), "{bad}");
}

#[test]
fn a_factor_outside_the_range_or_not_a_number_is_refused_and_nothing_changes() {
    let (mut rig, name) = box_rig("scale-range");
    for bad in [json!(0.0), json!(0.09), json!(10.01), json!(-2.0)] {
        let (code, _) = rig.err("print.scale", json!({"body": name, "factor": bad}));
        assert_eq!(code, "invalid_input", "{bad}");
    }
    let g = rig.ok("print.get", json!({}));
    assert!(near(f(&Rig::body(&g, &name)["scale"]), 1.0, 0.0));
    // the edges of the range are allowed
    rig.ok("print.scale", json!({"body": name, "factor": 0.1}));
    rig.ok("print.scale", json!({"body": name, "factor": 10.0}));
}

#[test]
fn undo_save_and_load_keep_the_scale_and_an_old_recipe_reads_as_one() {
    let (mut rig, name) = box_rig("scale-save");
    rig.ok("print.scale", json!({"body": name, "factor": 1.75}));
    rig.ok("document.save", json!({"path": "s.sforge"}));
    let mut other = Rig::new("scale-save2");
    other.s.project_dir = Some(rig.dir.clone());
    other.ok("document.open", json!({"path": "s.sforge"}));
    let got = other.ok("print.get", json!({}));
    let b = Rig::body(&got, &name);
    assert!(near(f(&b["scale"]), 1.75, 0.0));
    let [w, d, h] = size(b);
    assert!(near(w, 17.5, 1e-6) && near(d, 35.0, 1e-6) && near(h, 52.5, 1e-6));
    // undo takes it back to 1
    rig.s.undo().unwrap();
    let g = rig.ok("print.get", json!({}));
    assert!(near(f(&Rig::body(&g, &name)["scale"]), 1.0, 0.0));
    assert!(near(size(Rig::body(&g, &name))[2], 30.0, 1e-6));
    // a recipe without the field (from before) is of the size as modelled; scale 1 is not written
    let v = rig.s.document_mut(None).unwrap().extra["print.json"].clone();
    assert!(!v.to_string().contains("\"scale\""), "{v}");
}

#[test]
fn a_scaled_body_with_a_colour_region_or_raft_is_printed_whole_with_a_warning() {
    let (mut rig, name) = box_rig("scale-warn");
    rig.ok(
        "print.region_add",
        json!({"body": name, "mode": "height", "from": 0.0, "to": 10.0, "slot": 2}),
    );
    rig.ok("print.scale", json!({"body": name, "factor": 2.0}));
    let out = rig.full("print.export", json!({"path": "w.3mf"}));
    let text = out.to_string();
    assert!(text.contains("left out"), "{text}");
}
