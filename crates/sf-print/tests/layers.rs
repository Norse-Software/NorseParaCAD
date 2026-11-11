#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The layer preview (`print.layers`, `print.layer_section`, `print.layers_set`). Every expected
//! number is worked out here from the part's sizes and the layer arithmetic, not read back from
//! the code:
//!
//! * layers: `1 + ceil((H - first) / h)`, the top of layer n is `first + (n - 1) h`;
//! * a box's section at any layer is its footprint (a x b), a cylinder's is `pi r^2` less the
//!   tessellation, a lying cylinder's is the chord `2 sqrt(r^2 - (z - r)^2)` times its length;
//! * the checkerboard's slits (z 0.5 to 1.0) show only in the layers whose middle is inside;
//! * a brim or raft shows in the layers whose middle is inside its height range.

mod common;

use common::{Rig, f, near};
use serde_json::{Value, json};
use std::f64::consts::PI;

fn ceil_layers(h: f64, first: f64, lh: f64) -> usize {
    1 + ((h - first) / lh - 1e-6).ceil() as usize
}

fn section(rig: &mut Rig, args: Value) -> Value {
    rig.ok("print.layer_section", args)
}

fn piece<'a>(sec: &'a Value, kind: &str) -> Option<&'a Value> {
    sec["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["kind"] == json!(kind))
}

fn loops_of(p: &Value) -> &Vec<Value> {
    p["loops"].as_array().unwrap()
}

fn rig_box(label: &str, a: f64, b: f64, c: f64) -> Rig {
    let mut rig = Rig::new(label);
    rig.boxed(a, b, c);
    rig.ok("print.place", json!({"at": [100, 100]}));
    rig
}

#[test]
fn a_40_by_30_by_20_box_has_100_layers_and_a_first_layer_shifts_the_table() {
    let mut rig = rig_box("lay-count", 40.0, 30.0, 20.0);
    let v = rig.ok("print.layers", json!({"layer_height": 0.2}));
    assert_eq!(v["count"], json!(100), "{v}");
    assert!(near(f(&v["height"]), 20.0, 1e-9));
    let tops = v["tops"].as_array().unwrap();
    for (i, t) in tops.iter().enumerate() {
        assert!(
            near(f(t), 0.2 * (i + 1) as f64, 1e-9),
            "layer {}: {t}",
            i + 1
        );
    }
    // a first layer of 0.3: tops 0.3, 0.5, ... and the last reaches past 20 (20.1)
    let v = rig.ok(
        "print.layers",
        json!({"layer_height": 0.2, "first_layer_height": 0.3}),
    );
    assert_eq!(v["count"], json!(ceil_layers(20.0, 0.3, 0.2)));
    assert_eq!(v["count"], json!(100));
    let tops = v["tops"].as_array().unwrap();
    assert!(near(f(&tops[0]), 0.3, 1e-9));
    assert!(near(f(&tops[1]), 0.5, 1e-9));
    assert!(near(f(&tops[99]), 0.3 + 99.0 * 0.2, 1e-9));
    for lh in [0.05, 0.12, 0.16, 0.3, 0.6] {
        let v = rig.ok("print.layers", json!({"layer_height": lh}));
        assert_eq!(v["count"], json!(ceil_layers(20.0, lh, lh)), "lh {lh}: {v}");
    }
    // out-of-range settings are refused
    for bad in [
        json!({"layer_height": 0.04}),
        json!({"layer_height": 0.7}),
        json!({"first_layer_height": 0.0}),
    ] {
        assert_eq!(rig.err("print.layers", bad).0, "invalid_input");
    }
    assert_eq!(
        rig.err("print.layers", json!({"plate": 2})).0,
        "unknown_plate"
    );
    assert_eq!(
        rig.err("print.layer_section", json!({"layer": 101})).0,
        "layer_out_of_range"
    );
    assert_eq!(
        rig.err("print.layer_section", json!({"layer": 0})).0,
        "layer_out_of_range"
    );
}

