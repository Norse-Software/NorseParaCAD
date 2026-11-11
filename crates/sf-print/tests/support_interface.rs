#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The zero-gap interface on the supports the engine makes (F16.10h on F16.10a, b): with
//! `print.region_interface` `target: supports` the supports of a body meet the model (gap 0)
//! and the top layers of every tine and tip are an object of their own in the interface's slot.
//! Expected numbers are worked out here: a tine's band is `0.8 x 1.0 x 0.4`, a thumbtack's the
//! frustum of its cone's top 0.4 mm (`h/3 (A1 + A2 + sqrt(A1 A2))` of similar 24-gons, the
//! radius growing from 0.3 by `0.95 x 0.4 / 2`), and band and rest add up to the support.

mod common;

use std::f64::consts::TAU;

use common::{Rig, f, near};
use serde_json::{Value, json};
use sf_print::threemf::{self, ThreeMf};
use sf_sculpt::export::{Mesh, health};

fn ngon(r: f64, n: usize) -> f64 {
    0.5 * n as f64 * r * r * (TAU / n as f64).sin()
}

fn frustum(a1: f64, a2: f64, h: f64) -> f64 {
    h / 3.0 * (a1 + a2 + (a1 * a2).sqrt())
}

/// The T of `support.rs`: a column 10 x 10 x 20 and a shelf 40 x 10 x 4 on it, the shelf's
/// wings level at z = 20 over plate x 80..95 and 105..120 (y 95..105).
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

fn list(rig: &mut Rig) -> Vec<Value> {
    rig.ok("print.support_list", json!({}))["supports"]
        .as_array()
        .unwrap()
        .clone()
}

fn export(rig: &mut Rig, name: &str) -> ThreeMf {
    rig.ok("print.export", json!({"path": name, "overwrite": true}));
    threemf::read(&std::fs::read(rig.dir.join(format!("{name}.3mf"))).unwrap()).unwrap()
}

fn object(m: &ThreeMf, name: &str) -> (Mesh, threemf::ReadObject) {
    let o = m
        .objects
        .iter()
        .find(|o| o.name == name)
        .unwrap_or_else(|| {
            panic!(
                "no {name} in {:?}",
                m.objects.iter().map(|o| &o.name).collect::<Vec<_>>()
            )
        });
    let item = m.items.iter().find(|i| i.objectid == o.id).unwrap();
    (m.placed_mesh(item).unwrap(), o.clone())
}

fn closed(m: &Mesh) {
    let h = health(m, 1e-9);
    assert!(h.watertight && h.outward && h.consistent_winding, "{h:?}");
    assert_eq!(h.self_intersections, 0);
}