#[test]
fn the_section_of_a_box_at_mid_layer_is_its_footprint() {
    let mut rig = rig_box("lay-box", 40.0, 30.0, 20.0);
    for layer in [1usize, 2, 50, 100] {
        let sec = section(&mut rig, json!({"layer": layer}));
        assert!(
            near(f(&sec["mid"]), 0.2 * layer as f64 - 0.1, 1e-9),
            "{sec}"
        );
        let p = piece(&sec, "body").unwrap();
        assert!(near(f(&p["area_mm2"]), 1200.0, 1e-6), "layer {layer}: {p}");
        assert_eq!(loops_of(p).len(), 1);
        let pts = loops_of(p)[0]["points"].as_array().unwrap();
        let xs: Vec<f64> = pts.iter().map(|q| f(&q[0])).collect();
        let ys: Vec<f64> = pts.iter().map(|q| f(&q[1])).collect();
        let span = |v: &[f64]| {
            (
                v.iter().cloned().fold(f64::MAX, f64::min),
                v.iter().cloned().fold(f64::MIN, f64::max),
            )
        };
        // placed with the middle of its footprint at (100, 100)
        let (x0, x1) = span(&xs);
        let (y0, y1) = span(&ys);
        assert!(near(x0, 80.0, 1e-6) && near(x1, 120.0, 1e-6), "{x0} {x1}");
        assert!(near(y0, 85.0, 1e-6) && near(y1, 115.0, 1e-6), "{y0} {y1}");
        assert_eq!(loops_of(p)[0]["hole"], json!(false));
        assert_eq!(p["role"], json!("model"));
        assert_eq!(p["colour"], json!("#D9D9D9"));
    }
    // a 0.3 first layer: layer 1 is sampled at 0.15
    let sec = section(&mut rig, json!({"layer": 1, "first_layer_height": 0.3}));
    assert!(near(f(&sec["mid"]), 0.15, 1e-9) && near(f(&sec["top"]), 0.3, 1e-9));
}

#[test]
fn a_cylinder_standing_has_the_same_circle_at_every_layer_and_a_lying_one_follows_the_chord() {
    let r = 10.0;
    let mut rig = Rig::new("lay-cyl");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": r, "b": 20.0}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
    let circle = PI * r * r;
    for layer in [1usize, 37, 100] {
        let sec = section(&mut rig, json!({"layer": layer}));
        let a = f(&piece(&sec, "body").unwrap()["area_mm2"]);
        // the polygon sits inside the circle and within 1 % of it
        assert!(
            a < circle && a > 0.99 * circle,
            "layer {layer}: {a} vs {circle}"
        );
    }
    // lying: turned 90 degrees about X, length 30
    let mut rig = Rig::new("lay-lying");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": r, "b": 30.0}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
    rig.ok("print.orient", json!({"rotate": [90, 0, 0]}));
    let v = rig.ok("print.layers", json!({"layer_height": 0.5}));
    assert!(near(f(&v["height"]), 2.0 * r, 0.02), "{v}");
    assert_eq!(v["count"], json!(40));
    let mut checked = 0;
    for layer in 1..=40usize {
        let z = 0.5 * layer as f64 - 0.25;
        let chord = 2.0 * (r * r - (z - r).powi(2)).sqrt();
        let sec = section(&mut rig, json!({"layer": layer, "layer_height": 0.5}));
        let a = f(&piece(&sec, "body").unwrap()["area_mm2"]);
        // the tessellated cylinder lies inside the true one; near the bottom and top the flat
        // sides of the polygon matter more, so those layers get more room
        let want = chord * 30.0;
        if (3.0..=17.0).contains(&z) {
            // the polygon lies inside the true cylinder, within 3 %
            assert!(
                a <= want * 1.003 && a >= want * 0.97,
                "layer {layer} z {z}: {a} vs {want}"
            );
        } else {
            // at the flats of the first and last facets the chord is steep: 12 % room
            assert!(
                (a - want).abs() <= 0.12 * want,
                "layer {layer} z {z}: {a} vs {want}"
            );
        }
        checked += 1;
    }
    assert_eq!(checked, 40);
    // the widest layers are the ones nearest the middle
    let w = |rig: &mut Rig, l: usize| {
        f(&piece(
            &section(rig, json!({"layer": l, "layer_height": 0.5})),
            "body",
        )
        .unwrap()["area_mm2"])
    };
    assert!(w(&mut rig, 20) > w(&mut rig, 10) && w(&mut rig, 10) > w(&mut rig, 3));
}

#[test]
fn the_checkerboard_slits_show_only_in_the_layers_whose_middle_is_inside_the_band() {
    // 60 x 50 x 10, slits 0.6 wide at z 0.5 to 1.0, kept 1.2 from the wall, squares of 25 at most
    let mut rig = rig_box("lay-cb", 60.0, 50.0, 10.0);
    rig.ok("print.cavity_add", json!({"type": "checkerboard"}));
    let (a, b, sw, wall) = (60.0, 50.0, 0.6, 1.2);
    let (px, py) = (2.0, 1.0); // 3 x 2 squares: 2 + 1 slits
    let slit_area = sw * (px * (b - 2.0 * wall) + py * (a - 2.0 * wall)) - px * py * sw * sw;
    let body_area = a * b;
    // layer height 0.2: the middles are 0.1, 0.3, 0.5, 0.7, 0.9, 1.1; 0.7 and 0.9 are inside the
    // band (layers 4 and 5), 0.1, 0.3 and 1.1 are outside; 0.5 sits on the band's lower face
    let holes = |rig: &mut Rig, layer: usize, extra: Value| -> (usize, f64) {
        let mut args = json!({"layer": layer});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let sec = section(rig, args);
        let p = piece(&sec, "body").unwrap().clone();
        let n = loops_of(&p)
            .iter()
            .filter(|l| l["hole"] == json!(true))
            .count();
        (n, f(&p["area_mm2"]))
    };
    for layer in [1usize, 2, 6, 7, 40] {
        let (n, area) = holes(&mut rig, layer, json!({}));
        assert_eq!(n, 0, "layer {layer}");
        assert!(near(area, body_area, 1e-4), "layer {layer}: {area}");
    }
    for layer in [4usize, 5] {
        let (n, area) = holes(&mut rig, layer, json!({}));
        assert!(n >= 1, "layer {layer} shows no slit");
        assert!(
            near(area, body_area - slit_area, 1e-2),
            "layer {layer}: {area} vs {}",
            body_area - slit_area
        );
    }
    // layer height 0.3 (first 0.3): the middles are 0.15, 0.45, 0.75, 1.05: only layer 3 cuts
    let args = json!({"layer_height": 0.3});
    let in_band: Vec<usize> = (1..=6)
        .filter(|&l| holes(&mut rig, l, args.clone()).0 >= 1)
        .collect();
    assert_eq!(in_band, vec![3]);
}