#[test]
fn the_tines_and_tips_meet_the_model_and_their_top_layers_are_their_own_object() {
    let mut rig = Rig::new("sup-zero");
    t_part(&mut rig);
    rig.ok(
        "print.support_add",
        json!({"type": "shark_fin", "at": [87.5, 100], "length": 10}),
    );
    rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "at": [112.5, 100]}),
    );
    let before: Vec<f64> = list(&mut rig).iter().map(|s| f(&s["volume_mm3"])).collect();
    let i = rig.ok(
        "print.region_interface",
        json!({"target": "supports", "slot": 3}),
    );
    assert_eq!(i["interfaces"][0]["target"], json!("supports"));
    let l = list(&mut rig);
    // zero gap: the tines and the tip reach the shelf (within a hundred-thousandth)
    for s in &l {
        for c in s["contacts"].as_array().unwrap() {
            assert!(near(f(&c[2]), 20.0, 2e-5), "{s}");
        }
        assert!(near(f(&s["air_under_model"][0]), 0.0, 2e-5));
        assert!(f(&s["clearance_mm"]) >= 0.0);
        // a support stays inside nothing of the model: it was made against it
        assert_eq!(s["interface"]["slot"], json!(3), "{s}");
        assert_eq!(s["interface"]["gap_mm"], json!(0.0));
    }
    // the fin: 7 tines, each band 0.8 x 1.0 x 0.4; band and rest are the support
    let fin = &l[0];
    let band = f(&fin["interface"]["band_mm3"]);
    assert!(near(band, 7.0 * 0.8 * 1.0 * 0.4, 1e-4), "{fin}");
    assert!(near(
        band + f(&fin["interface"]["rest_mm3"]),
        f(&fin["volume_mm3"]),
        2e-4
    ));
    // 0.2 more of wall and tines than with the gap: 10 x 0.2 of wall (1 thick)
    assert!(near(f(&fin["volume_mm3"]) - before[0], 10.0 * 0.2, 1e-3));
    // the thumbtack: the top 0.4 of its cone
    let tack = &l[1];
    let tip = frustum(ngon(0.49, 24), ngon(0.3, 24), 0.4);
    assert!(
        near(f(&tack["interface"]["band_mm3"]), tip, 1e-4),
        "{tack} vs {tip}"
    );
    // in the file: two objects per support, the band in slot 3, both closed, where they were made
    let m = export(&mut rig, "zg");
    let (rest, _) = object(&m, "Solid1 shark fin 1");
    let (top, o) = object(&m, "Solid1 shark fin 1 - Interface");
    closed(&rest);
    closed(&top);
    assert_eq!(o.meta("paracad:filament_slot"), Some("3"));
    assert_eq!(o.meta("paracad:piece"), Some("interface"));
    assert_eq!(o.meta("paracad:interface_gap_mm"), Some("0"));
    assert_eq!(o.meta("paracad:support_id"), Some("1"));
    assert_eq!(o.meta("paracad:role"), Some("support"));
    assert!(near(top.signed_volume(), 7.0 * 0.8 * 0.4, 1e-6));
    let (lo, hi) = top.bounding_box().unwrap();
    assert!(
        near(lo[2], 19.6, 2e-5) && near(hi[2], 20.0, 2e-5),
        "{lo:?} {hi:?}"
    );
    // the fin is 1 thick round y = 100 and 10 long round x = 87.5
    assert!(near(lo[1], 99.5, 1e-9) && near(hi[1], 100.5, 1e-9));
    assert!(lo[0] >= 82.5 - 1e-9 && hi[0] <= 92.5 + 1e-9);
    let (_, rest_hi) = rest.bounding_box().unwrap();
    assert!(near(rest_hi[2], 19.6, 2e-5));
    let (tip_mesh, _) = object(&m, "Solid1 thumbtack 2 - Interface");
    closed(&tip_mesh);
    assert!(near(tip_mesh.signed_volume(), tip, 1e-6));
    let (t_rest, _) = object(&m, "Solid1 thumbtack 2");
    assert!(near(
        t_rest.signed_volume() + tip_mesh.signed_volume(),
        f(&tack["volume_mm3"]),
        2e-4
    ));
    // the interface's gap: 0.1 under the shelf
    rig.ok(
        "print.region_interface",
        json!({"target": "supports", "gap_mm": 0.1}),
    );
    let l = list(&mut rig);
    assert!(near(f(&l[0]["top"]), 19.9, 1e-9), "{}", l[0]);
    // off: the gap is the support's own again and there is no interface object
    rig.ok(
        "print.region_interface",
        json!({"target": "supports", "enabled": false}),
    );
    let l = list(&mut rig);
    assert!(near(f(&l[0]["top"]), 19.8, 1e-9));
    assert!(l[0].get("interface").is_none());
    let m = export(&mut rig, "zg_off");
    assert!(m.objects.iter().all(|o| !o.name.ends_with("Interface")));
}