#[test]
fn brims_rafts_and_supports_show_in_the_layers_they_fill() {
    // a raft: 1.0 thick (z 0 to 1.0), the body stands on it with 0.2 of air (z from 1.2)
    let mut rig = rig_box("lay-raft", 20.0, 20.0, 10.0);
    rig.ok("print.raft", json!({"type": "anti_warp"}));
    let v = rig.ok("print.layers", json!({"layer_height": 0.2}));
    assert!(near(f(&v["height"]), 11.2, 1e-6), "{v}");
    assert_eq!(v["count"], json!(ceil_layers(11.2, 0.2, 0.2)));
    let pieces = v["pieces"].as_array().unwrap().clone();
    assert!(
        pieces
            .iter()
            .any(|p| p["kind"] == json!("raft") && p["role"] == json!("support"))
    );
    // every layer: a piece shows exactly when the layer's middle is inside its height range
    // (these pieces are prisms, so inside the range they always cut something)
    for layer in 1..=v["count"].as_u64().unwrap() as usize {
        let sec = section(&mut rig, json!({"layer": layer}));
        let mid = f(&sec["mid"]);
        for p in &pieces {
            let inside = mid > f(&p["z_min"]) + 1e-9 && mid < f(&p["z_max"]) - 1e-9;
            let shown = sec["pieces"]
                .as_array()
                .unwrap()
                .iter()
                .any(|q| q["name"] == p["name"]);
            assert_eq!(shown, inside, "layer {layer} mid {mid} piece {p}");
        }
    }
    // the raft is first, the body only from 1.2 up
    assert!(piece(&section(&mut rig, json!({"layer": 1})), "raft").is_some());
    assert!(piece(&section(&mut rig, json!({"layer": 1})), "body").is_none());
    assert!(piece(&section(&mut rig, json!({"layer": 7})), "body").is_some());

    // a chamfer with a brim: the brim is 0.2 high, so only layer 1 (middle 0.1) holds it
    let mut rig = rig_box("lay-brim", 20.0, 30.0, 10.0);
    rig.ok("print.chamfer_brim", json!({}));
    let s1 = section(&mut rig, json!({"layer": 1}));
    let s2 = section(&mut rig, json!({"layer": 2}));
    let brim = piece(&s1, "brim").expect("brim in layer 1");
    assert_eq!(brim["role"], json!("support"));
    assert!(piece(&s2, "brim").is_none());
    // the brim is a ring: its outline and the hole where the body stands
    assert_eq!(loops_of(brim).len(), 2, "{brim}");

    // a support under a shelf: a T, supports show only below the shelf
    let mut rig = Rig::new("lay-sup");
    rig.ok("part.new", json!({}));
    rig.ok("param.set", json!({"name": "h", "expression": 20}));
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
    rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "at": [87.5, 100]}),
    );
    let v = rig.ok("print.layers", json!({}));
    let sup = v["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["kind"] == json!("support"))
        .expect("a support piece")
        .clone();
    assert!(f(&sup["z_max"]) < 20.0 && f(&sup["z_max"]) > 19.0, "{sup}");
    let low = section(&mut rig, json!({"layer": 5}));
    let high = section(&mut rig, json!({"layer": 110}));
    assert!(piece(&low, "support").is_some(), "{low}");
    assert!(piece(&high, "support").is_none(), "{high}");
    // the shelf's underside at 20: layer 100 ends at 20.0; the shelf shows from layer 101
    assert!(
        piece(&section(&mut rig, json!({"layer": 99})), "body")
            .map(|p| f(&p["area_mm2"]))
            .unwrap()
            < 101.0
    );
    assert!(near(
        f(&piece(&section(&mut rig, json!({"layer": 105})), "body").unwrap()["area_mm2"]),
        400.0,
        1e-6
    ));
}

#[test]
fn the_settings_are_kept_in_the_recipe_with_undo_and_the_answers_are_deterministic() {
    let mut rig = rig_box("lay-set", 40.0, 30.0, 20.0);
    let a = rig.ok("print.layers", json!({}));
    assert_eq!(a["stored"], json!(false));
    assert_eq!(a["count"], json!(100));
    rig.ok(
        "print.layers_set",
        json!({"layer_height": 0.25, "first_layer_height": 0.3}),
    );
    let b = rig.ok("print.layers", json!({}));
    assert_eq!(b["stored"], json!(true));
    assert!(
        near(f(&b["layer_height"]), 0.25, 1e-12) && near(f(&b["first_layer_height"]), 0.3, 1e-12)
    );
    assert_eq!(b["count"], json!(ceil_layers(20.0, 0.3, 0.25)));
    // an argument beats the stored value, the rest stays
    let c = rig.ok("print.layers", json!({"layer_height": 0.1}));
    assert_eq!(c["count"], json!(ceil_layers(20.0, 0.3, 0.1)));
    // in the document: the member holds the numbers, a recipe without them reads as the default
    let doc = &rig.s.entry(None).unwrap().1.doc;
    let m = &doc.extra["print.json"]["layers"];
    assert_eq!(m["layer_height"], json!(0.25));
    assert_eq!(m["first_layer_height"], json!(0.3));
    // invalid input leaves it alone
    assert_eq!(
        rig.err("print.layers_set", json!({"layer_height": 5.0})).0,
        "invalid_input"
    );
    assert_eq!(
        rig.ok("print.layers", json!({}))["layer_height"],
        json!(0.25)
    );
    // undo takes the setting back
    rig.s.undo().unwrap();
    assert_eq!(rig.ok("print.layers", json!({}))["stored"], json!(false));
    rig.ok("print.layers_set", json!({"layer_height": 0.4}));
    rig.ok("print.layers_set", json!({"reset": true}));
    assert_eq!(rig.ok("print.layers", json!({}))["stored"], json!(false));
    // determinism
    let s1 = section(&mut rig, json!({"layer": 33}));
    let s2 = section(&mut rig, json!({"layer": 33}));
    assert_eq!(s1, s2);
    assert_eq!(
        rig.ok("print.layers", json!({})),
        rig.ok("print.layers", json!({}))
    );
}