#[test]
fn under_a_sloping_shelf_every_tine_gets_its_own_band_from_its_own_top() {
    let mut rig = Rig::new("sup-zero-slope");
    t_part(&mut rig);
    rig.ok("print.orient", json!({"set": [0, 15, 0]}));
    let g = rig.ok("print.get", json!({}));
    let t = &g["bodies"][0]["translation"];
    // the left wing's middle (-7.5, 5, 20) turned 15 degrees about Y and moved
    let (s, c) = 15f64.to_radians().sin_cos();
    let at = [-7.5 * c + 20.0 * s + f(&t[0]), 5.0 + f(&t[1])];
    rig.ok(
        "print.support_add",
        json!({"type": "shark_fin", "at": at, "length": 8}),
    );
    rig.ok(
        "print.region_interface",
        json!({"target": "supports", "slot": 2, "layers": 2}),
    );
    let fin = list(&mut rig)[0].clone();
    let tops: Vec<f64> = fin["contacts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| f(&c[2]))
        .collect();
    assert!(tops.len() > 3, "{fin}");
    // each tine is level and has its own band 0.8 x 1 x 0.4 under its own top
    let band = f(&fin["interface"]["band_mm3"]);
    assert!(
        near(band, tops.len() as f64 * 0.8 * 0.4, 1e-4),
        "{band} for {} tines",
        tops.len()
    );
    let m = export(&mut rig, "slope");
    let name = format!("{} shark fin 1 - Interface", fin["body"].as_str().unwrap());
    let (bands, _) = object(&m, &name);
    closed(&bands);
    // every point of the bands is within 0.4 under the top of the tine it belongs to
    for p in &bands.points {
        let own = fin["contacts"]
            .as_array()
            .unwrap()
            .iter()
            .min_by(|a, b| (f(&a[0]) - p[0]).abs().total_cmp(&(f(&b[0]) - p[0]).abs()))
            .unwrap();
        assert!(
            p[2] <= f(&own[2]) + 1e-4 && p[2] >= f(&own[2]) - 0.4 - 1e-4,
            "{p:?} under {own}"
        );
    }
}

#[test]
fn a_contact_that_is_not_the_top_of_its_piece_gets_no_band_and_a_level_top_gets_its_prism() {
    use sf_print::support::interface::split_band;
    use sf_print::support::mesh::prism;
    let square = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
    let block = prism(&square, 0.0, 2.0);
    // a contact half-way up the block: the piece over the cut reaches higher than the contact
    assert!(split_band(&block, &[[1.0, 1.0, 1.0]], 0.4).is_err());
    // at its top: the top 0.4 of the block, 4 x 4 x 0.4, both parts closed
    let (rest, band) = split_band(&block, &[[1.0, 1.0, 2.0]], 0.4).unwrap();
    closed(&rest);
    closed(&band);
    assert!(near(band.signed_volume(), 6.4, 1e-12));
    assert!(near(rest.signed_volume(), 32.0 - 6.4, 1e-12));
    // a contact beside the block (not over it) gets nothing
    assert!(split_band(&block, &[[9.0, 9.0, 2.0]], 0.4).is_err());
    assert!(split_band(&block, &[[-5.0, 1.0, 2.0]], 0.4).is_err());
    assert!(split_band(&block, &[[1.0, -5.0, 2.0]], 0.4).is_err());
}

/// Two fins under the wings of the T (7 tines each): support 1 on the left wing, 2 on the right.
fn two_fins(rig: &mut Rig) {
    t_part(rig);
    rig.ok(
        "print.support_add",
        json!({"type": "shark_fin", "at": [87.5, 100], "length": 10}),
    );
    rig.ok(
        "print.support_add",
        json!({"type": "shark_fin", "at": [112.5, 100], "length": 10}),
    );
}

#[test]
fn only_the_support_that_is_flagged_gets_the_zero_gap_and_the_band() {
    let mut rig = Rig::new("sup-zero-one");
    two_fins(&mut rig);
    let before = list(&mut rig);
    let r = rig.ok("print.support_set", json!({"id": 1, "interface": true}));
    // asking for it on one support does not switch the body's supports on
    let g = rig.ok("print.get", json!({}));
    assert_eq!(g["interfaces"][0]["target"], json!("supports"));
    assert_eq!(g["interfaces"][0]["enabled"], json!(false), "{g}");
    assert_eq!(r["supports"][0]["interface_set"], json!(true));
    let l = list(&mut rig);
    // 1: meets the shelf (gap 0), 7 tines x 0.8 x 1.0 x 0.4 of band
    for c in l[0]["contacts"].as_array().unwrap() {
        assert!(near(f(&c[2]), 20.0, 2e-5), "{}", l[0]);
    }
    assert!(near(
        f(&l[0]["interface"]["band_mm3"]),
        7.0 * 0.8 * 1.0 * 0.4,
        1e-4
    ));
    assert_eq!(l[0]["zero_gap"], json!(true));
    // 2: untouched: the 0.2 gap, no band, the same volume as before
    for c in l[1]["contacts"].as_array().unwrap() {
        assert!(near(f(&c[2]), 19.8, 1e-9), "{}", l[1]);
    }
    assert!(l[1].get("interface").is_none());
    assert_eq!(l[1]["zero_gap"], json!(false));
    assert_eq!(l[1]["volume_mm3"], before[1]["volume_mm3"]);
    // 1 is 0.2 x 1.0 x 10 of wall taller than before
    assert!(near(
        f(&l[0]["volume_mm3"]) - f(&before[0]["volume_mm3"]),
        10.0 * 0.2,
        1e-3
    ));
    // in the file: a band for 1 only, in the interface slot
    let m = export(&mut rig, "one");
    let names: Vec<&str> = m.objects.iter().map(|o| o.name.as_str()).collect();
    assert!(
        names.contains(&"Solid1 shark fin 1 - Interface"),
        "{names:?}"
    );
    assert!(
        !names.iter().any(|n| n.starts_with("Solid1 shark fin 2 -")),
        "{names:?}"
    );
    let (top, o) = object(&m, "Solid1 shark fin 1 - Interface");
    closed(&top);
    assert!(near(top.signed_volume(), 7.0 * 0.8 * 0.4, 1e-6));
    assert_eq!(o.meta("paracad:support_id"), Some("1"));
    let (two, _) = object(&m, "Solid1 shark fin 2");
    assert!(near(two.signed_volume(), f(&l[1]["volume_mm3"]), 1e-3));
    // and the other one instead: flag 2, unflag 1
    rig.ok("print.support_set", json!({"id": 1, "interface": false}));
    rig.ok("print.support_set", json!({"id": 2, "interface": true}));
    let l = list(&mut rig);
    assert!(l[0].get("interface").is_none() && l[1].get("interface").is_some());
    let m = export(&mut rig, "other");
    assert!(
        m.objects
            .iter()
            .any(|o| o.name == "Solid1 shark fin 2 - Interface")
    );
    assert!(
        !m.objects
            .iter()
            .any(|o| o.name == "Solid1 shark fin 1 - Interface")
    );
}

#[test]
fn the_all_switch_sets_every_flag_and_a_single_flag_can_still_be_taken_back() {
    let mut rig = Rig::new("sup-zero-all");
    two_fins(&mut rig);
    rig.ok(
        "print.region_interface",
        json!({"target": "supports", "slot": 3, "enabled": true}),
    );
    let l = list(&mut rig);
    assert!(
        l.iter()
            .all(|s| s["interface_set"] == json!(true) && s["zero_gap"] == json!(true))
    );
    assert!(
        l.iter()
            .all(|s| near(f(&s["interface"]["band_mm3"]), 2.24, 1e-4))
    );
    // one taken back: the other keeps it
    rig.ok("print.support_set", json!({"id": 2, "interface": false}));
    let l = list(&mut rig);
    assert_eq!(l[0]["zero_gap"], json!(true));
    assert_eq!(l[1]["zero_gap"], json!(false));
    assert_eq!(l[1]["interface_set"], json!(false));
    // a support added afterwards follows the body's switch (still on)
    rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "at": [112.5, 100]}),
    );
    assert_eq!(list(&mut rig)[2]["zero_gap"], json!(true));
    // "all" off clears every flag
    rig.ok(
        "print.region_interface",
        json!({"target": "supports", "enabled": false}),
    );
    assert!(
        list(&mut rig)
            .iter()
            .all(|s| s["zero_gap"] == json!(false) && s["interface_set"] == json!(false))
    );
    // a mouse ear has no contact layers: refused, and the "all" switch leaves it unflagged
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
    rig.ok(
        "print.support_add",
        json!({"type": "mouse_ear", "at": [95, 95]}),
    );
    let (code, _) = rig.err("print.support_set", json!({"id": 1, "interface": true}));
    assert_eq!(code, "invalid_input");
    rig.ok(
        "print.region_interface",
        json!({"target": "supports", "enabled": true}),
    );
    let ear = list(&mut rig)[0].clone();
    assert_eq!(ear["interface_set"], json!(null), "{ear}");
    assert_eq!(ear["zero_gap"], json!(false));
    assert!(ear.get("interface").is_none());
}

#[test]
fn the_flag_survives_undo_save_and_reopen_and_an_old_recipe_reads_as_before() {
    let mut rig = Rig::new("sup-zero-file");
    two_fins(&mut rig);
    rig.ok("print.support_set", json!({"id": 2, "interface": true}));
    let want = list(&mut rig);
    assert_eq!(want[1]["zero_gap"], json!(true));
    // undo takes the flag (and the settings made with it) back; redo brings them
    rig.s.undo().unwrap();
    let back = list(&mut rig);
    assert_eq!(back[1]["zero_gap"], json!(false));
    assert!(
        rig.ok("print.get", json!({}))["interfaces"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    rig.s.redo().unwrap();
    assert_eq!(list(&mut rig), want);
    rig.ok("document.save", json!({"path": "z.sforge"}));
    let mut other = Rig::new("sup-zero-file2");
    other.s.project_dir = Some(rig.dir.clone());
    other.ok("document.open", json!({"path": "z.sforge"}));
    assert_eq!(list(&mut other), want);
    // the same bytes every time
    rig.ok("print.export", json!({"path": "a.3mf"}));
    rig.ok("print.export", json!({"path": "b.3mf"}));
    assert_eq!(
        std::fs::read(rig.dir.join("a.3mf")).unwrap(),
        std::fs::read(rig.dir.join("b.3mf")).unwrap()
    );
}

#[test]
fn a_recipe_from_before_the_flag_follows_the_body_setting_and_unset_is_not_written() {
    use sf_print::regions::{Interface, Target};
    use sf_print::support::interface::zero_gap;
    use sf_print::support::model::Support;
    let old = json!({
        "id": 1, "body": "B", "type": "shark_fin", "anchor": [0.0, 0.0, 1.0],
        "gap": 0.2, "include": true, "suggested": false
    });
    let sp: Support = serde_json::from_value(old).unwrap();
    assert_eq!(sp.interface, None);
    // not written when unset, so a recipe without the flag is the same text as before
    assert!(
        serde_json::to_value(&sp)
            .unwrap()
            .get("interface")
            .is_none()
    );
    let mut recipe = sf_print::model::Recipe::default();
    recipe.supports.push(sp.clone());
    assert!(!zero_gap(&recipe, &sp), "no setting: no interface");
    let mut on = Interface::new("B", Target::Supports, 1);
    recipe.interfaces.push(on.clone());
    assert!(!zero_gap(&recipe, &sp), "the body's switch is off");
    on.enabled = true;
    recipe.interfaces[0] = on;
    assert!(
        zero_gap(&recipe, &sp),
        "the body's switch is on: the old recipe is banded as before"
    );
    // its own flag wins over the body's
    let mut off = sp.clone();
    off.interface = Some(false);
    assert!(!zero_gap(&recipe, &off));
    assert_eq!(
        serde_json::to_value(&off).unwrap()["interface"],
        json!(false)
    );
}
